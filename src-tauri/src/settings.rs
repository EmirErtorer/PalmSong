//! User settings, persisted as JSON in the app config directory.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use engine::device::HapticsPath;
use engine::feel::FeelParams;
use engine::listen::ListenSettings;
use engine::lights::{LightSettings, TriggerSettings};
use engine::queue::Repeat;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct GameSettings {
    /// How late presses usually are with this sound output (ms). The game
    /// learns it while playing.
    pub timing_ms: f32,
    pub scroll_speed: f32,
    /// The controller button of each lane, left to right.
    pub buttons: [engine::session::PadButton; 4],
    /// The key of each lane (KeyboardEvent.code), for playing on the keyboard.
    pub keys: [String; 4],
}

impl Default for GameSettings {
    fn default() -> Self {
        GameSettings {
            timing_ms: 0.0,
            scroll_speed: 1.0,
            buttons: engine::session::DEFAULT_BUTTONS,
            keys: ["KeyD", "KeyF", "KeyJ", "KeyK"].map(String::from),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub params: FeelParams,
    pub lights: LightSettings,
    pub triggers: TriggerSettings,
    pub haptics_path: HapticsPath,
    pub lowpass: bool,
    /// Positive = haptics later than the music.
    pub offset_ms: f32,
    pub volume: f32,
    pub hide_dock: bool,
    pub tray_pulse: bool,
    pub game: GameSettings,
    pub theme: Theme,
    /// What to listen to when playing along with other apps.
    pub listen: ListenSettings,
    pub shuffle: bool,
    pub repeat: Repeat,
    /// The controller's buttons control PalmSong while it's in front.
    pub controller_remote: bool,
    /// The welcome has been seen.
    pub welcomed: bool,
    /// Sync per sound output, by its Core Audio id. The current one's is also
    /// in `offset_ms` and `game`.
    pub outputs: BTreeMap<String, OutputSync>,
    /// The id of the current sound output.
    pub output: String,
    /// The model that splits songs for Song mode.
    pub separation: engine::song::models::Model,
    /// Write lyrics for songs without any (needs a model download).
    pub write_lyrics: bool,
    pub lyrics_model: engine::song::whisper::LyricsModel,
    /// Translate lyrics into this language (a code like "es"); None: off.
    pub translate_to: Option<String>,
    /// Turn loud songs down to match quieter ones.
    pub level_volume: bool,
    /// Folders added to the library; new files in them are picked up.
    pub folders: Vec<String>,
    /// Keep cover art at 600 px to save space (off: kept as it came).
    pub shrink_covers: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct OutputSync {
    pub name: String,
    pub offset_ms: f32,
    pub timing_ms: f32,
}

impl Settings {
    /// Keep the current sync for this output.
    pub fn remember_sync(&mut self) {
        if let Some(o) = self.outputs.get_mut(&self.output) {
            o.offset_ms = self.offset_ms;
            o.timing_ms = self.game.timing_ms;
        }
    }

    /// The sound comes out somewhere else now: use that output's sync. A new
    /// one starts without any, except the very first.
    pub fn use_output(&mut self, id: &str, name: &str) {
        self.remember_sync();
        let first = self.output.is_empty();
        self.output = id.to_owned();
        let o = self.outputs.entry(id.to_owned()).or_default();
        o.name = name.to_owned();
        if first {
            return self.remember_sync();
        }
        self.offset_ms = o.offset_ms;
        self.game.timing_ms = o.timing_ms;
    }

    /// A window sent these. Its copy can be older than a change of the output.
    pub fn keeping_output(mut self, now: &Settings) -> Settings {
        if self.output != now.output {
            self.offset_ms = now.offset_ms;
            self.game.timing_ms = now.game.timing_ms;
        }
        self.output = now.output.clone();
        self.outputs = now.outputs.clone();
        self
    }
}

/// Appearance: follow macOS, or always light or dark.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            // New installs start in Song mode: the app is built around it.
            params: FeelParams {
                mode: engine::feel::FeelMode::Song,
                ..FeelParams::default()
            },
            lights: LightSettings::default(),
            triggers: TriggerSettings::default(),
            haptics_path: HapticsPath::Audio,
            lowpass: false,
            offset_ms: 0.0,
            volume: 1.0,
            hide_dock: false,
            tray_pulse: true,
            game: GameSettings::default(),
            theme: Theme::System,
            listen: ListenSettings::default(),
            shuffle: false,
            repeat: Repeat::Off,
            controller_remote: true,
            welcomed: false,
            outputs: BTreeMap::new(),
            output: String::new(),
            separation: Default::default(),
            write_lyrics: false,
            lyrics_model: Default::default(),
            translate_to: None,
            level_volume: true,
            folders: Vec::new(),
            shrink_covers: false,
        }
    }
}

