//! What to prepare for Song mode, and in which order.
//!
//! One builder does two kinds of work: the song being played (and the next one), and "prepare
//! all" in the background. The song being played interrupts a background build, which goes back
//! to the front of its list. Stopping the list never touches a song someone waits for, or
//! finished ones. The words of songs that were played come between the two: they can take minutes,
//! so any song the player wants goes first.

use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, UNIX_EPOCH};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

/// The background list as the app shows it.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct PrepareStatus {
    pub active: bool,
    /// The song being prepared now, for whichever reason.
    pub running: Option<PathBuf>,
    /// Background songs still to come, in order.
    pub waiting: Vec<PathBuf>,
    /// Background songs in this run, and how many are behind us.
    pub total: usize,
    pub done: usize,
    pub failed: usize,
    /// Held back until the Mac is charging.
    pub paused: bool,
    /// Why the list ended early, if it wasn't the user.
    pub problem: Option<String>,
    /// Seconds of work per second of music, measured on finished songs.
    pub pace: Option<f32>,
}

struct Running {
    path: PathBuf,
    cancel: Arc<AtomicBool>,
    /// Someone plays this song (or plays it next).
    wanted: bool,
    /// It's on the background list.
    batch: bool,
    /// It's ready, and gets its words.
    words: bool,
}

/// One song to build. Raise `cancel` to drop it.
pub struct Job {
    pub path: PathBuf,
    pub cancel: Arc<AtomicBool>,
    /// Background work: leave room for everything else.
    pub background: bool,
}

pub enum Outcome {
    /// The song map is on disk; `pace` when it was built just now.
    Ready {
        pace: Option<f32>,
    },
    Cancelled,
    Failed,
    /// Nothing more can be saved: no point in going on.
    Fatal(String),
}

/// Played songs that wait for their words; older ones get them when they're played again.
const WORDS_WAITING: usize = 3;

#[derive(Default)]
pub struct Plan {
    wanted: VecDeque<PathBuf>,
    /// Songs that need words: the one playing, then the latest.
    words: VecDeque<PathBuf>,
    batch: VecDeque<PathBuf>,
    running: Option<Running>,
    /// The song being played.
    current: PathBuf,
    /// Songs start without waiting for their words, and the next song is built before them.
    pub words_later: bool,
    active: bool,
    total: usize,
    done: usize,
    failed: usize,
    paused: bool,
    problem: Option<String>,
    pace: Option<f32>,
}

impl Plan {
    /// Songs to build for the player, most urgent first, replacing earlier
    /// wishes. `current` is the song being played: a build in its way stops.
    pub fn want(&mut self, songs: &[PathBuf], current: &Path) {
        self.wanted = songs.iter().cloned().collect();
        self.current = current.to_path_buf();
        let Some(r) = &mut self.running else { return };
        if r.cancel.load(Ordering::Relaxed) {
            return;
        }
        if self.wanted.contains(&r.path) {
            r.wanted = true;
            self.wanted.retain(|p| p != &r.path);
        } else if r.path != current {
            r.wanted = false;
        }
        let current_needs_it = self.wanted.iter().any(|p| p == current);
        let words_first = r.path == current && !self.words_later;
        let in_the_way = r.words && !r.batch && !self.wanted.is_empty() && !words_first;
        if current_needs_it || in_the_way || (!r.wanted && !r.batch && !r.words) {
            r.cancel.store(true, Ordering::Relaxed);
        }
    }

    /// A ready song needs its words written: the one `playing` before all others.
    pub fn want_words(&mut self, song: &Path, playing: bool) {
        let under_way = |r: &Running| r.path == song && (r.words || r.batch) && !r.cancel.load(Ordering::Relaxed);
        if self.running.as_ref().is_some_and(under_way) {
            return;
        }
        self.words.retain(|p| p != song);
        let at = if playing { 0 } else { self.words.len().min(1) };
        self.words.insert(at, song.to_path_buf());
        self.words.truncate(WORDS_WAITING);
    }

    /// Songs are split by another model: stop the song being built (a background one goes back to
    /// the front) and forget the pace.
    pub fn model_changed(&mut self) {
        // The list was made of songs the old model hadn't prepared: end it,
        // so the library shows what the new model has and can start again.
        self.stop_batch();
        self.words.clear();
        if let Some(r) = &mut self.running {
            r.words = false;
            r.cancel.store(true, Ordering::Relaxed);
        }
        self.pace = None;
    }

