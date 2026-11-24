//! The song map: what Song mode and (later) the Stage view know about a
//! song beyond beats and bass.
//!
//! Built offline once per file and cached: the song is split into stems
//! (drums, bass, other, vocals), the melody is tracked on the vocal stem,
//! drum hits are found on the drum stem, the bass stem is kept at a low
//! sample rate (it only carries < 400 Hz), and each stem's activity is
//! stored at 100 Hz.

pub mod melody;
#[cfg(feature = "stems")]
pub mod models;
#[cfg(feature = "stems")]
pub mod stems;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::analysis::Onset;
use crate::decode::{DecodeError, FileDecoder};
use crate::resample::StreamResampler;
pub use melody::{Melody, Note};

pub const SONG_VERSION: u32 = 8;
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
    /// at most one per 150 ms; `BEAT` marks the ones on the pulse.
    pub drums: Vec<Onset>,
    /// Per stem (drums, bass, other, vocals), 0..255 at `ACTIVITY_RATE`:
    /// how much that stem is playing, relative to its own loud parts.
    pub activity: [Vec<u8>; 4],
    /// 95th percentile RMS of each stem (linear), to compare stems.
    pub stem_loudness: [f32; 4],
    /// Seconds the build took, for the record.
    pub build_secs: f32,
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
    let cap = dec
        .info
        .frames
        .map(|f| (f as f64 * rate as f64 / dec.info.sample_rate as f64) as usize + 4096)
        .unwrap_or(0);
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

/// RMS per frame of `hop` samples.
fn rms_frames(x: &[f32], hop: usize) -> Vec<f32> {
    x.chunks(hop)
        .map(|c| (c.iter().map(|v| v * v).sum::<f32>() / c.len() as f32).sqrt())
        .collect()
}

fn percentile(v: &[f32], p: f32) -> f32 {
    if v.is_empty() {
        return 0.0;
    }
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.total_cmp(b));
    s[((s.len() - 1) as f32 * p).round() as usize]
}

/// Turn per-frame RMS into 0..255 activity. The reference is the stem's own
/// loud level, but never below a tenth of the mix's, so a nearly silent stem
/// (no vocals in an instrumental) doesn't get its bleed blown up.
fn activity(rms: &[f32], mix_loud: f32) -> (Vec<u8>, f32) {
    let loud = percentile(rms, 0.95);
    let reference = loud.max(mix_loud * 0.1).max(1e-6);
    let v = rms
        .iter()
        .map(|r| ((r / reference).min(1.0) * 255.0).round() as u8)
        .collect();
    (v, loud)
}

/// Keep only drum hits where the drum stem is really playing. The onset
/// picker normalises to the stem's own range, so on a song without drums it
/// would happily find "hits" in faint bleed. A hit survives when the stem's
/// activity reaches a quarter of its reference within 50 ms after it, and
/// none survive if the whole stem is under 5% of the mix's loudness.
fn gate_drums(drums: Vec<Onset>, activity: &[u8], stem_loud: f32, mix_loud: f32) -> Vec<Onset> {
    if stem_loud < 0.05 * mix_loud {
        return Vec::new();
    }
    drums
        .into_iter()
        .filter(|o| {
            let a = (o.time * ACTIVITY_RATE as f64).max(0.0) as usize;
            let b = (a + 6).min(activity.len());
            activity.get(a..b).is_some_and(|w| w.iter().any(|&v| v >= 64))
        })
        .collect()
}

