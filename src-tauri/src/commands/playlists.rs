//! Playlists: the person's own, and as files.

use std::collections::HashSet;
use std::path::PathBuf;

use engine::library::Track;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::commands::library::track_by_id;
use crate::playlists::{Entry, Playlist};
use crate::state::{AppState, CmdResult};
use crate::{covers, library, playlists};

/// After songs were added, lists that knew them by file find them again.
pub fn relink_playlists(app: &AppHandle) {
    let st = app.state::<AppState>();
    let tracks = st.library.lock().tracks.clone();
    let mut pl = st.playlists.lock();
    if pl.relink(&tracks) {
        pl.save();
        let _ = app.emit("playlists", pl.lists.clone());
    }
}

#[tauri::command]
pub fn playlists_get(st: State<'_, AppState>) -> Vec<Playlist> {
    st.playlists.lock().lists.clone()
}

/// Make a list or change one: the whole list is sent each time.
#[tauri::command]
pub fn playlist_put(app: AppHandle, st: State<'_, AppState>, playlist: Playlist) {
    let mut pl = st.playlists.lock();
    pl.put(playlist);
    pl.save();
    let _ = app.emit("playlists", pl.lists.clone());
    drop(pl);
    covers::tidy_chosen(&st);
}

#[tauri::command]
pub fn playlist_delete(app: AppHandle, st: State<'_, AppState>, id: String) {
    let mut pl = st.playlists.lock();
    pl.delete(&id);
    pl.save();
    let _ = app.emit("playlists", pl.lists.clone());
    drop(pl);
    covers::tidy_chosen(&st);
}

/// A cover from a picture file or a song's cover art.
#[derive(serde::Deserialize)]
pub struct CoverFrom {
    pub file: Option<String>,
    pub song: Option<String>,
}

/// A copy of it to keep (see `engine::covers::save_chosen`).
pub fn choose_cover(st: &AppState, from: CoverFrom) -> CmdResult<PathBuf> {
    let from = match (from.file, from.song) {
        (Some(f), _) => PathBuf::from(f),
        (None, Some(id)) => track_by_id(st, id)?.cover.ok_or("That song has no cover art.")?,
        (None, None) => return Err("No picture given.".into()),
    };
    let len = std::fs::metadata(&from).map_err(|_| "That file isn't there any more.".to_string())?.len();
    if len > engine::covers::MAX_CHOSEN_BYTES {
        return Err(format!("That picture is too big (over {} MB).", engine::covers::MAX_CHOSEN_BYTES >> 20));
    }
    let data = std::fs::read(&from).map_err(|e| format!("Couldn't read that file: {e}"))?;
    Ok(engine::covers::save_chosen(&covers::chosen_dir(st), &data)?)
}

/// Make a playlist cover (the list itself is saved by playlist_put).
#[tauri::command(async)]
pub fn playlist_cover_make(st: State<'_, AppState>, from: CoverFrom) -> CmdResult<PathBuf> {
    choose_cover(&st, from)
}

