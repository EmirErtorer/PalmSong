//! The song map: what Song mode and (later) the Stage view know about a
//! song beyond beats and bass.
//!
//! Built offline once per file and cached: the song is split into stems
//! (drums, bass, other, vocals), the melody is tracked on the vocal stem,
//! drum hits are found on the drum stem, the bass stem is kept at a low
//! sample rate (it only carries < 400 Hz), and each stem's activity is
//! stored at 100 Hz.

pub mod drums;
pub mod melody;
#[cfg(feature = "stems")]
pub mod models;
#[cfg(feature = "stems")]
pub mod spleeter;
#[cfg(feature = "stems")]
pub mod stems;
pub mod timbre;
#[cfg(feature = "whisper")]
pub mod whisper;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::analysis::Onset;
use crate::decode::{DecodeError, FileDecoder};
use crate::resample::StreamResampler;
pub use melody::{Melody, Note};

/// The form of a prepared song. Preparing a whole library takes hours, so an
/// update never asks for it again: songs from `FIRST_KEPT` on are used as they
/// are until something prepares them anew. To change `SongMap`, or what it
/// points to, raise this, keep a copy of the old types for `read_map`, and
/// leave the files in `testdata` alone (`prepared_songs_outlive_updates`).
pub const SONG_VERSION: u32 = 13;
/// The oldest form that can still be read.
pub const FIRST_KEPT: u32 = 13;

fn read_map(version: u32, bytes: &[u8]) -> Option<SongMap> {
    match version {
        13 => postcard::from_bytes(bytes).ok(),
        _ => None,
    }
}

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

/// RMS per frame of `hop` samples.
fn rms_frames(x: &[f32], hop: usize) -> Vec<f32> {
    x.chunks(hop).map(|c| (c.iter().map(|v| v * v).sum::<f32>() / c.len() as f32).sqrt()).collect()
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
    let v = rms.iter().map(|r| ((r / reference).min(1.0) * 255.0).round() as u8).collect();
    (v, loud)
}

/// Keep only drum hits where the drum stem is really playing. The detector
/// works relative to the stem's own level, so on a song without drums it
/// would happily find "hits" in faint bleed. A hit survives when the stem
/// reaches a quarter of its reference within 1.5 s (a quiet hi-hat counts as
/// part of the beat around it), and none survive if the whole stem is under
/// 5% of the mix's loudness.
fn gate_drums(drums: Vec<Onset>, activity: &[u8], stem_loud: f32, mix_loud: f32) -> Vec<Onset> {
    if stem_loud < 0.05 * mix_loud {
        return Vec::new();
    }
    let reach = (1.5 * ACTIVITY_RATE) as usize;
    drums
        .into_iter()
        .filter(|o| {
            let at = (o.time * ACTIVITY_RATE as f64).max(0.0) as usize;
            let b = (at + reach).min(activity.len());
            activity.get(at.saturating_sub(reach)..b).is_some_and(|w| w.iter().any(|&v| v >= 64))
        })
        .collect()
}

