//! Running a game against live controller input.
//!
//! Presses are timestamped when the HID report arrives and mapped onto the
//! track timeline through the music clock, then judged here in Rust; the UI
//! only draws. You feel the song itself the whole time, as in Song mode: its
//! kicks, snares and tune are the notes on the screen. A hit adds a click in
//! the hand that made it, and the song fills out as the streak grows. A miss
//! takes nothing away, because the song is what you keep time with.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender};
use dualsense::{InputState, triggers};
use serde::{Deserialize, Serialize};

use crate::clock::now_ns;
use crate::device::{DeviceCmd, InputEvent};
use crate::engine::Engine;
use crate::chart::{self, Difficulty, LANES, Note};
use crate::feel::{FeelMode, FxKind, Focus};
use crate::game::{self, Hit, Judge, Judgment, Score, Timing};
use crate::library::Track;
use crate::player::{Fx, PlayState};

#[derive(Clone, Copy, Debug)]
pub struct GameTuning {
    /// How late the presses usually are, as learned so far.
    pub offset_ms: f32,
    /// Flash the lightbar on hits and misses.
    pub flashes: bool,
    /// The controller button for each of the four lanes.
    pub buttons: [PadButton; LANES],
}

/// A controller button a lane of the game can be played with. Options,
/// Create and PS stay for pausing and the system.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PadButton {
    L2,
    R2,
    L1,
    R1,
    Square,
    Cross,
    Circle,
    Triangle,
    Up,
    Right,
    Down,
    Left,
    L3,
    R3,
}

/// L2 for the kick, the D-pad and Square for the tune, R2 for the snare.
pub const DEFAULT_BUTTONS: [PadButton; LANES] = [PadButton::L2, PadButton::Right, PadButton::Square, PadButton::R2];

