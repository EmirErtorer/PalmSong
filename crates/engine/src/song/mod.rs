//! The song map: what Song mode and (later) the Stage view know about a
//! song beyond beats and bass.
//!
//! Built offline once per file and cached: the song is split into stems
//! (drums, bass, other, vocals), the melody is tracked on the vocal stem,
//! drum hits are found on the drum stem, the bass stem is kept at a low
//! sample rate (it only carries < 400 Hz), and each stem's activity is
//! stored at 100 Hz.

mod build;
pub mod drums;
pub mod melody;
#[cfg(feature = "stems")]
pub mod models;
#[cfg(feature = "stems")]
pub mod spleeter;
#[cfg(feature = "stems")]
pub mod stems;
mod store;
pub mod timbre;
#[cfg(feature = "whisper")]
pub mod whisper;

use crate::analysis::Onset;
use crate::decode::{DecodeError, FileDecoder};
use crate::resample::StreamResampler;
pub use melody::{Melody, Note};
use serde::{Deserialize, Serialize};
use std::path::Path;

pub use build::{VoiceParts, build, build_with_voice, voice_print};
pub use store::{FIRST_KEPT, SONG_VERSION, SongCache};

/// Sample rate of the stored bass stem.
pub const BASS_RATE: u32 = 2_000;

/// Frame rate of the activity envelopes (same as the melody).
pub const ACTIVITY_RATE: f32 = melody::FRAME_RATE;

pub const STEM_DRUMS: usize = 0;
pub const STEM_BASS: usize = 1;
pub const STEM_OTHER: usize = 2;
pub const STEM_VOCALS: usize = 3;

/// Extra drum-hit flag (next to `analysis::KICK`/`SNARE`/`HAT`): the hit is
/// the pulse, the strongest hit at a beat of the drum part.
pub const BEAT: u8 = 8;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SongMap {
    pub version: u32,
    pub duration: f64,
    pub melody: Melody,
    /// The lead line of the other instruments (brass, strings, guitar,
    /// synths), tracked on the "other" stem the same way as the voice.
    pub instrument: Melody,
    /// Bass stem, mono, at `BASS_RATE`; sample = i16 / 32767 * `bass_scale`.
    pub bass: Vec<i16>,
    pub bass_scale: f32,
    /// 90th percentile RMS of the bass stem (linear), for auto-gain.
    pub bass_loudness: f32,
    /// Drum accents found on the drum stem alone (kick / snare / hat),
    /// at most one per 90 ms; `BEAT` marks the ones on the pulse.
    pub drums: Vec<Onset>,
    /// Per stem (drums, bass, other, vocals), 0..255 at `ACTIVITY_RATE`:
    /// how much that stem is playing, relative to its own loud parts.
    pub activity: [Vec<u8>; 4],
    /// 95th percentile RMS of each stem (linear), to compare stems.
    pub stem_loudness: [f32; 4],
    /// Seconds the build took, for the record.
    pub build_secs: f32,
    /// When each sung syllable starts, from the song's lyrics. Not stored:
    /// added when the map is loaded, since the lyrics can change.
    #[serde(skip)]
    pub syllables: Vec<f64>,
}

impl SongMap {
    /// Bass stem sample at `t` seconds (linear interpolation).
    #[inline]
    pub fn bass_at(&self, t: f64) -> f32 {
        let x = t * BASS_RATE as f64;
        if x < 0.0 {
            return 0.0;
        }
        let i = x as usize;
        let (Some(&a), Some(&b)) = (self.bass.get(i), self.bass.get(i + 1)) else {
            return 0.0;
        };
        let f = (x - i as f64) as f32;
        let s = a as f32 + (b as f32 - a as f32) * f;
        s * (self.bass_scale / 32767.0)
    }

    /// 0..1 activity of a stem at `t`.
    pub fn activity_at(&self, stem: usize, t: f64) -> f32 {
        let i = (t * ACTIVITY_RATE as f64).max(0.0) as usize;
        self.activity[stem].get(i).map_or(0.0, |&v| v as f32 / 255.0)
    }

    /// Index of the first drum hit at or after `t`.
    pub fn drum_index(&self, t: f64) -> usize {
        self.drums.partition_point(|o| o.time < t)
    }
}

/// Decode a file to planar stereo at `rate` (the music downmix).
pub fn decode_planar(path: &Path, rate: u32) -> Result<[Vec<f32>; 2], DecodeError> {
    let mut dec = FileDecoder::open(path)?;
    let cap =
        dec.info.frames.map(|f| (f as f64 * rate as f64 / dec.info.sample_rate as f64) as usize + 4096).unwrap_or(0);
    let mut rs = StreamResampler::new(dec.info.sample_rate, rate, 2);
    let (mut music, mut haptic, mut out) = (Vec::new(), Vec::new(), Vec::new());
    let mut l = Vec::with_capacity(cap);
    let mut r = Vec::with_capacity(cap);
    let mut push = |out: &[f32]| {
        for [a, b] in out.as_chunks::<2>().0 {
            l.push(*a);
            r.push(*b);
        }
    };
    while dec.next_stereo(&mut music, &mut haptic)?.is_some() {
        out.clear();
        rs.process(&music, &mut out);
        push(&out);
    }
    out.clear();
    rs.finish(&mut out);
    push(&out);
    Ok([l, r])
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn map_with_bass(bass: Vec<i16>, scale: f32) -> SongMap {
        SongMap {
            version: SONG_VERSION,
            duration: 1.0,
            melody: Melody::default(),
            instrument: Melody::default(),
            bass,
            bass_scale: scale,
            bass_loudness: 0.1,
            drums: Vec::new(),
            activity: [vec![0, 255], vec![], vec![], vec![]],
            stem_loudness: [0.0; 4],
            build_secs: 0.0,
            syllables: Vec::new(),
        }
    }

    #[test]
    fn bass_lookup_interpolates_and_scales() {
        let m = map_with_bass(vec![0, 32767, -32767], 0.5);
        let dt = 1.0 / BASS_RATE as f64;
        assert!((m.bass_at(0.5 * dt) - 0.25).abs() < 1e-4);
        assert!((m.bass_at(dt) - 0.5).abs() < 1e-4);
        assert_eq!(m.bass_at(-1.0), 0.0);
        assert_eq!(m.bass_at(5.0), 0.0);
        assert!((m.activity_at(STEM_DRUMS, 0.015) - 1.0).abs() < 1e-6);
    }
}