/// Thin the drum hits to what a hand can follow. Drum parts often roll at
/// 16 hits a second (Woodkid's *Iron*); felt one by one that's a blur with
/// no pulse. Keep only accents (the strongest hit within 150 ms either
/// side), then mark as `BEAT` the strongest accent within 70 ms of each beat
/// of the drum part. Without a beat grid, strong accents count as the pulse.
fn accent_drums(drums: Vec<Onset>, beats: &[f64]) -> Vec<Onset> {
    const WINDOW: f64 = 0.15;
    let mut kept: Vec<Onset> = drums
        .iter()
        .filter(|o| {
            !drums.iter().any(|p| {
                (p.time - o.time).abs() <= WINDOW
                    && (p.strength > o.strength || (p.strength == o.strength && p.time < o.time))
            })
        })
        .copied()
        .collect();
    if beats.len() < 4 {
        for o in kept.iter_mut().filter(|o| o.strength >= 0.8) {
            o.kinds |= BEAT;
        }
        return kept;
    }
    // The pulse: for every beat, the strongest hit within 70 ms of it,
    // taken from all hits (the thinning may have dropped it for a slightly
    // stronger neighbour off the beat). Off-beat accents crowding a pulse
    // hit (closer than 120 ms) give way to it.
    for &b in beats {
        let best = drums
            .iter()
            .filter(|o| (o.time - b).abs() <= 0.07)
            .max_by(|x, y| x.strength.total_cmp(&y.strength));
        let Some(best) = best else { continue };
        kept.retain(|o| o.time == best.time || o.kinds & BEAT != 0 || (o.time - best.time).abs() >= 0.12);
        match kept.iter_mut().find(|o| o.time == best.time) {
            Some(o) => o.kinds |= BEAT,
            None => {
                let mut p = *best;
                p.kinds |= BEAT;
                let at = kept.partition_point(|o| o.time < p.time);
                kept.insert(at, p);
            }
        }
    }
    kept
}

/// Collects what the song map needs while the separator streams out stems.
#[cfg(feature = "stems")]
struct Collector {
    vocals: Vec<f32>,
    bass_rs: StreamResampler,
    bass: Vec<f32>,
    drums_rs: StreamResampler,
    drums_an: crate::analysis::Analyzer,
    stem_mono: [Vec<f32>; 4],
    scratch: Vec<f32>,
    out: Vec<f32>,
}

#[cfg(feature = "stems")]
impl Collector {
    fn new(frames: usize) -> Collector {
        Collector {
            vocals: Vec::with_capacity(frames),
            bass_rs: StreamResampler::new(stems::RATE, BASS_RATE, 1),
            bass: Vec::with_capacity(frames / 20),
            drums_rs: StreamResampler::new(stems::RATE, crate::analysis::RATE, 2),
            drums_an: crate::analysis::Analyzer::new(),
            stem_mono: Default::default(),
            scratch: Vec::new(),
            out: Vec::new(),
        }
    }

    fn push(&mut self, block: &[[f32; 8]]) {
        // Mono of each stem.
        for (s, mono) in self.stem_mono.iter_mut().enumerate() {
            mono.extend(block.iter().map(|f| 0.5 * (f[2 * s] + f[2 * s + 1])));
        }
        let n = block.len();
        let base = self.stem_mono[0].len() - n;
        self.vocals
            .extend_from_slice(&self.stem_mono[STEM_VOCALS][base..]);
        self.out.clear();
        self.bass_rs
            .process(&self.stem_mono[STEM_BASS][base..], &mut self.out);
        self.bass.extend_from_slice(&self.out);
        self.scratch.clear();
        self.scratch
            .extend(block.iter().flat_map(|f| [f[0], f[1]]));
        self.out.clear();
        self.drums_rs.process(&self.scratch, &mut self.out);
        self.drums_an.push(&self.out);
    }
}

