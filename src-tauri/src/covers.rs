//! Keeps the cover files in line with "Smaller cover art": turned on, full-size covers are
//! shrunk; turned off, shrunk ones are read again from their songs. Songs point at the new files
//! before the old ones go. It runs at every start too, to finish a pass that was cut short, bring
//! back covers the system cleared, and remove unused ones.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, SystemTime};

use engine::covers;
use engine::decode::FileDecoder;
use parking_lot::Mutex;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::state::AppState;

/// Each pass gets a number; a pass stops when a newer one is asked for.
static RUN: AtomicU64 = AtomicU64::new(0);
/// One pass at a time: a new one waits for the old one to stop.
static ONE: Mutex<()> = Mutex::new(());
static BUSY: AtomicBool = AtomicBool::new(false);
static DONE: AtomicUsize = AtomicUsize::new(0);
static TOTAL: AtomicUsize = AtomicUsize::new(0);

/// A cover no song uses is only removed once it's this old: a song being
/// added writes its cover a moment before it joins the library.
const ORPHAN_AGE: Duration = Duration::from_secs(600);

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct CoverInfo {
    /// Space the covers use now.
    pub bytes: u64,
    pub files: usize,
    pub busy: bool,
    pub done: usize,
    pub total: usize,
    /// After turning it off: shrunk covers whose songs couldn't be read
    /// (moved, or on a drive that isn't connected). They stay small.
    pub kept_small: usize,
}

static KEPT_SMALL: AtomicUsize = AtomicUsize::new(0);

pub fn info(dir: &Path) -> CoverInfo {
    let size = |dir: &Path| {
        let files = std::fs::read_dir(dir).into_iter().flatten().flatten();
        files.filter_map(|e| e.metadata().ok()).filter(|m| m.is_file()).fold((0, 0), |(b, n), m| (b + m.len(), n + 1))
    };
    let (bytes, files) = size(dir);
    let bytes = bytes + size(&covers::small_dir(dir)).0;
    CoverInfo {
        bytes,
        files,
        busy: BUSY.load(Ordering::Relaxed),
        done: DONE.load(Ordering::Relaxed),
        total: TOTAL.load(Ordering::Relaxed),
        kept_small: KEPT_SMALL.load(Ordering::Relaxed),
    }
}

fn emit(app: &AppHandle, dir: &Path) {
    let _ = app.emit("covers", info(dir));
}

/// Start a pass in the background (the setting changed).
pub fn start(app: AppHandle) {
    let run = RUN.fetch_add(1, Ordering::SeqCst) + 1;
    let _ = std::thread::Builder::new().name("covers".into()).spawn(move || {
        engine::work::go_easy();
        tidy(&app, run)
    });
}

/// Run a pass here (at start, on the library thread).
pub fn tidy_now(app: &AppHandle) {
    let run = RUN.fetch_add(1, Ordering::SeqCst) + 1;
    tidy(app, run);
}

fn tidy(app: &AppHandle, run: u64) {
    let _one = ONE.lock();
    let stale = || RUN.load(Ordering::SeqCst) != run;
    if stale() {
        return;
    }
    let st = app.state::<AppState>();
    let shrink = covers::shrink_on();
    // Each cover file and the songs that use it.
    let (dir, uses): (PathBuf, HashMap<PathBuf, Vec<PathBuf>>) = {
        let lib = st.library.lock();
        let mut uses: HashMap<PathBuf, Vec<PathBuf>> = HashMap::new();
        for t in &lib.tracks {
            if let Some(c) = &t.cover {
                let songs = uses.entry(c.clone()).or_default();
                if !songs.contains(&t.path) {
                    songs.push(t.path.clone());
                }
            }
        }
        (lib.cover_dir.clone(), uses)
    };
    // What needs doing: covers in the wrong form, and covers that are gone.
    let mut todo: Vec<(&PathBuf, &Vec<PathBuf>)> =
        uses.iter().filter(|(c, _)| !c.exists() || covers::is_shrunk(c) != shrink).collect();
    todo.sort();
    if !shrink {
        KEPT_SMALL.store(0, Ordering::Relaxed);
    }
    let mut moved: HashMap<PathBuf, PathBuf> = HashMap::new();
    if !todo.is_empty() {
        BUSY.store(true, Ordering::Relaxed);
        DONE.store(0, Ordering::Relaxed);
        TOTAL.store(todo.len(), Ordering::Relaxed);
        emit(app, &dir);
        let mut kept_small = 0;
        for (i, (cover, songs)) in todo.iter().enumerate() {
            if stale() {
                break;
            }
            let new = if shrink && cover.exists() {
                // Small art, or art that isn't a readable image, stays as is.
                covers::shrink_file(cover)
            } else {
                // Read the art from the song again; saved as the setting says.
                let found = from_songs(&dir, songs);
                if found.is_none() && cover.exists() {
                    kept_small += 1;
                }
                found
            };
            if let Some(n) = new.filter(|n| n != *cover) {
                moved.insert((*cover).clone(), n);
            }
            DONE.store(i + 1, Ordering::Relaxed);
            if i % 20 == 19 {
                emit(app, &dir);
            }
        }
        KEPT_SMALL.store(kept_small, Ordering::Relaxed);
    }
    if !moved.is_empty() {
        let referenced: HashSet<PathBuf> = {
            let mut lib = st.library.lock();
            for t in lib.tracks.iter_mut() {
                if let Some(n) = t.cover.as_ref().and_then(|c| moved.get(c)) {
                    t.cover = Some(n.clone());
                }
            }
            lib.save();
            lib.tracks.iter().filter_map(|t| t.cover.clone()).collect()
        };
        st.engine.retarget_covers(&moved);
        let _ = app.emit("library", st.library.lock().tracks.clone());
        crate::commands::playback::emit_queue(app, &st);
        for old in moved.keys().filter(|o| !referenced.contains(*o)) {
            let _ = std::fs::remove_file(old);
        }
        log::info!("covers: {} {}", if shrink { "shrunk" } else { "restored" }, moved.len());
    }
    remove_unused(&st, &dir);
    BUSY.store(false, Ordering::Relaxed);
    emit(app, &dir);
}

