//! Reading PalmSong's own files without losing any. One that can't be read (from a newer version,
//! or damaged) is copied aside before anything is written over it, and what can be read is still
//! used.

use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use parking_lot::Mutex;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

/// Files that couldn't be written, with what belongs in them.
static WAITING: Mutex<BTreeMap<PathBuf, Vec<u8>>> = Mutex::new(BTreeMap::new());

/// Writes a file in one go, so that there's never half of it. If that fails, `retry` tries again.
pub fn save(file: &Path, bytes: Vec<u8>) {
    let mut waiting = WAITING.lock();
    match put(file, &bytes) {
        Ok(()) => {
            waiting.remove(file);
        }
        Err(e) => {
            log::error!("{} couldn't be saved: {e}", file.display());
            waiting.insert(file.to_path_buf(), bytes);
        }
    }
}

/// Whether anything waits to be saved.
pub fn waiting() -> bool {
    !WAITING.lock().is_empty()
}

/// Tries again to write what couldn't be. Gives why it still can't.
pub fn retry() -> Option<String> {
    let mut why = None;
    WAITING.lock().retain(|file, bytes| match put(file, bytes) {
        Ok(()) => false,
        Err(e) => {
            why = Some(match e.kind() {
                ErrorKind::StorageFull => "there isn't enough free space".into(),
                ErrorKind::PermissionDenied => "PalmSong isn't allowed to write in its data folder".into(),
                _ => e.to_string(),
            });
            true
        }
    });
    why
}

fn put(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = file.with_extension("json.tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(tmp, file)
}

/// What's in `file`; the default when there's none.
pub fn read<T: DeserializeOwned + Serialize + Default>(file: &Path) -> T {
    open(file, salvage)
}

/// The list in `file`, without the entries that can't be read.
pub fn read_list<T: DeserializeOwned>(file: &Path) -> Vec<T> {
    open(file, |v| list(&v))
}

/// The entries of a list that can be read.
pub fn list<T: DeserializeOwned>(v: &Value) -> Vec<T> {
    v.as_array().into_iter().flatten().filter_map(|x| T::deserialize(x).ok()).collect()
}

/// What's in `file`, or what `part` makes of it when it can't all be read.
pub fn open<T: DeserializeOwned + Default>(file: &Path, part: impl Fn(Value) -> T) -> T {
    let bytes = match std::fs::read(file) {
        Ok(b) => b,
        Err(e) => {
            if e.kind() != std::io::ErrorKind::NotFound {
                log::error!("{} can't be opened: {e}", file.display());
            }
            return T::default();
        }
    };
    match serde_json::from_slice(&bytes) {
        Ok(t) => t,
        Err(e) => {
            // Not inside the log line, which isn't worked out when nothing logs.
            let kept = aside(file, &bytes);
            log::warn!("{} can't all be read ({e}); kept as {kept:?}", file.display());
            serde_json::from_slice(&bytes).map(part).unwrap_or_default()
        }
    }
}

/// A copy next to the file: "settings.unreadable.json", then "…unreadable-2…".
fn aside(file: &Path, bytes: &[u8]) -> Option<PathBuf> {
    let stem = file.file_stem()?.to_string_lossy().into_owned();
    for n in 1..100 {
        let to = file.with_file_name(if n == 1 {
            format!("{stem}.unreadable.json")
        } else {
            format!("{stem}.unreadable-{n}.json")
        });
        match std::fs::read(&to) {
            Ok(b) if b == bytes => return Some(to),
            Ok(_) => continue,
            Err(_) => return std::fs::write(&to, bytes).is_ok().then_some(to),
        }
    }
    None
}

/// The default with every value of `saved` that fits in it.
fn salvage<T: DeserializeOwned + Serialize + Default>(saved: Value) -> T {
    let Ok(mut whole) = serde_json::to_value(T::default()) else { return T::default() };
    fit::<T>(&mut whole, &mut Vec::new(), &saved);
    serde_json::from_value(whole).unwrap_or_default()
}

fn at<'a>(v: &'a mut Value, path: &[String]) -> &'a mut Value {
    path.iter().fold(v, |v, k| &mut v[k.as_str()])
}

