//! What PalmSong has open while it runs, and what the buttons do to it.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64};
use std::time::Duration;

use engine::device::{DeviceCmd, DeviceStatus};
use engine::feel::FeelMode;
use engine::listen::ListenState;
use engine::{Engine, PlayerStatus};
use parking_lot::Mutex;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::library::Library;
use crate::looks::Looks;
use crate::nowplaying::{NowPlaying, OtherSong};
use crate::playlists::Playlists;
use crate::remote::Press;
use crate::resume::Resume;
use crate::settings::{Settings, SettingsStore};

pub struct AppState {
    pub engine: Arc<Engine>,
    pub library: Arc<Mutex<Library>>,
    pub playlists: Mutex<Playlists>,
    /// How the controller looks.
    pub looks: Mutex<Looks>,
    pub settings: Mutex<Settings>,
    pub store: SettingsStore,
    /// Which songs the windows were last told are queued, as a hash.
    pub queue_sent: AtomicU64,
    pub now: NowPlaying,
    pub resume: Resume,
    pub unfinished: Mutex<crate::unfinished::Unfinished>,
    /// Which windows are in front: 1 the main one, 2 the panel.
    pub front: AtomicU8,
    /// Windows whose page can't be seen: behind others, or minimised.
    pub covered: AtomicU8,
    /// The welcome is open and gets the controller's buttons.
    pub touring: AtomicBool,
    /// The page waits for a button to be chosen: nothing else is done with it.
    pub pads: AtomicBool,
    /// Goes up when adding songs is cancelled.
    pub scans_stopped: AtomicU64,
}

/// What media keys and the controller ask for. It's done on a thread of its
/// own: opening a song can take long.
pub enum Do {
    Act(&'static str),
    Seek(f64),
    /// This many seconds on, or back. The Mac's media keys don't ask for it.
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    SeekBy(f64),
    Press(Press),
    /// This much more intensity.
    Intensity(f32),
}

/// Something changed with the controller, to show for a moment.
#[derive(Serialize, Clone)]
pub struct Hud {
    pub text: String,
    /// 0..1, if it's a level.
    pub value: Option<f32>,
}

impl AppState {
    /// Goes on with the songs that were still to be prepared when PalmSong closed.
    pub fn prepare_unfinished(&self) {
        let playable = self.library.lock().tracks.iter().filter(|t| t.error.is_none()).map(|t| t.path.clone()).collect();
        let songs = self.unfinished.lock().take(&playable);
        if !songs.is_empty() && self.engine.separation().installed(&self.engine.models_dir) {
            log::info!("{} songs were still to be prepared", songs.len());
            self.engine.prepare_all(songs);
        }
    }

    /// Change the settings, use and save them, and tell the windows.
    pub fn change(&self, app: &AppHandle, f: impl FnOnce(&mut Settings)) {
        let (old, new) = {
            let mut s = self.settings.lock();
            let old = s.clone();
            f(&mut s);
            s.remember_sync();
            s.remember_feel();
            if *s != old {
                self.store.save(&s);
            }
            (old, s.clone())
        };
        self.apply_settings(&new, Some(&old));
        let _ = app.emit("settings", new);
    }

    /// The song that's heard from another app, if it says what it is.
    pub fn other(&self) -> Option<OtherSong> {
        let heard = self.engine.status().listening?.state == ListenState::Hearing;
        self.now.song(heard)
    }

    /// PalmSong is about to play something itself: pause the other app.
    pub fn hush(&self) {
        if self.other().is_some_and(|s| s.playing) {
            self.now.tell("pause");
        }
    }

    /// The play, pause, next and previous buttons, wherever they are, for what's shown: the song
    /// from the library, or the other app's. Not during a game or a calibration.
    pub fn act(&self, what: &str) {
        let e = &self.engine;
        if e.busy() {
            return;
        }
        let other = self.other();
        match what {
            "toggle" => match other {
                Some(s) => self.now.tell(if s.playing { "pause" } else { "play" }),
                // Without a song that's known, stop listening.
                None => e.toggle(),
            },
            // The song from the library, also while listening.
            "play" => {
                self.hush();
                e.play();
            }
            "pause" => e.pause(),
            "next" | "prev" if other.is_some() => self.now.tell(what),
            "next" | "prev" if e.listening() => {}
            "next" => e.next(),
            "prev" => e.prev(),
            "stop" => {
                e.stop_listening();
                e.player.stop();
            }
            _ => {}
        }
    }

    pub fn seek(&self, secs: f64) {
        match self.other() {
            Some(_) => self.now.tell(&format!("seek {secs}")),
            None => self.engine.seek(secs),
        }
    }

