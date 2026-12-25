//! User settings, persisted as JSON in the app config directory.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use engine::device::HapticsPath;
use engine::feel::{FeelMode, FeelParams};
use engine::library::Track;
use engine::lights::{LightSettings, TriggerSettings};
use engine::listen::ListenSettings;
use engine::queue::Repeat;
use parking_lot::{Condvar, Mutex};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct GameSettings {
    /// How late presses usually are with this sound output (ms). The game
    /// learns it while playing.
    pub timing_ms: f32,
    pub scroll_speed: f32,
    /// What to play along with: the drums, the drums and instruments, the instruments or the voice.
    pub parts: engine::chart::Parts,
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
            parts: Default::default(),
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
    /// So does its touchpad, if the buttons do.
    pub touchpad: bool,
    /// Scrolling with it moves the page with the finger, as on a phone, and not the highlight.
    pub touchpad_like_phone: bool,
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
    /// What lyrics are written on.
    pub lyrics_on: engine::song::card::RunOn,
    /// The window that offers the downloads for songs and lyrics was answered.
    pub asked_downloads: bool,
    /// Translate lyrics into this language (a code like "es"); None: off.
    pub translate_to: Option<String>,
    /// Turn loud songs down to match quieter ones.
    pub level_volume: bool,
    /// Folders added to the library; new files in them are picked up.
    pub folders: Vec<String>,
    /// Keep cover art at 600 px to save space (off: kept as it came).
    pub shrink_covers: bool,
    /// Ask GitHub once a day whether there's a newer PalmSong.
    pub look_for_updates: bool,
    /// Versions that are still being tried out count too.
    pub early_versions: bool,
    /// The mode and intensity kept for songs and genres (`feel_key`).
    pub feels: BTreeMap<String, Feel>,
    /// Which of its genres a song goes by, by song, when it has several.
    pub feel_genres: BTreeMap<String, String>,
    /// Whose feel `params` has now; None: the one for all songs.
    pub feel_of: Option<String>,
    /// The one for all songs, while `feel_of` is another's.
    pub usual: Option<Feel>,
}

/// What's remembered for a song or a genre.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Feel {
    pub mode: FeelMode,
    pub master: f32,
}

/// Whose feel to change.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum FeelFor {
    All,
    Genre,
    Song,
}

/// What a feel is kept under: `song:<id>` or `genre:<name>`.
fn song_key(t: &Track) -> String {
    format!("song:{}", t.id)
}

fn genre_keys(t: &Track) -> Vec<String> {
    let tag = t.genre.as_deref().unwrap_or("");
    engine::library::genres_of(tag).iter().map(|g| genre_key(g)).collect()
}

