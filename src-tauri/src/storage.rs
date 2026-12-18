//! The space PalmSong uses, by what it's for, and making some of it free.

use std::collections::HashSet;
use std::path::Path;
use std::time::Duration;

use engine::analysis::ANALYSIS_VERSION;
use engine::song::{FIRST_KEPT, SONG_VERSION};
use serde::{Deserialize, Serialize};

use crate::{covers, state::AppState};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// Downloaded models.
    Models,
    /// Songs prepared for Song mode, and the beats of every song.
    Prepared,
    /// Written lyrics and machine translations.
    Words,
    Covers,
    /// Files of older versions, unfinished ones, covers nothing uses.
    Leftovers,
}

#[derive(Serialize)]
pub struct Space {
    kind: Kind,
    bytes: u64,
    files: usize,
}

/// What a file in the analysis folder is.
fn kind_of(name: &str) -> Option<Kind> {
    let version = |part: &str| name.rsplit_once(part)?.1.strip_suffix(".bin")?.parse::<u32>().ok();
    if name.contains(".tmp") {
        return Some(Kind::Leftovers);
    }
    if let Some(v) = version(".song.v") {
        return Some(if (FIRST_KEPT..=SONG_VERSION).contains(&v) { Kind::Prepared } else { Kind::Leftovers });
    }
    if version(".voice.v").is_some() {
        return Some(Kind::Prepared);
    }
    if let Some(v) = version(".v") {
        return Some(if v == ANALYSIS_VERSION { Kind::Prepared } else { Kind::Leftovers });
    }
    (name.ends_with(".lyrics.json") || name.contains(".tr-")).then_some(Kind::Words)
}

/// Every file under these folders that counts as this kind.
fn each(st: &AppState, mut f: impl FnMut(Kind, &Path, u64)) {
    fn walk(dir: &Path, f: &mut impl FnMut(&Path, &str, u64)) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            match e.metadata() {
                Ok(m) if m.is_dir() => walk(&e.path(), f),
                Ok(m) => f(&e.path(), &e.file_name().to_string_lossy(), m.len()),
                Err(_) => {}
            }
        }
    }
    walk(st.engine.cache().dir(), &mut |p, name, n| {
        if let Some(k) = kind_of(name) {
            f(k, p, n);
        }
    });
    walk(&st.engine.models_dir, &mut |p, _, n| f(Kind::Models, p, n));
    let used = covers::used(st);
    let dir = st.library.lock().cover_dir.clone();
    walk(&dir, &mut |p, _, n| f(if used.contains(p) { Kind::Covers } else { Kind::Leftovers }, p, n));
}

pub fn info(st: &AppState) -> Vec<Space> {
    let mut all: Vec<Space> = [Kind::Models, Kind::Prepared, Kind::Covers, Kind::Words, Kind::Leftovers]
        .map(|kind| Space { kind, bytes: 0, files: 0 })
        .into();
    each(st, |k, _, n| {
        let s = all.iter_mut().find(|s| s.kind == k).expect("every kind is listed");
        s.bytes += n;
        s.files += 1;
    });
    all
}

/// Remove these. Models and covers in use have their own settings.
pub fn clear(st: &AppState, kind: Kind) {
    if matches!(kind, Kind::Models | Kind::Covers) {
        return;
    }
    if kind == Kind::Prepared {
        st.engine.prepare_stop();
    }
    let mut gone = HashSet::new();
    each(st, |k, p, _| {
        // A file made this minute may still be written to or about to be used.
        let fresh = || {
            p.metadata()
                .and_then(|m| m.modified())
                .is_ok_and(|t| t.elapsed().unwrap_or_default() < Duration::from_secs(60))
        };
        if k == kind && !(k == Kind::Leftovers && fresh()) {
            gone.insert(p.to_path_buf());
        }
    });
    for p in &gone {
        let _ = std::fs::remove_file(p);
    }
    log::info!("removed {} files ({kind:?})", gone.len());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_its_files() {
        let k = "0034399cb34ca7057284a8689b3597ad";
        let is = |rest: &str| kind_of(&format!("{k}{rest}"));
        assert_eq!(is(&format!("-spleeter.song.v{SONG_VERSION}.bin")), Some(Kind::Prepared));
        assert_eq!(is(".song.v12.bin"), Some(Kind::Leftovers));
        assert_eq!(is(&format!(".v{ANALYSIS_VERSION}.bin")), Some(Kind::Prepared));
        assert_eq!(is(".v2.bin"), Some(Kind::Leftovers));
        assert_eq!(is("-spleeter.voice.v1.bin"), Some(Kind::Prepared));
        assert_eq!(is("-spleeter.lyrics.json"), Some(Kind::Words));
        assert_eq!(is("-spleeter.tr-en.json"), Some(Kind::Words));
        assert_eq!(is(".song.tmp"), Some(Kind::Leftovers));
        // What's known about all songs stays.
        assert_eq!((kind_of("facts.bin"), kind_of("file-keys.bin")), (None, None));
    }
}
