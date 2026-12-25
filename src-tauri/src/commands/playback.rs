//! The queue, the player and listening to other apps.

use std::hash::{Hash, Hasher};
use std::sync::atomic::Ordering;

use engine::listen::ListenSettings;
use engine::tap::SoundApp;
use tauri::{AppHandle, Emitter, State};

use crate::commands::window::open_link;
use crate::game;
use crate::state::{AppState, CmdResult, status_payload};

pub fn emit_queue(app: &AppHandle, st: &AppState) {
    let (q, i) = st.engine.queue();
    // The songs only when they aren't the ones sent last: a queue can be thousands long.
    let mut h = std::hash::DefaultHasher::new();
    q.iter().for_each(|t| (&t.id, &t.title, &t.artist, &t.album, &t.cover).hash(&mut h));
    let songs = h.finish();
    let _ = match st.queue_sent.swap(songs, Ordering::AcqRel) == songs {
        true => app.emit("queue-at", i),
        false => app.emit("queue", (q, i)),
    };
    st.resume.save(&st.engine);
}

// Commands that open a song run off the main thread. The first time macOS may
// ask about the folder it's in, and opening then waits for the answer.
#[tauri::command(async)]
pub fn queue_set(app: AppHandle, st: State<'_, AppState>, ids: Vec<String>, start: Option<usize>) {
    let tracks = st.library.lock().by_ids(&ids);
    if start.is_some() {
        st.hush();
    }
    st.engine.set_queue(tracks, start);
    emit_queue(&app, &st);
}

/// Play these songs shuffled.
#[tauri::command]
pub fn play_shuffled(app: AppHandle, st: State<'_, AppState>, ids: Vec<String>) {
    let tracks = st.library.lock().by_ids(&ids);
    st.hush();
    st.engine.play_shuffled(tracks);
    emit_queue(&app, &st);
}

/// The favourites (the pages keep them), which shuffle plays sooner.
#[tauri::command]
pub fn set_liked(st: State<'_, AppState>, ids: std::collections::HashSet<String>) {
    st.engine.set_liked(ids);
}

#[tauri::command]
pub fn queue_add(app: AppHandle, st: State<'_, AppState>, ids: Vec<String>) {
    let tracks = st.library.lock().by_ids(&ids);
    st.engine.add_to_queue(tracks);
    emit_queue(&app, &st);
}

/// Queue songs after everything already queued.
#[tauri::command(async)]
pub fn queue_add_end(app: AppHandle, st: State<'_, AppState>, ids: Vec<String>) {
    let tracks = st.library.lock().by_ids(&ids);
    st.engine.add_to_queue_end(tracks);
    emit_queue(&app, &st);
}

#[tauri::command(async)]
pub fn queue_move(app: AppHandle, st: State<'_, AppState>, from: usize, to: usize) {
    st.engine.move_in_queue(from, to);
    emit_queue(&app, &st);
}

/// Drop everything queued after the current song.
#[tauri::command(async)]
pub fn queue_clear(app: AppHandle, st: State<'_, AppState>) {
    st.engine.clear_queue_next();
    emit_queue(&app, &st);
}

#[tauri::command(async)]
pub fn queue_remove(app: AppHandle, st: State<'_, AppState>, index: usize) {
    st.engine.remove_from_queue(index);
    emit_queue(&app, &st);
}

/// Play one song now; the queue carries on after it.
#[tauri::command(async)]
pub fn play_now(app: AppHandle, st: State<'_, AppState>, id: String) {
    let Some(track) = st.library.lock().by_ids(&[id]).pop() else { return };
    st.hush();
    st.engine.play_now(track);
    emit_queue(&app, &st);
}

#[tauri::command(async)]
pub fn play_index(st: State<'_, AppState>, index: usize) {
    st.hush();
    st.engine.play_index(index);
}

#[tauri::command(async)]
pub fn transport(app: AppHandle, st: State<'_, AppState>, action: String) {
    st.act(&action);
    if st.now.on() {
        let _ = app.emit("status", status_payload(&st));
    }
}

#[tauri::command]
pub fn seek(st: State<'_, AppState>, secs: f64) {
    st.seek(secs);
}

/// Play the song slower, at the same pitch (until the next song).
#[tauri::command]
pub fn playback_speed(st: State<'_, AppState>, speed: f64) {
    st.engine.set_speed(speed);
}

#[tauri::command]
pub fn calibration_start(st: State<'_, AppState>, bpm: f64) {
    st.hush();
    st.engine.play_click_track(bpm);
}

#[tauri::command]
pub fn calibration_stop(st: State<'_, AppState>) {
    st.engine.give_back();
}

/// Apps whose sound can be picked, the ones playing first.
#[tauri::command(async)]
pub fn sound_apps() -> Vec<SoundApp> {
    engine::tap::pickable_apps()
}

/// Play along with what other apps play. The choice is remembered.
#[tauri::command(async)]
pub fn listen_start(app: AppHandle, st: State<'_, AppState>, gs: State<'_, game::GameState>, listen: ListenSettings) {
    if let Some(game) = gs.session.lock().take() {
        game.stop();
    }
    st.change(&app, |s| s.listen = listen.clone());
    let id = listen.app.as_deref().and_then(engine::tap::bundle_id);
    st.engine.listen(listen);
    st.now.follow(id.as_deref());
    let _ = app.emit("status", status_payload(&st));
}

#[tauri::command(async)]
pub fn listen_stop(app: AppHandle, st: State<'_, AppState>) {
    st.engine.stop_listening();
    st.now.stop();
    let _ = app.emit("status", status_payload(&st));
}

/// Where macOS keeps the switch that lets PalmSong hear other apps. Windows
/// and Linux ask for no permission.
#[tauri::command]
pub fn open_listen_permission() -> CmdResult<()> {
    if cfg!(target_os = "macos") {
        open_link("x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture")
    } else {
        Ok(())
    }
}