    /// Start the background list, or add to it while it runs. Songs already
    /// on it are left where they are.
    pub fn start_batch(&mut self, songs: impl IntoIterator<Item = PathBuf>) {
        if !self.active {
            self.batch.clear();
            (self.total, self.done, self.failed) = (0, 0, 0);
            (self.paused, self.problem) = (false, None);
        }
        let mut seen: HashSet<PathBuf> = self.batch.iter().cloned().collect();
        if let Some(r) = &self.running
            && r.batch
        {
            // Also one that's stopping for the player: it goes back on the list by itself.
            seen.insert(r.path.clone());
        }
        for p in songs {
            if !seen.insert(p.clone()) {
                continue;
            }
            self.total += 1;
            match &mut self.running {
                // Already being prepared for the player: count it, don't redo it.
                Some(r) if r.path == p && !r.cancel.load(Ordering::Relaxed) => r.batch = true,
                _ => self.batch.push_back(p),
            }
        }
        self.active = self.total > self.done;
    }

    /// Stop the background list. The song it was working on is dropped,
    /// unless it's also wanted by the player.
    pub fn stop_batch(&mut self) {
        self.batch.clear();
        self.active = false;
        self.paused = false;
        if let Some(r) = &mut self.running {
            r.batch = false;
            if !r.wanted && !r.words {
                r.cancel.store(true, Ordering::Relaxed);
            }
        }
    }

    /// Take songs off the background list. One being prepared for the player goes on.
    pub fn forget(&mut self, songs: &HashSet<PathBuf>) {
        let before = self.batch.len();
        self.batch.retain(|p| !songs.contains(p));
        self.total -= before - self.batch.len();
        self.words.retain(|p| !songs.contains(p));
        if let Some(r) = &mut self.running
            && (r.batch || r.words)
            && songs.contains(&r.path)
        {
            self.total -= r.batch as usize;
            (r.batch, r.words) = (false, false);
            if !r.wanted {
                r.cancel.store(true, Ordering::Relaxed);
            }
        }
        self.settle();
    }

    /// Hold the background list back (low battery), or let it go on.
    pub fn set_paused(&mut self, paused: bool) -> bool {
        let paused = paused && self.active;
        std::mem::replace(&mut self.paused, paused) != paused
    }

    /// The next song to build, if nothing is being built.
    pub fn take(&mut self) -> Option<Job> {
        if self.running.is_some() {
            return None;
        }
        let words_first = !self.words_later
            && self.words.front() == Some(&self.current)
            && self.wanted.front() != Some(&self.current);
        let next = if words_first { None } else { self.wanted.pop_front() };
        let (path, wanted, batch, words) = if let Some(p) = next {
            let listed = self.batch.iter().position(|b| b == &p);
            if let Some(i) = listed {
                self.batch.remove(i);
            }
            (p, true, listed.is_some(), false)
        } else if let Some(p) = self.words.pop_front() {
            (p, false, false, true)
        } else if self.active && !self.paused {
            (self.batch.pop_front()?, false, true, false)
        } else {
            return None;
        };
        let cancel = Arc::new(AtomicBool::new(false));
        self.running = Some(Running { path: path.clone(), cancel: cancel.clone(), wanted, batch, words });
        Some(Job { path, cancel, background: !wanted })
    }

    /// The running build ended. Returns whether the player wants the song.
    pub fn finish(&mut self, outcome: Outcome) -> bool {
        let Some(r) = self.running.take() else {
            return false;
        };
        if let Outcome::Ready { pace: Some(p) } = outcome {
            self.pace = Some(self.pace.map_or(p, |old| 0.6 * old + 0.4 * p));
        }
        if r.words && matches!(outcome, Outcome::Cancelled) {
            // Its place is behind the song that was in a hurry.
            self.words.push_front(r.path.clone());
            self.words.truncate(WORDS_WAITING);
        }
        if r.batch {
            match &outcome {
                // Interrupted by the song being played: first in line again.
                Outcome::Cancelled => self.batch.push_front(r.path),
                Outcome::Ready { .. } => self.done += 1,
                Outcome::Failed => {
                    self.done += 1;
                    self.failed += 1;
                }
                Outcome::Fatal(why) => {
                    self.problem = Some(why.clone());
                    self.batch.clear();
                    self.active = false;
                }
            }
        }
        self.settle();
        r.wanted
    }

