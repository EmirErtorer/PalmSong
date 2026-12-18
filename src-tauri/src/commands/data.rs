//! Storage, backups and the bug report.

use std::path::PathBuf;

use tauri::{AppHandle, Manager, State};

use crate::state::{AppState, CmdResult};
use crate::{backup, covers, facts, report, storage};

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

/// Use a backup in place of what's here, which is kept as a backup itself.
/// Returns what the window kept; PalmSong must start again right after.
#[tauri::command(async)]
pub fn backup_restore(app: AppHandle, st: State<'_, AppState>, path: String, page: Page) -> CmdResult<Page> {
    let b = backup::Backup::read(&PathBuf::from(path))?;
    let at = backup_places(&app, &st)?;
    backup::Backup::make(&at, page).save(&at.data.join("before-restore.palmsong"))?;
    let now = st.settings.lock().clone();
    st.engine.prepare_stop();
    b.restore(&at, &now)?;
    Ok(b.page)
}

#[tauri::command]
pub fn start_again(app: AppHandle) {
    app.restart();
}