fn genre_key(genre: &str) -> String {
    format!("genre:{}", genre.trim().to_lowercase())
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

    /// Settings from a backup, with this computer's sound outputs and sync.
    pub fn on_this_computer(mut self, now: &Settings) -> Settings {
        self.output = now.output.clone();
        self.outputs = now.outputs.clone();
        self.offset_ms = now.offset_ms;
        self.game.timing_ms = now.game.timing_ms;
        self
    }

    fn feel(&self) -> Feel {
        Feel { mode: self.params.mode, master: self.params.master }
    }

    fn set_feel(&mut self, f: Feel) {
        (self.params.mode, self.params.master) = (f.mode, f.master);
    }

    /// The mode or intensity was changed: keep it for whose feel it is.
    pub fn remember_feel(&mut self) {
        let now = self.feel();
        if let Some(f) = self.feel_of.as_ref().and_then(|k| self.feels.get_mut(k)) {
            *f = now;
        }
    }

    /// Another song plays (None: no song from the library): use what's kept
    /// for it, else for one of its genres (the one picked for it first), else
    /// the one for all songs.
    pub fn use_feel(&mut self, t: Option<&Track>) {
        self.remember_feel();
        let key = t.and_then(|t| {
            let genres = genre_keys(t);
            let picked = self.feel_genres.get(&t.id).filter(|k| genres.contains(k)).cloned();
            [song_key(t)].into_iter().chain(picked).chain(genres).find(|k| self.feels.contains_key(k))
        });
        if key == self.feel_of {
            return;
        }
        let to = match &key {
            Some(k) => {
                if self.feel_of.is_none() {
                    self.usual = Some(self.feel());
                }
                self.feels.get(k).copied()
            }
            None => self.usual.take(),
        };
        self.feel_of = key;
        if let Some(f) = to {
            self.set_feel(f);
        }
    }

    /// From now on this song's feel is its own, its genre's or everyone's.
    /// A new one starts as it feels now. `genre` says which, of several.
    pub fn feel_for(&mut self, what: FeelFor, t: &Track, genre: Option<&str>) {
        let now = self.feel();
        let genres = genre_keys(t);
        if what != FeelFor::Song {
            self.feels.remove(&song_key(t));
        }
        match what {
            FeelFor::All => {
                self.feels.retain(|k, _| !genres.contains(k));
                self.feel_genres.remove(&t.id);
            }
            FeelFor::Genre => {
                let asked = genre.map(genre_key).filter(|k| genres.contains(k));
                if let Some(k) = asked.or_else(|| genres.first().cloned()) {
                    if genres.len() > 1 {
                        self.feel_genres.insert(t.id.clone(), k.clone());
                    }
                    self.feels.entry(k).or_insert(now);
                }
            }
            FeelFor::Song => {
                self.feels.entry(song_key(t)).or_insert(now);
            }
        }
        self.use_feel(Some(t));
    }

    /// Parameters a window sent for this one's feel.
    pub fn take_params(&mut self, p: FeelParams, feel_of: &Option<String>) {
        let was = self.feel();
        self.params = p;
        if self.feel_of != *feel_of {
            self.set_feel(was);
        }
    }

    /// A song's feel goes to the copy that stays, unless it has its own.
    pub fn move_feel(&mut self, gone: &str, kept: &str) {
        if let Some(f) = self.feels.remove(&format!("song:{gone}")) {
            self.feels.entry(format!("song:{kept}")).or_insert(f);
        }
    }

    /// The same for these parts: a window's copy can also be older than a
    /// change of the song, whose feel must not go to the next one.
    fn keeping_feel(&mut self, now: &Settings) {
        if self.feel_of != now.feel_of {
            self.set_feel(now.feel());
        }
        self.feels = now.feels.clone();
        self.feel_genres = now.feel_genres.clone();
        self.feel_of = now.feel_of.clone();
        self.usual = now.usual;
    }

    /// A window sent these. Its copy can be older than a change of the output.
    pub fn keeping_output(mut self, now: &Settings) -> Settings {
        if self.output != now.output {
            self.offset_ms = now.offset_ms;
            self.game.timing_ms = now.game.timing_ms;
        }
        self.output = now.output.clone();
        self.outputs = now.outputs.clone();
        self.keeping_feel(now);
        self
    }
}

/// Appearance: always dark or light, or as the system is.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    Dark,
    Light,
    System,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            // New installs start in Song mode: the app is built around it.
            params: FeelParams { mode: engine::feel::FeelMode::Song, ..FeelParams::default() },
            lights: LightSettings::default(),
            triggers: TriggerSettings::default(),
            haptics_path: HapticsPath::Audio,
            lowpass: false,
            offset_ms: 0.0,
            volume: 1.0,
            hide_dock: false,
            tray_pulse: true,
            game: GameSettings::default(),
            theme: Theme::Dark,
            listen: ListenSettings::default(),
            shuffle: false,
            repeat: Repeat::Off,
            controller_remote: true,
            touchpad: true,
            touchpad_like_phone: false,
            welcomed: false,
            outputs: BTreeMap::new(),
            output: String::new(),
            separation: Default::default(),
            write_lyrics: true,
            lyrics_model: Default::default(),
            lyrics_on: Default::default(),
            asked_downloads: false,
            translate_to: None,
            level_volume: true,
            folders: Vec::new(),
            shrink_covers: false,
            look_for_updates: true,
            early_versions: false,
            feels: BTreeMap::new(),
            feel_genres: BTreeMap::new(),
            feel_of: None,
            usual: None,
        }
    }
}

pub struct SettingsStore {
    path: PathBuf,
    waiting: Arc<(Mutex<Option<Settings>>, Condvar)>,
}

/// How long settings must stay as they are before they're written: a slider changes them many
/// times a second.
const SETTLE: Duration = Duration::from_millis(400);

impl SettingsStore {
    pub fn new(dir: &Path) -> SettingsStore {
        let store = SettingsStore { path: dir.join("settings.json"), waiting: Arc::default() };
        let (path, waiting) = (store.path.clone(), store.waiting.clone());
        let _ = std::thread::Builder::new().name("settings".into()).spawn(move || {
            let (next, bell) = &*waiting;
            loop {
                let mut s = next.lock();
                while s.is_none() {
                    bell.wait(&mut s);
                }
                while !bell.wait_for(&mut s, SETTLE).timed_out() {}
                // Still locked, so that `flush` waits until it's on disk.
                write(&path, s.take());
            }
        });
        store
    }

