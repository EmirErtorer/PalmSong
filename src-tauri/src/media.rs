//! The library song in the system's media controls (Control Center, the Windows media flyout,
//! MPRIS) and on the media keys. Not while PalmSong listens to another app or a game is on: the
//! keys then belong to the other app.

use std::sync::OnceLock;
use std::time::Instant;

use crossbeam_channel::Sender;
use engine::PlayerStatus;
use engine::player::PlayState;
use tauri::AppHandle;

use crate::state::Do;

/// One song as the system is told about it.
struct Song<'a> {
    title: &'a str,
    artist: Option<&'a str>,
    album: Option<&'a str>,
    cover: Option<String>,
    duration: f64,
    position: f64,
    playing: bool,
}

#[cfg(target_os = "macos")]
use mac::Native;
#[cfg(not(target_os = "macos"))]
use other::Native;

#[cfg(target_os = "macos")]
mod mac {
    use std::ffi::{CString, c_char, c_int};
    use std::ptr::null;

    use super::{DO, Do, Song};

    unsafe extern "C" {
        fn palmsong_media_start(f: extern "C" fn(c_int, f64));
        fn palmsong_media_show(
            title: *const c_char,
            artist: *const c_char,
            album: *const c_char,
            cover: *const c_char,
            duration: f64,
            position: f64,
            playing: bool,
        );
        fn palmsong_media_clear();
    }

    extern "C" fn pressed(what: c_int, value: f64) {
        let Some(tx) = DO.get() else { return };
        let _ = tx.send(match what {
            0 => Do::Act("play"),
            1 => Do::Act("pause"),
            2 => Do::Act("toggle"),
            3 => Do::Act("next"),
            4 => Do::Act("prev"),
            _ => Do::Seek(value),
        });
    }

    pub struct Native;

    impl Native {
        pub fn start(_app: &tauri::AppHandle) -> Option<Native> {
            // SAFETY: the function stays, and takes plain numbers.
            unsafe { palmsong_media_start(pressed) };
            Some(Native)
        }

        pub fn show(&mut self, song: &Song) {
            let c = |s: &str| CString::new(s.replace('\0', "")).ok();
            let title = c(song.title);
            let artist = song.artist.and_then(c);
            let album = song.album.and_then(c);
            let cover = song.cover.as_deref().and_then(c);
            let ptr = |s: &Option<CString>| s.as_ref().map_or(null(), |s| s.as_ptr());
            // SAFETY: strings that end in 0 or null, copied before it returns.
            unsafe {
                palmsong_media_show(
                    ptr(&title),
                    ptr(&artist),
                    ptr(&album),
                    ptr(&cover),
                    song.duration,
                    song.position,
                    song.playing,
                );
            }
        }

