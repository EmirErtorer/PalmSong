//! Library scanning: tags, cover art and cue-sheet tracks for local files.
//! Unreadable files become entries with an `error`, so the UI can show why.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::decode::FileDecoder;

pub const AUDIO_EXTENSIONS: &[&str] = &[
    "mp3", "flac", "wav", "wave", "aif", "aiff", "aifc", "m4a", "mp4", "aac", "alac", "ogg", "oga",
    "caf",
];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Track {
    /// Stable id: hash of path + range.
    pub id: String,
    pub path: PathBuf,
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub track_number: Option<u64>,
    /// Seconds into the file where this track starts (cue tracks).
    pub start: f64,
    pub end: Option<f64>,
    pub duration: Option<f64>,
    pub sample_rate: Option<u32>,
    pub bits: Option<u32>,
    pub channels: Option<usize>,
    pub codec: Option<String>,
    /// Cached cover image path, if the file has art.
    pub cover: Option<PathBuf>,
    pub error: Option<String>,
    #[serde(default)]
    pub year: Option<u32>,
    #[serde(default)]
    pub genre: Option<String>,
    #[serde(default)]
    pub album_artist: Option<String>,
    #[serde(default)]
    pub disc_number: Option<u64>,
    /// Which version of the tag reading filled this in; older ones are
    /// read again in the background (`TAGS_VERSION`).
    #[serde(default)]
    pub tags: u8,
}

/// Bumped when `scan_file` starts reading more tags.
pub const TAGS_VERSION: u8 = 1;

/// The year in a date tag ("1987", "1987-05-12", "05/1987").
fn year_of(date: &str) -> Option<u32> {
    let digits: Vec<&str> = date.split(|c: char| !c.is_ascii_digit()).filter(|p| p.len() == 4).collect();
    digits.first().and_then(|y| y.parse().ok()).filter(|y| (1000..3000).contains(y))
}

pub fn is_audio(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| AUDIO_EXTENSIONS.contains(&e.to_lowercase().as_str()))
        .unwrap_or(false)
}

fn id_for(path: &Path, start: f64) -> String {
    let mut h = blake3::Hasher::new();
    h.update(path.to_string_lossy().as_bytes());
    h.update(&start.to_le_bytes());
    h.finalize().to_hex()[..16].to_string()
}

/// Expand folders recursively, keep audio files, drop duplicates.
pub fn expand_paths(paths: &[PathBuf]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    fn walk(p: &Path, out: &mut Vec<PathBuf>, seen: &mut HashSet<PathBuf>, depth: usize) {
        if depth > 12 {
            return;
        }
        if p.is_dir() {
            let Ok(rd) = std::fs::read_dir(p) else { return };
            let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
            entries.sort();
            for e in entries {
                let hidden = e
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with('.'));
                if !hidden {
                    walk(&e, out, seen, depth + 1);
                }
            }
        } else if (is_audio(p) || p.extension().is_none()) && seen.insert(p.to_path_buf()) {
            out.push(p.to_path_buf());
        }
    }
    for p in paths {
        walk(p, &mut out, &mut seen, 0);
    }
    out
}

fn file_stem(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "Unknown".into())
}

/// Read one file into one or more tracks (several when it has a cue sheet).
pub fn scan_file(path: &Path, cover_dir: &Path) -> Vec<Track> {
    let dec = match FileDecoder::open(path) {
        Ok(d) => d,
        Err(e) => {
            return vec![Track {
                id: id_for(path, 0.0),
                path: path.to_path_buf(),
                title: file_stem(path),
                artist: None,
                album: None,
                track_number: None,
                start: 0.0,
                end: None,
                duration: None,
                sample_rate: None,
                bits: None,
                channels: None,
                codec: None,
                cover: None,
                error: Some(e.to_string()),
                year: None,
                genre: None,
                album_artist: None,
                disc_number: None,
                tags: TAGS_VERSION,
            }];
        }
    };
    let cover = dec.cover.as_ref().and_then(|c| {
        let ext = if c.mime.contains("png") { "png" } else { "jpg" };
        let key = blake3::hash(&c.data).to_hex()[..20].to_string();
        let p = cover_dir.join(format!("{key}.{ext}"));
        if !p.exists() {
            std::fs::create_dir_all(cover_dir).ok()?;
            std::fs::write(&p, &c.data).ok()?;
        }
        Some(p)
    });
    let info = &dec.info;
    let tags = &dec.tags;
    let base = Track {
        id: id_for(path, 0.0),
        path: path.to_path_buf(),
        title: tags.title.clone().unwrap_or_else(|| file_stem(path)),
        artist: tags.artist.clone().or(tags.album_artist.clone()),
        album: tags.album.clone(),
        track_number: tags.track_number,
        start: 0.0,
        end: None,
        duration: info.duration_secs(),
        sample_rate: Some(info.sample_rate),
        bits: info.bits_per_sample,
        channels: Some(info.channels),
        codec: Some(info.codec.clone()),
        cover,
        error: None,
        year: tags.date.as_deref().and_then(year_of),
        genre: tags.genre.clone(),
        album_artist: tags.album_artist.clone(),
        disc_number: tags.disc_number,
        tags: TAGS_VERSION,
    };
    if dec.chapters.len() < 2 {
        return vec![base];
    }
    dec.chapters
        .iter()
        .enumerate()
        .map(|(i, c)| Track {
            id: id_for(path, c.start),
            title: c
                .title
                .clone()
                .unwrap_or_else(|| format!("{} – part {}", base.title, i + 1)),
            artist: c.performer.clone().or(base.artist.clone()),
            track_number: Some(i as u64 + 1),
            start: c.start,
            end: c.end,
            duration: c.end.map(|e| e - c.start),
            ..base.clone()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unreadable_files_get_an_error_entry() {
        let dir = std::env::temp_dir().join(format!("mh-lib-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("broken.mp3");
        std::fs::write(&f, b"definitely not audio, just text in a file").unwrap();
        let t = scan_file(&f, &dir);
        assert_eq!(t.len(), 1);
        assert!(t[0].error.is_some());
        assert_eq!(t[0].title, "broken");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn cue_sheet_files_expand_into_tracks() {
        let corpus = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/corpus");
        let f = corpus.join("flac_cuesheet_tag.flac");
        if !f.exists() {
            return;
        }
        let tracks = scan_file(&f, &std::env::temp_dir());
        assert_eq!(tracks.len(), 3);
        assert_eq!(tracks[1].title, "Second");
        assert!((tracks[1].start - 4.0).abs() < 0.01);
        assert!((tracks[1].duration.unwrap() - 4.4).abs() < 0.01);
    }
}