/// Drum sound leaking into the bass stem comes in short bursts at the drum
/// hits; felt, they're extra pulses next to the drum taps. The drums layer
/// owns those moments, so a burst in the 2 kHz bass stem (above a quarter
/// of its loud level for less than 150 ms) that starts within 50 ms of a
/// drum hit is faded out (10 ms ramps). Longer notes, and short notes away
/// from the drums (a real staccato bass line), stay.
fn remove_bass_bursts(bass: &mut [f32], drums: &[Onset]) {
    let win = (BASS_RATE as f32 * 0.01) as usize; // 10 ms frames
    let env = rms_frames(bass, win);
    let thresh = 0.25 * percentile(&env, 0.95);
    let min_frames = 15; // 150 ms
    // Everything stays except the short bursts at drum hits.
    let mut keep = vec![true; env.len()];
    let mut i = 0;
    while i < env.len() {
        if env[i] < thresh {
            i += 1;
            continue;
        }
        let mut j = i;
        while j < env.len() && env[j] >= thresh {
            j += 1;
        }
        let start = i as f64 * 0.01;
        let at_drum = drums.iter().any(|d| (d.time - start).abs() <= 0.05);
        if j - i < min_frames && at_drum {
            // The burst plus its decay tail.
            let b = (j + 3).min(env.len());
            keep[i.saturating_sub(1)..b].iter_mut().for_each(|k| *k = false);
        }
        i = j;
    }
    // Smooth the keep mask into a gain with 10 ms ramps.
    let ramp = 1.0 / win as f32;
    let mut g = 0.0f32;
    for (n, x) in bass.iter_mut().enumerate() {
        let target = if keep.get(n / win).copied().unwrap_or(false) { 1.0 } else { 0.0 };
        g = if target > g { (g + ramp).min(1.0) } else { (g - ramp).max(0.0) };
        *x *= g;
    }
}

