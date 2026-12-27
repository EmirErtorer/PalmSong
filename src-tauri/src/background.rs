//! The threads that keep the windows, the menu bar and the settings up to date.

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender};
use engine::PlayerStatus;
use tauri::{AppHandle, Emitter, Manager};

use crate::commands::library::{check_files, refresh_tags, rescan_folders};
use crate::commands::playback::emit_queue;
use crate::feed::Feed;
use crate::state::{AppState, Do, status_payload};
use crate::touchpad::{Gesture, Touchpad};
use crate::{covers, facts, media, remote, tray};

/// How often the buttons and the engine's events are looked at: while PalmSong is in use, and
/// while it only plays.
const BUSY: Duration = Duration::from_millis(8);
const QUIET: Duration = Duration::from_millis(40);
/// Between two looks at the status.
const STATUS: Duration = Duration::from_millis(240);

/// Keeps the windows up to date (see `feed`), and follows the controller's buttons.
pub fn spawn_emitter(app: AppHandle, todo: Sender<Do>) {
    std::thread::Builder::new()
        .name("ui-emitter".into())
        .spawn(move || {
            let st = app.state::<AppState>();
            let events = st.engine.events();
            let mut feed = Feed::new();
            let mut status_at = Instant::now();
            let mut pulse = tray::Pulse::default();
            let mut remote = remote::Remote::default();
            let mut touchpad = Touchpad::default();
            let mut keys = media::MediaKeys::new(todo.clone(), &app);
            loop {
                let in_use = feed.seen() || st.front.load(Ordering::Relaxed) != 0;
                std::thread::sleep(if in_use { BUSY } else { QUIET });
                feed.look(&app, &st);
                let m = st.engine.meters();
                feed.meters(&app, &m);
                let pad = remote::Pad { buttons: m.buttons, stick: [m.sticks[0], m.sticks[1]], triggers: m.triggers };
                let front = st.front.load(Ordering::Relaxed);
                let (buttons_on, touchpad_on) = {
                    let s = st.settings.lock();
                    (s.controller_remote, s.controller_remote && s.touchpad)
                };
                let free = !st.engine.busy() && !st.pads.load(Ordering::Relaxed);
                let touring = st.touring.load(Ordering::Relaxed);
                let touch_on = touchpad_on && free && !touring && front != 0;
                for g in touchpad.step(m.touch, m.buttons, touch_on, Instant::now()) {
                    let _ = match g {
                        Gesture::Song(way) => todo.send(Do::Act(if way < 0 { "prev" } else { "next" })),
                        Gesture::Level(by) => todo.send(Do::Intensity(by)),
                        Gesture::DoubleClick => todo.send(Do::Act("toggle")),
                        // One finger is for the page (`lib/touch.ts`).
                        _ if front & 1 != 0 => {
                            let _ = app.emit_to("main", "touch", g);
                            continue;
                        }
                        _ => continue,
                    };
                }
                if let Some(p) = remote.step(pad, Instant::now())
                    && front != 0
                {
                    let on = free && buttons_on;
                    if touring || (on && front & 1 != 0 && !p.is_remote(pad.create())) {
                        let _ = app.emit("pad", p.name());
                    } else if on {
                        let _ = todo.send(Do::Press(p));
                    }
                }
                if status_at.elapsed() >= STATUS {
                    status_at = Instant::now();
                    // A song from the library also ends the listening.
                    if st.now.on() && !st.engine.listening() {
                        st.now.stop();
                    }
                    let now = status_payload(&st);
                    follow_song(&app, &st, &now.player);
                    keys.update(&now.player, now.player.listening.is_none() && !st.engine.busy());
                    feed.status(&app, &now);
                }
                while let Ok(ev) = events.try_recv() {
                    let queue_changed = matches!(ev, engine::EngineEvent::TrackChanged { .. });
                    if matches!(
                        ev,
                        engine::EngineEvent::AnalysisReady { .. }
                            | engine::EngineEvent::SongReady { .. }
                            | engine::EngineEvent::LyricsReady { .. }
                    ) {
                        facts::refresh();
                    }
                    if let engine::EngineEvent::Prepare { status } = &ev {
                        st.unfinished.lock().follow(status);
                    }
                    let _ = app.emit("engine-event", ev);
                    if queue_changed {
                        emit_queue(&app, &st);
                        let now = status_payload(&st);
                        follow_song(&app, &st, &now.player);
                        let _ = app.emit("status", now);
                    }
                }
                let enabled =
                    st.settings.lock().tray_pulse && st.engine.player.state() == engine::player::PlayState::Playing;
                pulse.update(&app, enabled, m.kick.max(m.sub * 0.8));
            }
        })
        .expect("spawn emitter");
}

/// Each song feels the way it's kept for it. Sound from other apps feels the
/// way all songs do, and a game has its own.
pub fn follow_song(app: &AppHandle, st: &AppState, p: &PlayerStatus) {
    if st.engine.busy() {
        return;
    }
    let song = p.track.as_ref().filter(|_| p.listening.is_none());
    let mut s = st.settings.lock().clone();
    let was = s.feel_of.clone();
    s.use_feel(song);
    if s.feel_of != was {
        st.change(app, |s| s.use_feel(song));
    }
}

/// Does what media keys and the controller ask for.
pub fn spawn_doer(app: AppHandle, todo: Receiver<Do>) {
    std::thread::Builder::new()
        .name("buttons".into())
        .spawn(move || {
            let st = app.state::<AppState>();
            for d in todo {
                match d {
                    Do::Act(what) => st.act(what),
                    Do::Seek(secs) if !st.engine.busy() => st.seek(secs),
                    Do::SeekBy(by) if !st.engine.busy() => st.seek((st.engine.player.position() + by).max(0.0)),
                    Do::Seek(_) | Do::SeekBy(_) => {}
                    Do::Press(p) => st.press(&app, p),
                    Do::Intensity(by) => st.add_intensity(&app, by),
                }
                let _ = app.emit("status", status_payload(&st));
            }
        })
        .expect("spawn buttons");
}

/// Once a second: is the sound coming out somewhere else now? And now and
/// then, remember where the song is.
pub fn spawn_caretaker(app: AppHandle) {
    std::thread::Builder::new()
        .name("caretaker".into())
        .spawn(move || {
            let st = app.state::<AppState>();
            let mut trouble = false;
            loop {
                for n in 0..15 {
                    std::thread::sleep(Duration::from_secs(1));
                    follow_output(&app, &st);
                    if n % 5 == 0 && (trouble || crate::keep::waiting()) {
                        let why = crate::keep::retry();
                        trouble = why.is_some();
                        let _ = app.emit("save-trouble", why);
                    }
                }
                st.resume.save(&st.engine);
            }
        })
        .expect("spawn caretaker");
}

pub fn follow_output(app: &AppHandle, st: &AppState) {
    let Some((id, name)) = engine::tap::Output::current().and_then(|o| o.who()) else {
        return;
    };
    // The music never goes to the controller.
    if st.settings.lock().output != id && !engine::player::is_controller_name(&name) {
        log::info!("sound output: {name}");
        st.change(app, |s| s.use_output(&id, &name));
    }
}

/// The library catches up: older tags, then new files in its folders, again
/// every ten minutes.
pub fn spawn_library_watch(app: AppHandle) {
    std::thread::Builder::new()
        .name("library-watch".into())
        .spawn(move || {
            check_files(&app);
            covers::tidy_now(&app);
            refresh_tags(&app);
            loop {
                rescan_folders(&app);
                std::thread::sleep(Duration::from_secs(600));
            }
        })
        .expect("spawn library watch");
}
