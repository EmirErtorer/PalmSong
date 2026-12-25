//! Library scanning: tags, cover art and cue-sheet tracks for local files.
//! Unreadable files become entries with an `error`, so the UI can show why.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::decode::FileDecoder;

pub const AUDIO_EXTENSIONS: &[&str] =
    &["mp3", "flac", "wav", "wave", "aif", "aiff", "aifc", "m4a", "mp4", "aac", "alac", "ogg", "oga", "caf"];

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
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
    /// Its details were changed in PalmSong; the file says something else.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub edited: bool,
}

/// New details for songs: `None` leaves one as it is, "" or 0 clears it.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Details {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    /// Genres to add to each song, and to take out. The rest stay.
    pub genre_add: Vec<String>,
    pub genre_remove: Vec<String>,
    pub year: Option<u32>,
    pub track_number: Option<u64>,
    pub disc_number: Option<u64>,
}

/// The genres in a genre tag: "Musical, Soundtrack" is two, "R&B/Soul" one.
/// None is there twice.
pub fn genres_of(tag: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for g in tag.split([',', ';', '\0']).map(str::trim).filter(|g| !g.is_empty()) {
        if !out.iter().any(|o| o.to_lowercase() == g.to_lowercase()) {
            out.push(g.to_string());
        }
    }
    out
}

/// Genres as one text, the way the library keeps them.
pub fn genre_text(genres: &[String]) -> Option<String> {
    Some(genres_of(&genres.join(",")).join(", ")).filter(|g| !g.is_empty())
}

impl Track {
    /// Change its details. They're kept in the library, not in the file.
    pub fn edit(&mut self, d: &Details, cover: Option<&Path>) {
        fn text(to: &mut Option<String>, from: &Option<String>) {
            if let Some(v) = from {
                *to = Some(v.trim().to_string()).filter(|v| !v.is_empty());
            }
        }
        // A song always has a title.
        if let Some(t) = d.title.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
            self.title = t.to_string();
        }
        text(&mut self.artist, &d.artist);
        text(&mut self.album, &d.album);
        text(&mut self.album_artist, &d.album_artist);
        if !d.genre_add.is_empty() || !d.genre_remove.is_empty() {
            let gone: Vec<String> = d.genre_remove.iter().map(|g| g.trim().to_lowercase()).collect();
            let mut genres = genres_of(self.genre.as_deref().unwrap_or(""));
            genres.retain(|g| !gone.contains(&g.to_lowercase()));
            genres.extend(d.genre_add.iter().cloned());
            self.genre = genre_text(&genres);
        }
        if let Some(y) = d.year {
            self.year = (y > 0).then_some(y);
        }
        if let Some(n) = d.track_number {
            self.track_number = (n > 0).then_some(n);
        }
        if let Some(n) = d.disc_number {
            self.disc_number = (n > 0).then_some(n);
        }
        if let Some(c) = cover {
            self.cover = Some(c.to_path_buf());
        }
        self.edited = true;
    }

    /// Take the details of another reading of the same song.
    pub fn details_from(&mut self, t: &Track) {
        self.title = t.title.clone();
        self.artist = t.artist.clone();
        self.album = t.album.clone();
        self.album_artist = t.album_artist.clone();
        self.genre = t.genre.clone();
        self.year = t.year;
        self.track_number = t.track_number;
        self.disc_number = t.disc_number;
        self.cover = t.cover.clone();
        self.edited = t.edited;
    }
}

/// Bumped when `scan_file` starts reading more tags.
pub const TAGS_VERSION: u8 = 2;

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
                let hidden = e.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with('.'));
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
    path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "Unknown".into())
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
                error: Some(e.to_string()),
                tags: TAGS_VERSION,
                ..Track::default()
            }];
        }
    };
    let cover = dec.cover.as_ref().and_then(|c| crate::covers::save(cover_dir, &c.data, &c.mime));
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
        edited: false,
    };
    if dec.chapters.len() < 2 {
        return vec![base];
    }
    dec.chapters
        .iter()
        .enumerate()
        .map(|(i, c)| Track {
            id: id_for(path, c.start),
            title: c.title.clone().unwrap_or_else(|| format!("{} – part {}", base.title, i + 1)),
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
    fn several_genres_and_artists_in_one_tag() {
        let f = std::env::temp_dir().join(format!("palmsong-several-{}.mp3", std::process::id()));
        let text = |id: &[u8], v: &[u8]| [id, &(v.len() as u32 + 1).to_be_bytes(), &[0, 0, 3], v].concat();
        let tags = [text(b"TPE1", b"Ana\0Leo"), text(b"TCON", b"Pop\0Rock\0pop")].concat();
        let mut file = [b"ID3\x04\0\0\0\0\0".as_slice(), &[tags.len() as u8], &tags].concat();
        // Silent frames, or it isn't a song.
        for _ in 0..20 {
            file.extend([0xFF, 0xFB, 0x90, 0x64]);
            file.extend([0; 413]);
        }
        std::fs::write(&f, file).unwrap();
        let t = scan_file(&f, &std::env::temp_dir()).remove(0);
        std::fs::remove_file(&f).ok();
        assert_eq!((t.artist.as_deref(), t.genre.as_deref()), (Some("Ana; Leo"), Some("Pop, Rock")));
    }

    #[test]
    fn genres_are_added_and_taken_out_one_by_one() {
        let mut t = crate::queue::tests::track(1);
        t.genre = Some("Pop; rock,Pop, R&B/Soul".into());
        let edit = |t: &mut Track, add: &[&str], remove: &[&str]| {
            let list = |of: &[&str]| of.iter().map(|g| g.to_string()).collect();
            t.edit(&Details { genre_add: list(add), genre_remove: list(remove), ..Default::default() }, None);
            t.genre.clone()
        };
        assert_eq!(edit(&mut t, &["Rock", "Indie, Folk"], &["pop"]).as_deref(), Some("rock, R&B/Soul, Indie, Folk"));
        assert_eq!(edit(&mut t, &[], &[]).as_deref(), Some("rock, R&B/Soul, Indie, Folk"));
        assert_eq!(edit(&mut t, &[], &["Rock", "R&B/Soul", "Indie", "Folk"]), None);
    }

    #[test]
    fn edits_change_only_what_was_given() {
        let mut t = Track { artist: Some("A".into()), year: Some(1990), ..crate::queue::tests::track(1) };
        t.title = "Old".into();
        t.edit(
            &Details { title: Some("  ".into()), album: Some(" X ".into()), year: Some(0), ..Default::default() },
            None,
        );
        assert_eq!(
            (t.title.as_str(), t.artist.as_deref(), t.album.as_deref(), t.year),
            ("Old", Some("A"), Some("X"), None)
        );
        assert!(t.edited);
        let json = serde_json::to_string(&t).unwrap();
        assert!(serde_json::from_str::<Track>(&json).unwrap().edited);
        // A library from before has no such field.
        t.edited = false;
        assert!(!serde_json::to_string(&t).unwrap().contains("edited"));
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
