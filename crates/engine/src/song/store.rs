//! Song maps on disk, and reading the ones older versions made.

use std::path::{Path, PathBuf};
use std::{fs, io};

use super::{SongMap, timbre};

/// The form of a prepared song. An update never asks to prepare again: songs from `FIRST_KEPT` on
/// are used as they are. To change `SongMap` or what it points to, raise this, keep a copy of the
/// old types for `read_map`, and leave the files in `testdata` alone
/// (`prepared_songs_outlive_updates`).
pub const SONG_VERSION: u32 = 13;

/// The oldest form that can still be read.
pub const FIRST_KEPT: u32 = 13;

fn read_map(version: u32, bytes: &[u8]) -> Option<SongMap> {
    match version {
        13 => postcard::from_bytes(bytes).ok(),
        _ => None,
    }
}

/// Song maps on disk, next to the analysis cache, keyed by file contents.
pub struct SongCache {
    dir: PathBuf,
}

impl SongCache {
    pub fn new(dir: impl Into<PathBuf>) -> SongCache {
        SongCache { dir: dir.into() }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn path_for(&self, key: &str, version: u32) -> PathBuf {
        self.dir.join(format!("{key}.song.v{version}.bin"))
    }

    /// The forms this version reads, newest first.
    fn kept() -> impl Iterator<Item = u32> {
        (FIRST_KEPT..=SONG_VERSION).rev()
    }

    /// Whether a song is prepared, without reading its map.
    pub fn has(&self, key: &str) -> bool {
        Self::kept().any(|v| self.path_for(key, v).is_file())
    }

    pub fn load(&self, key: &str) -> Option<SongMap> {
        Self::kept().find_map(|v| read_map(v, &fs::read(self.path_for(key, v)).ok()?).filter(|m| m.version == v))
    }

    fn lyrics_path(&self, key: &str) -> PathBuf {
        self.dir.join(format!("{key}.lyrics.json"))
    }

    /// Lyrics PalmSong wrote for a song (empty when it heard no words).
    pub fn load_lyrics(&self, key: &str) -> Option<crate::lyrics::Lyrics> {
        serde_json::from_slice(&fs::read(self.lyrics_path(key)).ok()?).ok()
    }

    pub fn has_lyrics(&self, key: &str) -> bool {
        self.lyrics_path(key).is_file()
    }

    pub fn store_lyrics(&self, key: &str, l: &crate::lyrics::Lyrics) -> io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        let tmp = self.dir.join(format!("{key}.lyrics.tmp"));
        fs::write(&tmp, serde_json::to_vec(l).map_err(io::Error::other)?)?;
        fs::rename(tmp, self.lyrics_path(key))
    }

    fn translation_path(&self, key: &str, lang: &str) -> PathBuf {
        self.dir.join(format!("{key}.tr-{lang}.json"))
    }

    pub fn load_translation(&self, key: &str, lang: &str) -> Option<crate::lyrics::StoredTranslation> {
        serde_json::from_slice(&fs::read(self.translation_path(key, lang)).ok()?).ok()
    }