fn fit<T: DeserializeOwned>(whole: &mut Value, path: &mut Vec<String>, saved: &Value) {
    let Value::Object(saved) = saved else { return };
    for (k, v) in saved {
        let Value::Object(here) = at(whole, path) else { return };
        let before = here.insert(k.clone(), v.clone());
        if T::deserialize(&*whole).is_ok() {
            continue;
        }
        let deeper = before.as_ref().is_some_and(Value::is_object) && v.is_object();
        if let Value::Object(here) = at(whole, path) {
            match before {
                Some(b) => here.insert(k.clone(), b),
                None => here.remove(k),
            };
        }
        if deeper {
            path.push(k.clone());
            fit::<T>(whole, path, v);
            path.pop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;

    fn file(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("palmsong-keep-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d.join("settings.json")
    }

    #[test]
    fn settings_without_a_choice_of_part_play_the_drums() {
        let f = file("parts");
        let mut v = serde_json::to_value(Settings { volume: 0.4, ..Default::default() }).unwrap();
        v["game"]["scrollSpeed"] = 1.5.into();
        v["game"].as_object_mut().unwrap().remove("parts").unwrap();
        std::fs::write(&f, v.to_string()).unwrap();
        let s: Settings = read(&f);
        assert_eq!((s.volume, s.game.scroll_speed, s.game.parts), (0.4, 1.5, engine::chart::Parts::Drums));
        // Nothing was unreadable.
        assert_eq!(std::fs::read_dir(f.parent().unwrap()).unwrap().count(), 1);
    }

    #[test]
    fn settings_of_another_version_lose_only_what_cant_be_read() {
        let f = file("other");
        let mine = Settings { volume: 0.4, welcomed: true, offset_ms: 80.0, ..Default::default() };
        let mut v = serde_json::to_value(&mine).unwrap();
        // A theme and a button this version doesn't have.
        v["theme"] = "aurora".into();
        v["game"]["timingMs"] = 33.0.into();
        v["game"]["buttons"] = serde_json::json!(["paddle"]);
        v["somethingElse"] = 1.into();
        std::fs::write(&f, v.to_string()).unwrap();
        let s: Settings = read(&f);
        assert_eq!((s.volume, s.welcomed, s.offset_ms, s.game.timing_ms), (0.4, true, 80.0, 33.0));
        assert_eq!((s.theme, s.game.buttons), (Settings::default().theme, Settings::default().game.buttons));
        // The file itself is kept, once.
        assert_eq!(std::fs::read_to_string(f.with_file_name("settings.unreadable.json")).unwrap(), v.to_string());
        let _: Settings = read(&f);
        assert_eq!(std::fs::read_dir(f.parent().unwrap()).unwrap().count(), 2);
        // Another unreadable one doesn't take its place.
        std::fs::write(&f, "{half").unwrap();
        assert_eq!(read::<Settings>(&f), Settings::default());
        assert_eq!(std::fs::read_to_string(f.with_file_name("settings.unreadable-2.json")).unwrap(), "{half");
    }

    #[test]
    fn a_list_keeps_the_entries_it_can_read() {
        let f = file("list");
        std::fs::write(&f, r#"[1, "two", 3]"#).unwrap();
        assert_eq!(read_list::<u32>(&f), [1, 3]);
        assert_eq!(read_list::<u32>(&f.with_file_name("none.json")), [0u32; 0]);
    }

    #[test]
    fn what_cant_be_saved_is_saved_later() {
        let dir = std::env::temp_dir().join(format!("palmsong-later-{}", std::process::id()));
        // A file where the folder should be.
        std::fs::write(&dir, "in the way").unwrap();
        let file = dir.join("x.json");
        save(&file, b"1".to_vec());
        save(&file, b"2".to_vec());
        assert!(waiting() && retry().is_some());
        std::fs::remove_file(&dir).unwrap();
        assert_eq!(retry(), None);
        assert!(!waiting());
        assert_eq!(std::fs::read(&file).unwrap(), b"2");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
