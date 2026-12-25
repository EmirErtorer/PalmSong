//! Songs that were still being prepared when PalmSong closed: it goes on with them at the next
//! start. A song PalmSong crashed on twice is left out, so it can't stop the others for good.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use engine::prepare::PrepareStatus;
use serde::{Deserialize, Serialize};

const CRASHES: u32 = 2;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    songs: Vec<PathBuf>,
    /// The one being worked on. Still here at the start means that PalmSong crashed.
    at: Option<PathBuf>,
    crashed: BTreeMap<PathBuf, u32>,
}

pub struct Unfinished {
    file: PathBuf,
    kept: Kept,
}

impl Unfinished {
    pub fn load(data: &Path) -> Unfinished {
        let file = data.join("preparing.json");
        let kept = crate::keep::read(&file);
        Unfinished { file, kept }
    }

    /// The songs to go on with, of those in the library.
    pub fn take(&mut self, library: &HashSet<PathBuf>) -> Vec<PathBuf> {
        if let Some(p) = self.kept.at.take() {
            *self.kept.crashed.entry(p).or_default() += 1;
        }
        let crashed = &self.kept.crashed;
        self.kept.songs.retain(|p| library.contains(p) && crashed.get(p).is_none_or(|n| *n < CRASHES));
        self.save();
        self.kept.songs.clone()
    }

    /// Remembers what's left, whenever that changes.
    pub fn follow(&mut self, s: &PrepareStatus) {
        let mut kept = Kept { crashed: self.kept.crashed.clone(), ..Kept::default() };
        if s.active {
            // The running one may be for the player and not on the list.
            let listed = s.total > s.done + s.waiting.len();
            kept.at = s.running.clone().filter(|_| listed);
            kept.songs = kept.at.iter().chain(&s.waiting).cloned().collect();
        }
        // Done or taken off the list: a later crash has nothing to do with it.
        kept.crashed.retain(|p, _| kept.songs.contains(p));
        if kept != self.kept {
            self.kept = kept;
            self.save();
        }
    }

    /// PalmSong closes as it should: the song it's at did nothing wrong.
    pub fn close(&mut self) {
        if self.kept.at.take().is_some() {
            self.save();
        }
    }

    fn save(&self) {
        if self.kept == Kept::default() {
            let _ = std::fs::remove_file(&self.file);
        } else {
            crate::library::write_json(&self.file, &self.kept);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> PathBuf {
        PathBuf::from(s)
    }

    fn status(running: &str, waiting: &[&str]) -> PrepareStatus {
        PrepareStatus {
            active: true,
            running: Some(p(running)),
            waiting: waiting.iter().map(|s| p(s)).collect(),
            total: waiting.len() + 1,
            ..PrepareStatus::default()
        }
    }

    #[test]
    fn it_goes_on_after_a_crash_but_not_forever_with_the_same_song() {
        let dir = std::env::temp_dir().join(format!("palmsong-unfinished-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let all: HashSet<PathBuf> = ["bad", "b", "c"].map(p).into();
        Unfinished::load(&dir).follow(&status("bad", &["b", "gone"]));
        // The first crash: once more. "gone" left the library.
        let mut u = Unfinished::load(&dir);
        assert_eq!(u.take(&all), [p("bad"), p("b")]);
        u.follow(&status("bad", &["b"]));
        // The second one: without it.
        let mut u = Unfinished::load(&dir);
        assert_eq!(u.take(&all), [p("b")]);
        // Quitting isn't a crash, however often.
        for _ in 0..3 {
            u.follow(&status("b", &["c"]));
            u.close();
            u = Unfinished::load(&dir);
            assert_eq!(u.take(&all), [p("b"), p("c")]);
        }
        // Done after one crash: that no longer counts.
        u.follow(&status("bad", &["b"]));
        u = Unfinished::load(&dir);
        u.take(&all);
        u.follow(&status("b", &[]));
        assert!(u.kept.crashed.is_empty());
        // Stopped or done: nothing to go on with.
        u.follow(&PrepareStatus::default());
        assert!(!dir.join("preparing.json").exists());
        assert!(Unfinished::load(&dir).take(&all).is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
