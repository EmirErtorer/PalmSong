//! Game mode commands, high scores and calibration results.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crossbeam_channel::{Receiver, Sender};
use engine::game::Difficulty;
use engine::session::{self, GameEvent, GameTuning, SessionControl};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::AppState;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Best {
    pub score: u64,
    pub accuracy: f32,
    pub grade: String,
    pub max_combo: u32,
    pub date: u64,
}

pub struct Scores {
    file: PathBuf,
    map: HashMap<String, Best>,
}

impl Scores {
    pub fn load(dir: &Path) -> Scores {
        let file = dir.join("scores.json");
        let map = std::fs::read(&file)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        Scores { file, map }
    }

    fn save(&self) {
        if let Some(d) = self.file.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        if let Ok(b) = serde_json::to_vec_pretty(&self.map) {
            let _ = std::fs::write(&self.file, b);
        }
    }
}

pub struct GameState {
    pub session: Mutex<Option<SessionControl>>,
    pub tx: Sender<GameEvent>,
    pub scores: Mutex<Scores>,
}

fn key(path: &Path, start: f64, d: Difficulty) -> Option<String> {
    let k = engine::cache::file_key(path).ok()?;
    Some(format!("{k}:{start:.2}:{d:?}"))
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct OverPayload {
    results: session::GameResults,
    best: Option<Best>,
    new_best: bool,
}

/// Forwards game events to the UI; records scores and calibration results.
pub fn spawn_forwarder(app: AppHandle, rx: Receiver<GameEvent>) {
    std::thread::Builder::new()
        .name("game-events".into())
        .spawn(move || {
            while let Ok(ev) = rx.recv() {
                match &ev {
                    GameEvent::Over { results } => {
                        let gs = app.state::<GameState>();
                        let lib_track = app
                            .state::<AppState>()
                            .library
                            .lock()
                            .by_ids(std::slice::from_ref(&results.track_id))
                            .into_iter()
                            .next();
                        let start = lib_track.map_or(0.0, |t| t.start);
                        let k = key(Path::new(&results.path), start, results.difficulty);
                        let mut new_best = false;
                        let mut best = None;
                        if let Some(k) = k {
                            let mut sc = gs.scores.lock();
                            let prev = sc.map.get(&k).cloned();
                            if results.completed
                                && prev.as_ref().is_none_or(|p| results.score.score > p.score)
                            {
                                let b = Best {
                                    score: results.score.score,
                                    accuracy: results.score.accuracy,
                                    grade: results.grade.clone(),
                                    max_combo: results.score.max_combo,
                                    date: std::time::SystemTime::now()
                                        .duration_since(std::time::UNIX_EPOCH)
                                        .map(|d| d.as_secs())
                                        .unwrap_or(0),
                                };
                                sc.map.insert(k, b.clone());
                                sc.save();
                                new_best = prev.is_some();
                                best = Some(b);
                            } else {
                                best = prev;
                            }
                        }
                        let _ = app.emit(
                            "game-over",
                            OverPayload {
                                results: results.clone(),
                                best,
                                new_best,
                            },
                        );
                        *gs.session.lock() = None;
                    }
                    GameEvent::CalibDone {
                        mode, offset_ms, ..
                    } => {
                        let st = app.state::<AppState>();
                        st.change(&app, |s| {
                            if mode == "feel" {
                                s.game.input_offset_ms = offset_ms.round();
                            } else {
                                // The sound test measures the whole chain; the feel
                                // test's part is kept separately as input offset.
                                s.game.audio_offset_ms = (offset_ms - s.game.input_offset_ms).round();
                                s.game.calibrated = true;
                            }
                        });
                    }
                    _ => {}
                }
                let _ = app.emit("game", ev);
            }
        })
        .expect("spawn game forwarder");
}

#[tauri::command]
pub fn game_start(
    st: State<'_, AppState>,
    gs: State<'_, GameState>,
    track_id: String,
    difficulty: Difficulty,
) -> Result<(), String> {
    if let Some(old) = gs.session.lock().take() {
        old.stop();
    }
    let track = st
        .library
        .lock()
        .by_ids(&[track_id])
        .into_iter()
        .next()
        .ok_or("track not found")?;
    st.hush();
    let (g, flashes) = {
        let s = st.settings.lock();
        (s.game.clone(), s.lights.flash_on_beats)
    };
    let tuning = GameTuning {
        perfect_ms: g.perfect_ms,
        good_ms: g.good_ms,
        audio_offset_ms: g.audio_offset_ms,
        input_offset_ms: g.input_offset_ms,
        flashes,
    };
    let ctl = session::start_game(st.engine.clone(), track, difficulty, tuning, gs.tx.clone());
    *gs.session.lock() = Some(ctl);
    Ok(())
}

#[tauri::command]
pub fn game_stop(gs: State<'_, GameState>) {
    if let Some(s) = gs.session.lock().take() {
        s.stop();
    }
}

#[tauri::command]
pub fn game_pause(st: State<'_, AppState>, paused: bool) {
    if paused {
        st.engine.player.pause();
    } else {
        st.engine.player.play();
    }
}

#[tauri::command]
pub fn calib_tap_start(st: State<'_, AppState>, gs: State<'_, GameState>, mode: String) {
    if let Some(old) = gs.session.lock().take() {
        old.stop();
    }
    st.hush();
    let ctl = session::start_tap_calibration(st.engine.clone(), mode == "feel", gs.tx.clone());
    *gs.session.lock() = Some(ctl);
}

#[tauri::command]
pub fn calib_tap_stop(gs: State<'_, GameState>) {
    if let Some(s) = gs.session.lock().take() {
        s.stop();
    }
}

/// Best scores for a track, per difficulty.
#[tauri::command]
pub fn game_scores(
    st: State<'_, AppState>,
    gs: State<'_, GameState>,
    track_id: String,
) -> HashMap<String, Best> {
    let Some(t) = st.library.lock().by_ids(&[track_id]).into_iter().next() else {
        return HashMap::new();
    };
    let sc = gs.scores.lock();
    let mut out = HashMap::new();
    for d in Difficulty::ALL {
        if let Some(k) = key(&t.path, t.start, d)
            && let Some(b) = sc.map.get(&k)
        {
            out.insert(format!("{d:?}").to_lowercase(), b.clone());
        }
    }
    out
}