impl PadButton {
    /// Whether it's down. The triggers count from a light pull on, long
    /// before they reach their end, and need to go back further than that,
    /// so that a resting finger doesn't press twice. A D-pad direction also
    /// counts with the thumb a little to either side.
    fn down(self, s: &InputState, was: bool) -> bool {
        let pulled = |v: u8| v >= if was { 14 } else { 30 };
        let b = &s.buttons;
        let hat = |dirs: [u8; 3]| dirs.contains(&b.hat);
        match self {
            PadButton::L2 => b.l2 || pulled(s.l2),
            PadButton::R2 => b.r2 || pulled(s.r2),
            PadButton::L1 => b.l1,
            PadButton::R1 => b.r1,
            PadButton::Square => b.square,
            PadButton::Cross => b.cross,
            PadButton::Circle => b.circle,
            PadButton::Triangle => b.triangle,
            PadButton::Up => hat([7, 0, 1]),
            PadButton::Right => hat([1, 2, 3]),
            PadButton::Down => hat([3, 4, 5]),
            PadButton::Left => hat([5, 6, 7]),
            PadButton::L3 => b.l3,
            PadButton::R3 => b.r3,
        }
    }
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
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum GameEvent {
    /// The song is being split into its parts first. How far it is comes as
    /// the engine's `SongProgress`.
    Preparing,
    Chart {
        notes: Vec<Note>,
        difficulty: Difficulty,
        tempo: f32,
        duration: f64,
        title: String,
        start: f64,
        beats: Vec<f64>,
        downbeats: Vec<f64>,
        /// How far off Perfect, Great and Good may be (ms).
        windows: [f64; 3],
    },
    State {
        /// What is heard at the moment `at_ms` of the Mac's clock.
        time: f64,
        at_ms: f64,
        playing: bool,
        score: Score,
    },
    Paused {
        paused: bool,
        /// The controller is gone.
        no_controller: bool,
    },
    /// Quit with the controller.
    Quit,
    /// How late the presses were, to start with next time.
    Learned {
        offset_ms: f32,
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
}

/// How long the notes come in before the music starts (s).
const LEAD: f64 = 3.0;
/// After a pause the song goes back this much.
const RUN_UP: f64 = 2.0;
/// How strong the song is felt without a streak.
const BED: f32 = 0.6;

pub struct SessionControl {
    stop: Arc<AtomicBool>,
    pause: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
    keys: Sender<(u8, bool)>,
}

impl SessionControl {
    /// A lane pressed or let go from the keyboard.
    pub fn key(&self, lane: u8, down: bool) {
        if (lane as usize) < LANES {
            let _ = self.keys.send((lane, down));
        }
    }

    pub fn pause(&self, paused: bool) {
        self.pause.store(paused, Ordering::Release);
    }

    pub fn stop(mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

/// Which lanes of the game the controller holds down, by their buttons.
fn lanes_down(s: &InputState, before: &[bool; LANES], buttons: &[PadButton; LANES]) -> [bool; LANES] {
    std::array::from_fn(|l| buttons[l].down(s, before[l]))
}

fn lane_pan(lane: u8) -> f32 {
    [-0.9, -0.6, 0.6, 0.9][lane as usize]
}

/// Restores what a session changed, even on early exit.
struct Restore {
    engine: Arc<Engine>,
    params: crate::feel::FeelParams,
}

impl Restore {
    fn new(engine: &Arc<Engine>) -> Restore {
        engine.take_over();
        Restore {
            engine: engine.clone(),
            params: engine.params(),
        }
    }
}

impl Drop for Restore {
    fn drop(&mut self) {
        let sh = &self.engine.player.shared;
        sh.game_bed.set(1.0);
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
    let pause = Arc::new(AtomicBool::new(false));
    let (st, pa) = (stop.clone(), pause.clone());
    let (keys, keys_rx) = crossbeam_channel::unbounded();
    #[cfg(debug_assertions)]
    let bot_keys = keys.clone();
    let handle = std::thread::Builder::new()
        .name("game".into())
        .spawn(move || {
            #[cfg(debug_assertions)]
            let keys = (keys_rx, bot_keys);
            #[cfg(not(debug_assertions))]
            let keys = keys_rx;
            if let Err(e) = run_game(&engine, &track, difficulty, tuning, &events, &st, &pa, keys) {
                let _ = events.send(GameEvent::Error {
                    message: e.to_string(),
                });
            }
        })
        .expect("spawn game thread");
    SessionControl {
        stop,
        pause,
        handle: Some(handle),
        keys,
    }
}

#[cfg(debug_assertions)]
type Keys = (Receiver<(u8, bool)>, Sender<(u8, bool)>);
#[cfg(not(debug_assertions))]
type Keys = Receiver<(u8, bool)>;

fn run_game(
    engine: &Arc<Engine>,
    track: &Track,
    difficulty: Difficulty,
    tuning: GameTuning,
    events: &Sender<GameEvent>,
    stop: &AtomicBool,
    pause: &AtomicBool,
    keys: Keys,
) -> anyhow::Result<()> {
    #[cfg(debug_assertions)]
    let (keys, bot_keys) = keys;
    if let Some(e) = &track.error {
        anyhow::bail!("{}: {e}", track.title);
    }
    let _restore = Restore::new(engine);
    let _ = events.send(GameEvent::Preparing);
    let Some((map, analysis)) = engine.parts_of(&track.path, stop)? else {
        return Ok(());
    };
    let chart = chart::generate(&map, &analysis, difficulty);
    let start = track.start;
    let end = track.end.unwrap_or(map.duration);
    // Inside this track (of a cue sheet), and with a moment to get ready.
    let notes: Vec<Note> = chart
        .notes
        .into_iter()
        .filter(|n| n.time >= start + 0.8 && n.time + n.hold <= end)
        .collect();
    if notes.len() < 5 {
        anyhow::bail!("There are too few clear notes in this song to play along. Try another one.");
    }
    let windows = game::windows(difficulty);
    let inside = |v: &[f64]| v.iter().copied().filter(|t| (start..end).contains(t)).collect();
    let _ = events.send(GameEvent::Chart {
        notes: notes.clone(),
        difficulty,
        tempo: chart.tempo,
        duration: end,
        title: track.title.clone(),
        start,
        beats: inside(&analysis.beats),
        downbeats: inside(&analysis.downbeats),
        windows: [windows.perfect, windows.great, windows.good].map(|w| w * 1000.0),
    });

    let sh = engine.player.shared.clone();
    let mut params = engine.params();
    params.mode = FeelMode::Song;
    params.song.focus = Focus::All;
    engine.set_params(params);
    sh.game_bed.set(BED);

    let (tx, rx): (Sender<InputEvent>, Receiver<InputEvent>) = crossbeam_channel::unbounded();
    #[cfg(debug_assertions)]
    let _bot = bot::start(engine, &notes, bot_keys);
    // Played on the keyboard, the game goes on without a controller; one
    // that was there and goes away pauses it.
    let had_controller = engine.device_status().connected;
    engine.device_cmd(DeviceCmd::SubscribeInput(Some(tx)));
    // A little click in the triggers, behind the point where they count.
    let trigger = |held: bool| if held { triggers::feedback(1, 3) } else { triggers::weapon(2, 3, 2) };
    engine.device_cmd(DeviceCmd::TriggerOverride(Some((trigger(false), trigger(false)))));

    let state = |time: f64, playing: bool, score: &Score| {
        let _ = events.send(GameEvent::State {
            time,
            at_ms: now_ns() as f64 * 1e-6,
            playing,
            score: score.clone(),
        });
    };

    let last_note_end = notes.iter().map(|n| n.time + n.hold).fold(0.0, f64::max);
    let total = notes.len();
    let mut judge = Judge::new(notes, windows);

    // The notes come in for 3 s before the music starts.
    engine.load_for_game(track, map.clone(), analysis.clone())?;
    let t0 = Instant::now();
    loop {
        let left = LEAD - t0.elapsed().as_secs_f64();
        if stop.load(Ordering::Acquire) {
            return Ok(());
        }
        if left <= 0.0 {
            break;
        }
        state(start - left, true, &judge.score);
        std::thread::sleep(Duration::from_millis(16));
    }
    engine.player.play();
    let w = Instant::now();
    while sh.position() < start + 0.005 && w.elapsed() < Duration::from_secs(3) {
        std::thread::sleep(Duration::from_millis(2));
    }

    let mut timing = Timing::new(tuning.offset_ms as f64 / 1000.0);
    let mut hits = 0;
    // Held on the controller, on the keyboard, and either (what counts).
    let mut pad = [false; LANES];
    let mut key = [false; LANES];
    let mut down = [false; LANES];
    let mut menu = [false; 3];
    let mut paused = false;
    let mut last_state = Instant::now();
    let mut last_look = Instant::now();
    let mut light_until: Option<Instant> = None;
    let mut sent_triggers = [false; 2];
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
        let want = pause.load(Ordering::Acquire);
        if want != paused {
            paused = want;
            if paused {
                engine.player.pause();
            } else {
                // A run-up into the next notes.
                engine.player.seek((sh.position() - RUN_UP).max(start));
                engine.player.play();
            }
            let no_controller = paused && !engine.device_status().connected;
            let _ = events.send(GameEvent::Paused { paused, no_controller });
        }
        // Input, judged on the music timeline. Keys first: they come without
        // a report time, so they're timed as they arrive.
        let mut changes: Vec<(usize, bool, f64)> = Vec::new();
        while let Ok((lane, is_down)) = keys.try_recv() {
            key[lane as usize] = is_down;
            let now = pad[lane as usize] || is_down;
            if now != down[lane as usize] {
                down[lane as usize] = now;
                changes.push((lane as usize, now, sh.position()));
            }
        }
        let mut next = rx.recv_timeout(Duration::from_millis(2)).ok();
        while let Some(ev) = next.take() {
            let b = &ev.state.buttons;
            let now_menu = [b.options, b.cross, b.circle];
            let new = |i: usize| now_menu[i] && !menu[i];
            if new(0) {
                pause.store(!paused, Ordering::Release);
            } else if paused && new(1) {
                pause.store(false, Ordering::Release);
            } else if paused && new(2) {
                stop.store(true, Ordering::Release);
                let _ = events.send(GameEvent::Quit);
            }
            menu = now_menu;
            pad = lanes_down(&ev.state, &pad, &tuning.buttons);
            let heard = sh.clock.time_at(ev.at_ns).unwrap_or_else(|| sh.position());
            for lane in 0..LANES {
                let now = pad[lane] || key[lane];
                if now != down[lane] {
                    down[lane] = now;
                    changes.push((lane, now, heard));
                }
            }
            next = rx.try_recv().ok();
        }
        {
            for (lane, is_down, heard) in changes {
                let _ = events.send(GameEvent::Press {
                    lane: lane as u8,
                    down: is_down,
                });
                if paused {
                    continue;
                }
                let t = heard - timing.offset();
                if !is_down {
                    judge.release(lane as u8, t);
                    continue;
                }
                let near = judge.nearest(lane as u8, t);
                let hit = judge.press(lane as u8, t);
                if let Some(e) = near {
                    timing.learn(e);
                }
                let Some(hit) = hit else { continue };
                hits += 1;
                let (kind, amp, light) = match hit.judgment {
                    Judgment::Perfect => (FxKind::Click, 1.0, (255, 255, 255)),
                    Judgment::Great => (FxKind::Click, 0.75, (255, 140, 180)),
                    _ => (FxKind::Soft, 0.65, (60, 140, 255)),
                };
                sh.fire_fx(Fx {
                    kind,
                    amp,
                    pan: lane_pan(lane as u8),
                });
                flash(light, 70, &mut light_until);
                let _ = events.send(GameEvent::Judgment {
                    hit,
                    score: judge.score.clone(),
                });
            }
        }

        let heard = sh.position();
        if !paused {
            let (misses, _done) = judge.advance(heard - timing.offset());
            if !misses.is_empty() {
                flash((255, 30, 40), 140, &mut light_until);
            }
            for hit in misses {
                let _ = events.send(GameEvent::Judgment {
                    hit,
                    score: judge.score.clone(),
                });
            }
        }
        // The song fills out as the streak grows.
        sh.game_bed
            .set(BED + (1.0 - BED) * (judge.score.combo as f32 / 24.0).min(1.0));

        // The trigger that plays a lane tightens while that lane holds a note.
        let on = |b: PadButton| tuning.buttons.iter().position(|&x| x == b).is_some_and(|l| judge.holding(l as u8));
        let holding = [on(PadButton::L2), on(PadButton::R2)];
        if sent_triggers != holding {
            let t = (trigger(holding[0]), trigger(holding[1]));
            engine.device_cmd(DeviceCmd::TriggerOverride(Some(t)));
            sent_triggers = holding;
        }
        if light_until.is_some_and(|u| Instant::now() > u) {
            engine.device_cmd(DeviceCmd::LightOverride(None));
            light_until = None;
        }
        // Without a controller nobody can play on.
        if !paused && last_look.elapsed() >= Duration::from_millis(300) {
            last_look = Instant::now();
            if had_controller && !engine.device_status().connected && !crate::alone() {
                pause.store(true, Ordering::Release);
            }
        }

        // The window counts on by itself; this keeps it right.
        if last_state.elapsed() >= Duration::from_millis(33) {
            last_state = Instant::now();
            state(heard, !paused && engine.player.state() == PlayState::Playing, &judge.score);
        }
        let over = (judge.finished() && heard > last_note_end + 1.5)
            || heard > end + 0.5
            || (sh.ended() && heard > last_note_end);
        if over && !paused {
            break;
        }
    }

    engine.player.pause();
    if hits >= 12 {
        let _ = events.send(GameEvent::Learned {
            offset_ms: (timing.offset() * 1000.0) as f32,
        });
    }
    if stop.load(Ordering::Acquire) {
        return Ok(());
    }
    // Anything left counts as missed.
    judge.advance(f64::MAX);
    let score = judge.score.clone();
    let _ = events.send(GameEvent::Over {
        results: GameResults {
            grade: game::grade(score.accuracy).to_string(),
            score,
            difficulty,
            title: track.title.clone(),
            track_id: track.id.clone(),
            path: track.path.to_string_lossy().into_owned(),
            notes: total,
        },
    });
    Ok(())
}

/// Plays the game without a controller, to try it out in development builds:
/// `PALMSONG_BOT=late,spread` presses that many ms late, up to `spread` ms
/// off, and leaves out some notes. It presses like the keyboard does.
#[cfg(debug_assertions)]
mod bot {
    use super::*;

    pub struct Bot(Arc<AtomicBool>);

    impl Drop for Bot {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Release);
        }
    }

    pub fn start(engine: &Arc<Engine>, notes: &[Note], tx: Sender<(u8, bool)>) -> Option<Bot> {
        let how = std::env::var("PALMSONG_BOT").ok()?;
        let (late, spread) = how.split_once(',')?;
        let (late, spread): (f64, f64) = (late.parse().ok()?, spread.parse().ok()?);
        // When each button goes down and up again.
        let mut todo = Vec::new();
        for (i, n) in notes.iter().enumerate() {
            let chance = (i as u32).wrapping_mul(2_654_435_761) >> 16;
            if chance.is_multiple_of(23) {
                continue;
            }
            let off = (chance % 1000) as f64 / 500.0 - 1.0;
            let at = n.time + (late + spread * off) / 1000.0;
            todo.push((at, n.lane, true));
            todo.push((at + n.hold.max(0.07), n.lane, false));
        }
        todo.sort_by(|a, b| a.0.total_cmp(&b.0));
        let stop = Arc::new(AtomicBool::new(false));
        let (st, sh) = (stop.clone(), engine.player.shared.clone());
        std::thread::spawn(move || {
            let mut left = todo.into_iter().peekable();
            while !st.load(Ordering::Acquire) && left.peek().is_some() {
                std::thread::sleep(Duration::from_millis(1));
                while let Some((_, lane, down)) = left.next_if(|t| sh.position() >= t.0) {
                    let _ = tx.send((lane, down));
                }
            }
        });
        Some(Bot(stop))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(hat: u8, buttons: u8, l2: u8, r2: u8) -> InputState {
        let mut d = [0u8; 64];
        d[0] = 0x01;
        d[1 + 7] = hat | buttons;
        (d[1 + 4], d[1 + 5]) = (l2, r2);
        InputState::parse_usb(&d).unwrap()
    }

    #[test]
    fn the_four_buttons() {
        let up = [false; LANES];
        assert_eq!(lanes_down(&report(8, 0, 0, 0), &up, &DEFAULT_BUTTONS), up);
        assert_eq!(lanes_down(&report(2, 0, 0, 0), &up, &DEFAULT_BUTTONS), [false, true, false, false]);
        // A thumb that slips a little still presses right; up and left don't.
        assert!(lanes_down(&report(1, 0, 0, 0), &up, &DEFAULT_BUTTONS)[1] && lanes_down(&report(3, 0, 0, 0), &up, &DEFAULT_BUTTONS)[1]);
        assert_eq!(lanes_down(&report(0, 0, 0, 0), &up, &DEFAULT_BUTTONS), up);
        assert_eq!(lanes_down(&report(6, 0, 0, 0), &up, &DEFAULT_BUTTONS), up);
        // Square is on, cross isn't part of it (unless a lane is put on it).
        assert_eq!(lanes_down(&report(8, 0x10, 0, 0), &up, &DEFAULT_BUTTONS), [false, false, true, false]);
        assert_eq!(lanes_down(&report(8, 0x20, 0, 0), &up, &DEFAULT_BUTTONS), up);
    }

    #[test]
    fn lanes_follow_their_buttons() {
        let up = [false; LANES];
        let mine = [PadButton::L1, PadButton::Left, PadButton::Cross, PadButton::R1];
        // Cross (0x20) on lane 2, the D-pad left (6) on lane 1.
        assert_eq!(lanes_down(&report(8, 0x20, 0, 0), &up, &mine), [false, false, true, false]);
        assert_eq!(lanes_down(&report(6, 0, 0, 0), &up, &mine), [false, true, false, false]);
        // L2 isn't played any more.
        assert_eq!(lanes_down(&report(8, 0, 255, 0), &up, &mine), up);
    }

    #[test]
    fn a_light_pull_counts_once() {
        let mut d = [false; LANES];
        let mut presses = 0;
        // A pull that trembles around the point where it counts.
        for v in [0, 10, 28, 31, 27, 33, 26, 60, 200, 90, 31, 20, 16, 20, 5, 0] {
            let now = lanes_down(&report(8, 0, v, 0), &d, &DEFAULT_BUTTONS);
            presses += (now[0] && !d[0]) as usize;
            d = now;
        }
        assert_eq!(presses, 1);
        assert!(!d[0]);
    }
}
