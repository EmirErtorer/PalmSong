//! The library: scanned tracks, persisted as JSON, scanned in the background.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use engine::library::{Track, expand_paths, scan_file};
use parking_lot::Mutex;

/// How often the library is saved while songs are added.
const SAVE_EVERY: Duration = Duration::from_secs(4);

pub struct Library {
    pub tracks: Vec<Track>,
    /// Files taken out of the library: looking through the watched folders
    /// doesn't bring them back, adding them again does.
    removed: HashSet<PathBuf>,
    file: PathBuf,
    pub cover_dir: PathBuf,
}

impl Library {
    pub fn load(data_dir: &Path, cache_dir: &Path) -> Library {
        let file = data_dir.join("library.json");
        Library {
            tracks: crate::keep::read_list(&file),
            removed: crate::keep::read_list(&data_dir.join("removed.json")).into_iter().collect(),
            file,
            cover_dir: cache_dir.join("covers"),
        }
    }

    /// Where the library and everything else that can't be made again is kept.
    pub fn data_dir(&self) -> &Path {
        self.file.parent().unwrap_or(Path::new("."))
    }

    pub fn save(&self) {
        write_json(&self.file, &self.tracks);
    }

    fn save_removed(&self) {
        write_json(&self.data_dir().join("removed.json"), &self.removed);
    }

    pub fn by_ids(&self, ids: &[String]) -> Vec<Track> {
        if let [id] = ids {
            return self.tracks.iter().find(|t| &t.id == id).cloned().into_iter().collect();
        }
        let by_id: HashMap<&String, &Track> = self.tracks.iter().map(|t| (&t.id, t)).collect();
        ids.iter().filter_map(|id| by_id.get(id).map(|t| (*t).clone())).collect()
    }

    pub fn remove(&mut self, ids: &[String]) {
        let set: HashSet<&String> = ids.iter().collect();
        let (gone, kept): (Vec<Track>, Vec<Track>) =
            std::mem::take(&mut self.tracks).into_iter().partition(|t| set.contains(&t.id));
        self.tracks = kept;
        self.removed.extend(gone.into_iter().map(|t| t.path));
        // Several songs can share one file (cue sheets).
        for t in &self.tracks {
            self.removed.remove(&t.path);
        }
        self.save_removed();
    }
}

pub fn write_json(file: &Path, what: &impl serde::Serialize) {
    if let Ok(b) = serde_json::to_vec(what) {
        crate::keep::save(file, b);
    }
}

/// Scan files or folders and merge them into the library, calling `progress(done, total, added)`.
/// Returns the new tracks. `asked`: someone added these, so songs removed before come back. What's
/// found so far stays when `stop` says to end it.
pub fn scan_into(
    lib: &Arc<Mutex<Library>>,
    paths: Vec<PathBuf>,
    asked: bool,
    stop: impl Fn() -> bool + Sync,
    mut progress: impl FnMut(usize, usize, &[Track]),
) -> Vec<Track> {
    let files = expand_paths(&paths);
    let (cover_dir, known) = {
        let mut lib = lib.lock();
        let mut known: HashSet<PathBuf> = lib.tracks.iter().map(|t| t.path.clone()).collect();
        if asked {
            let before = lib.removed.len();
            files.iter().for_each(|f| {
                lib.removed.remove(f);
            });
            if lib.removed.len() != before {
                lib.save_removed();
            }
        }
        known.extend(lib.removed.iter().cloned());
        (lib.cover_dir.clone(), known)
    };
    let total = files.len();
    let new: Vec<&PathBuf> = files.iter().filter(|f| !known.contains(*f)).collect();
    let before = total - new.len();
    let mut added_all: Vec<Track> = Vec::new();
    let mut batch = Vec::new();
    let mut saved = Instant::now();
    in_order(
        &new,
        &stop,
        |f| scan_file(f, &cover_dir),
        |i, tracks| {
            batch.extend(tracks);
            if batch.len() >= 8 || i + 1 == new.len() {
                lib.lock().tracks.extend(batch.iter().cloned());
                progress(before + i + 1, total, &batch);
                added_all.append(&mut batch);
                // A big folder takes long: what's found isn't lost if PalmSong closes.
                if saved.elapsed() >= SAVE_EVERY {
                    lib.lock().save();
                    saved = Instant::now();
                }
            }
        },
    );
    // It ended early.
    if !batch.is_empty() {
        lib.lock().tracks.extend(batch.iter().cloned());
        progress(total, total, &batch);
        added_all.append(&mut batch);
    }
    progress(total, total, &[]);
    if !added_all.is_empty() {
        lib.lock().save();
    }
    added_all
}

/// Does `work` on a few items at a time, and gives the results to `then` in the items' order.
/// Begins no more of them once `stop` says so.
fn in_order<T: Sync, R: Send>(items: &[T], stop: impl Fn() -> bool + Sync, work: impl Fn(&T) -> R + Sync, mut then: impl FnMut(usize, R)) {
    let next = AtomicUsize::new(0);
    // Little room, so that one slow file doesn't let the others pile up.
    let (tx, rx) = crossbeam_channel::bounded(32);
    std::thread::scope(|s| {
        for _ in 0..engine::work::few_threads().min(items.len()) {
            let (tx, next, work, stop) = (tx.clone(), &next, &work, &stop);
            s.spawn(move || {
                while !stop() {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(x) = items.get(i) else { break };
                    if tx.send((i, work(x))).is_err() {
                        break;
                    }
                }
            });
        }
        drop(tx);
        let mut early = HashMap::new();
        let mut turn = 0;
        for (i, r) in rx {
            early.insert(i, r);
            while let Some(r) = early.remove(&turn) {
                then(turn, r);
                turn += 1;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn results_come_in_order() {
        let items: Vec<u64> = (0..100).collect();
        let mut got = Vec::new();
        in_order(
            &items,
            || false,
            |&x| {
                std::thread::sleep(std::time::Duration::from_micros(x * 37 % 11 * 50));
                x * 2
            },
            |i, r| got.push((i as u64, r)),
        );
        assert_eq!(got, items.iter().map(|&x| (x, x * 2)).collect::<Vec<_>>());
        in_order(&[] as &[u64], || false, |&x| x, |_, _| panic!("nothing to do"));
    }

    #[test]
    fn removed_songs_stay_away_until_added_again() {
        let dir = std::env::temp_dir().join(format!("palmsong-removed-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let music = dir.join("music");
        std::fs::create_dir_all(&music).unwrap();
        for n in ["a.mp3", "b.mp3"] {
            std::fs::write(music.join(n), b"not really a song").unwrap();
        }
        let load = || Arc::new(Mutex::new(Library::load(&dir, &dir)));
        let lib = load();
        let scan = |lib: &Arc<Mutex<Library>>, asked| scan_into(lib, vec![music.clone()], asked, || false, |_, _, _| {}).len();
        assert_eq!(scan(&lib, false), 2);
        let id = lib.lock().tracks[0].id.clone();
        lib.lock().remove(&[id]);
        lib.lock().save();
        // Also after a restart.
        let lib = load();
        assert_eq!((scan(&lib, false), lib.lock().tracks.len()), (0, 1));
        assert_eq!((scan(&lib, true), lib.lock().tracks.len()), (1, 2));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