/// Read an .m3u: songs that exist join the library, the rest stay in the
/// list greyed out. Returns the new list's id.
#[tauri::command(async)]
pub fn playlist_import(app: AppHandle, st: State<'_, AppState>, path: String) -> CmdResult<String> {
    let path = PathBuf::from(path);
    let bytes = std::fs::read(&path).map_err(|e| format!("Couldn't read {}: {e}", path.display()))?;
    let text = String::from_utf8(bytes.clone()).unwrap_or_else(|_| bytes.iter().map(|&b| b as char).collect());
    let dir = path.parent().unwrap_or(std::path::Path::new("/"));
    let items = playlists::read_m3u(&text, dir);
    if items.is_empty() {
        return Err("That playlist has no songs in it.".into());
    }
    let found: Vec<PathBuf> = items.iter().map(|i| i.path.clone()).filter(|p| p.is_file()).collect();
    if !found.is_empty() {
        library::scan_into(&st.library, found, true, |_, _, _| {});
        let _ = app.emit("library", st.library.lock().tracks.clone());
    }
    let tracks = st.library.lock().tracks.clone();
    // A list from someone else: their songs are found here by name.
    let names = playlists::ByName::new(&tracks);
    let mut entries = Vec::new();
    for it in items {
        let mut matched: Vec<Entry> = tracks.iter().filter(|t| t.path == it.path).map(Entry::of).collect();
        if matched.is_empty()
            && let Some(t) = it.title.as_deref().and_then(|n| names.find(n))
        {
            take_lyrics(&st, t, &it.path.with_extension("lrc"));
            matched.push(Entry::of(t));
        }
        if matched.is_empty() {
            let stem = it.path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            matched.push(Entry {
                id: format!("missing:{}", it.path.display()),
                path: it.path,
                title: it.title.unwrap_or(stem),
                artist: None,
            });
        }
        entries.append(&mut matched);
    }
    let id = playlists::new_id();
    let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Imported".into());
    let mut pl = st.playlists.lock();
    pl.put(Playlist { id: id.clone(), name, entries, smart: None, cover: None });
    pl.save();
    let _ = app.emit("playlists", pl.lists.clone());
    Ok(id)
}

/// Write these songs as an .m3u8.
#[tauri::command(async)]
pub fn playlist_export(st: State<'_, AppState>, path: String, entries: Vec<Entry>) -> CmdResult<()> {
    let text = playlists::write_m3u(&entries, &st.library.lock().tracks, |_, e| e.path.display().to_string());
    std::fs::write(&path, text).map_err(|e| format!("Couldn't save the playlist: {e}"))
}

/// Lyrics that came with a list go beside a song that has none.
pub fn take_lyrics(st: &AppState, t: &Track, lrc: &std::path::Path) {
    let own = t.path.with_extension("lrc");
    if !lrc.is_file() || own.exists() || st.engine.lyrics_for(&t.path, t.start).is_some() {
        return;
    }
    if std::fs::copy(lrc, &own).is_ok() {
        st.engine.lyrics_changed(&t.path);
    }
}

/// Make a folder to pass on: the list, and the lyrics of its songs beside it.
/// Anyone with the same songs gets the list and the words by importing it.
/// Returns how many songs have lyrics in it.
#[tauri::command(async)]
pub fn playlist_share(st: State<'_, AppState>, path: String, entries: Vec<Entry>) -> CmdResult<usize> {
    let dir = PathBuf::from(path);
    let cant = |e: std::io::Error| format!("Couldn't save the playlist: {e}");
    let tracks = st.library.lock().tracks.clone();
    let mut seen = HashSet::new();
    let names: Vec<String> = entries
        .iter()
        .map(|e| {
            let name = playlists::file_name(&playlists::name_of(e, &tracks));
            (1..)
                .map(|n| if n == 1 { name.clone() } else { format!("{name} ({n})") })
                .find(|n| seen.insert(n.to_lowercase()))
                .unwrap_or(name.clone())
        })
        .collect();
    std::fs::create_dir_all(&dir).map_err(cant)?;
    let list = playlists::file_name(&dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
    let text = playlists::write_m3u(&entries, &tracks, |i, e| {
        let ext = e.path.extension().map(|x| x.to_string_lossy().into_owned()).unwrap_or_else(|| "mp3".into());
        format!("{}.{ext}", names[i])
    });
    std::fs::write(dir.join(format!("{list}.m3u8")), text).map_err(cant)?;
    let mut with = 0;
    for (e, name) in entries.iter().zip(&names) {
        let Some(t) = tracks.iter().find(|t| t.id == e.id) else { continue };
        let Some(l) = st.engine.lyrics_for(&t.path, t.start) else { continue };
        let text = if l.timing == engine::lyrics::Timing::None {
            l.lines.iter().map(|x| format!("{}\n", x.text)).collect()
        } else {
            engine::lyrics::to_lrc(&l.lines, &l.voices, l.singers_set, 0.0)
        };
        std::fs::write(dir.join(format!("{name}.lrc")), text).map_err(cant)?;
        with += 1;
    }
    Ok(with)
}
