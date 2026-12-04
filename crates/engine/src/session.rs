//! Running a game (or a tap calibration) against live controller input.
//!
//! Presses are timestamped when the HID report arrives and mapped onto the
//! track timeline through the music clock, then judged here in Rust; the UI
//! only draws. Feedback is haptic first: a crisp click on Perfect, a softer
//! one on Good, the bass bed drops out for a beat on a miss and fills out as
//! the combo grows. Trigger notes come with adaptive-trigger resistance, and
//! holds keep the tension until release.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender};
use dualsense::{InputState, TriggerEffect, triggers};
use serde::Serialize;

use crate::clock::now_ns;
use crate::device::{DeviceCmd, InputEvent};
use crate::engine::Engine;
use crate::feel::{FeelMode, FxKind};
use crate::game::{self, Chart, Difficulty, Hit, Judge, Judgment, L2, LANES, Note, R2, Score};
use crate::library::Track;
use crate::player::{Fx, PlayState};

#[derive(Clone, Copy, Debug)]
pub struct GameTuning {
    pub perfect_ms: f32,
    pub good_ms: f32,
    pub audio_offset_ms: f32,
    pub input_offset_ms: f32,
    /// Flash the lightbar on hits and misses.
    pub flashes: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameResults {
    pub score: Score,
    pub grade: String,
    pub difficulty: Difficulty,
    pub title: String,
    pub track_id: String,
    pub path: String,
    pub notes: usize,
    pub completed: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum GameEvent {
    Preparing {
        progress: f32,
    },
    Chart {
        notes: Vec<Note>,
        difficulty: Difficulty,
        tempo: f32,
        duration: f64,
        title: String,
        start: f64,
    },
    State {
        time: f64,
        playing: bool,
        score: Score,
    },
    Judgment {
        hit: Hit,
        score: Score,
    },
    Press {
        lane: u8,
        down: bool,
    },
    Over {
        results: GameResults,
    },
    Error {
        message: String,
    },
    CalibTap {
        count: usize,
        needed: usize,
        error_ms: f32,
    },
    CalibDone {
        mode: String,
        offset_ms: f32,
        spread_ms: f32,
        taps: usize,
    },
}

pub struct SessionControl {
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl SessionControl {
    pub fn stop(mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

/// Which lanes are down in a report. Analog triggers count past ~20%.
fn lanes_down(s: &InputState) -> [bool; LANES] {
    let b = s.buttons;
    [
        b.l2 || s.l2 > 50,
        b.square,
        b.cross,
        b.circle,
        b.triangle,
        b.r2 || s.r2 > 50,
    ]
}

fn lane_pan(lane: u8) -> f32 {
    match lane {
        0 => -0.9,
        1 => -0.4,
        2 => -0.1,
        3 => 0.1,
        4 => 0.4,
        _ => 0.9,
    }
}

/// Restores what a session changed, even on early exit.
struct Restore {
    engine: Arc<Engine>,
    params: crate::feel::FeelParams,
    volume: f32,
}

impl Restore {
    fn new(engine: &Arc<Engine>) -> Restore {
        engine.take_over();
        Restore {
            engine: engine.clone(),
            params: engine.params(),
            volume: engine.player.shared.volume.get(),
        }
    }
}

impl Drop for Restore {
    fn drop(&mut self) {
        let sh = &self.engine.player.shared;
        sh.game_bed.set(1.0);
        sh.duck_until_ns.store(0, Ordering::Relaxed);
        sh.haptic_mute.store(false, Ordering::Relaxed);
        sh.volume.set(self.volume);
        self.engine.set_params(self.params);
        self.engine.device_cmd(DeviceCmd::SubscribeInput(None));
        self.engine.device_cmd(DeviceCmd::TriggerOverride(None));
        self.engine.device_cmd(DeviceCmd::LightOverride(None));
        self.engine.give_back();
    }
}

pub fn start_game(
    engine: Arc<Engine>,
    track: Track,
    difficulty: Difficulty,
    tuning: GameTuning,
    events: Sender<GameEvent>,
) -> SessionControl {
    let stop = Arc::new(AtomicBool::new(false));
    let st = stop.clone();
    let handle = std::thread::Builder::new()
        .name("game".into())
        .spawn(move || {
            if let Err(e) = run_game(&engine, &track, difficulty, tuning, &events, &st) {
                let _ = events.send(GameEvent::Error {
                    message: e.to_string(),
                });
            }
        })
        .expect("spawn game thread");
    SessionControl {
        stop,
        handle: Some(handle),
    }
}

fn run_game(
    engine: &Arc<Engine>,
    track: &Track,
    difficulty: Difficulty,
    tuning: GameTuning,
    events: &Sender<GameEvent>,
    stop: &AtomicBool,
) -> anyhow::Result<()> {
    if let Some(e) = &track.error {
        anyhow::bail!("{}: {e}", track.title);
    }
    let _restore = Restore::new(engine);
    let analysis = match engine.analysis_for(&track.path) {
        Some(a) => a,
        None => {
            let ev = events.clone();
            let (_, a, _) = engine.cache().get_or_analyze(&track.path, |p| {
                let _ = ev.send(GameEvent::Preparing { progress: p });
            })?;
            Arc::new(a)
        }
    };
    let mut chart: Chart = game::generate(&analysis, difficulty);
    // Cue tracks: keep the notes inside this track's range.
    let start = track.start;
    let end = track.end.unwrap_or(analysis.duration);
    chart
        .notes
        .retain(|n| n.time >= start + 0.3 && n.time + n.hold <= end);
    if chart.notes.is_empty() {
        anyhow::bail!("no playable notes found in this song");
    }
    let _ = events.send(GameEvent::Chart {
        notes: chart.notes.clone(),
        difficulty,
        tempo: chart.tempo,
        duration: end,
        title: track.title.clone(),
        start,
    });

    let sh = engine.player.shared.clone();
    let mut params = engine.params();
    params.mode = FeelMode::Subwoofer;
    engine.set_params(params);
    sh.game_bed.set(0.3);

    let (tx, rx): (Sender<InputEvent>, Receiver<InputEvent>) = crossbeam_channel::unbounded();
    engine.device_cmd(DeviceCmd::SubscribeInput(Some(tx)));

    // Lead-in: the highway scrolls in for 3 s before the music starts.
    let lead = 3.0;
    let t0 = Instant::now();
    while t0.elapsed().as_secs_f64() < lead {
        if stop.load(Ordering::Acquire) {
            return Ok(());
        }
        let _ = events.send(GameEvent::State {
            time: start - (lead - t0.elapsed().as_secs_f64()),
            playing: true,
            score: Score::default(),
        });
        std::thread::sleep(Duration::from_millis(16));
    }
    engine.start_queue(vec![track.clone()], Some(0));
    // Wait for the flush so stale clock values aren't used.
    let w = Instant::now();
    while engine.player.state() != PlayState::Playing && w.elapsed() < Duration::from_secs(3) {
        std::thread::sleep(Duration::from_millis(5));
    }
    std::thread::sleep(Duration::from_millis(60));
    let _ = rx.try_iter().count();

    let mut judge = Judge::new(chart.notes.clone(), tuning.perfect_ms, tuning.good_ms);
    let offset_s = (tuning.audio_offset_ms + tuning.input_offset_ms) as f64 / 1000.0;
    let beat_s = if chart.tempo > 0.0 {
        60.0 / chart.tempo as f64
    } else {
        0.5
    };
    let mut down = [false; LANES];
    let mut last_state = Instant::now();
    let mut light_until: Option<Instant> = None;
    let mut sent_triggers: Option<(TriggerEffect, TriggerEffect)> = None;
    let last_note_end = chart
        .notes
        .iter()
        .map(|n| n.time + n.hold)
        .fold(0.0, f64::max);
    let flash = |c: (u8, u8, u8), ms: u64, until: &mut Option<Instant>| {
        if !tuning.flashes {
            return;
        }
        engine.device_cmd(DeviceCmd::LightOverride(Some(c)));
        *until = Some(Instant::now() + Duration::from_millis(ms));
    };

    loop {
        if stop.load(Ordering::Acquire) {
            break;
        }
        // Input, judged on the music timeline.
        while let Ok(ev) = rx.recv_timeout(Duration::from_millis(2)) {
            let lanes = lanes_down(&ev.state);
            let at = ev.at_ns;
            let t = sh
                .clock
                .time_at(at)
                .map(|t| t - offset_s)
                .unwrap_or_else(|| sh.position());
            for lane in 0..LANES {
                if lanes[lane] == down[lane] {
                    continue;
                }
                down[lane] = lanes[lane];
                let _ = events.send(GameEvent::Press {
                    lane: lane as u8,
                    down: lanes[lane],
                });
                if lanes[lane] {
                    if let Some(hit) = judge.press(lane as u8, t) {
                        let pan = lane_pan(lane as u8);
                        match hit.judgment {
                            Judgment::Perfect => {
                                sh.fire_fx(Fx {
                                    kind: FxKind::Click,
                                    amp: 1.0,
                                    pan,
                                });
                                flash((255, 255, 255), 70, &mut light_until);
                            }
                            Judgment::Good => {
                                sh.fire_fx(Fx {
                                    kind: FxKind::Soft,
                                    amp: 0.65,
                                    pan,
                                });
                                flash((60, 140, 255), 70, &mut light_until);
                            }
                            Judgment::Miss => {}
                        }
                        let _ = events.send(GameEvent::Judgment {
                            hit,
                            score: judge.score.clone(),
                        });
                    }
                } else {
                    judge.release(lane as u8, t);
                }
            }
            if rx.is_empty() {
                break;
            }
        }

        let now = sh.position() - offset_s;
        let (misses, _done) = judge.advance(now);
        if !misses.is_empty() {
            sh.duck_until_ns
                .store(now_ns() + (beat_s * 1e9) as u64, Ordering::Relaxed);
            flash((255, 30, 40), 140, &mut light_until);
            for hit in misses {
                let _ = events.send(GameEvent::Judgment {
                    hit,
                    score: judge.score.clone(),
                });
            }
        }
        // The bed fills out as the streak grows.
        sh.game_bed
            .set(0.3 + 0.7 * (judge.score.combo as f32 / 24.0).min(1.0));

        // Trigger resistance: light ahead of trigger notes, strong while held.
        let effect = |lane: u8| {
            if judge.holding(lane) {
                triggers::feedback(1, 7)
            } else if judge
                .next_on_lane(lane, now)
                .is_some_and(|t| t - now < 0.35)
            {
                triggers::feedback(2, 3)
            } else {
                triggers::off()
            }
        };
        let trig = (effect(L2), effect(R2));
        if sent_triggers != Some(trig) {
            engine.device_cmd(DeviceCmd::TriggerOverride(Some(trig)));
            sent_triggers = Some(trig);
        }
        if light_until.is_some_and(|u| Instant::now() > u) {
            engine.device_cmd(DeviceCmd::LightOverride(None));
            light_until = None;
        }

        if last_state.elapsed() >= Duration::from_millis(16) {
            last_state = Instant::now();
            let _ = events.send(GameEvent::State {
                time: now,
                playing: engine.player.state() == PlayState::Playing,
                score: judge.score.clone(),
            });
        }
        let over = (judge.finished() && now > last_note_end + 1.5)
            || now > end + 0.5
            || (sh.ended() && now > last_note_end);
        if over {
            break;
        }
    }

    let completed = judge.finished();
    if !completed {
        // Anything left counts as missed for the results.
        judge.advance(f64::MAX);
    }
    engine.player.pause();
    let score = judge.score.clone();
    let _ = events.send(GameEvent::Over {
        results: GameResults {
            grade: game::grade(score.accuracy).to_string(),
            score,
            difficulty,
            title: track.title.clone(),
            track_id: track.id.clone(),
            path: track.path.to_string_lossy().into_owned(),
            notes: chart.notes.len(),
            completed,
        },
    });
    Ok(())
}

/// Tap along to a click track. `feel` mutes the music so you tap to the
/// pulses in your hands; otherwise the actuators are muted and you tap to
/// what you hear. Reports the median timing error.
pub fn start_tap_calibration(
    engine: Arc<Engine>,
    feel: bool,
    events: Sender<GameEvent>,
) -> SessionControl {
    let stop = Arc::new(AtomicBool::new(false));
    let st = stop.clone();
    let handle = std::thread::Builder::new()
        .name("calibration".into())
        .spawn(move || {
            run_calibration(&engine, feel, &events, &st);
        })
        .expect("spawn calibration thread");
    SessionControl {
        stop,
        handle: Some(handle),
    }
}

const CALIB_TAPS: usize = 16;
const CALIB_WARMUP: usize = 3;

fn run_calibration(
    engine: &Arc<Engine>,
    feel: bool,
    events: &Sender<GameEvent>,
    stop: &AtomicBool,
) {
    let sh = engine.player.shared.clone();
    let _restore = Restore::new(engine);
    if feel {
        sh.volume.set(0.0);
    } else {
        sh.haptic_mute.store(true, Ordering::Relaxed);
    }
    let bpm = 100.0;
    let period = 60.0 / bpm;
    let (tx, rx) = crossbeam_channel::unbounded::<InputEvent>();
    engine.device_cmd(DeviceCmd::SubscribeInput(Some(tx)));
    engine.play_click_track(bpm);
    let mut down = [false; LANES];
    let mut errors: Vec<f64> = Vec::new();
    let mut taps = 0usize;
    let started = Instant::now();
    while !stop.load(Ordering::Acquire) && started.elapsed() < Duration::from_secs(90) {
        let Ok(ev) = rx.recv_timeout(Duration::from_millis(20)) else {
            continue;
        };
        let lanes = lanes_down(&ev.state);
        let pressed = (0..LANES).any(|i| lanes[i] && !down[i]);
        down = lanes;
        if !pressed {
            continue;
        }
        let Some(t) = sh.clock.time_at(ev.at_ns) else {
            continue;
        };
        let mut e = t - (t / period).round() * period;
        if e > period / 2.0 {
            e -= period;
        }
        taps += 1;
        if taps > CALIB_WARMUP {
            errors.push(e);
        }
        let _ = events.send(GameEvent::CalibTap {
            count: errors.len(),
            needed: CALIB_TAPS,
            error_ms: (e * 1000.0) as f32,
        });
        if errors.len() >= CALIB_TAPS {
            break;
        }
    }
    engine.player.stop();
    if errors.len() >= CALIB_TAPS / 2 {
        errors.sort_by(f64::total_cmp);
        let med = errors[errors.len() / 2];
        let q1 = errors[errors.len() / 4];
        let q3 = errors[errors.len() * 3 / 4];
        let _ = events.send(GameEvent::CalibDone {
            mode: if feel { "feel" } else { "audio" }.into(),
            offset_ms: (med * 1000.0) as f32,
            spread_ms: ((q3 - q1) * 1000.0) as f32,
            taps: errors.len(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lane_mapping_uses_analog_triggers() {
        let mut d = [0u8; 64];
        d[0] = 0x01;
        d[1 + 7] = 0x08 | 0x20; // cross
        d[1 + 4] = 200; // L2 analog
        let s = InputState::parse_usb(&d).unwrap();
        let l = lanes_down(&s);
        assert!(l[0] && l[2] && !l[5]);
    }
}
