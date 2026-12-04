//! The songs and the place in the current one, kept for the next start.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use engine::library::Track;
use engine::queue::Saved;
use parking_lot::Mutex;

pub struct Resume {
    file: PathBuf,
    written: Mutex<Saved>,
}

impl Resume {
    pub fn load(dir: &Path) -> Resume {
        let file = dir.join("resume.json");
        let written = std::fs::read(&file)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        Resume {
            file,
            written: Mutex::new(written),
        }
    }

    /// Put last time's songs back, without opening any.
    pub fn restore(&self, engine: &engine::Engine, library: &[Track]) {
        let by_id: HashMap<&str, &Track> = library.iter().map(|t| (t.id.as_str(), t)).collect();
        engine.restore_queue(&self.written.lock(), |id| by_id.get(id).map(|t| (*t).clone()));
    }

    pub fn save(&self, engine: &engine::Engine) {
        let Some(now) = engine.save_queue() else {
            return;
        };
        let mut written = self.written.lock();
        if *written == now {
            return;
        }
        if let Ok(b) = serde_json::to_vec(&now) {
            let tmp = self.file.with_extension("json.tmp");
            if std::fs::write(&tmp, b).is_ok() && std::fs::rename(tmp, &self.file).is_ok() {
                *written = now;
            }
        }
    }
}