/// Thin the drum hits to what a hand can follow. Drum parts often roll at
/// 16 hits a second (Woodkid's *Iron*); felt one by one that's a blur with
/// no pulse. Keep only accents (the strongest hit within 90 ms either
/// side), then mark as `BEAT` the strongest accent within 70 ms of each beat
/// of the drum part. Without a beat grid, strong accents count as the pulse.
fn accent_drums(drums: Vec<Onset>, beats: &[f64]) -> Vec<Onset> {
    // 90 ms keeps a "da-DUM" double (two 16ths at 130 BPM are 115 ms
    // apart) while a 16-per-second roll still thins out.
    const WINDOW: f64 = 0.09;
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
    // hit (closer than 90 ms) give way to it.
    for &b in beats {
        let best = drums.iter().filter(|o| (o.time - b).abs() <= 0.07).max_by(|x, y| x.strength.total_cmp(&y.strength));
        let Some(best) = best else { continue };
        kept.retain(|o| o.time == best.time || o.kinds & BEAT != 0 || (o.time - best.time).abs() >= WINDOW);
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
    drums: [Vec<f32>; 2],
    stem_mono: [Vec<f32>; 4],
    out: Vec<f32>,
}

#[cfg(feature = "stems")]
impl Collector {
    fn new(frames: usize) -> Collector {
        Collector {
            vocals: Vec::with_capacity(frames),
            bass_rs: StreamResampler::new(stems::RATE, BASS_RATE, 1),
            bass: Vec::with_capacity(frames / 20),
            drums: [Vec::with_capacity(frames), Vec::with_capacity(frames)],
            stem_mono: Default::default(),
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
        self.vocals.extend_from_slice(&self.stem_mono[STEM_VOCALS][base..]);
        self.out.clear();
        self.bass_rs.process(&self.stem_mono[STEM_BASS][base..], &mut self.out);
        self.bass.extend_from_slice(&self.out);
        for (ch, d) in self.drums.iter_mut().enumerate() {
            d.extend(block.iter().map(|f| f[2 * STEM_DRUMS + ch]));
        }
    }
}

/// Build the song map for a file. `progress` gets (stage, 0..1) where stage
/// is "decode", "separate" or "melody".
#[cfg(feature = "stems")]
pub fn build(path: &Path, sep: &mut stems::Separator, progress: impl FnMut(&str, f32)) -> anyhow::Result<SongMap> {
    build_with_voice(path, sep, false, progress).map(|(m, _)| m)
}

/// What a build finds about the voice besides the map.
pub struct VoiceParts {
    /// The voice stem at 16 kHz mono, when asked for (to write lyrics).
    pub audio: Option<Vec<f32>>,
    /// The colour of the voice over time, to tell singers apart.
    pub print: timbre::VoicePrint,
}

/// Only the voice print of a file, for a song that's prepared without one:
/// the split is needed again, but not the melody, the drums or the bass.
#[cfg(feature = "stems")]
pub fn voice_print(
    path: &Path,
    sep: &mut stems::Separator,
    progress: impl FnMut(f32),
) -> anyhow::Result<timbre::VoicePrint> {
    let mix = decode_planar(path, stems::RATE)?;
    let mut vocals = Vec::with_capacity(mix[0].len());
    let voice = 2 * STEM_VOCALS;
    sep.separate_streaming(
        &mix,
        |block| vocals.extend(block.iter().map(|f| 0.5 * (f[voice] + f[voice + 1]))),
        progress,
    )?;
    Ok(timbre::print(&vocals, stems::RATE))
}

/// `build`, also giving the voice stem at 16 kHz mono when `keep_voice`,
/// for writing lyrics, and the voice print.
#[cfg(feature = "stems")]
pub fn build_with_voice(
    path: &Path,
    sep: &mut stems::Separator,
    keep_voice: bool,
    mut progress: impl FnMut(&str, f32),
) -> anyhow::Result<(SongMap, VoiceParts)> {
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

    // Drum hits from the drum stem.
    let [dl, dr] = std::mem::take(&mut col.drums);
    let drums = accent_drums(
        gate_drums(drums::detect(&dl, &dr, stems::RATE), &act[STEM_DRUMS], stem_loudness[STEM_DRUMS], mix_loud),
        &mix_beats,
    );

    // Bass at the low rate, stored as i16.
    col.out.clear();
    col.bass_rs.finish(&mut col.out);
    col.bass.extend_from_slice(&col.out);
    // Hats don't reach the bass, and cutting at each one would eat real notes.
    let low_hits: Vec<Onset> =
        drums.iter().filter(|o| o.kinds & (crate::analysis::KICK | crate::analysis::SNARE) != 0).copied().collect();
    remove_bass_bursts(&mut col.bass, &low_hits);
    let bass_peak = col.bass.iter().fold(0.0f32, |m, v| m.max(v.abs())).max(1e-6);
    let bass: Vec<i16> = col.bass.iter().map(|v| (v / bass_peak * 32767.0).round() as i16).collect();
    let bass_win = (BASS_RATE as f32 * 0.05) as usize;
    let bass_loudness = percentile(&rms_frames(&col.bass, bass_win), 0.9);

    if sep.cancelled() {
        return Err(stems::Cancelled.into());
    }
    let vocals = std::mem::take(&mut col.vocals);
    let melody = melody::track(&vocals, stems::RATE, |p| progress("melody", p));
    let mut instrument = melody::track(&other, stems::RATE, |p| progress("instrument", p));
    melody::sustain(&mut instrument);
    let voice = keep_voice.then(|| {
        let mut rs = StreamResampler::new(stems::RATE, 16_000, 1);
        let mut out = Vec::with_capacity(vocals.len() * 16_000 / stems::RATE as usize + 1024);
        for c in vocals.chunks(1 << 16) {
            rs.process(c, &mut out);
        }
        rs.finish(&mut out);
        out
    });
    let print = timbre::print(&vocals, stems::RATE);
    drop(vocals);
    let map = SongMap {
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
        syllables: Vec::new(),
    };
    Ok((map, VoiceParts { audio: voice, print }))
}

/// Song maps on disk, next to the analysis cache, keyed by file contents.
pub struct SongCache {
    dir: PathBuf,
}

impl SongCache {
    pub fn new(dir: impl Into<PathBuf>) -> SongCache {
        SongCache { dir: dir.into() }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn path_for(&self, key: &str, version: u32) -> PathBuf {
        self.dir.join(format!("{key}.song.v{version}.bin"))
    }

    /// The forms this version reads, newest first.
    fn kept() -> impl Iterator<Item = u32> {
        (FIRST_KEPT..=SONG_VERSION).rev()
    }

    /// Whether a song is prepared, without reading its map.
    pub fn has(&self, key: &str) -> bool {
        Self::kept().any(|v| self.path_for(key, v).is_file())
    }

    pub fn load(&self, key: &str) -> Option<SongMap> {
        Self::kept().find_map(|v| read_map(v, &fs::read(self.path_for(key, v)).ok()?).filter(|m| m.version == v))
    }

    fn lyrics_path(&self, key: &str) -> PathBuf {
        self.dir.join(format!("{key}.lyrics.json"))
    }

    /// Lyrics PalmSong wrote for a song (empty when it heard no words).
    pub fn load_lyrics(&self, key: &str) -> Option<crate::lyrics::Lyrics> {
        serde_json::from_slice(&fs::read(self.lyrics_path(key)).ok()?).ok()
    }

    pub fn has_lyrics(&self, key: &str) -> bool {
        self.lyrics_path(key).is_file()
    }

    pub fn store_lyrics(&self, key: &str, l: &crate::lyrics::Lyrics) -> io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        let tmp = self.dir.join(format!("{key}.lyrics.tmp"));
        fs::write(&tmp, serde_json::to_vec(l).map_err(io::Error::other)?)?;
        fs::rename(tmp, self.lyrics_path(key))
    }

    fn translation_path(&self, key: &str, lang: &str) -> PathBuf {
        self.dir.join(format!("{key}.tr-{lang}.json"))
    }

    pub fn load_translation(&self, key: &str, lang: &str) -> Option<crate::lyrics::StoredTranslation> {
        serde_json::from_slice(&fs::read(self.translation_path(key, lang)).ok()?).ok()
    }

    pub fn store_translation(&self, key: &str, lang: &str, t: &crate::lyrics::StoredTranslation) -> io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        let tmp = self.dir.join(format!("{key}.tr-{lang}.tmp"));
        fs::write(&tmp, serde_json::to_vec(t).map_err(io::Error::other)?)?;
        fs::rename(tmp, self.translation_path(key, lang))
    }

    fn print_path(&self, key: &str) -> PathBuf {
        self.dir.join(format!("{key}.voice.v1.bin"))
    }

    pub fn has_print(&self, key: &str) -> bool {
        self.print_path(key).is_file()
    }

    /// The voice print of a prepared song, if it was made with one.
    pub fn load_print(&self, key: &str) -> Option<timbre::VoicePrint> {
        postcard::from_bytes(&fs::read(self.print_path(key)).ok()?).ok()
    }

    pub fn store_print(&self, key: &str, p: &timbre::VoicePrint) -> io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        let tmp = self.dir.join(format!("{key}.voice.tmp"));
        fs::write(&tmp, postcard::to_stdvec(p).map_err(io::Error::other)?)?;
        fs::rename(tmp, self.print_path(key))
    }

    pub fn store(&self, key: &str, m: &SongMap) -> io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        let bytes = postcard::to_stdvec(m).map_err(io::Error::other)?;
        let tmp = self.dir.join(format!("{key}.song.tmp"));
        fs::write(&tmp, bytes)?;
        fs::rename(tmp, self.path_for(key, SONG_VERSION))?;
        // This song's maps from older versions are dead weight now.
        for v in 1..SONG_VERSION {
            let _ = fs::remove_file(self.path_for(key, v));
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
            syllables: Vec::new(),
        }
    }

    /// A prepared song and a voice print as version 0.1.0 wrote them must
    /// always be readable, or everyone's prepared songs are lost with an
    /// update. When this fails, don't write new files: see `SONG_VERSION`.
    #[test]
    fn prepared_songs_outlive_updates() {
        let note = Note { start: 0.5, end: 1.25, midi: 64.5, level: 0.75, attack: true };
        let melody = Melody { level: vec![0.0, 0.5], midi: vec![0.0, 64.5], notes: vec![note], low: 60.0, high: 70.0 };
        let hit = Onset {
            time: 1.5,
            strength: 0.75,
            kinds: crate::analysis::KICK | BEAT,
            low: 1.0,
            mid: 0.5,
            high: 0.25,
            pan: -0.5,
        };
        let was = SongMap {
            version: 13,
            duration: 2.5,
            instrument: Melody { low: 40.0, ..melody.clone() },
            melody,
            bass: vec![0, 300, -32767],
            bass_scale: 0.5,
            bass_loudness: 0.125,
            drums: vec![hit],
            activity: [vec![1, 255], vec![2], vec![], vec![200]],
            stem_loudness: [0.5, 0.25, 0.125, 1.0],
            build_secs: 11.5,
            syllables: Vec::new(),
        };
        let dir = std::env::temp_dir().join(format!("palmsong-kept-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("k.song.v13.bin"), include_bytes!("testdata/song.v13.bin")).unwrap();
        fs::write(dir.join("old.song.v12.bin"), b"from before").unwrap();
        let cache = SongCache::new(&dir);
        assert!(cache.has("k") && !cache.has("old"));
        let m = cache.load("k").expect("a song prepared with 0.1.0 can't be read any more");
        // In a newer form new fields may be there; what was known still is.
        assert_eq!((m.duration, m.melody, m.instrument, m.bass), (was.duration, was.melody, was.instrument, was.bass));
        assert_eq!(
            (m.drums, m.activity, m.stem_loudness, m.bass_scale),
            (was.drums, was.activity, was.stem_loudness, was.bass_scale)
        );
        let p: timbre::VoicePrint = postcard::from_bytes(include_bytes!("testdata/voice.v1.bin"))
            .expect("a voice print from 0.1.0 can't be read any more");
        assert_eq!(p.frames, vec![[7i8; timbre::COEFFS], [-3; timbre::COEFFS]]);
        let _ = fs::remove_dir_all(dir);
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
        let hit = |t: f64| Onset {
            time: t,
            strength: 1.0,
            kinds: crate::analysis::KICK,
            low: 1.0,
            mid: 0.0,
            high: 0.0,
            pan: 0.0,
        };
        let mut act = vec![0u8; 800];
        act[300..310].fill(200); // drums play around 3.0 s only
        let kept = gate_drums(vec![hit(1.0), hit(2.2), hit(2.99), hit(6.0)], &act, 0.2, 0.3);
        // The quiet hit just before belongs to the same beat.
        assert_eq!(kept.iter().map(|o| o.time).collect::<Vec<_>>(), [2.2, 2.99]);
        // A nearly silent stem keeps nothing, whatever its own activity says.
        assert!(gate_drums(vec![hit(2.99)], &act, 0.001, 0.3).is_empty());
    }

    #[test]
    fn drum_rolls_thin_to_accents_and_the_pulse() {
        let hit = |t: f64, s: f32| Onset {
            time: t,
            strength: s,
            kinds: crate::analysis::KICK,
            low: 1.0,
            mid: 0.0,
            high: 0.0,
            pan: 0.0,
        };
        // A 16th-note roll at 120 BPM (every 0.125 s) with accents on beats.
        let roll: Vec<Onset> =
            (0..32).map(|k| hit(k as f64 * 0.125, if k % 4 == 0 { 1.0 } else { 0.5 + 0.01 * k as f32 })).collect();
        let beats: Vec<f64> = (0..8).map(|k| k as f64 * 0.5).collect();
        let mut roll = roll;
        // A stronger hit 100 ms after a beat (outside its window) must not
        // steal that beat's pulse.
        roll.push(hit(1.10, 1.1));
        roll.sort_by(|a, b| a.time.total_cmp(&b.time));
        let d = accent_drums(roll, &beats);
        // Never two hits closer than 90 ms.
        assert!(
            d.windows(2).all(|w| w[1].time - w[0].time >= 0.09),
            "{:?}",
            d.iter().map(|o| o.time).collect::<Vec<_>>()
        );
        // Every beat has its accent marked as the pulse, and only those.
        let pulse: Vec<f64> = d.iter().filter(|o| o.kinds & BEAT != 0).map(|o| o.time).collect();
        assert_eq!(pulse, beats);
    }

    #[test]
    fn short_bass_bursts_go_and_bass_notes_stay() {
        let r = BASS_RATE as usize;
        let mut bass = vec![0.0f32; r * 2];
        // A 400 ms bass note at 0.2 s, an 80 ms burst at 1.2 s.
        for (k, x) in bass.iter_mut().enumerate() {
            let t = k as f32 / r as f32;
            let s = (std::f32::consts::TAU * 60.0 * t).sin();
            if (0.2..0.6).contains(&t) || (1.2..1.28).contains(&t) {
                *x = 0.5 * s;
            }
        }
        let kick = |t: f64| Onset {
            time: t,
            strength: 1.0,
            kinds: crate::analysis::KICK,
            low: 1.0,
            mid: 0.0,
            high: 0.0,
            pan: 0.0,
        };
        let mut lone = bass.clone();
        remove_bass_bursts(&mut bass, &[kick(1.2)]);
        let rms = |a: f32, b: f32| {
            let v = &bass[(a * r as f32) as usize..(b * r as f32) as usize];
            (v.iter().map(|x| x * x).sum::<f32>() / v.len() as f32).sqrt()
        };
        assert!(rms(0.25, 0.55) > 0.3, "the note stays");
        assert!(rms(1.2, 1.28) < 0.02, "the burst at a drum hit goes");
        // Without a drum hit there, the short note is a real staccato note.
        remove_bass_bursts(&mut lone, &[]);
        let v = &lone[(1.2 * r as f32) as usize..(1.28 * r as f32) as usize];
        assert!((v.iter().map(|x| x * x).sum::<f32>() / v.len() as f32).sqrt() > 0.3);
    }

    #[test]
    fn quiet_bass_is_never_removed() {
        // A soft, continuous bass line (well under the loud level) with one
        // loud note: the soft part must stay.
        let r = BASS_RATE as usize;
        let mut bass: Vec<f32> =
            (0..r * 2).map(|k| 0.05 * (std::f32::consts::TAU * 55.0 * k as f32 / r as f32).sin()).collect();
        for x in bass[r / 2..r / 2 + r / 5].iter_mut() {
            *x *= 12.0;
        }
        remove_bass_bursts(&mut bass, &[]);
        let v = &bass[(1.5 * r as f32) as usize..(1.9 * r as f32) as usize];
        let rms = (v.iter().map(|x| x * x).sum::<f32>() / v.len() as f32).sqrt();
        assert!(rms > 0.03, "{rms}");
    }

    #[test]
    fn a_fast_roll_thins_but_doubles_survive() {
        let hit = |t: f64, s: f32| Onset {
            time: t,
            strength: s,
            kinds: crate::analysis::KICK,
            low: 1.0,
            mid: 0.0,
            high: 0.0,
            pan: 0.0,
        };
        // A 32nd-note roll (every 62.5 ms) thins to about half.
        let roll: Vec<Onset> = (0..16).map(|k| hit(k as f64 * 0.0625, 0.5 + 0.03 * (k % 3) as f32)).collect();
        assert!(accent_drums(roll, &[]).len() <= 9);
        // A double 115 ms apart keeps both hits.
        let d = accent_drums(vec![hit(1.0, 0.8), hit(1.115, 1.0)], &[]);
        assert_eq!(d.len(), 2);
    }

    #[test]
    fn cache_roundtrip() {
        let dir = std::env::temp_dir().join(format!("palmsong-song-cache-{}", std::process::id()));
        let c = SongCache::new(&dir);
        let m = map_with_bass(vec![1, 2, 3], 0.3);
        assert!(!c.has("k"));
        c.store("k", &m).unwrap();
        assert!(c.has("k") && !c.has("missing"));
        assert_eq!(c.load("k"), Some(m));
        assert_eq!(c.load("missing"), None);
        let _ = fs::remove_dir_all(dir);
    }
}
