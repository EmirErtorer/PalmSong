//! Storage, backups and the bug report.

use std::path::PathBuf;

use tauri::{AppHandle, Manager, State};

use crate::state::{AppState, CmdResult};
use crate::{backup, covers, facts, report, storage, updates};

#[tauri::command(async)]
pub fn storage_info(st: State<'_, AppState>) -> Vec<storage::Space> {
    storage::info(&st)
}

#[tauri::command(async)]
pub fn storage_clear(st: State<'_, AppState>, kind: storage::Kind) -> Vec<storage::Space> {
    storage::clear(&st, kind);
    if kind == storage::Kind::Words
        && let Some(p) = st.engine.current_path()
    {
        st.engine.lyrics_changed(&p);
    }
    facts::refresh();
    storage::info(&st)
}

#[tauri::command(async)]
pub fn bug_report(st: State<'_, AppState>) -> report::Report {
    report::make(&st)
}

pub fn backup_places(app: &AppHandle, st: &AppState) -> CmdResult<backup::Places> {
    st.store.flush();
    let (data, covers) = {
        let lib = st.library.lock();
        (lib.data_dir().to_path_buf(), lib.cover_dir.clone())
    };
    Ok(backup::Places {
        stickers: crate::looks::pictures_dir(&data),
        data,
        config: app.path().app_config_dir().map_err(|e| e.to_string())?,
        covers,
        chosen: covers::chosen_dir(st),
        analysis: st.engine.cache().dir().to_path_buf(),
    })
}

pub type Page = std::collections::BTreeMap<String, String>;

#[tauri::command(async)]
pub fn backup_make(app: AppHandle, st: State<'_, AppState>, path: String, page: Page) -> CmdResult<backup::Contents> {
    let b = backup::Backup::make(&backup_places(&app, &st)?, page);
    b.save(&PathBuf::from(path))?;
    Ok(b.contents())
}

/// What's in a backup, without using it.
#[tauri::command(async)]
pub fn backup_look(path: String) -> CmdResult<backup::Contents> {
    Ok(backup::Backup::read(&PathBuf::from(path))?.contents())
}

/// Favourites and plays, in a file of their own. The windows keep them too, but what a window
/// keeps can get lost.
const MUSIC: &str = "music.json";

#[tauri::command(async)]
pub fn music_kept(st: State<'_, AppState>) -> serde_json::Value {
    crate::keep::open(&st.library.lock().data_dir().join(MUSIC), |v| v)
}

#[tauri::command(async)]
pub fn music_keep(st: State<'_, AppState>, music: serde_json::Value) {
    crate::library::write_json(&st.library.lock().data_dir().join(MUSIC), &music);
}

/// The favourites and plays in what a window kept, for the file.
fn music_in(page: &Page) -> serde_json::Value {
    let part = |k: &str| page.get(k).and_then(|v| serde_json::from_str::<serde_json::Value>(v).ok());
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    serde_json::json!({
        "at": now,
        "favourites": part("palmsong.favourites").unwrap_or(serde_json::json!([])),
        "plays": part("palmsong.plays").unwrap_or(serde_json::json!({})),
    })
}

/// A backup PalmSong made by itself.
#[derive(serde::Serialize)]
pub struct KeptBackup {
    path: PathBuf,
    /// When (s since 1970).
    at: u64,
    /// Before an update, or else before a backup was used.
    update: bool,
}

/// The backups PalmSong made by itself, the latest first.
#[tauri::command(async)]
pub fn backups_kept(st: State<'_, AppState>) -> Vec<KeptBackup> {
    let data = st.library.lock().data_dir().to_path_buf();
    let mut all = Vec::new();
    for (dir, update) in [(updates::BACKUP_DIR, true), (RESTORE_DIR, false)] {
        for path in backup::kept_in(&data.join(dir)) {
            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let Some(at) = name.split([' ', '.']).next().and_then(|n| n.parse().ok()) else { continue };
            all.push(KeptBackup { path, at, update });
        }
    }
    all.sort_by_key(|b| std::cmp::Reverse(b.at));
    all
}

/// Where the data goes that a backup takes the place of.
const RESTORE_DIR: &str = "restore-backups";

/// Use a backup in place of what's here, which is kept as a backup itself.
/// Returns what the window kept; PalmSong must start again right after.
#[tauri::command(async)]
pub fn backup_restore(app: AppHandle, st: State<'_, AppState>, path: String, page: Page) -> CmdResult<Page> {
    let b = backup::Backup::read(&PathBuf::from(path))?;
    let at = backup_places(&app, &st)?;
    backup::Backup::make(&at, page).keep(&at.data.join(RESTORE_DIR), "before using a backup")?;
    let now = st.settings.lock().clone();
    st.engine.prepare_stop();
    b.restore(&at, &now)?;
    crate::library::write_json(&at.data.join(MUSIC), &music_in(&b.page));
    Ok(b.page)
}

#[tauri::command]
pub fn start_again(app: AppHandle) {
    app.restart();
}