    pub fn load(&self) -> Settings {
        crate::keep::read(&self.path)
    }

    /// Write these once they settle.
    pub fn save(&self, s: &Settings) {
        *self.waiting.0.lock() = Some(s.clone());
        self.waiting.1.notify_one();
    }

    /// Write what's waiting now: before PalmSong closes or the file is read.
    pub fn flush(&self) {
        write(&self.path, self.waiting.0.lock().take());
    }
}

fn write(path: &Path, s: Option<Settings>) {
    let Some(s) = s else { return };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    match serde_json::to_vec_pretty(&s) {
        Ok(b) => {
            let tmp = path.with_extension("json.tmp");
            if std::fs::write(&tmp, b).is_ok() {
                let _ = std::fs::rename(tmp, path);
            }
        }
        Err(e) => log::warn!("settings not saved: {e}"),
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

    #[test]
    fn songs_and_genres_keep_their_feel() {
        let song = |id: &str, genre: &str| -> Track {
            serde_json::from_value(
                serde_json::json!({"id": id, "path": format!("/{id}"), "title": id, "start": 0.0, "genre": genre}),
            )
            .unwrap()
        };
        let (a, b, c) = (song("a", "Rock"), song("b", "rock "), song("c", ""));
        let mut s = Settings::default();
        let set = |s: &mut Settings, mode, master| {
            (s.params.mode, s.params.master) = (mode, master);
            s.remember_feel();
        };
        let is = |s: &Settings| (s.params.mode, s.params.master);
        use FeelMode::*;
        set(&mut s, Song, 0.5);
        s.use_feel(Some(&a));
        s.feel_for(FeelFor::Song, &a, None);
        set(&mut s, Beat, 0.9);
        s.use_feel(Some(&b));
        assert_eq!(is(&s), (Song, 0.5));
        s.feel_for(FeelFor::Genre, &b, None);
        set(&mut s, Hybrid, 0.2);
        s.use_feel(Some(&c));
        assert_eq!(is(&s), (Song, 0.5));
        // The song's own comes before its genre's.
        s.use_feel(Some(&a));
        assert_eq!(is(&s), (Beat, 0.9));
        // A window that hasn't heard of the new song can't change its feel.
        let mut old = s.clone();
        old.volume = 0.3;
        s.use_feel(Some(&b));
        let mut n = old.keeping_output(&s);
        n.remember_feel();
        assert_eq!((is(&n), n.volume, n.feels["genre:rock"]), ((Hybrid, 0.2), 0.3, Feel { mode: Hybrid, master: 0.2 }));
        // Back to its genre's, then to everyone's.
        s.use_feel(Some(&a));
        s.feel_for(FeelFor::Genre, &a, None);
        assert_eq!(is(&s), (Hybrid, 0.2));
        s.feel_for(FeelFor::All, &a, None);
        assert_eq!((is(&s), s.feels.len(), s.usual), ((Song, 0.5), 0, None));
        // A song without a genre has none to keep it for.
        s.use_feel(Some(&c));
        s.feel_for(FeelFor::Genre, &c, None);
        assert_eq!((s.feels.len(), s.feel_of.clone()), (0, None));
        // A song of two genres has the feel of either, and goes by the one picked for it.
        let d = song("d", "Pop, Rock");
        s.use_feel(Some(&a));
        s.feel_for(FeelFor::Genre, &a, None);
        set(&mut s, Beat, 0.7);
        s.use_feel(Some(&d));
        assert_eq!((is(&s), s.feel_of.as_deref()), ((Beat, 0.7), Some("genre:rock")));
        s.feel_for(FeelFor::Genre, &d, Some("Pop"));
        assert_eq!((is(&s), s.feel_of.as_deref()), ((Beat, 0.7), Some("genre:pop")));
        set(&mut s, Hybrid, 0.4);
        s.feel_for(FeelFor::Genre, &d, Some("Rock"));
        assert_eq!(is(&s), (Beat, 0.7));
        s.use_feel(Some(&c));
        s.use_feel(Some(&d));
        assert_eq!((is(&s), s.feel_of.as_deref()), ((Beat, 0.7), Some("genre:rock")));
        s.feel_for(FeelFor::All, &d, None);
        assert_eq!((is(&s), s.feels.len(), s.feel_genres.len()), ((Song, 0.5), 0, 0));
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
        assert!(s.lights.flash_on_beats && s.controller_remote && s.touchpad && !s.welcomed);
        assert!(!Settings::default().lights.flash_on_beats);
    }
}
