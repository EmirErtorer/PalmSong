//! Preparing songs for Song mode.

use std::path::PathBuf;

use engine::prepare::PrepareStatus;
use serde::Serialize;
use tauri::State;

use crate::state::AppState;

/// Try building the current song's map again (after a failure).
#[tauri::command]
pub fn song_retry(st: State<'_, AppState>) {
    st.engine.prepare_song();
}

#[derive(Serialize)]
pub struct Prepared {
    pub status: PrepareStatus,
    /// Files in the library that are ready for Song mode.
    pub ready: Vec<PathBuf>,
}

/// What's prepared for Song mode and what's being prepared.
#[tauri::command(async)]
pub fn prepared(st: State<'_, AppState>) -> Prepared {
    let paths: Vec<PathBuf> = st.library.lock().tracks.iter().map(|t| t.path.clone()).collect();
    Prepared { ready: st.engine.prepared(&paths), status: st.engine.prepare_status() }
}

/// Prepare these songs in the background, in this order. Progress comes as
/// `engine-event`s; ready songs are skipped.
#[tauri::command(async)]
pub fn prepare_all(st: State<'_, AppState>, ids: Vec<String>) {
    let tracks = st.library.lock().by_ids(&ids);
    let paths = tracks.into_iter().filter(|t| t.error.is_none()).map(|t| t.path);
    st.engine.prepare_all(paths.collect());
}

#[tauri::command]
pub fn prepare_stop(st: State<'_, AppState>) {
    st.engine.prepare_stop();
}

/// Take only these songs off the background list.
#[tauri::command(async)]
pub fn prepare_skip(st: State<'_, AppState>, ids: Vec<String>) {
    let tracks = st.library.lock().by_ids(&ids);
    st.engine.prepare_forget(&tracks.into_iter().map(|t| t.path).collect());
}

/// Try writing this song's lyrics again.
#[tauri::command(async)]
pub fn lyrics_retry(st: State<'_, AppState>, path: PathBuf) {
    st.engine.catch_up_lyrics(&path);
}

/// Delete what was prepared for these songs. Gives the bytes freed.
#[tauri::command(async)]
pub fn unprepare(st: State<'_, AppState>, ids: Vec<String>) -> u64 {
    let tracks = st.library.lock().by_ids(&ids);
    let freed = st.engine.unprepare(&tracks.into_iter().map(|t| t.path).collect());
    crate::facts::refresh();
    freed
}
