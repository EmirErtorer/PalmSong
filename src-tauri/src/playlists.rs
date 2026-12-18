//! Playlists: your own lists of songs and smart lists that fill themselves,
//! saved next to the library. Songs are kept by id and path, so a list still
//! shows a song whose file has gone (greyed out) and finds it again if it
//! comes back. Smart lists keep only their rule; the window applies it.

use std::path::{Path, PathBuf};

use engine::library::Track;
use serde::{Deserialize, Serialize};

/// Bumped when the file's shape changes; older files are moved forward on load.
const VERSION: u32 = 1;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: String,
    pub path: PathBuf,
    pub title: String,
    #[serde(default)]
    pub artist: Option<String>,
}

impl Entry {
    pub fn of(t: &Track) -> Entry {
        Entry {
            id: t.id.clone(),
            path: t.path.clone(),
            title: t.title.clone(),
            artist: t.artist.clone(),
        }
    }
}

/// Which songs a smart list holds.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Rule {
    /// Text the song must contain; empty matches every song.
    pub text: String,
    /// Where to look for it: any, title, artist or album.
    pub field: String,
    /// Only songs ready for Song mode.
    pub ready: bool,
    /// Only the songs added last, this many.
    pub recent: Option<usize>,
    /// How the music feels: calm, steady or driving (see `energyOf`).
    pub feel: Option<String>,
    /// Slow, medium or fast.
    pub tempo: Option<String>,
    /// Sung or instrumental.
    pub voice: Option<String>,
    /// The language of the words, as a code.
    pub lang: Option<String>,
    /// Only songs whose words have a translation.
    pub translated: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Playlist {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub entries: Vec<Entry>,
    #[serde(default)]
    pub smart: Option<Rule>,
    /// A cover chosen for the list (a copy in the app's cache); none: the
    /// mosaic of its songs' covers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover: Option<PathBuf>,
}

#[derive(Serialize, Deserialize)]
struct File {
    version: u32,
    playlists: Vec<Playlist>,
}

pub struct Playlists {
    pub lists: Vec<Playlist>,
    file: PathBuf,
}

impl Playlists {
    pub fn load(data_dir: &Path) -> Playlists {
        let file = data_dir.join("playlists.json");
        let lists = match std::fs::read(&file) {
            Ok(b) => match serde_json::from_slice::<File>(&b) {
                Ok(f) => f.playlists,
                Err(e) => {
                    // Keep the unreadable file instead of writing over it.
                    log::warn!("playlists.json unreadable ({e}); kept as playlists.unreadable.json");
                    let _ = std::fs::copy(&file, data_dir.join("playlists.unreadable.json"));
                    Vec::new()
                }
            },
            Err(_) => Vec::new(),
        };
        Playlists { lists, file }
    }

    pub fn save(&self) {
        if let Some(dir) = self.file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let f = File {
            version: VERSION,
            playlists: self.lists.clone(),
        };
        if let Ok(b) = serde_json::to_vec_pretty(&f) {
            let tmp = self.file.with_extension("json.tmp");
            if std::fs::write(&tmp, b).is_ok() {
                let _ = std::fs::rename(tmp, &self.file);
            }
        }
    }

    /// Add or replace a list by id.
    pub fn put(&mut self, p: Playlist) {
        match self.lists.iter_mut().find(|x| x.id == p.id) {
            Some(x) => *x = p,
            None => self.lists.push(p),
        }
    }

    pub fn delete(&mut self, id: &str) {
        self.lists.retain(|p| p.id != id);
    }

    /// Put other songs in the place of these, by id. A list that had both
    /// keeps the first.
    pub fn swap(&mut self, to: &std::collections::HashMap<&String, &Track>) {
        for p in &mut self.lists {
            let mut swapped = false;
            for e in &mut p.entries {
                if let Some(t) = to.get(&e.id) {
                    *e = Entry::of(t);
                    swapped = true;
                }
            }
            if swapped {
                let kept: std::collections::HashSet<&String> = to.values().map(|t| &t.id).collect();
                let mut seen = std::collections::HashSet::new();
                p.entries.retain(|e| !kept.contains(&e.id) || seen.insert(e.id.clone()));
            }
        }
    }