pub struct SettingsStore {
    path: PathBuf,
}

impl SettingsStore {
    pub fn new(dir: &Path) -> SettingsStore {
        SettingsStore {
            path: dir.join("settings.json"),
        }
    }

    pub fn load(&self) -> Settings {
        std::fs::read(&self.path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, s: &Settings) {
        if let Some(dir) = self.path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        match serde_json::to_vec_pretty(s) {
            Ok(b) => {
                let tmp = self.path.with_extension("json.tmp");
                if std::fs::write(&tmp, b).is_ok() {
                    let _ = std::fs::rename(tmp, &self.path);
                }
            }
            Err(e) => log::warn!("settings not saved: {e}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_output_has_its_own_sync() {
        let mut s = Settings { offset_ms: 12.0, ..Default::default() };
        s.game.timing_ms = 40.0;
        // What was set before this existed belongs to the first one.
        s.use_output("speakers", "Speakers");
        assert_eq!((s.offset_ms, s.game.timing_ms), (12.0, 40.0));
        s.use_output("airpods", "AirPods");
        assert_eq!((s.offset_ms, s.game.timing_ms), (0.0, 0.0));
        s.offset_ms = -30.0;
        s.remember_sync();
        s.use_output("speakers", "Speakers");
        assert_eq!((s.offset_ms, s.game.timing_ms), (12.0, 40.0));
        assert_eq!(s.outputs["airpods"].offset_ms, -30.0);
        let json = serde_json::to_string(&s).unwrap();
        assert_eq!(serde_json::from_str::<Settings>(&json).unwrap(), s);
    }

    #[test]
    fn a_window_with_old_settings_cant_undo_the_switch() {
        let mut s = Settings { offset_ms: 12.0, ..Default::default() };
        s.use_output("speakers", "Speakers");
        let mut old = s.clone();
        old.volume = 0.5;
        s.use_output("airpods", "AirPods");
        let n = old.keeping_output(&s);
        assert_eq!((n.offset_ms, n.volume, n.output.as_str()), (0.0, 0.5, "airpods"));
    }

    /// The tap tests of older versions were often wrong by 0.2 s.
    #[test]
    fn old_tap_tests_are_forgotten() {
        let s: Settings = serde_json::from_str(
            r#"{"game":{"audioOffsetMs":-256.0,"inputOffsetMs":70.0,"perfectMs":35.0,"goodMs":80.0,"scrollSpeed":1.2,"calibrated":true}}"#,
        )
        .unwrap();
        assert_eq!((s.game.timing_ms, s.game.scroll_speed), (0.0, 1.2));
    }

    /// Settings saved by an older version stay as they were.
    #[test]
    fn flashes_that_were_on_stay_on() {
        let s: Settings = serde_json::from_str(
            r#"{"lights":{"mode":"energy","flash_on_beats":true,"color":[1,2,3],"brightness":0.9,"led_meter":true}}"#,
        )
        .unwrap();
        assert!(s.lights.flash_on_beats && s.controller_remote && !s.welcomed);
        assert!(!Settings::default().lights.flash_on_beats);
    }
}
