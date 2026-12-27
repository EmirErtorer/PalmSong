//! One file with everything that can't be found out again: the library with its edits, playlists,
//! settings, chosen covers, the controller's looks, scores, lyrics and translations, favourites and plays. Not the songs
//! themselves.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use serde_json::Value;

const VERSION: u32 = 1;
/// The data files, as they are.
const FILES: [&str; 5] = ["library.json", "removed.json", "playlists.json", "scores.json", crate::looks::FILE];
const SETTINGS: &str = "settings.json";

#[derive(Serialize, Deserialize)]
pub struct Backup {
    palmsong: u32,
    files: BTreeMap<String, Value>,
    /// Chosen covers, by file name (base64).
    covers: BTreeMap<String, String>,
    /// Pictures of stickers, the same way.
    #[serde(default)]
    stickers: BTreeMap<String, String>,
    /// Written lyrics and translations, by file name.
    words: BTreeMap<String, Value>,
    /// What the window keeps.
    pub page: BTreeMap<String, String>,
}

/// Backups PalmSong makes by itself that stay in a folder.
const KEPT: usize = 3;

/// The backups in a folder, the oldest first (their names start with the time).
pub fn kept_in(dir: &Path) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = each(dir).map(|(_, p)| p).filter(|p| p.extension().is_some_and(|x| x == "palmsong")).collect();
    all.sort();
    all
}

/// Only the newest backups stay.
fn prune(dir: &Path) {
    for old in kept_in(dir).iter().rev().skip(KEPT) {
        let _ = std::fs::remove_file(old);
    }
}

/// Where things are on this computer.
pub struct Places {
    pub data: PathBuf,
    pub config: PathBuf,
    pub covers: PathBuf,
    pub chosen: PathBuf,
    pub stickers: PathBuf,
    pub analysis: PathBuf,
}

/// What's in a backup, to say before and after restoring.
#[derive(Serialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Contents {
    pub songs: usize,
    /// Songs whose file is on this computer.
    pub here: usize,
    pub playlists: usize,
}

fn json(p: &Path) -> Option<Value> {
    serde_json::from_slice(&std::fs::read(p).ok()?).ok()
}

/// The files in `dir`, by name.
fn each(dir: &Path) -> impl Iterator<Item = (String, PathBuf)> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
}

/// The files in `dir`, as base64.
fn encoded(dir: &Path) -> BTreeMap<String, String> {
    each(dir).filter_map(|(n, p)| Some((n, STANDARD.encode(std::fs::read(p).ok()?)))).collect()
}

fn is_words(name: &str) -> bool {
    name.ends_with(".lyrics.json") || (name.contains(".tr-") && name.ends_with(".json"))
}

/// Only a name, never a way to another folder.
fn plain_name(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('.') && !name.contains(['/', '\\', ':'])
}

fn write(p: &Path, bytes: &[u8]) -> Result<(), String> {
    let tmp = p.with_extension("restoring");
    std::fs::write(&tmp, bytes)
        .and_then(|_| std::fs::rename(&tmp, p))
        .map_err(|e| format!("Couldn't write {}: {e}", p.display()))
}

impl Backup {
    pub fn make(at: &Places, page: BTreeMap<String, String>) -> Backup {
        let mut files: BTreeMap<String, Value> =
            FILES.iter().filter_map(|f| Some((f.to_string(), json(&at.data.join(f))?))).collect();
        files.extend(json(&at.config.join(SETTINGS)).map(|s| (SETTINGS.to_string(), s)));
        Backup {
            palmsong: VERSION,
            files,
            covers: encoded(&at.chosen),
            stickers: encoded(&at.stickers),
            words: each(&at.analysis).filter(|(n, _)| is_words(n)).filter_map(|(n, p)| Some((n, json(&p)?))).collect(),
            page,
        }
    }

    pub fn save(&self, to: &Path) -> Result<(), String> {
        write(to, &serde_json::to_vec(self).map_err(|e| e.to_string())?)
    }

    /// Keeps it in this folder, with the newest of the others there.
    pub fn keep(&self, dir: &Path, why: &str) -> Result<(), String> {
        std::fs::create_dir_all(dir).map_err(|e| format!("Couldn't write {}: {e}", dir.display()))?;
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        self.save(&dir.join(format!("{now} {why}.palmsong")))?;
        prune(dir);
        Ok(())
    }