    /// A button on the controller, while PalmSong is in front.
    pub fn press(&self, app: &AppHandle, p: Press) {
        let hud = |text: &str, value| {
            let _ = app.emit("hud", Hud { text: text.into(), value });
        };
        match p {
            Press::Square => self.act("toggle"),
            Press::L1 => self.act("prev"),
            Press::R1 => self.act("next"),
            Press::Up | Press::Down => {
                let step = if p == Press::Up { 0.1 } else { -0.1 };
                let mut now = 0.0;
                self.change(app, |s| {
                    // In whole steps of 10 %.
                    let m = (s.params.master * 10.0).round() / 10.0 + step;
                    s.params.master = (m * 10.0).round().clamp(0.0, 10.0) / 10.0;
                    now = s.params.master;
                });
                hud("Intensity", Some(now));
            }
            Press::Left | Press::Right => {
                let listening = self.engine.listening();
                let mut name = "";
                self.change(app, |s| {
                    let (m, n) = next_mode(s.params.mode, p == Press::Right, listening);
                    s.params.mode = m;
                    name = n;
                });
                hud(name, None);
            }
            _ => {}
        }
    }

    /// Two fingers on the touchpad, sliding.
    pub fn add_intensity(&self, app: &AppHandle, by: f32) {
        let mut now = 0.0;
        self.change(app, |s| {
            s.params.master = ((s.params.master + by) * 100.0).round().clamp(0.0, 100.0) / 100.0;
            now = s.params.master;
        });
        let _ = app.emit("hud", Hud { text: "Intensity".into(), value: Some(now) });
    }

    /// Use these settings; with `old`, only what's different.
    pub fn apply_settings(&self, s: &Settings, old: Option<&Settings>) {
        let e = &self.engine;
        macro_rules! changed {
            ($f:ident) => {
                old.is_none_or(|o| o.$f != s.$f)
            };
        }
        if changed!(params) {
            e.set_params(s.params);
        }
        if changed!(volume) {
            e.set_volume(s.volume);
        }
        if changed!(offset_ms) {
            e.set_offset_ms(s.offset_ms);
        }
        if changed!(shuffle) {
            e.set_shuffle(s.shuffle);
        }
        if changed!(shrink_covers) {
            engine::covers::set_shrink(s.shrink_covers);
        }
        if changed!(level_volume) {
            e.set_levelling(s.level_volume);
        }
        if changed!(repeat) {
            e.set_repeat(s.repeat);
        }
        if changed!(haptics_path) {
            e.device_cmd(DeviceCmd::SetPath(s.haptics_path));
        }
        if changed!(lowpass) {
            e.device_cmd(DeviceCmd::SetLowPass(s.lowpass));
        }
        if changed!(lights) {
            e.device_cmd(DeviceCmd::SetLights(s.lights));
        }
        if changed!(triggers) {
            e.device_cmd(DeviceCmd::SetTriggers(s.triggers));
        }
        // HT-Demucs's weights may not be shared, so release builds always use
        // Spleeter; the choice is only for testing in debug builds.
        if changed!(separation) && cfg!(debug_assertions) {
            e.set_separation(s.separation);
        }
        if changed!(translate_to) {
            e.set_translate_to(s.translate_to.clone());
        }
        if changed!(lyrics_on) {
            e.set_lyrics_on(s.lyrics_on);
        }
        if changed!(write_lyrics) || changed!(lyrics_model) {
            e.set_lyrics_model(s.write_lyrics.then_some(s.lyrics_model));
        }
    }
}

/// The mode before or after this one, and its name.
pub fn next_mode(m: FeelMode, forward: bool, listening: bool) -> (FeelMode, &'static str) {
    const MODES: [(FeelMode, &str); 4] = [
        (FeelMode::Song, "Song"),
        (FeelMode::Subwoofer, "Subwoofer"),
        (FeelMode::Beat, "Beat"),
        (FeelMode::Hybrid, "Hybrid"),
    ];
    // Song mode needs a file; other apps' sound feels like Hybrid instead.
    let (modes, m) = match (listening, m) {
        (true, FeelMode::Song) => (&MODES[1..], FeelMode::Hybrid),
        (true, m) => (&MODES[1..], m),
        (false, m) => (&MODES[..], m),
    };
    let i = modes.iter().position(|x| x.0 == m).unwrap_or(0);
    let n = modes.len();
    modes[(i + if forward { 1 } else { n - 1 }) % n]
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct StatusPayload {
    pub player: PlayerStatus,
    /// What another app plays, while listening.
    pub other: Option<OtherSong>,
    pub device: DeviceStatus,
}

pub fn status_payload(st: &AppState) -> StatusPayload {
    StatusPayload { player: st.engine.status(), other: st.other(), device: st.engine.device_status() }
}

pub type CmdResult<T> = Result<T, String>;

/// What has to be done before PalmSong closes.
pub fn leave(app: &AppHandle) {
    let st = app.state::<AppState>();
    st.store.flush();
    st.engine.flush();
    st.resume.save(&st.engine);
    st.unfinished.lock().close();
    st.now.stop();
    crate::keep::retry();
    // A rumble level stays until the next one comes.
    let (tx, rx) = crossbeam_channel::bounded(1);
    st.engine.device_cmd(DeviceCmd::Quiet(tx));
    let _ = rx.recv_timeout(Duration::from_millis(400));
}