        pub fn clear(&mut self) {
            // SAFETY: takes nothing.
            unsafe { palmsong_media_clear() };
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod other {
    use std::time::Duration;

    use souvlaki::{
        MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig, SeekDirection,
    };

    use super::{DO, Do, Song};

    pub struct Native(MediaControls);


    impl Native {
        pub fn start(app: &tauri::AppHandle) -> Option<Native> {
            // Windows ties the controls to the main window.
            #[cfg(windows)]
            let hwnd = {
                use tauri::Manager;
                Some(app.get_webview_window("main")?.hwnd().ok()?.0 as *mut std::ffi::c_void)
            };
            #[cfg(not(windows))]
            let hwnd = None;
            let config = PlatformConfig { display_name: "PalmSong", dbus_name: "palmsong", hwnd };
            let mut c = MediaControls::new(config).inspect_err(|e| log::warn!("no media controls: {e:?}")).ok()?;
            let app = app.clone();
            c.attach(move |e| {
                let Some(tx) = DO.get() else { return };
                let what = match e {
                    // The player in the desktop's panel was clicked.
                    MediaControlEvent::Raise => return crate::tray::show_main(&app),
                    MediaControlEvent::Quit => return app.exit(0),
                    MediaControlEvent::Stop => Do::Act("pause"),
                    MediaControlEvent::SeekBy(SeekDirection::Forward, by) => Do::SeekBy(by.as_secs_f64()),
                    MediaControlEvent::SeekBy(SeekDirection::Backward, by) => Do::SeekBy(-by.as_secs_f64()),
                    MediaControlEvent::Play => Do::Act("play"),
                    MediaControlEvent::Pause => Do::Act("pause"),
                    MediaControlEvent::Toggle => Do::Act("toggle"),
                    MediaControlEvent::Next => Do::Act("next"),
                    MediaControlEvent::Previous => Do::Act("prev"),
                    MediaControlEvent::SetPosition(MediaPosition(at)) => Do::Seek(at.as_secs_f64()),
                    _ => return,
                };
                let _ = tx.send(what);
            })
            .ok()?;
            Some(Native(c))
        }

        pub fn show(&mut self, song: &Song) {
            let cover = song.cover.as_deref().map(super::file_url);
            let _ = self.0.set_metadata(MediaMetadata {
                title: Some(song.title),
                artist: song.artist,
                album: song.album,
                cover_url: cover.as_deref(),
                duration: (song.duration > 0.0).then(|| Duration::from_secs_f64(song.duration)),
            });
            self.moved(song.position, song.playing);
        }

        /// Only the position, or whether it plays, is new.
        pub fn moved(&mut self, position: f64, playing: bool) {
            let progress = Some(MediaPosition(Duration::from_secs_f64(position.max(0.0))));
            let _ = self.0.set_playback(if playing {
                MediaPlayback::Playing { progress }
            } else {
                MediaPlayback::Paused { progress }
            });
        }

        pub fn clear(&mut self) {
            let _ = self.0.set_playback(MediaPlayback::Stopped);
            let _ = self.0.set_metadata(MediaMetadata::default());
        }
    }
}

/// A file's address for other programs. Windows takes the path as it is.
#[cfg(not(target_os = "macos"))]
pub fn file_url(path: &str) -> String {
    if cfg!(windows) {
        return format!("file://{path}");
    }
    use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
    const ENCODED: &AsciiSet = &NON_ALPHANUMERIC.remove(b'/').remove(b'.').remove(b'-').remove(b'_');
    format!("file://{}", utf8_percent_encode(path, ENCODED))
}

static DO: OnceLock<Sender<Do>> = OnceLock::new();

/// What the system was told last.
struct Told {
    track: String,
    playing: bool,
    position: f64,
    at: Instant,
}

impl Told {
    /// macOS and Windows move the position on by themselves.
    fn still_true(&self, p: &PlayerStatus, track: &str, now: Instant) -> bool {
        let moved = if self.playing { (now - self.at).as_secs_f64() } else { 0.0 };
        self.track == track
            && self.playing == (p.state == PlayState::Playing)
            && (self.position + moved - p.position).abs() < 1.0
    }
}

pub struct MediaKeys {
    told: Option<Told>,
    native: Option<Native>,
    #[cfg(target_os = "linux")]
    moved: Instant,
}

impl MediaKeys {
    pub fn new(tx: Sender<Do>, app: &AppHandle) -> MediaKeys {
        let native = if (!engine::alone() || engine::alone_with_keys()) && DO.set(tx).is_ok() {
            Native::start(app)
        } else {
            None
        };
        MediaKeys {
            told: None,
            native,
            #[cfg(target_os = "linux")]
            moved: Instant::now(),
        }
    }

    /// Call a few times a second. `ours`: the player has a library song.
    pub fn update(&mut self, p: &PlayerStatus, ours: bool) {
        // A song from last time that hasn't been played yet isn't there either.
        let track = p.track.as_ref().filter(|_| ours && p.state != PlayState::Stopped);
        let Some(native) = self.native.as_mut() else { return };
        let Some(t) = track else {
            if self.told.take().is_some() {
                native.clear();
            }
            return;
        };
        let now = Instant::now();
        if self.told.as_ref().is_some_and(|s| s.still_true(p, &t.id, now)) {
            // MPRIS players are asked where they are and have to know.
            #[cfg(target_os = "linux")]
            if p.state == PlayState::Playing && self.moved.elapsed().as_millis() > 900 {
                self.moved = now;
                native.moved(p.position, true);
            }
            return;
        }
        let playing = p.state == PlayState::Playing;
        native.show(&Song {
            title: &t.title,
            artist: t.artist.as_deref(),
            album: t.album.as_deref(),
            cover: t.cover.as_ref().map(|p| p.to_string_lossy().into_owned()),
            duration: p.duration,
            position: p.position,
            playing,
        });
        self.told = Some(Told { track: t.id.clone(), playing, position: p.position, at: now });
    }
}