    pub fn store_translation(&self, key: &str, lang: &str, t: &crate::lyrics::StoredTranslation) -> io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        let tmp = self.dir.join(format!("{key}.tr-{lang}.tmp"));
        fs::write(&tmp, serde_json::to_vec(t).map_err(io::Error::other)?)?;
        fs::rename(tmp, self.translation_path(key, lang))
    }

    fn print_path(&self, key: &str) -> PathBuf {
        self.dir.join(format!("{key}.voice.v1.bin"))
    }

    pub fn has_print(&self, key: &str) -> bool {
        self.print_path(key).is_file()
    }

    /// The voice print of a prepared song, if it was made with one.
    pub fn load_print(&self, key: &str) -> Option<timbre::VoicePrint> {
        postcard::from_bytes(&fs::read(self.print_path(key)).ok()?).ok()
    }

    pub fn store_print(&self, key: &str, p: &timbre::VoicePrint) -> io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        let tmp = self.dir.join(format!("{key}.voice.tmp"));
        fs::write(&tmp, postcard::to_stdvec(p).map_err(io::Error::other)?)?;
        fs::rename(tmp, self.print_path(key))
    }

    /// Delete what was prepared for a song, but not its lyrics. Gives the bytes freed.
    pub fn remove(&self, key: &str) -> u64 {
        Self::kept()
            .map(|v| self.path_for(key, v))
            .chain([self.print_path(key)])
            .filter_map(|p| {
                let size = p.metadata().ok()?.len();
                fs::remove_file(p).ok().map(|_| size)
            })
            .sum()
    }

    pub fn store(&self, key: &str, m: &SongMap) -> io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        let bytes = postcard::to_stdvec(m).map_err(io::Error::other)?;
        let tmp = self.dir.join(format!("{key}.song.tmp"));
        fs::write(&tmp, bytes)?;
        fs::rename(tmp, self.path_for(key, SONG_VERSION))?;
        // This song's maps from older versions are dead weight now.
        for v in 1..SONG_VERSION {
            let _ = fs::remove_file(self.path_for(key, v));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::map_with_bass;
    use super::super::{BEAT, Melody, Note};
    use super::*;
    use crate::analysis::Onset;

    /// A prepared song and a voice print as version 0.1.0 wrote them must stay readable, or
    /// everyone's prepared songs are lost with an update. When this fails, don't write new files:
    /// see `SONG_VERSION`.
    #[test]
    fn prepared_songs_outlive_updates() {
        let note = Note { start: 0.5, end: 1.25, midi: 64.5, level: 0.75, attack: true };
        let melody = Melody { level: vec![0.0, 0.5], midi: vec![0.0, 64.5], notes: vec![note], low: 60.0, high: 70.0 };
        let hit = Onset {
            time: 1.5,
            strength: 0.75,
            kinds: crate::analysis::KICK | BEAT,
            low: 1.0,
            mid: 0.5,
            high: 0.25,
            pan: -0.5,
        };
        let was = SongMap {
            version: 13,
            duration: 2.5,
            instrument: Melody { low: 40.0, ..melody.clone() },
            melody,
            bass: vec![0, 300, -32767],
            bass_scale: 0.5,
            bass_loudness: 0.125,
            drums: vec![hit],
            activity: [vec![1, 255], vec![2], vec![], vec![200]],
            stem_loudness: [0.5, 0.25, 0.125, 1.0],
            build_secs: 11.5,
            syllables: Vec::new(),
            loudness: Vec::new(),
        };
        let dir = std::env::temp_dir().join(format!("palmsong-kept-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("k.song.v13.bin"), include_bytes!("testdata/song.v13.bin")).unwrap();
        fs::write(dir.join("old.song.v12.bin"), b"from before").unwrap();
        let cache = SongCache::new(&dir);
        assert!(cache.has("k") && !cache.has("old"));
        let m = cache.load("k").expect("a song prepared with 0.1.0 can't be read any more");
        // In a newer form new fields may be there; what was known still is.
        assert_eq!((m.duration, m.melody, m.instrument, m.bass), (was.duration, was.melody, was.instrument, was.bass));
        assert_eq!(
            (m.drums, m.activity, m.stem_loudness, m.bass_scale),
            (was.drums, was.activity, was.stem_loudness, was.bass_scale)
        );
        let p: timbre::VoicePrint = postcard::from_bytes(include_bytes!("testdata/voice.v1.bin"))
            .expect("a voice print from 0.1.0 can't be read any more");
        assert_eq!(p.frames, vec![[7i8; timbre::COEFFS], [-3; timbre::COEFFS]]);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn cache_roundtrip() {
        let dir = std::env::temp_dir().join(format!("palmsong-song-cache-{}", std::process::id()));
        let c = SongCache::new(&dir);
        let m = map_with_bass(vec![1, 2, 3], 0.3);
        assert!(!c.has("k"));
        c.store("k", &m).unwrap();
        assert!(c.has("k") && !c.has("missing"));
        assert_eq!(c.load("k"), Some(m));
        assert_eq!(c.load("missing"), None);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn deleting_a_prepared_song_keeps_its_lyrics() {
        let dir = std::env::temp_dir().join(format!("palmsong-unprepare-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        for f in ["a.song.v13.bin", "a.voice.v1.bin", "a.lyrics.json", "b.song.v13.bin"] {
            fs::write(dir.join(f), b"12345").unwrap();
        }
        let c = SongCache::new(&dir);
        assert_eq!((c.remove("a"), c.remove("a")), (10, 0));
        assert_eq!((c.has("a"), c.has_print("a"), c.has_lyrics("a"), c.has("b")), (false, false, true, true));
        fs::remove_dir_all(dir).unwrap();
    }
}
