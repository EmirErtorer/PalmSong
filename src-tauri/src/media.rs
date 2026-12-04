//! The library song in Control Center and on the media keys.
//!
//! While PalmSong listens to another app or a game is on, it isn't there, so
//! the keys belong to the other app.

use std::ffi::{CString, c_char, c_int};
use std::ptr::null;
use std::sync::OnceLock;
use std::time::Instant;

use crossbeam_channel::Sender;
use engine::PlayerStatus;
use engine::player::PlayState;

use crate::Do;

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

static DO: OnceLock<Sender<Do>> = OnceLock::new();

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

/// What macOS was told last.
struct Told {
    track: String,
    playing: bool,
    position: f64,
    at: Instant,
}

impl Told {
    /// macOS moves the position on by itself.
    fn still_true(&self, p: &PlayerStatus, track: &str, now: Instant) -> bool {
        let moved = if self.playing { (now - self.at).as_secs_f64() } else { 0.0 };
        self.track == track
            && self.playing == (p.state == PlayState::Playing)
            && (self.position + moved - p.position).abs() < 1.0
    }
}

pub struct MediaKeys {
    told: Option<Told>,
}

impl MediaKeys {
    pub fn new(tx: Sender<Do>) -> MediaKeys {
        if (!engine::alone() || engine::alone_with_keys()) && DO.set(tx).is_ok() {
            // SAFETY: the function stays, and takes plain numbers.
            unsafe { palmsong_media_start(pressed) };
        }
        MediaKeys { told: None }
    }

    /// Call a few times a second. `ours`: the player has a library song.
    pub fn update(&mut self, p: &PlayerStatus, ours: bool) {
        // A song from last time that hasn't been played yet isn't there either.
        let track = p
            .track
            .as_ref()
            .filter(|_| ours && p.state != PlayState::Stopped && DO.get().is_some());
        let Some(t) = track else {
            if self.told.take().is_some() {
                // SAFETY: takes nothing.
                unsafe { palmsong_media_clear() };
            }
            return;
        };
        let now = Instant::now();
        if self.told.as_ref().is_some_and(|s| s.still_true(p, &t.id, now)) {
            return;
        }
        let playing = p.state == PlayState::Playing;
        let c = |s: &str| CString::new(s.replace('\0', "")).ok();
        let title = c(&t.title);
        let artist = t.artist.as_deref().and_then(c);
        let album = t.album.as_deref().and_then(c);
        let cover = t.cover.as_ref().and_then(|p| c(&p.to_string_lossy()));
        let ptr = |s: &Option<CString>| s.as_ref().map_or(null(), |s| s.as_ptr());
        // SAFETY: strings that end in 0 or null, copied before it returns.
        unsafe {
            palmsong_media_show(
                ptr(&title),
                ptr(&artist),
                ptr(&album),
                ptr(&cover),
                p.duration,
                p.position,
                playing,
            );
        }
        self.told = Some(Told {
            track: t.id.clone(),
            playing,
            position: p.position,
            at: now,
        });
    }
}