/// The art of the first of these songs that can be read, saved again.
fn from_songs(dir: &Path, songs: &[PathBuf]) -> Option<PathBuf> {
    songs.iter().find_map(|s| {
        let dec = FileDecoder::open(s).ok()?;
        let c = dec.cover.as_ref()?;
        covers::save(dir, &c.data, &c.mime)
    })
}

/// Covers (and half-written files) no song uses, once they're old enough.
fn remove_unused(st: &AppState, dir: &Path) {
    let used: HashSet<PathBuf> = st.library.lock().tracks.iter().filter_map(|t| t.cover.clone()).collect();
    let n = sweep(dir, &used, ORPHAN_AGE);
    if n > 0 {
        log::info!("covers: removed {n} no song uses");
    }
    remove_unused_small(dir, &used);
    remove_unused_small(&chosen_dir(st), &self::used(st));
}

/// Small copies of covers that are gone.
fn remove_unused_small(dir: &Path, used: &HashSet<PathBuf>) {
    let names: HashSet<String> =
        used.iter().filter_map(|p| Some(p.file_stem()?.to_string_lossy().into_owned())).collect();
    for e in std::fs::read_dir(covers::small_dir(dir)).into_iter().flatten().flatten() {
        let p = e.path();
        if covers::small_of(&p).is_none_or(|n| !names.contains(&n)) {
            let _ = std::fs::remove_file(p);
        }
    }
}

/// Where pictures people chose as covers are kept, for playlists and songs:
/// with the app's data, since nothing could bring them back.
pub fn chosen_dir(st: &AppState) -> PathBuf {
    st.library.lock().data_dir().join("chosen-covers")
}

/// The covers songs and playlists have.
pub fn used(st: &AppState) -> HashSet<PathBuf> {
    let mut used: HashSet<PathBuf> = st.library.lock().tracks.iter().filter_map(|t| t.cover.clone()).collect();
    used.extend(st.playlists.lock().lists.iter().filter_map(|p| p.cover.clone()));
    used.extend(st.engine.queue().0.into_iter().filter_map(|t| t.cover));
    used
}

/// Remove chosen covers nothing uses any more. Ones made in the last minute
/// stay: a cover is made just before what it's for is saved.
pub fn tidy_chosen(st: &AppState) {
    sweep(&chosen_dir(st), &used(st), Duration::from_secs(60));
}

/// Removes the files in `dir` that aren't `used` and are older than `age`.
fn sweep(dir: &Path, used: &HashSet<PathBuf>, age: Duration) -> usize {
    let Ok(rd) = std::fs::read_dir(dir) else { return 0 };
    let now = SystemTime::now();
    let mut n = 0;
    for e in rd.flatten() {
        let p = e.path();
        let old =
            e.metadata().and_then(|m| m.modified()).is_ok_and(|t| now.duration_since(t).unwrap_or_default() > age);
        if old && !used.contains(&p) && std::fs::remove_file(&p).is_ok() {
            n += 1;
        }
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sweeps_only_old_unused_files() {
        let dir = std::env::temp_dir().join(format!("palmsong-sweep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let [kept, old, fresh] = ["kept.jpg", "old.jpg", "fresh.jpg"].map(|n| dir.join(n));
        let past = SystemTime::now() - Duration::from_secs(120);
        for f in [&kept, &old, &fresh] {
            std::fs::write(f, b"x").unwrap();
        }
        for f in [&kept, &old] {
            std::fs::File::options().write(true).open(f).unwrap().set_modified(past).unwrap();
        }
        assert_eq!(sweep(&dir, &HashSet::from([kept.clone()]), Duration::from_secs(60)), 1);
        assert!(kept.exists() && fresh.exists() && !old.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
