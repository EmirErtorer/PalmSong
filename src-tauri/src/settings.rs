//! User settings, persisted as JSON in the app config directory.

use std::path::{Path, PathBuf};

use engine::device::HapticsPath;
use engine::feel::FeelParams;
use engine::listen::ListenSettings;
use engine::lights::{LightSettings, TriggerSettings};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct GameSettings {
    /// Added to the audio clock when judging (ms). Set by calibration.
    pub audio_offset_ms: f32,
    /// Subtracted from input timestamps (ms). Set by calibration.
    pub input_offset_ms: f32,
    pub perfect_ms: f32,
    pub good_ms: f32,
    pub scroll_speed: f32,
    pub calibrated: bool,
}

impl Default for GameSettings {
    fn default() -> Self {
        GameSettings {
            audio_offset_ms: 0.0,
            input_offset_ms: 0.0,
            perfect_ms: 35.0,
            good_ms: 80.0,
            scroll_speed: 1.0,
            calibrated: false,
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
