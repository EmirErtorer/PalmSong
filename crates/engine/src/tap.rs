//! Hearing what other apps play, for "Any sound".
//!
//! Each system has its own way; they all give the same things: the apps
//! that use sound, a [`Tap`] that hears everything or some of them, and the
//! output it listens to.

use std::path::PathBuf;

/// What plays first, then by name.
fn in_order(mut apps: Vec<SoundApp>) -> Vec<SoundApp> {
    for a in &mut apps {
        a.objects.sort_unstable();
    }
    apps.sort_by_key(|a| (!a.playing, a.name.to_lowercase()));
    apps
}

#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
pub use mac::*;
#[cfg(windows)]
mod win;
#[cfg(windows)]
pub use win::*;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::*;

/// What tells one sound source from another on this system.
pub type ObjectId = u32;

/// Gets every captured buffer: interleaved stereo, and the host time (ns)
/// at which its first frame is heard.
pub type OnSound = Box<dyn FnMut(&[f32], u64) + Send>;

/// What to listen to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// Every app except this one.
    Everything,
    /// Only these sound objects (Core Audio process objects on the Mac,
    /// process ids on Windows, playback streams on Linux).
    Only(Vec<ObjectId>),
}

/// An app that uses sound. Browsers play from helper processes, which count
/// as the browser.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct SoundApp {
    pub name: String,
    /// Where the app is on disk; the choice is remembered by it.
    pub path: PathBuf,
    /// Is it playing something now?
    pub playing: bool,
    #[serde(skip)]
    pub objects: Vec<ObjectId>,
}