    fn settle(&mut self) {
        if self.batch.is_empty() && !self.running.as_ref().is_some_and(|r| r.batch) {
            self.active = false;
            self.paused = false;
        }
    }

    pub fn active(&self) -> bool {
        self.active
    }

    /// Being worked on for the player right now, its words included.
    pub fn at_work(&self, path: &Path) -> bool {
        self.running.as_ref().is_some_and(|r| r.path == path && r.wanted && !r.cancel.load(Ordering::Relaxed))
    }

    /// Being built, or about to be, for the player. A song that only gets its words is ready.
    pub fn building(&self, path: &Path) -> bool {
        self.wanted.iter().any(|p| p == path)
            || self.running.as_ref().is_some_and(|r| {
                r.path == path && (r.wanted || !r.words) && !r.cancel.load(Ordering::Relaxed)
            })
    }

    pub fn status(&self) -> PrepareStatus {
        PrepareStatus {
            active: self.active,
            running: self.running.as_ref().filter(|r| !r.cancel.load(Ordering::Relaxed)).map(|r| r.path.clone()),
            waiting: self.batch.iter().cloned().collect(),
            total: self.total,
            done: self.done,
            failed: self.failed,
            paused: self.paused,
            problem: self.problem.clone(),
            pace: self.pace,
        }
    }
}

/// How far a build is as a whole, so one number climbs evenly from 0 to 1. `split` is the
/// separation's share of the time (measured: 0.95 for HT-Demucs, 0.8 for Spleeter), decoding
/// takes 2%, the melody 45% of the rest.
pub fn overall(stage: &str, p: f32, split: f32) -> f32 {
    let decode = 0.02;
    let melody = decode + split + 0.45 * (1.0 - decode - split);
    let (from, to) = match stage {
        "decode" => (0.0, decode),
        "separate" => (decode, decode + split),
        "melody" => (decode + split, melody),
        _ => (melody, 1.0),
    };
    from + (to - from) * p.clamp(0.0, 1.0)
}

#[derive(Clone, Serialize, Deserialize)]
struct Entry {
    size: u64,
    modified: u128,
    key: String,
}

/// Remembers each file's content hash, so telling which songs are prepared doesn't read them all
/// again. A changed size or date means a new hash.
pub struct FileKeys(Arc<Keys>);

struct Keys {
    file: PathBuf,
    map: Mutex<HashMap<PathBuf, Entry>>,
    /// The map has keys the file doesn't, and a thread is about to write it.
    unsaved: AtomicBool,
}

/// Keys found within this long of each other are written together.
const KEYS_TOGETHER: Duration = Duration::from_secs(1);

impl FileKeys {
    pub fn load(file: PathBuf) -> FileKeys {
        let map = fs::read(&file).ok().and_then(|b| postcard::from_bytes(&b).ok()).unwrap_or_default();
        FileKeys(Arc::new(Keys { file, map: Mutex::new(map), unsaved: AtomicBool::new(false) }))
    }

    fn stamp(path: &Path) -> io::Result<(u64, u128)> {
        let m = fs::metadata(path)?;
        let t = m.modified()?.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        Ok((m.len(), t))
    }

    /// The key if the file was hashed before and hasn't changed since.
    pub fn known(&self, path: &Path) -> Option<String> {
        let (size, modified) = Self::stamp(path).ok()?;
        let map = self.0.map.lock();
        let e = map.get(path)?;
        (e.size == size && e.modified == modified).then(|| e.key.clone())
    }

    pub fn key(&self, path: &Path) -> io::Result<String> {
        if let Some(k) = self.known(path) {
            return Ok(k);
        }
        let (size, modified) = Self::stamp(path)?;
        let key = crate::cache::file_key(path)?;
        self.0.map.lock().insert(path.to_path_buf(), Entry { size, modified, key: key.clone() });
        if !self.0.unsaved.swap(true, Ordering::AcqRel) {
            let keys = self.0.clone();
            std::thread::spawn(move || {
                std::thread::sleep(KEYS_TOGETHER);
                keys.save();
            });
        }
        Ok(key)
    }