    /// Point entries at songs again after the library changed: a song read
    /// again from the same file gets the same id, but a cue track might not.
    pub fn relink(&mut self, tracks: &[Track]) -> bool {
        let mut changed = false;
        for p in &mut self.lists {
            for e in &mut p.entries {
                if tracks.iter().any(|t| t.id == e.id) {
                    continue;
                }
                if let Some(t) = tracks.iter().find(|t| t.path == e.path) {
                    e.id = t.id.clone();
                    changed = true;
                }
            }
        }
        changed
    }
}

pub fn new_id() -> String {
    let n = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("pl{n:x}")
}

/// One line of an .m3u: a file and the title the list gave it.
#[derive(Debug, PartialEq)]
pub struct M3uItem {
    pub path: PathBuf,
    pub title: Option<String>,
}

/// Read an .m3u or .m3u8. Relative paths are from the list's folder;
/// file:// URLs are read too; web addresses are left out.
pub fn read_m3u(text: &str, dir: &Path) -> Vec<M3uItem> {
    let mut out = Vec::new();
    let mut title = None;
    for line in text.trim_start_matches('\u{feff}').lines() {
        let line = line.trim();
        if let Some(info) = line.strip_prefix("#EXTINF:") {
            title = info.split_once(',').map(|(_, t)| t.trim().to_string()).filter(|t| !t.is_empty());
            continue;
        }
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let path = if let Some(u) = line.strip_prefix("file://") {
            PathBuf::from(percent_decode(u.strip_prefix("localhost").unwrap_or(u)))
        } else if line.contains("://") {
            title = None;
            continue;
        } else {
            let p = PathBuf::from(line.replace('\\', std::path::MAIN_SEPARATOR_STR));
            if p.is_absolute() || is_windows_absolute(line) { PathBuf::from(line) } else { dir.join(p) }
        };
        out.push(M3uItem { path: tidy(&path), title: title.take() });
    }
    out
}

/// The path without "." and "..", so "a/sub/../b" reads "a/b".
fn tidy(p: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            c => out.push(c.as_os_str()),
        }
    }
    out
}

fn is_windows_absolute(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() > 2 && b[0].is_ascii_alphabetic() && b[1] == b':'
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let Ok(v) = u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or(""), 16)
        {
            out.push(v);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Words for comparing titles: no case, no punctuation.
fn plain(s: &str) -> String {
    s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
}

/// Finds songs a list names ("Artist - Title") but whose files aren't here.
pub struct ByName<'a>(std::collections::HashMap<String, &'a Track>);

impl<'a> ByName<'a> {
    pub fn new(tracks: &'a [Track]) -> Self {
        let mut map = std::collections::HashMap::new();
        for t in tracks.iter().filter(|t| t.error.is_none()) {
            let artist = t.artist.as_deref().unwrap_or("");
            // Also by its first artist alone.
            for a in [artist, artist.split([';', ',', '/', '&']).next().unwrap_or("")] {
                map.entry(plain(&format!("{a} {}", t.title))).or_insert(t);
            }
        }
        ByName(map)
    }

    pub fn find(&self, name: &str) -> Option<&'a Track> {
        self.0.get(&plain(name)).copied().filter(|_| !plain(name).is_empty())
    }
}

/// "Artist - Title" of an entry.
pub fn name_of(e: &Entry, tracks: &[Track]) -> String {
    let t = tracks.iter().find(|t| t.id == e.id);
    let who = t.and_then(|t| t.artist.clone()).or_else(|| e.artist.clone());
    let title = t.map(|t| t.title.clone()).unwrap_or_else(|| e.title.clone());
    match who {
        Some(a) => format!("{a} - {title}"),
        None => title,
    }
}

/// A name a file can have on every system.
pub fn file_name(s: &str) -> String {
    let s: String = s.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '-' } else { c }).take(120).collect();
    let s = s.trim().trim_matches('.').trim();
    if s.is_empty() { "Song".into() } else { s.into() }
}