    pub fn read(from: &Path) -> Result<Backup, String> {
        let bytes = std::fs::read(from).map_err(|e| format!("Couldn't read the backup: {e}"))?;
        let b: Backup = serde_json::from_slice(&bytes).map_err(|_| "That isn't a PalmSong backup.".to_string())?;
        if b.palmsong > VERSION {
            return Err("This backup was made by a newer PalmSong. Update PalmSong first.".into());
        }
        // Nothing is written unless all of it can be read.
        b.tracks().ok_or_else(|| "This backup is damaged: its library can't be read.".to_string())?;
        if let Some(s) = b.files.get(SETTINGS) {
            serde_json::from_value::<crate::settings::Settings>(s.clone()).map_err(|_| "This backup is damaged: its settings can't be read.".to_string())?;
        }
        Ok(b)
    }

    fn tracks(&self) -> Option<Vec<engine::library::Track>> {
        serde_json::from_value(self.files.get("library.json")?.clone()).ok()
    }

    pub fn contents(&self) -> Contents {
        let tracks = self.tracks().unwrap_or_default();
        Contents {
            songs: tracks.len(),
            here: tracks.iter().filter(|t| t.path.is_file()).count(),
            playlists: self
                .files
                .get("playlists.json")
                .and_then(|p| p.get("playlists")?.as_array().map(Vec::len))
                .unwrap_or(0),
        }
    }