/// Build the song map for a file. `progress` gets (stage, 0..1) where stage
/// is "decode", "separate" or "melody".
#[cfg(feature = "stems")]
pub fn build(
    path: &Path,
    sep: &mut stems::Separator,
    mut progress: impl FnMut(&str, f32),
) -> anyhow::Result<SongMap> {
    let t0 = std::time::Instant::now();
    progress("decode", 0.0);
    let mix = decode_planar(path, stems::RATE)?;
    progress("decode", 1.0);
    let frames = mix[0].len();
    let duration = frames as f64 / stems::RATE as f64;
    let mut col = Collector::new(frames);
    sep.separate_streaming(&mix, |block| col.push(block), |p| progress("separate", p))?;

    // Mix loudness, for the activity reference.
    let hop = (stems::RATE as f32 / ACTIVITY_RATE).round() as usize;
    let mix_mono: Vec<f32> = mix[0].iter().zip(&mix[1]).map(|(a, b)| 0.5 * (a + b)).collect();
    // The beat grid comes from the whole mix: the drum stem alone tracks
    // worse (rolls and toms confuse the tempo), and the mix grid is what
    // the rest of the app uses.
    let mix_beats = {
        let mut rs = StreamResampler::new(stems::RATE, crate::analysis::RATE, 2);
        let mut an = crate::analysis::Analyzer::new();
        let mut inter = Vec::with_capacity(8192);
        let mut out = Vec::new();
        for (cl, cr) in mix[0].chunks(4096).zip(mix[1].chunks(4096)) {
            inter.clear();
            inter.extend(cl.iter().zip(cr).flat_map(|(a, b)| [*a, *b]));
            out.clear();
            rs.process(&inter, &mut out);
            an.push(&out);
        }
        out.clear();
        rs.finish(&mut out);
        an.push(&out);
        an.finish().beats
    };
    drop(mix);
    let mix_loud = percentile(&rms_frames(&mix_mono, hop), 0.95);
    drop(mix_mono);
    let mut act: [Vec<u8>; 4] = Default::default();
    let mut stem_loudness = [0.0f32; 4];
    for s in 0..4 {
        let (a, loud) = activity(&rms_frames(&col.stem_mono[s], hop), mix_loud);
        act[s] = a;
        stem_loudness[s] = loud;
    }
    let other = std::mem::take(&mut col.stem_mono[STEM_OTHER]);
    col.stem_mono = Default::default();

    // Bass at the low rate, stored as i16.
    col.out.clear();
    col.bass_rs.finish(&mut col.out);
    col.bass.extend_from_slice(&col.out);
    let bass_peak = col.bass.iter().fold(0.0f32, |m, v| m.max(v.abs())).max(1e-6);
    let bass: Vec<i16> = col
        .bass
        .iter()
        .map(|v| (v / bass_peak * 32767.0).round() as i16)
        .collect();
    let bass_win = (BASS_RATE as f32 * 0.05) as usize;
    let bass_loudness = percentile(&rms_frames(&col.bass, bass_win), 0.9);

    // Drum hits from the drum stem.
    col.out.clear();
    col.drums_rs.finish(&mut col.out);
    let mut an = std::mem::take(&mut col.drums_an);
    an.push(&col.out);
    let drum_analysis = an.finish();
    let drums = accent_drums(
        gate_drums(
            drum_analysis.onsets,
            &act[STEM_DRUMS],
            stem_loudness[STEM_DRUMS],
            mix_loud,
        ),
        &mix_beats,
    );

    let vocals = std::mem::take(&mut col.vocals);
    let melody = melody::track(&vocals, stems::RATE, |p| progress("melody", p));
    let instrument = melody::track(&other, stems::RATE, |p| progress("instrument", p));
    Ok(SongMap {
        version: SONG_VERSION,
        duration,
        melody,
        instrument,
        bass,
        bass_scale: bass_peak,
        bass_loudness,
        drums,
        activity: act,
        stem_loudness,
        build_secs: t0.elapsed().as_secs_f32(),
    })
}

/// Song maps on disk, next to the analysis cache, keyed by file contents.
pub struct SongCache {
    dir: PathBuf,
}

impl SongCache {
    pub fn new(dir: impl Into<PathBuf>) -> SongCache {
        SongCache { dir: dir.into() }
    }

    fn path_for(&self, key: &str) -> PathBuf {
        self.dir.join(format!("{key}.song.v{SONG_VERSION}.bin"))
    }

