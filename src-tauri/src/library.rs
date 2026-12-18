//! The library: scanned tracks, persisted as JSON, scanned in the background.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use engine::library::{Track, expand_paths, scan_file};
use parking_lot::Mutex;

pub struct Library {
    pub tracks: Vec<Track>,
    file: PathBuf,
    pub cover_dir: PathBuf,
}

impl Library {
    pub fn load(data_dir: &Path, cache_dir: &Path) -> Library {
        let file = data_dir.join("library.json");
        let mut tracks: Vec<Track> = std::fs::read(&file)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        // Files deleted since last run show as errors instead of vanishing.
        for t in &mut tracks {
            if !t.path.exists() {
                t.error = Some("file not found".into());
            }
        }
        Library {
            tracks,
            file,
            cover_dir: cache_dir.join("covers"),
        }
    }

    /// Where the library and everything else that can't be made again is kept.
    pub fn data_dir(&self) -> &Path {
        self.file.parent().unwrap_or(Path::new("."))
    }

    pub fn save(&self) {
        if let Some(dir) = self.file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(b) = serde_json::to_vec(&self.tracks) {
            let tmp = self.file.with_extension("json.tmp");
            if std::fs::write(&tmp, b).is_ok() {
                let _ = std::fs::rename(tmp, &self.file);
            }
        }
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
        self.tracks.retain(|t| !set.contains(&t.id));
    }
}

/// Scan `paths` (files or folders) and merge into the library, calling
/// `progress(done, total, added)` along the way. Returns the new tracks.
pub fn scan_into(
    lib: &Arc<Mutex<Library>>,
    paths: Vec<PathBuf>,
    mut progress: impl FnMut(usize, usize, &[Track]),
) -> Vec<Track> {
    let files = expand_paths(&paths);
    let cover_dir = lib.lock().cover_dir.clone();
    let known: HashSet<PathBuf> = lib.lock().tracks.iter().map(|t| t.path.clone()).collect();
    let total = files.len();
    let mut added_all = Vec::new();
    let mut batch = Vec::new();
    for (i, f) in files.iter().enumerate() {
        if known.contains(f) {
            continue;
        }
        let tracks = scan_file(f, &cover_dir);
        batch.extend(tracks);
        if batch.len() >= 8 || i + 1 == total {
            lib.lock().tracks.extend(batch.iter().cloned());
            progress(i + 1, total, &batch);
            added_all.append(&mut batch);
        }
    }
    if !batch.is_empty() {
        lib.lock().tracks.extend(batch.iter().cloned());
        added_all.append(&mut batch);
    }
    progress(total, total, &[]);
    lib.lock().save();
    added_all
}
