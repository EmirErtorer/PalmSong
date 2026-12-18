//! Lyrics and their translations.

use engine::translate::Kind as TranslateKind;
use tauri::State;

use crate::commands::library::track_by_id;
use crate::state::{AppState, CmdResult};

/// The words of a song in the library or the queue, with their times.
#[tauri::command(async)]
pub fn lyrics(st: State<'_, AppState>, id: String) -> Option<engine::lyrics::Lyrics> {
    let ids = [id];
    let track =
        st.library.lock().by_ids(&ids).pop().or_else(|| st.engine.queue().0.into_iter().find(|t| t.id == ids[0]))?;
    st.engine.lyrics_for(&track.path, track.start)
}

/// Where a song's lyrics stand: its own, written, none found, waiting, off.
#[tauri::command(async)]
pub fn lyrics_state(st: State<'_, AppState>, id: String) -> CmdResult<engine::engine::LyricsState> {
    let track = track_by_id(&st, id)?;
    Ok(st.engine.lyrics_state(&track.path))
}

/// Lines whose starts were tapped along with the song.
#[derive(serde::Deserialize)]
pub struct Taps {
    pub lines: Vec<usize>,
    /// The other lines have times of their own.
    pub timed: bool,
    /// Where the song ends (seconds).
    pub end: f64,
}

/// Save edited lyrics as an .lrc next to the song, which then comes first.
/// `singers_set`: who sings each line was set by hand.
#[tauri::command(async)]
pub fn lyrics_save(
    st: State<'_, AppState>,
    id: String,
    mut lines: Vec<engine::lyrics::Line>,
    voices: Vec<String>,
    singers_set: bool,
    taps: Option<Taps>,
) -> CmdResult<()> {
    let track = track_by_id(&st, id)?;
    if let Some(t) = taps {
        st.engine.place_tapped(&track.path, track.start, &mut lines, &t.lines, t.timed, t.end);
    }
    // An .lrc that's there already is the one being edited.
    let file = engine::lyrics::lrc_path(&track.path).unwrap_or_else(|| track.path.with_extension("lrc"));
    std::fs::write(&file, engine::lyrics::to_lrc(&lines, &voices, singers_set, track.start))
        .map_err(|e| format!("Couldn't save the lyrics next to the song ({}): {e}", file.display()))?;
    st.engine.lyrics_changed(&track.path);
    // New words need a new translation.
    if st.settings.lock().translate_to.is_some() {
        st.engine.catch_up_lyrics(&track.path);
    }
    Ok(())
}

/// Save a corrected translation as `Song.<lang>.lrc` next to the song; it
/// then comes before the machine one. `lines`: one per lyrics line.
#[tauri::command(async)]
pub fn translation_save(st: State<'_, AppState>, id: String, lang: String, lines: Vec<String>) -> CmdResult<()> {
    let track = track_by_id(&st, id)?;
    let lyrics = st.engine.lyrics_for(&track.path, track.start).ok_or("That song has no lyrics.")?;
    let out: Vec<engine::lyrics::Line> = lyrics
        .lines
        .iter()
        .zip(&lines)
        .filter(|(_, t)| !t.trim().is_empty())
        .map(|(l, t)| engine::lyrics::Line { text: t.trim().to_string(), words: Vec::new(), ..l.clone() })
        .collect();
    let file = engine::lyrics::translation_lrc(&track.path, &lang).ok_or("That song's file name can't be used.")?;
    std::fs::write(&file, engine::lyrics::to_lrc(&out, &[], false, track.start))
        .map_err(|e| format!("Couldn't save the translation next to the song ({}): {e}", file.display()))?;
    Ok(())
}

/// Every translation language, what each is for, and what's downloaded.
#[tauri::command(async)]
pub fn translation_catalog(st: State<'_, AppState>) -> engine::translate::Catalog {
    engine::translate::catalog(&st.engine.models_dir)
}

/// Delete a language's translation models (all of them with no `code`).
#[tauri::command(async)]
pub fn translation_remove(st: State<'_, AppState>, kind: Option<TranslateKind>, code: Option<String>) -> CmdResult<()> {
    let dir = &st.engine.models_dir;
    let res = match (kind, code) {
        (Some(kind), Some(code)) => engine::translate::remove(dir, kind, &code),
        _ => engine::translate::remove_all(dir),
    };
    res.map_err(|e| format!("Couldn't delete the models: {e}"))?;
    Ok(())
}