    pub fn load(&self, key: &str) -> Option<SongMap> {
        let bytes = fs::read(self.path_for(key)).ok()?;
        let m: SongMap = postcard::from_bytes(&bytes).ok()?;
        (m.version == SONG_VERSION).then_some(m)
    }

    pub fn store(&self, key: &str, m: &SongMap) -> io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        let bytes = postcard::to_stdvec(m).map_err(io::Error::other)?;
        let tmp = self.dir.join(format!("{key}.song.tmp"));
        fs::write(&tmp, bytes)?;
        fs::rename(tmp, self.path_for(key))?;
        // Maps from older versions of the format are dead weight now.
        for v in 1..SONG_VERSION {
            let _ = fs::remove_file(self.dir.join(format!("{key}.song.v{v}.bin")));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map_with_bass(bass: Vec<i16>, scale: f32) -> SongMap {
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

    #[test]
    fn activity_never_inflates_a_silent_stem() {
        let quiet = vec![0.001f32; 100];
        let (a, _) = activity(&quiet, 0.2);
        assert!(a.iter().all(|&v| v <= 13), "{:?}", &a[..4]);
        let loud: Vec<f32> = (0..100).map(|i| if i < 50 { 0.2 } else { 0.02 }).collect();
        let (a, _) = activity(&loud, 0.2);
        assert_eq!(a[0], 255);
        assert!(a[99] < 40);
    }

    #[test]
    fn drum_hits_need_a_playing_drum_stem() {
        let hit = |t: f64| Onset { time: t, strength: 1.0, kinds: crate::analysis::KICK, low: 1.0, mid: 0.0, high: 0.0, pan: 0.0 };
        let mut act = vec![0u8; 300];
        act[100..110].fill(200); // drums play around 1.0 s only
        let kept = gate_drums(vec![hit(0.5), hit(0.99), hit(2.0)], &act, 0.2, 0.3);
        assert_eq!(kept.len(), 1);
        assert!((kept[0].time - 0.99).abs() < 1e-9);
        // A nearly silent stem keeps nothing, whatever its own activity says.
        assert!(gate_drums(vec![hit(0.99)], &act, 0.001, 0.3).is_empty());
    }

    #[test]
    fn drum_rolls_thin_to_accents_and_the_pulse() {
        let hit = |t: f64, s: f32| Onset { time: t, strength: s, kinds: crate::analysis::KICK, low: 1.0, mid: 0.0, high: 0.0, pan: 0.0 };
        // A 16th-note roll at 120 BPM (every 0.125 s) with accents on beats.
        let roll: Vec<Onset> = (0..32)
            .map(|k| hit(k as f64 * 0.125, if k % 4 == 0 { 1.0 } else { 0.5 + 0.01 * k as f32 }))
            .collect();
        let beats: Vec<f64> = (0..8).map(|k| k as f64 * 0.5).collect();
        let mut roll = roll;
        // A stronger hit 100 ms after a beat (outside its window) must not
        // steal that beat's pulse.
        roll.push(hit(1.10, 1.1));
        roll.sort_by(|a, b| a.time.total_cmp(&b.time));
        let d = accent_drums(roll, &beats);
        // Never two hits closer than 120 ms.
        assert!(d.windows(2).all(|w| w[1].time - w[0].time >= 0.12), "{:?}", d.iter().map(|o| o.time).collect::<Vec<_>>());
        // Every beat has its accent marked as the pulse, and only those.
        let pulse: Vec<f64> = d.iter().filter(|o| o.kinds & BEAT != 0).map(|o| o.time).collect();
        assert_eq!(pulse, beats);
    }

    #[test]
    fn cache_roundtrip() {
        let dir = std::env::temp_dir().join(format!("palmsong-song-cache-{}", std::process::id()));
        let c = SongCache::new(&dir);
        let m = map_with_bass(vec![1, 2, 3], 0.3);
        c.store("k", &m).unwrap();
        assert_eq!(c.load("k"), Some(m));
        assert_eq!(c.load("missing"), None);
        let _ = fs::remove_dir_all(dir);
    }
}