/// An .m3u8 for these songs, each at the file `at` gives.
pub fn write_m3u(entries: &[Entry], tracks: &[Track], at: impl Fn(usize, &Entry) -> String) -> String {
    let mut s = String::from("#EXTM3U\n");
    for (i, e) in entries.iter().enumerate() {
        let t = tracks.iter().find(|t| t.id == e.id);
        let secs = t.and_then(|t| t.duration).map(|d| d.round() as i64).unwrap_or(-1);
        s.push_str(&format!("#EXTINF:{secs},{}\n{}\n", name_of(e, tracks), at(i, e)));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_m3u_lines() {
        let text = "\u{feff}#EXTM3U\n#EXTINF:215,Aleah - Vapour\nsub/../music/vapour.flac\n\n# a comment\n/abs/open sky.mp3\nhttp://radio.example/stream\nfile:///Users/me/My%20Song.m4a\n";
        let items = read_m3u(text, Path::new("/lists"));
        assert_eq!(
            items,
            vec![
                M3uItem { path: PathBuf::from("/lists/music/vapour.flac"), title: Some("Aleah - Vapour".into()) },
                M3uItem { path: PathBuf::from("/abs/open sky.mp3"), title: None },
                M3uItem { path: PathBuf::from("/Users/me/My Song.m4a"), title: None },
            ]
        );
    }

    #[test]
    fn finds_songs_by_name() {
        let song = |id: &str, artist: &str, title: &str| -> Track {
            serde_json::from_value(serde_json::json!({"id": id, "path": format!("/{id}.mp3"), "title": title, "artist": artist, "start": 0.0})).unwrap()
        };
        let tracks = [song("1", "Aleah", "Vapour - Acoustic"), song("2", "Duman; Guest", "Elleri Ellerime"), song("3", "米津玄師", "Lemon")];
        let n = ByName::new(&tracks);
        let id = |s: &str| n.find(s).map(|t| t.id.as_str());
        assert_eq!(id("ALEAH - Vapour (Acoustic)"), Some("1"));
        assert_eq!(id("Duman - Elleri Ellerime"), Some("2"));
        assert_eq!(id("米津玄師 - Lemon"), Some("3"));
        assert_eq!((id("Aleah - Vapour"), id(" - "), id("")), (None, None, None));
        assert_eq!((file_name("AC/DC - T.N.T."), file_name("...")), ("AC-DC - T.N.T".into(), "Song".into()));
    }

    #[test]
    fn swaps_copies_and_keeps_one() {
        let song = |id: &str| -> Track {
            serde_json::from_value(serde_json::json!({"id": id, "path": format!("/{id}.mp3"), "title": id, "start": 0.0})).unwrap()
        };
        let list = |ids: &[&str]| Playlist { id: ids.join(""), name: "L".into(), entries: ids.iter().map(|i| Entry::of(&song(i))).collect(), smart: None, cover: None };
        let mut p = Playlists { lists: vec![list(&["a", "b", "c", "a"]), list(&["c", "c"])], file: PathBuf::new() };
        let (gone, kept) = ("b".to_string(), song("a"));
        p.swap(&std::collections::HashMap::from([(&gone, &kept)]));
        let ids = |p: &Playlist| p.entries.iter().map(|e| e.id.clone()).collect::<Vec<_>>().join("");
        assert_eq!((ids(&p.lists[0]).as_str(), ids(&p.lists[1]).as_str()), ("ac", "cc"));
    }

    #[test]
    fn saves_and_loads_again() {
        let dir = std::env::temp_dir().join(format!("palmsong-pl-{}", new_id()));
        let mut p = Playlists::load(&dir);
        assert!(p.lists.is_empty());
        p.put(Playlist {
            id: "a".into(),
            name: "Night".into(),
            entries: vec![Entry { id: "t1".into(), path: "/x/a.flac".into(), title: "A".into(), artist: None }],
            smart: None,
            cover: Some("/cache/playlist-covers/c.jpg".into()),
        });
        p.put(Playlist { id: "b".into(), name: "Ready".into(), entries: vec![], smart: Some(Rule { ready: true, ..Rule::default() }), cover: None });
        p.save();
        let again = Playlists::load(&dir);
        assert_eq!(again.lists[0].cover.as_deref(), Some(Path::new("/cache/playlist-covers/c.jpg")));
        assert_eq!(again.lists[1].cover, None);
        assert_eq!(again.lists, p.lists);
        // A broken file is kept aside, not lost.
        std::fs::write(dir.join("playlists.json"), b"{nope").unwrap();
        assert!(Playlists::load(&dir).lists.is_empty());
        assert!(dir.join("playlists.unreadable.json").exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn writes_m3u() {
        let e = vec![Entry { id: "gone".into(), path: "/x/a.flac".into(), title: "A".into(), artist: Some("B".into()) }];
        assert_eq!(write_m3u(&e, &[], |_, e| e.path.display().to_string()), "#EXTM3U\n#EXTINF:-1,B - A\n/x/a.flac\n");
    }
}
