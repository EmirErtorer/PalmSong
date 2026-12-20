//! Audio engine: decoding, analysis, haptic DSP, playback and the controller link.

pub mod analysis;
#[cfg(target_os = "linux")]
mod borrow;
pub mod bt;
pub mod bt_out;
pub mod cache;
pub mod captions;
pub mod chart;
pub mod clock;
pub mod covers;
pub mod decode;
pub mod device;
mod drum_sound;
pub mod dsp;
pub mod engine;
pub mod facts;
pub mod feel;
pub mod game;
pub mod library;
pub mod lights;
pub mod listen;
pub mod live;
pub mod lyrics;
pub mod motion;
pub mod palette;
pub mod picture;
pub mod player;
pub mod power;
pub mod prepare;
pub mod queue;
pub mod resample;
pub mod session;
pub mod shuffle;
pub mod song;
pub mod source;
mod stats;
pub mod stretch;
pub mod tap;
pub mod testsignals;
mod tick;
pub mod tour;
#[cfg(feature = "translate")]
pub mod translate;
pub mod voices;
pub mod wav;
pub mod work;

pub use engine::{Engine, EngineEvent, MeterFrame, PlayerStatus};

/// For a development build next to a PalmSong that's in use: PALMSONG_ALONE leaves the controller
/// alone, and the media keys too unless it's `PALMSONG_ALONE=keys`.
pub fn alone() -> bool {
    cfg!(debug_assertions) && std::env::var_os("PALMSONG_ALONE").is_some()
}

pub fn alone_with_keys() -> bool {
    alone() && std::env::var("PALMSONG_ALONE").is_ok_and(|v| v == "keys")
}