    /// Keys that only files have which `kept` says no to.
    pub fn left(&self, kept: impl Fn(&Path) -> bool) -> HashSet<String> {
        let map = self.0.map.lock();
        let used: HashSet<&String> = map.iter().filter(|(p, _)| kept(p)).map(|(_, e)| &e.key).collect();
        map.values().map(|e| &e.key).filter(|k| !used.contains(k)).cloned().collect()
    }

    /// Write keys still waiting to be, before PalmSong closes.
    pub fn flush(&self) {
        self.0.save();
    }
}

impl Keys {
    /// Only a shortcut: if it can't be saved, files are hashed again.
    fn save(&self) {
        let map = self.map.lock();
        if !self.unsaved.swap(false, Ordering::AcqRel) {
            return;
        }
        if let Ok(b) = postcard::to_stdvec(&*map) {
            let tmp = self.file.with_extension("tmp");
            let _ = self.file.parent().map(fs::create_dir_all);
            if fs::write(&tmp, b).is_ok() {
                let _ = fs::rename(tmp, &self.file);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> PathBuf {
        PathBuf::from(s)
    }
    fn songs(s: &str) -> Vec<PathBuf> {
        s.split_whitespace().map(p).collect()
    }
    const READY: Outcome = Outcome::Ready { pace: None };

    #[test]
    fn the_list_is_worked_through_in_order() {
        let mut plan = Plan::default();
        plan.start_batch(songs("a b a c"));
        assert_eq!(plan.status().total, 3);
        for (i, want) in ["a", "b", "c"].iter().enumerate() {
            let j = plan.take().unwrap();
            assert_eq!(j.path, p(want));
            assert!(j.background);
            assert!(plan.take().is_none(), "one at a time");
            assert!(!plan.finish(READY));
            assert_eq!(plan.status().done, i + 1);
        }
        assert!(!plan.active());
        assert!(plan.take().is_none());
    }

    #[test]
    fn stopping_drops_only_the_song_in_progress() {
        let mut plan = Plan::default();
        plan.start_batch(songs("a b c"));
        plan.take().unwrap();
        plan.finish(READY);
        let b = plan.take().unwrap();
        plan.stop_batch();
        assert!(b.cancel.load(Ordering::Relaxed));
        let s = plan.status();
        assert!(!s.active && s.running.is_none() && s.waiting.is_empty());
        assert_eq!(s.done, 1);
        plan.finish(Outcome::Cancelled);
        assert!(plan.take().is_none(), "a stopped list stays stopped");
        // Pressing the button again picks up the rest.
        plan.start_batch(songs("b c"));
        let j = plan.take().unwrap();
        assert_eq!(j.path, p("b"));
        assert!(!j.cancel.load(Ordering::Relaxed));
    }

    #[test]
    fn another_model_ends_the_list_and_drops_the_build() {
        let mut plan = Plan::default();
        plan.start_batch(songs("a b c"));
        let j = plan.take().unwrap();
        plan.model_changed();
        assert!(j.cancel.load(Ordering::Relaxed));
        assert!(!plan.status().active);
        plan.finish(Outcome::Cancelled);
        assert!(plan.take().is_none());
        assert!(plan.status().waiting.is_empty());
    }

    #[test]
    fn starting_again_before_the_stopped_build_has_ended() {
        let mut plan = Plan::default();
        plan.start_batch(songs("a b"));
        plan.take().unwrap();
        plan.stop_batch();
        plan.start_batch(songs("a b"));
        assert_eq!((plan.status().total, plan.status().waiting.len()), (2, 2));
        plan.finish(Outcome::Cancelled);
        assert_eq!(plan.status().waiting, songs("a b"), "not counted twice");
        assert_eq!(plan.take().unwrap().path, p("a"));
        plan.finish(READY);
        plan.take().unwrap();
        plan.finish(READY);
        assert_eq!(plan.status().done, 2);
        assert!(!plan.active());
    }

    #[test]
    fn the_song_being_played_goes_first_and_the_list_carries_on() {
        let mut plan = Plan::default();
        plan.start_batch(songs("a b c"));
        let a = plan.take().unwrap();
        plan.want(&songs("x c"), &p("x"));
        assert!(a.cancel.load(Ordering::Relaxed));
        assert!(plan.building(&p("x")));
        plan.finish(Outcome::Cancelled);
        let x = plan.take().unwrap();
        assert_eq!(x.path, p("x"));
        assert!(!x.background);
        assert!(plan.finish(READY));
        // The next song is on the list too: built once, counted there.
        assert_eq!(plan.take().unwrap().path, p("c"));
        assert!(plan.finish(READY));
        assert_eq!(plan.status().done, 1);
        assert_eq!(plan.take().unwrap().path, p("a"));
        plan.finish(READY);
        assert_eq!(plan.take().unwrap().path, p("b"));
        plan.finish(READY);
        assert!(!plan.active());
    }

    #[test]
    fn a_ready_song_playing_leaves_the_list_alone() {
        let mut plan = Plan::default();
        plan.start_batch(songs("a b"));
        let a = plan.take().unwrap();
        plan.want(&[], &p("x"));
        plan.want(&songs("y"), &p("x")); // only the next song is missing
        assert!(!a.cancel.load(Ordering::Relaxed));
        plan.finish(READY);
        assert_eq!(plan.take().unwrap().path, p("y"));
    }

    #[test]
    fn stopping_keeps_a_song_someone_waits_for() {
        let mut plan = Plan::default();
        plan.start_batch(songs("a b"));
        let a = plan.take().unwrap();
        plan.want(&songs("a"), &p("a"));
        plan.stop_batch();
        assert!(!a.cancel.load(Ordering::Relaxed));
        assert_eq!(plan.status().running, Some(p("a")));
        assert!(plan.finish(READY));
        assert!(plan.take().is_none());
    }

    #[test]
    fn a_left_song_is_dropped_unless_its_on_the_list() {
        let mut plan = Plan::default();
        plan.want(&songs("x"), &p("x"));
        let x = plan.take().unwrap();
        plan.want(&[], &p("z"));
        assert!(x.cancel.load(Ordering::Relaxed));
        plan.finish(Outcome::Cancelled);
        assert!(plan.take().is_none());

        plan.want(&songs("x"), &p("x"));
        let x = plan.take().unwrap();
        plan.start_batch(songs("x a"));
        assert_eq!(plan.status().waiting, songs("a"));
        plan.want(&[], &p("z"));
        assert!(!x.cancel.load(Ordering::Relaxed));
        assert!(!plan.finish(READY));
        assert_eq!(plan.status().done, 1);
    }

    #[test]
    fn failures_are_skipped_but_a_full_disk_ends_it() {
        let mut plan = Plan::default();
        plan.start_batch(songs("a b c"));
        plan.take().unwrap();
        plan.finish(Outcome::Failed);
        assert!(plan.active());
        plan.take().unwrap();
        plan.finish(Outcome::Fatal("disk full".into()));
        let s = plan.status();
        assert!(!s.active && s.waiting.is_empty());
        assert_eq!((s.failed, s.problem.as_deref()), (1, Some("disk full")));
        plan.start_batch(songs("b"));
        assert_eq!(plan.status().problem, None);
    }

    #[test]
    fn pausing_holds_the_list_but_not_the_player() {
        let mut plan = Plan::default();
        assert!(!plan.set_paused(true), "nothing to pause");
        plan.start_batch(songs("a"));
        assert!(plan.set_paused(true));
        assert!(plan.take().is_none());
        plan.want(&songs("x"), &p("x"));
        assert_eq!(plan.take().unwrap().path, p("x"));
        plan.finish(READY);
        assert!(plan.active(), "still on hold");
        assert!(plan.set_paused(false));
        assert_eq!(plan.take().unwrap().path, p("a"));
    }

    #[test]
    fn the_playing_song_gets_its_words_before_the_next_is_built() {
        let mut plan = Plan::default();
        plan.want(&songs("b"), &p("a"));
        plan.want_words(&p("a"), true);
        let a = plan.take().unwrap();
        assert_eq!(a.path, p("a"));
        plan.want(&songs("b"), &p("a"));
        assert!(!a.cancel.load(Ordering::Relaxed));
        plan.finish(READY);
        assert!(plan.take().unwrap().path == p("b") && plan.at_work(&p("b")));
        // Another song is played, and has to be built first.
        plan.want(&songs("c d"), &p("c"));
        assert!(!plan.at_work(&p("b")));
        plan.finish(Outcome::Cancelled);
        assert_eq!(plan.take().unwrap().path, p("c"));
    }

    #[test]
    fn words_come_after_the_songs_the_player_wants() {
        let mut plan = Plan { words_later: true, ..Plan::default() };
        plan.start_batch(songs("z"));
        plan.take().unwrap();
        plan.want_words(&p("a"), true);
        plan.finish(READY);
        let a = plan.take().unwrap();
        assert!(a.path == p("a") && a.background);
        assert!(!plan.building(&p("a")), "it's ready already");
        // The song after it isn't ready: the words wait, and go on afterwards.
        plan.want(&songs("b"), &p("a"));
        assert!(a.cancel.load(Ordering::Relaxed));
        plan.finish(Outcome::Cancelled);
        assert_eq!(plan.take().unwrap().path, p("b"));
        plan.finish(READY);
        plan.want_words(&p("b"), true);
        plan.want_words(&p("c"), false);
        for (song, why) in [("b", "it plays"), ("c", "it's next")] {
            assert_eq!(plan.take().unwrap().path, p(song), "{why}");
            plan.finish(READY);
        }
        let a = plan.take().unwrap();
        // Leaving the song or stopping the list doesn't stop them.
        plan.want(&[], &p("c"));
        plan.stop_batch();
        assert!(!a.cancel.load(Ordering::Relaxed));
        plan.forget(&songs("a").into_iter().collect());
        assert!(a.cancel.load(Ordering::Relaxed));
        plan.finish(Outcome::Cancelled);
        assert!(plan.take().is_none());
    }

    #[test]
    fn removed_songs_leave_the_list() {
        let mut plan = Plan::default();
        plan.start_batch(songs("a b c"));
        let a = plan.take().unwrap();
        plan.forget(&songs("a c").into_iter().collect());
        assert!(a.cancel.load(Ordering::Relaxed));
        assert_eq!((plan.status().total, plan.status().waiting), (1, songs("b")));
        plan.finish(Outcome::Cancelled);
        assert_eq!(plan.take().unwrap().path, p("b"));
        plan.forget(&songs("b").into_iter().collect());
        assert!(!plan.active());
    }

    #[test]
    fn adding_an_interrupted_song_again_counts_it_once() {
        let mut plan = Plan::default();
        plan.start_batch(songs("a b"));
        plan.take().unwrap();
        plan.want(&songs("x"), &p("x"));
        plan.start_batch(songs("a c"));
        plan.finish(Outcome::Cancelled);
        let s = plan.status();
        assert_eq!((s.total, s.waiting), (3, songs("a b c")));
    }

    #[test]
    fn progress_only_climbs() {
        for split in [0.8, 0.95] {
            let mut last = -1.0;
            for stage in ["decode", "separate", "melody", "instrument"] {
                for i in 0..=10 {
                    let v = overall(stage, i as f32 / 10.0, split);
                    assert!(v >= last, "{stage} {i}");
                    last = v;
                }
            }
            assert!((last - 1.0).abs() < 1e-6);
        }
    }

    #[test]
    fn file_keys_are_remembered_until_the_file_changes() {
        let dir = std::env::temp_dir().join(format!("palmsong-keys-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let (song, index) = (dir.join("song"), dir.join("keys.bin"));
        fs::write(&song, b"one").unwrap();
        let keys = FileKeys::load(index.clone());
        assert_eq!(keys.known(&song), None);
        let k = keys.key(&song).unwrap();
        assert_eq!(k, crate::cache::file_key(&song).unwrap());
        keys.flush();
        let again = FileKeys::load(index);
        assert_eq!(again.known(&song), Some(k.clone()));
        fs::write(&song, b"three").unwrap();
        assert_eq!(again.known(&song), None);
        assert_ne!(again.key(&song).unwrap(), k);
        assert!(again.key(&dir.join("missing")).is_err());
        let _ = fs::remove_dir_all(dir);
    }
}