    /// Put it all in place. PalmSong has to start again afterwards.
    pub fn restore(&self, at: &Places, now: &crate::settings::Settings) -> Result<(), String> {
        for d in [&at.data, &at.config, &at.chosen, &at.stickers, &at.analysis] {
            std::fs::create_dir_all(d).map_err(|e| format!("Couldn't write {}: {e}", d.display()))?;
        }
        for (dir, pictures) in [(&at.chosen, &self.covers), (&at.stickers, &self.stickers)] {
            for (name, b64) in pictures.iter().filter(|(n, _)| plain_name(n)) {
                if let Ok(bytes) = STANDARD.decode(b64) {
                    write(&dir.join(name), &bytes)?;
                }
            }
        }
        for (name, v) in self.words.iter().filter(|(n, _)| plain_name(n) && is_words(n)) {
            write(&at.analysis.join(name), v.to_string().as_bytes())?;
        }
        // The covers may have been somewhere else on the other computer.
        let cover = |was: &Path| {
            let name = was.file_name()?;
            [&at.chosen, &at.covers].into_iter().map(|d| d.join(name)).find(|p| p.is_file())
        };
        for name in FILES {
            let Some(v) = self.files.get(name) else {
                let _ = std::fs::remove_file(at.data.join(name));
                continue;
            };
            let mut v = v.clone();
            match name {
                "library.json" => {
                    let mut tracks = self.tracks().unwrap_or_default();
                    for t in &mut tracks {
                        if let Some(was) = t.cover.take() {
                            t.cover = cover(&was);
                            if t.cover.is_none() {
                                // Its cover is read from the file again.
                                t.tags = 0;
                            }
                        }
                    }
                    v = serde_json::to_value(tracks).map_err(|e| e.to_string())?;
                }
                "playlists.json" => {
                    for p in v.get_mut("playlists").and_then(Value::as_array_mut).into_iter().flatten() {
                        if let Some(c) = p.get("cover").and_then(Value::as_str).map(PathBuf::from) {
                            p["cover"] = serde_json::json!(cover(&c));
                        }
                    }
                }
                _ => {}
            }
            write(&at.data.join(name), v.to_string().as_bytes())?;
        }
        if let Some(s) =
            self.files.get(SETTINGS).and_then(|s| serde_json::from_value::<crate::settings::Settings>(s.clone()).ok())
        {
            // The sound output and its sync belong to this computer.
            let s = s.on_this_computer(now);
            write(&at.config.join(SETTINGS), &serde_json::to_vec_pretty(&s).map_err(|e| e.to_string())?)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;

    fn places(name: &str) -> Places {
        let root = std::env::temp_dir().join(format!("palmsong-backup-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let p = Places {
            data: root.join("data"),
            config: root.join("config"),
            covers: root.join("covers"),
            chosen: root.join("data/chosen-covers"),
            stickers: root.join("data/stickers"),
            analysis: root.join("analysis"),
        };
        for d in [&p.data, &p.config, &p.covers, &p.chosen, &p.stickers, &p.analysis] {
            std::fs::create_dir_all(d).unwrap();
        }
        p
    }

    #[test]
    fn comes_back_on_another_computer() {
        let (a, b) = (places("a"), places("b"));
        let song = |id: &str, cover: PathBuf| serde_json::json!({"id": id, "path": format!("/gone/{id}.mp3"), "title": id, "start": 0.0, "cover": cover, "edited": true, "tags": 2});
        std::fs::write(a.chosen.join("mine.jpg"), b"a picture").unwrap();
        let lib = serde_json::json!([song("one", a.chosen.join("mine.jpg")), song("two", a.covers.join("other.jpg"))]);
        std::fs::write(a.data.join("library.json"), lib.to_string()).unwrap();
        let pl = serde_json::json!({"version": 1, "playlists": [{"id": "p", "name": "Evening", "entries": [], "cover": a.chosen.join("mine.jpg")}]});
        std::fs::write(a.data.join("playlists.json"), pl.to_string()).unwrap();
        let s = Settings { volume: 0.4, output: "old speakers".into(), offset_ms: 80.0, ..Default::default() };
        std::fs::write(a.config.join(SETTINGS), serde_json::to_vec(&s).unwrap()).unwrap();
        std::fs::write(a.stickers.join("cat.png"), b"a cat").unwrap();
        std::fs::write(a.data.join(crate::looks::FILE), r#"{"looks":[],"current":"x","pictures":["cat.png"]}"#)
            .unwrap();
        std::fs::write(a.analysis.join("k.lyrics.json"), r#"{"lines":[]}"#).unwrap();
        std::fs::write(a.analysis.join("k.song.v13.bin"), b"big").unwrap();

        let file = a.data.join("x.palmsong");
        Backup::make(&a, BTreeMap::from([("palmsong.favourites".into(), r#"["one"]"#.into())])).save(&file).unwrap();
        let r = Backup::read(&file).unwrap();
        assert_eq!(r.contents(), Contents { songs: 2, here: 0, playlists: 1 });
        assert_eq!(r.page["palmsong.favourites"], r#"["one"]"#);

        std::fs::write(b.data.join("scores.json"), "{}").unwrap();
        let now = Settings { output: "new speakers".into(), offset_ms: 5.0, ..Default::default() };
        r.restore(&b, &now).unwrap();
        let t: Vec<engine::library::Track> =
            serde_json::from_value(json(&b.data.join("library.json")).unwrap()).unwrap();
        assert_eq!((t[0].cover.clone(), t[0].edited), (Some(b.chosen.join("mine.jpg")), true));
        assert_eq!((t[1].cover.clone(), t[1].tags), (None, 0));
        assert_eq!(std::fs::read(b.chosen.join("mine.jpg")).unwrap(), b"a picture");
        assert_eq!(
            json(&b.data.join("playlists.json")).unwrap()["playlists"][0]["cover"],
            serde_json::json!(b.chosen.join("mine.jpg"))
        );
        assert!(b.analysis.join("k.lyrics.json").exists() && !b.analysis.join("k.song.v13.bin").exists());
        assert_eq!(std::fs::read(b.stickers.join("cat.png")).unwrap(), b"a cat");
        assert_eq!(json(&b.data.join(crate::looks::FILE)).unwrap()["current"], "x");
        // What wasn't there before isn't there after.
        assert!(!b.data.join("scores.json").exists());
        let s: Settings = serde_json::from_value(json(&b.config.join(SETTINGS)).unwrap()).unwrap();
        assert_eq!((s.volume, s.output.as_str(), s.offset_ms), (0.4, "new speakers", 5.0));
    }

    #[test]
    fn refuses_what_it_cant_read() {
        let a = places("bad");
        let f = a.data.join("f.palmsong");
        let say = |text: &str| {
            std::fs::write(&f, text).unwrap();
            Backup::read(&f).err().unwrap_or_default()
        };
        assert!(say("{}").contains("isn't a PalmSong backup"));
        assert!(say(r#"{"palmsong":9,"files":{},"covers":{},"words":{},"page":{}}"#).contains("newer"));
        assert!(
            say(r#"{"palmsong":1,"files":{"library.json":[{"a":1}]},"covers":{},"words":{},"page":{}}"#)
                .contains("library")
        );
        assert!(!plain_name("../x") && !plain_name("a/b") && !plain_name(".x") && plain_name("a.jpg"));
    }

    #[test]
    fn keeps_the_newest_backups() {
        let d = std::env::temp_dir().join(format!("palmsong-updates-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        for n in 1..=5 {
            std::fs::write(d.join(format!("{} before.palmsong", 1_800_000_000 + n)), "").unwrap();
        }
        std::fs::write(d.join("notes.txt"), "").unwrap();
        prune(&d);
        let mut left: Vec<String> =
            std::fs::read_dir(&d).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        assert_eq!(
            left,
            ["1800000003 before.palmsong", "1800000004 before.palmsong", "1800000005 before.palmsong", "notes.txt"]
        );
        std::fs::remove_dir_all(d).unwrap();
    }
}
