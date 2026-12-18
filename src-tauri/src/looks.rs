//! How the controller looks: the colours and stickers people chose, saved next to the library. The
//! window draws them; here they're kept, with the pictures on the stickers.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Bumped when the file's shape changes.
const VERSION: u32 = 1;
pub const FILE: &str = "looks.json";
/// Pictures of stickers, in the app's data folder.
pub const PICTURES: &str = "stickers";
/// Longest side of a sticker's picture; the window makes them this small.
const MAX_SIDE: u32 = 512;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Sticker {
    pub id: String,
    /// A ready-made one ("made:heart"), or a file in the pictures folder.
    pub art: String,
    /// Front or back.
    pub side: String,
    /// Its middle on the controller, its longest side (mm) and its turn (degrees).
    pub x: f32,
    pub z: f32,
    pub size: f32,
    #[serde(default)]
    pub turn: f32,
    /// Its outline: cut, rounded or circle.
    pub cut: String,
    #[serde(default)]
    pub border: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(untagged)]
pub enum Colour {
    /// "match" (the real controller's) or a ready-made one.
    Named(String),
    Own {
        shell: String,
        centre: String,
        buttons: String,
        back: String,
    },
}

/// The light a look was last used with.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Light {
    pub mode: engine::lights::LightMode,
    pub color: [u8; 3],
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Look {
    pub id: String,
    pub name: String,
    pub colour: Colour,
    pub stickers: Vec<Sticker>,
    #[serde(default)]
    pub light: Option<Light>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Looks {
    version: u32,
    pub looks: Vec<Look>,
    /// The one that's on.
    pub current: String,
    /// People's own pictures, for the sticker tray.
    pub pictures: Vec<String>,
    /// The look last used with each controller.
    pub controllers: BTreeMap<String, String>,
}

/// What can be read of a file that can't all be.
fn part(v: Value) -> Looks {
    let looks = v["looks"].as_array().into_iter().flatten().filter_map(|l| {
        // A look keeps what's good in it.
        let mut l = l.clone();
        l["stickers"] = serde_json::to_value(crate::keep::list::<Sticker>(&l["stickers"])).ok()?;
        if serde_json::from_value::<Colour>(l["colour"].clone()).is_err() {
            l["colour"] = "match".into();
        }
        if serde_json::from_value::<Option<Light>>(l["light"].clone()).is_err() {
            l["light"] = Value::Null;
        }
        serde_json::from_value(l).ok()
    });
    Looks {
        version: VERSION,
        looks: looks.collect(),
        current: v["current"].as_str().unwrap_or_default().into(),
        pictures: crate::keep::list(&v["pictures"]),
        controllers: serde_json::from_value(v["controllers"].clone()).unwrap_or_default(),
    }
}

pub fn load(data_dir: &Path) -> Looks {
    let looks = crate::keep::open(&data_dir.join(FILE), part);
    sweep(&data_dir.join(PICTURES), &looks);
    looks
}

/// Saves them; the old file stays until the new one is all there.
pub fn save(data_dir: &Path, looks: &Looks) -> Result<(), String> {
    let cant = |e: std::io::Error| format!("The controller's look couldn't be saved: {e}");
    std::fs::create_dir_all(data_dir).map_err(cant)?;
    let file = data_dir.join(FILE);
    let tmp = file.with_extension("json.tmp");
    let all = Looks { version: VERSION, ..looks.clone() };
    std::fs::write(&tmp, serde_json::to_vec_pretty(&all).map_err(|e| e.to_string())?).map_err(cant)?;
    std::fs::rename(tmp, file).map_err(cant)
}

/// Removes pictures nothing uses. Only at start: until then, undo may bring a sticker back.
fn sweep(dir: &Path, looks: &Looks) {
    let used: HashSet<&str> = looks
        .pictures
        .iter()
        .map(String::as_str)
        .chain(looks.looks.iter().flat_map(|l| l.stickers.iter().map(|s| s.art.as_str())))
        .collect();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if !used.contains(e.file_name().to_string_lossy().as_ref()) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// Keeps a picture the window made for a sticker, under the hash of what's in it. Returns its name.
pub fn keep_picture(dir: &Path, png: &[u8]) -> Result<String, String> {
    let bad = || "That picture couldn't be made into a sticker.".to_string();
    if !png.starts_with(b"\x89PNG") {
        return Err(bad());
    }
    let (w, h) = engine::covers::picture_size(png).ok_or_else(bad)?;
    if w == 0 || h == 0 || w.max(h) > MAX_SIDE {
        return Err(bad());
    }
    let name = format!("{}.png", engine::covers::key(png));
    let p = dir.join(&name);
    if !p.exists() {
        std::fs::create_dir_all(dir)
            .and_then(|_| engine::covers::write_atomic(&p, png))
            .map_err(|e| format!("The sticker couldn't be saved: {e}"))?;
    }
    Ok(name)
}

/// The biggest side of a picture that's opened: bigger ones would take a lot of memory.
const MAX_OPENED: u32 = 12_000;

/// What's in a picture file someone chose, if it's one the window can open.
pub fn read_picture(path: &Path) -> Result<Vec<u8>, String> {
    let most = engine::covers::MAX_CHOSEN_BYTES;
    let len = std::fs::metadata(path).map_err(|_| "That file isn't there any more.".to_string())?.len();
    if len > most {
        return Err(format!("That picture is too big (over {} MB).", most >> 20));
    }
    let data = std::fs::read(path).map_err(|e| format!("Couldn't read that file: {e}"))?;
    let (w, h) = engine::covers::picture_size(&data)
        .or_else(|| webp_size(&data))
        .ok_or("That file isn't a PNG, JPEG or WebP picture.")?;
    if w.max(h) > MAX_OPENED {
        return Err(format!("That picture is too large ({w} × {h}); pick one under {MAX_OPENED} pixels across."));
    }
    Ok(data)
}

/// The size of a WebP picture, from the start of its file.
fn webp_size(d: &[u8]) -> Option<(u32, u32)> {
    if d.get(..4)? != b"RIFF" || d.get(8..12)? != b"WEBP" {
        return None;
    }
    let at = |i: usize| d.get(i).map(|&b| b as u32);
    match d.get(12..16)? {
        b"VP8X" => {
            Some((1 + at(24)? + (at(25)? << 8) + (at(26)? << 16), 1 + at(27)? + (at(28)? << 8) + (at(29)? << 16)))
        }
        b"VP8L" => {
            let bits = at(21)? | at(22)? << 8 | at(23)? << 16 | at(24)? << 24;
            Some((1 + (bits & 0x3fff), 1 + (bits >> 14 & 0x3fff)))
        }
        b"VP8 " => Some(((at(26)? | at(27)? << 8) & 0x3fff, (at(28)? | at(29)? << 8) & 0x3fff)),
        _ => None,
    }
}

pub fn pictures_dir(data_dir: &Path) -> PathBuf {
    data_dir.join(PICTURES)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("palmsong-looks-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn look(art: &str) -> Value {
        serde_json::json!({"id": "a", "name": "Night", "colour": {"shell": "#111111", "centre": "#222222", "buttons": "#333333", "back": "#444444"},
            "stickers": [{"id": "s", "art": art, "side": "front", "x": 1.5, "z": -2.0, "size": 24.0, "turn": 12.0, "cut": "cut", "border": true}],
            "light": {"mode": "static", "color": [1, 2, 3]}})
    }

    #[test]
    fn comes_back_as_it_was() {
        let d = dir("same");
        let v = serde_json::json!({"looks": [look("made:heart")], "current": "a", "pictures": ["x.png"], "controllers": {"c": "a"}});
        let l: Looks = serde_json::from_value(v).unwrap();
        save(&d, &l).unwrap();
        let back = load(&d);
        assert_eq!((&back.looks, back.version), (&l.looks, VERSION));
        assert!(matches!(back.looks[0].colour, Colour::Own { .. }));
        assert_eq!(back.controllers["c"], "a");
    }

    #[test]
    fn keeps_what_it_can_read() {
        let d = dir("part");
        let mut bad = look("made:star");
        bad["stickers"].as_array_mut().unwrap().push(serde_json::json!({"id": 4}));
        bad["colour"] = 7.into();
        bad["light"] = "odd".into();
        let v = serde_json::json!({"looks": [bad, {"name": "no id"}], "current": "a"});
        std::fs::write(d.join(FILE), v.to_string()).unwrap();
        let l = load(&d);
        assert_eq!((l.looks.len(), l.looks[0].stickers.len()), (1, 1));
        assert_eq!((&l.looks[0].colour, l.looks[0].light), (&Colour::Named("match".into()), None));
        // The file as it was is still there.
        assert!(d.join("looks.unreadable.json").exists());
        std::fs::write(d.join(FILE), "not json").unwrap();
        assert!(load(&d).looks.is_empty());
    }

    #[test]
    fn only_pictures_in_use_stay() {
        let d = dir("sweep");
        let pictures = pictures_dir(&d);
        std::fs::create_dir_all(&pictures).unwrap();
        for n in ["used.png", "tray.png", "gone.png"] {
            std::fs::write(pictures.join(n), b"x").unwrap();
        }
        let v = serde_json::json!({"looks": [look("used.png")], "current": "a", "pictures": ["tray.png"]});
        save(&d, &serde_json::from_value(v).unwrap()).unwrap();
        load(&d);
        let has = |n: &str| pictures.join(n).exists();
        assert!(has("used.png") && has("tray.png") && !has("gone.png"));
    }

    #[test]
    fn knows_pictures() {
        let mut x = b"RIFF\0\0\0\0WEBPVP8X".to_vec();
        x.extend([0; 8]);
        x.extend([0xff, 0x01, 0, 0x2b, 0x01, 0]);
        assert_eq!(webp_size(&x), Some((512, 300)));
        assert_eq!((webp_size(b"RIFF"), webp_size(b"\x89PNG....")), (None, None));
        let d = dir("pictures");
        std::fs::write(d.join("a.png"), b"hello").unwrap();
        assert!(read_picture(&d.join("a.png")).unwrap_err().contains("isn't a PNG"));
        assert!(keep_picture(&d, b"\x89PNG broken").is_err());
    }
}
