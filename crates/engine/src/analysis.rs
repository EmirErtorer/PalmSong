//! Offline analysis of a whole track, run ahead of playback.
//!
//! Streaming front end (constant memory): 48 kHz stereo in, per-hop features
//! out (band energies, spectral flux, stereo balance). The back end works on
//! those features: onset picking, kick/snare/hat classification, tempo,
//! beat tracking (dynamic programming, Ellis 2007), downbeats, energy
//! sections and drops, and loudness for auto-gain.

use std::path::Path;
use std::sync::Arc;

use rustfft::num_complex::Complex32;
use rustfft::{Fft, FftPlanner};
use serde::{Deserialize, Serialize};

use crate::decode::{DecodeError, FileDecoder};
use crate::dsp::{Biquad, Lr4};
use crate::resample::StreamResampler;

pub const ANALYSIS_VERSION: u32 = 3;
pub const RATE: u32 = 48_000;
pub const HOP: usize = 256;
pub const FFT_LEN: usize = 1024;
/// Hops per second.
pub const FPS: f64 = RATE as f64 / HOP as f64;
/// Envelopes are stored every `ENV_DECIM` hops (~46.9 Hz).
pub const ENV_DECIM: usize = 4;

pub const KICK: u8 = 1;
pub const SNARE: u8 = 2;
pub const HAT: u8 = 4;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct Onset {
    /// Seconds from the start of the track.
    pub time: f64,
    /// 0..1 overall strength.
    pub strength: f32,
    /// KICK | SNARE | HAT bit flags (0 = unclassified onset).
    pub kinds: u8,
    /// Normalised band strengths at the onset.
    pub low: f32,
    pub mid: f32,
    pub high: f32,
    /// -1 (left) .. 1 (right).
    pub pan: f32,
}

impl Onset {
    pub fn is(&self, kind: u8) -> bool {
        self.kinds & kind != 0
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Section {
    pub start: f64,
    pub end: f64,
    /// 0..1 relative energy.
    pub energy: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Analysis {
    pub version: u32,
    pub duration: f64,
    /// 90th percentile RMS of the < 120 Hz band (linear, full scale = 1).
    pub bass_loudness: f32,
    /// 90th percentile full-band RMS.
    pub loudness: f32,
    pub tempo: f32,
    pub beats: Vec<f64>,
    pub downbeats: Vec<f64>,
    pub onsets: Vec<Onset>,
    /// Envelope sample rate (Hz) for `energy` and `bass`.
    pub env_rate: f32,
    /// Full-band energy 0..1.
    pub energy: Vec<f32>,
    /// Bass energy 0..1.
    pub bass: Vec<f32>,
    pub sections: Vec<Section>,
    pub drops: Vec<f64>,
}

impl Analysis {
    /// Nothing known, with room for `onsets` hits.
    pub fn empty(onsets: usize) -> Analysis {
        Analysis {
            version: ANALYSIS_VERSION,
            duration: 0.0,
            bass_loudness: 0.0,
            loudness: 0.0,
            tempo: 0.0,
            beats: vec![],
            downbeats: vec![],
            onsets: Vec::with_capacity(onsets),
            env_rate: (FPS / ENV_DECIM as f64) as f32,
            energy: vec![],
            bass: vec![],
            sections: vec![],
            drops: vec![],
        }
    }

    pub fn energy_at(&self, t: f64) -> f32 {
        sample_env(&self.energy, self.env_rate, t)
    }

    pub fn bass_at(&self, t: f64) -> f32 {
        sample_env(&self.bass, self.env_rate, t)
    }

    /// Index of the first onset at or after `t` (binary search).
    pub fn onset_index(&self, t: f64) -> usize {
        self.onsets.partition_point(|o| o.time < t)
    }

    pub fn beat_index(&self, t: f64) -> usize {
        self.beats.partition_point(|&b| b < t)
    }
}

fn sample_env(env: &[f32], rate: f32, t: f64) -> f32 {
    if env.is_empty() || t < 0.0 {
        return 0.0;
    }
    let x = t * rate as f64;
    let i = x as usize;
    if i + 1 >= env.len() {
        return *env.last().unwrap();
    }
    let f = (x - i as f64) as f32;
    env[i] * (1.0 - f) + env[i + 1] * f
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Hop {
    pub(crate) low_e: f32,
    pub(crate) sub_e: f32,
    pub(crate) bass_e: f32,
    pub(crate) rms: f32,
    pub(crate) low_l: f32,
    pub(crate) low_r: f32,
    pub(crate) mid_flux: f32,
    pub(crate) high_flux: f32,
    pub(crate) full_flux: f32,
    pub(crate) mid_l: f32,
    pub(crate) mid_r: f32,
    pub(crate) high_l: f32,
    pub(crate) high_r: f32,
}

/// Per-channel time-domain filters.
#[derive(Clone, Copy)]
struct ChanFilters {
    low: Lr4,
    sub: Lr4,
    bass: Lr4,
}

impl ChanFilters {
    fn new() -> ChanFilters {
        let fs = RATE as f32;
        ChanFilters {
            low: Lr4::lowpass(fs, 150.0),
            sub: Lr4::lowpass(fs, 60.0),
            bass: Lr4::lowpass(fs, 120.0),
        }
    }
}

/// Streaming feature extractor.
pub struct Analyzer {
    fft: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    ring: Vec<[f32; 2]>,
    ring_pos: usize,
    since_hop: usize,
    filt: [ChanFilters; 2],
    dc: [Biquad; 2],
    acc: Hop,
    prev_logmag: Vec<f32>,
    spec: Vec<Complex32>,
    scratch: Vec<Complex32>,
    hops: Vec<Hop>,
    frames: u64,
}

impl Default for Analyzer {
    fn default() -> Self {
        Self::new()
    }
}

impl Analyzer {
    pub fn new() -> Analyzer {
        let mut planner = FftPlanner::new();
        let fft = planner.plan_fft_forward(FFT_LEN);
        let scratch = vec![Complex32::default(); fft.get_inplace_scratch_len()];
        let window = (0..FFT_LEN)
            .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / FFT_LEN as f32).cos())
            .collect();
        let dc = Biquad::highpass(RATE as f32, 15.0, std::f32::consts::FRAC_1_SQRT_2);
        Analyzer {
            fft,
            window,
            ring: vec![[0.0; 2]; FFT_LEN],
            ring_pos: 0,
            since_hop: 0,
            filt: [ChanFilters::new(), ChanFilters::new()],
            dc: [dc, dc],
            acc: Hop::default(),
            prev_logmag: vec![0.0; FFT_LEN / 2],
            spec: vec![Complex32::default(); FFT_LEN],
            scratch,
            hops: Vec::new(),
            frames: 0,
        }
    }

    /// Push interleaved stereo at 48 kHz.
    pub fn push(&mut self, stereo: &[f32]) {
        for f in stereo.as_chunks::<2>().0 {
            let l = self.dc[0].process(f[0]);
            let r = self.dc[1].process(f[1]);
            self.ring[self.ring_pos] = [l, r];
            self.ring_pos = (self.ring_pos + 1) % FFT_LEN;
            let fl = &mut self.filt[0];
            let low_l = fl.low.process(l);
            let sub_l = fl.sub.process(l);
            let bass_l = fl.bass.process(l);
            let fr = &mut self.filt[1];
            let low_r = fr.low.process(r);
            let sub_r = fr.sub.process(r);
            let bass_r = fr.bass.process(r);
            let a = &mut self.acc;
            let low_m = 0.5 * (low_l + low_r);
            let sub_m = 0.5 * (sub_l + sub_r);
            let bass_m = 0.5 * (bass_l + bass_r);
            let m = 0.5 * (l + r);
            a.low_e += low_m * low_m;
            a.sub_e += sub_m * sub_m;
            a.bass_e += bass_m * bass_m;
            a.rms += m * m;
            a.low_l += low_l * low_l;
            a.low_r += low_r * low_r;
            self.since_hop += 1;
            self.frames += 1;
            if self.since_hop == HOP {
                self.since_hop = 0;
                self.finish_hop();
            }
        }
    }

    fn finish_hop(&mut self) {
        let n = HOP as f32;
        let mut h = self.acc;
        self.acc = Hop::default();
        h.low_e /= n;
        h.sub_e /= n;
        h.bass_e /= n;
        h.rms = (h.rms / n).sqrt();
        h.low_l /= n;
        h.low_r /= n;
        // One complex FFT carries both channels: z = L + iR.
        for i in 0..FFT_LEN {
            let [l, r] = self.ring[(self.ring_pos + i) % FFT_LEN];
            let w = self.window[i];
            self.spec[i] = Complex32::new(l * w, r * w);
        }
        self.fft
            .process_with_scratch(&mut self.spec, &mut self.scratch);
        let bin_hz = RATE as f32 / FFT_LEN as f32;
        let mid_range = (150.0 / bin_hz) as usize..(2500.0 / bin_hz) as usize;
        let high_range = (5000.0 / bin_hz) as usize..(16000.0 / bin_hz) as usize;
        for k in 1..FFT_LEN / 2 {
            let z = self.spec[k];
            let zc = self.spec[FFT_LEN - k].conj();
            let xl = (z + zc) * 0.5;
            let xr = (z - zc) * Complex32::new(0.0, -0.5);
            let el = xl.norm_sqr();
            let er = xr.norm_sqr();
            let mono = ((xl + xr) * 0.5).norm();
            let lm = (1.0 + 1000.0 * mono / FFT_LEN as f32).ln();
            let d = (lm - self.prev_logmag[k]).max(0.0);
            self.prev_logmag[k] = lm;
            h.full_flux += d;
            if mid_range.contains(&k) {
                h.mid_flux += d;
                h.mid_l += el;
                h.mid_r += er;
            } else if high_range.contains(&k) {
                h.high_flux += d;
                h.high_l += el;
                h.high_r += er;
            }
        }
        self.hops.push(h);
    }

    /// Hand over the hops finished since the last call (live listening).
    pub(crate) fn take_hops(&mut self, mut f: impl FnMut(&Hop)) {
        self.hops.iter().for_each(&mut f);
        self.hops.clear();
    }

    pub fn frames(&self) -> u64 {
        self.frames
    }

    pub fn finish(self) -> Analysis {
        finish(&self.hops, self.frames)
    }
}

fn percentile(v: &[f32], p: f32) -> f32 {
    if v.is_empty() {
        return 0.0;
    }
    let mut s: Vec<f32> = v.to_vec();
    s.sort_by(f32::total_cmp);
    let i = ((s.len() - 1) as f32 * p).round() as usize;
    s[i]
}

fn moving_mean(x: &[f32], half: usize) -> Vec<f32> {
    let n = x.len();
    let mut prefix = vec![0.0f64; n + 1];
    for i in 0..n {
        prefix[i + 1] = prefix[i] + x[i] as f64;
    }
    (0..n)
        .map(|i| {
            let a = i.saturating_sub(half);
            let b = (i + half + 1).min(n);
            ((prefix[b] - prefix[a]) / (b - a) as f64) as f32
        })
        .collect()
}

/// Log-energy rise per hop: the low band's onset novelty.
fn energy_flux(e: &[f32]) -> Vec<f32> {
    let mut out = vec![0.0; e.len()];
    for i in 1..e.len() {
        let a = (1e-7 + e[i]).ln();
        // Compare with the minimum of the last two hops so slow attacks count.
        let b = (1e-7 + e[i - 1].min(e[i.saturating_sub(2)])).ln();
        out[i] = (a - b).max(0.0) * e[i].sqrt().min(1.0).powf(0.25);
    }
    out
}

/// Adaptive-threshold peak picking. Returns hop indices.
fn pick_peaks(nov: &[f32], min_gap: usize, k: f32, floor_frac: f32) -> Vec<usize> {
    let mean = moving_mean(nov, (0.15 * FPS) as usize);
    let floor = percentile(nov, 0.95) * floor_frac;
    let w = 3;
    let mut peaks = Vec::new();
    let mut last: Option<usize> = None;
    for i in w..nov.len().saturating_sub(w) {
        let v = nov[i];
        if v <= mean[i] * k + floor {
            continue;
        }
        if nov[i - w..=i + w].iter().any(|&x| x > v) {
            continue;
        }
        if let Some(l) = last
            && i - l < min_gap
        {
            if v > nov[l] {
                peaks.pop();
            } else {
                continue;
            }
        }
        peaks.push(i);
        last = Some(i);
    }
    peaks
}

fn normalise(v: &mut [f32]) {
    let s = percentile(v, 0.98).max(1e-9);
    v.iter_mut().for_each(|x| *x = (*x / s).min(1.5));
}

/// Kick, snare or hat, from the strengths in the low, mid and high band and
/// which of them has a peak.
pub(crate) fn classify(peak: [bool; 3], low: f32, mid: f32, high: f32) -> u8 {
    let mut kinds = 0u8;
    if peak[0] && low >= 0.25 && low >= 0.6 * mid.max(high * 0.7) {
        kinds |= KICK;
    }
    if peak[1] && mid >= 0.3 && high >= 0.2 && mid >= 0.7 * low {
        kinds |= SNARE;
    }
    if peak[2] && high >= 0.2 && kinds & (KICK | SNARE) == 0 && low < 0.35 {
        kinds |= HAT;
    }
    kinds
}

pub(crate) fn pan_of(l: f32, r: f32) -> f32 {
    let t = l + r;
    if t <= 1e-12 {
        0.0
    } else {
        ((r - l) / t).clamp(-1.0, 1.0)
    }
}

/// Window centre offsets so reported times line up with the true attack.
/// Time-domain bands report at the hop end; FFT bands at the window centre.
pub(crate) const LOW_LAG_S: f64 = HOP as f64 / RATE as f64 * 0.5;
pub(crate) const FFT_LAG_S: f64 = (FFT_LEN as f64 * 0.5 - HOP as f64 * 0.25) / RATE as f64;

fn finish(hops: &[Hop], frames: u64) -> Analysis {
    let duration = frames as f64 / RATE as f64;
    let n = hops.len();
    let hop_t = |i: usize| (i + 1) as f64 / FPS;
    if n < 16 {
        return Analysis {
            duration,
            ..Analysis::empty(0)
        };
    }

    // Loudness over non-silent hops.
    let audible: Vec<&Hop> = hops.iter().filter(|h| h.rms > 1e-3).collect();
    let bass_rms: Vec<f32> = audible.iter().map(|h| h.bass_e.sqrt()).collect();
    let full_rms: Vec<f32> = audible.iter().map(|h| h.rms).collect();
    let bass_loudness = percentile(&bass_rms, 0.9);
    let loudness = percentile(&full_rms, 0.9);

    // Onset novelty per band.
    let low_e: Vec<f32> = hops.iter().map(|h| h.low_e).collect();
    let mut low_nov = energy_flux(&low_e);
    let mut mid_nov: Vec<f32> = hops.iter().map(|h| h.mid_flux).collect();
    let mut high_nov: Vec<f32> = hops.iter().map(|h| h.high_flux).collect();
    let mut full_nov: Vec<f32> = hops.iter().map(|h| h.full_flux).collect();
    // Remove slow trends from the spectral flux bands.
    for v in [&mut mid_nov, &mut high_nov, &mut full_nov] {
        let m = moving_mean(v, (0.05 * FPS) as usize);
        for (x, mm) in v.iter_mut().zip(m) {
            *x = (*x - mm * 0.5).max(0.0);
        }
    }
    normalise(&mut low_nov);
    normalise(&mut mid_nov);
    normalise(&mut high_nov);
    normalise(&mut full_nov);

    let gap = (0.06 * FPS) as usize;
    let low_p = pick_peaks(&low_nov, (0.1 * FPS) as usize, 1.8, 0.1);
    let mid_p = pick_peaks(&mid_nov, gap, 1.6, 0.08);
    let high_p = pick_peaks(&high_nov, (0.05 * FPS) as usize, 1.5, 0.08);

    // Merge band peaks that are within ~16 ms into one onset.
    let mut all: Vec<(usize, u8)> = low_p
        .iter()
        .map(|&i| (i, 0u8))
        .chain(mid_p.iter().map(|&i| (i, 1)))
        .chain(high_p.iter().map(|&i| (i, 2)))
        .collect();
    all.sort();
    let merge = 3usize;
    let mut groups: Vec<Vec<(usize, u8)>> = Vec::new();
    for p in all {
        match groups.last_mut() {
            Some(g) if p.0 - g[0].0 <= merge => g.push(p),
            _ => groups.push(vec![p]),
        }
    }
    let at = |v: &[f32], i: usize| -> f32 {
        let a = i.saturating_sub(2);
        let b = (i + 3).min(v.len());
        v[a..b].iter().cloned().fold(0.0, f32::max)
    };
    let mut onsets = Vec::new();
    for g in groups {
        let has = |b: u8| g.iter().find(|p| p.1 == b).map(|p| p.0);
        let li = has(0);
        let mi = has(1);
        let hi = has(2);
        let i0 = g[0].0;
        let low = li.map_or(at(&low_nov, i0) * 0.5, |i| low_nov[i]);
        let mid = mi.map_or(at(&mid_nov, i0) * 0.5, |i| mid_nov[i]);
        let high = hi.map_or(at(&high_nov, i0) * 0.5, |i| high_nov[i]);
        let kinds = classify([li.is_some(), mi.is_some(), hi.is_some()], low, mid, high);
        // Time: prefer the band that defines the event.
        let time = if let Some(i) = li.filter(|_| kinds & KICK != 0) {
            hop_t(i) - LOW_LAG_S
        } else {
            let i = mi.or(hi).unwrap_or(i0);
            hop_t(i) - FFT_LAG_S
        }
        .max(0.0);
        let hh = &hops[i0.min(n - 1)];
        let pan = if kinds & KICK != 0 {
            pan_of(hh.low_l, hh.low_r)
        } else if kinds & SNARE != 0 {
            pan_of(hh.mid_l, hh.mid_r)
        } else {
            pan_of(hh.high_l, hh.high_r)
        };
        let strength = (low.max(mid).max(high) / 1.2).clamp(0.0, 1.0);
        onsets.push(Onset {
            time,
            strength,
            kinds,
            low,
            mid,
            high,
            pan,
        });
    }

    demote_weak(&mut onsets, KICK, |o| o.low, 0.5);
    demote_weak(&mut onsets, SNARE, |o| o.mid.min(o.high * 1.5), 0.45);
    demote_weak(&mut onsets, HAT, |o| o.high, 0.4);

    // Tempo from the autocorrelation of the combined novelty.
    let combined: Vec<f32> = (0..n)
        .map(|i| low_nov[i] * 1.0 + mid_nov[i] * 0.5 + full_nov[i] * 0.3)
        .collect();
    let mean = moving_mean(&combined, FPS as usize);
    let beat_nov: Vec<f32> = combined
        .iter()
        .zip(&mean)
        .map(|(c, m)| (c - m).max(0.0))
        .collect();
    let (tempo, period) = estimate_tempo(&beat_nov);
    let beat_frames = if period > 0.0 {
        track_beats(&beat_nov, period)
    } else {
        Vec::new()
    };
    // Beat novelty mixes time-domain and FFT bands; use the average lag.
    let beat_lag = 0.5 * (LOW_LAG_S + FFT_LAG_S);
    let beats: Vec<f64> = beat_frames
        .iter()
        .map(|&i| (hop_t(i) - beat_lag).max(0.0))
        .collect();

    // Downbeats: the bar phase with the most bass energy right after the beat
    // (energy, not flux, so accents count).
    let low_rms: Vec<f32> = hops.iter().map(|h| h.low_e.sqrt()).collect();
    let mut phase_score = [0.0f32; 4];
    for (k, &bf) in beat_frames.iter().enumerate() {
        let b = (bf + 6).min(n);
        let peak = low_rms[bf.min(n - 1)..b]
            .iter()
            .cloned()
            .fold(0.0, f32::max);
        phase_score[k % 4] += peak;
    }
    let phase = (0..4)
        .max_by(|&a, &b| phase_score[a].total_cmp(&phase_score[b]))
        .unwrap_or(0);
    let downbeats: Vec<f64> = beats.iter().skip(phase).step_by(4).copied().collect();

    // Envelopes.
    let dec = |f: &dyn Fn(&Hop) -> f32| -> Vec<f32> {
        hops.chunks(ENV_DECIM)
            .map(|c| c.iter().map(f).sum::<f32>() / c.len() as f32)
            .collect()
    };
    let mut energy = dec(&|h| h.rms);
    let mut bass = dec(&|h| h.low_e.sqrt());
    let env_rate = (FPS / ENV_DECIM as f64) as f32;
    for v in [&mut energy, &mut bass] {
        let s = percentile(v, 0.98).max(1e-6);
        v.iter_mut().for_each(|x| *x = (*x / s).min(1.0));
    }

    let (sections, drops) = find_sections(&energy, env_rate, &downbeats, duration);

    Analysis {
        version: ANALYSIS_VERSION,
        duration,
        bass_loudness,
        loudness,
        tempo,
        beats,
        downbeats,
        onsets,
        env_rate,
        energy,
        bass,
        sections,
        drops,
    }
}

/// Dense mixes produce many small low-band rises (bass notes, pads). Keep a
/// class label only where the onset is strong relative to its neighbours of
/// the same class within ±1 s.
fn demote_weak(onsets: &mut [Onset], kind: u8, key: impl Fn(&Onset) -> f32, frac: f32) {
    let idx: Vec<usize> = (0..onsets.len()).filter(|&i| onsets[i].is(kind)).collect();
    let vals: Vec<(f64, f32)> = idx
        .iter()
        .map(|&i| (onsets[i].time, key(&onsets[i])))
        .collect();
    let mut lo = 0;
    let mut hi = 0;
    for (j, &i) in idx.iter().enumerate() {
        let t = vals[j].0;
        while vals[lo].0 < t - 1.0 {
            lo += 1;
        }
        while hi < vals.len() && vals[hi].0 <= t + 1.0 {
            hi += 1;
        }
        let local_max = vals[lo..hi].iter().map(|v| v.1).fold(0.0f32, f32::max);
        if vals[j].1 < frac * local_max {
            onsets[i].kinds &= !kind;
        }
    }
}

/// Returns (bpm, period in hops). Log-Gaussian tempo prior around 120 BPM.
fn estimate_tempo(nov: &[f32]) -> (f32, f64) {
    let min_lag = (60.0 * FPS / 210.0) as usize;
    let max_lag = (60.0 * FPS / 55.0) as usize;
    if nov.len() < max_lag * 3 {
        return (0.0, 0.0);
    }
    let energy: f32 = nov.iter().map(|x| x * x).sum();
    if energy <= 1e-9 {
        return (0.0, 0.0);
    }
    let ac = |lag: usize| -> f32 {
        let mut s = 0.0f32;
        for i in lag..nov.len() {
            s += nov[i] * nov[i - lag];
        }
        s / (nov.len() - lag) as f32
    };
    let top = (max_lag * 2 + 2).min(nov.len() / 2);
    let raw: Vec<f32> = (0..=top)
        .map(|l| if l < min_lag - 1 { 0.0 } else { ac(l) })
        .collect();
    let l0 = 60.0 * FPS / 120.0;
    let mut best = (0usize, 0.0f32);
    for lag in min_lag..=max_lag {
        let oct = (lag as f64 / l0).log2();
        let w = (-0.5 * (oct / 0.9).powi(2)).exp() as f32;
        // Reward lags whose double also correlates (metrical support).
        let support = raw.get(lag * 2).copied().unwrap_or(0.0) * 0.5;
        let s = (raw[lag] + support) * w;
        if s > best.1 {
            best = (lag, s);
        }
    }
    let lag = best.0;
    if lag == 0 {
        return (0.0, 0.0);
    }
    // Parabolic refinement.
    let (a, b, c) = (raw[lag - 1], raw[lag], raw[lag + 1]);
    let denom = a - 2.0 * b + c;
    let delta = if denom.abs() > 1e-12 {
        (0.5 * (a - c) / denom).clamp(-0.5, 0.5)
    } else {
        0.0
    };
    let period = lag as f64 + delta as f64;
    ((60.0 * FPS / period) as f32, period)
}

/// Dynamic-programming beat tracker (Ellis, "Beat Tracking by Dynamic
/// Programming", 2007). Returns hop indices.
fn track_beats(nov: &[f32], period: f64) -> Vec<usize> {
    let n = nov.len();
    let tightness = 300.0f32;
    let mut score = vec![0.0f32; n];
    let mut back = vec![usize::MAX; n];
    let lo = (period * 0.5).round() as usize;
    let hi = (period * 2.0).round() as usize;
    for t in 0..n {
        let mut best = 0.0f32;
        let mut arg = usize::MAX;
        if t >= lo {
            let first = t.saturating_sub(hi);
            for (prev, &sp) in score.iter().enumerate().take(t - lo + 1).skip(first) {
                let d = ((t - prev) as f64 / period).ln() as f32;
                let s = sp - tightness * d * d;
                if arg == usize::MAX || s > best {
                    best = s;
                    arg = prev;
                }
            }
        }
        score[t] = nov[t]
            + if arg == usize::MAX {
                0.0
            } else {
                best.max(0.0)
            };
        back[t] = if best > 0.0 { arg } else { usize::MAX };
    }
    // Start from the best score in the last period.
    let tail = n.saturating_sub(period.ceil() as usize);
    let mut t = (tail..n)
        .max_by(|&a, &b| score[a].total_cmp(&score[b]))
        .unwrap_or(n - 1);
    let mut beats = vec![t];
    while back[t] != usize::MAX {
        t = back[t];
        beats.push(t);
    }
    beats.reverse();
    // Extend backwards over a quiet intro at the same period.
    let first = beats[0];
    let mut extra = Vec::new();
    let mut f = first as f64 - period;
    while f >= 0.0 {
        extra.push(f.round() as usize);
        f -= period;
    }
    extra.reverse();
    let mut out = extra;
    out.extend(beats);
    out
}

/// Bar-level energy sections and drops (a loud bar after a quieter run).
fn find_sections(
    energy: &[f32],
    env_rate: f32,
    downbeats: &[f64],
    duration: f64,
) -> (Vec<Section>, Vec<f64>) {
    let bounds: Vec<f64> = if downbeats.len() >= 8 {
        downbeats.to_vec()
    } else {
        // No reliable meter: 2 s blocks.
        (0..(duration / 2.0) as usize)
            .map(|i| i as f64 * 2.0)
            .collect()
    };
    let bar_e: Vec<f32> = bounds
        .iter()
        .enumerate()
        .map(|(i, &s)| {
            let e = bounds.get(i + 1).copied().unwrap_or(duration);
            let a = (s * env_rate as f64) as usize;
            let b = ((e * env_rate as f64) as usize).min(energy.len());
            if b > a {
                energy[a..b].iter().sum::<f32>() / (b - a) as f32
            } else {
                0.0
            }
        })
        .collect();
    let max_e = bar_e.iter().cloned().fold(0.0f32, f32::max).max(1e-6);
    let mut drops = Vec::new();
    for i in 4..bar_e.len() {
        let before = bar_e[i - 4..i].iter().sum::<f32>() / 4.0;
        let now = bar_e[i];
        let next = bar_e.get(i + 1).copied().unwrap_or(now);
        if now > 1.5 * before && now > 0.6 * max_e && next > 0.5 * max_e && before < 0.6 * max_e {
            if drops.last().is_some_and(|&d: &f64| bounds[i] - d < 8.0) {
                continue;
            }
            drops.push(bounds[i]);
        }
    }
    // Sections: merge consecutive bars of similar energy.
    let mut sections: Vec<Section> = Vec::new();
    for (i, &e) in bar_e.iter().enumerate() {
        let start = bounds[i];
        let end = bounds.get(i + 1).copied().unwrap_or(duration);
        let rel = e / max_e;
        match sections.last_mut() {
            Some(s) if (s.energy - rel).abs() < 0.2 => {
                let len_old = s.end - s.start;
                let len_new = end - start;
                s.energy = ((s.energy as f64 * len_old + rel as f64 * len_new)
                    / (len_old + len_new)) as f32;
                s.end = end;
            }
            _ => sections.push(Section {
                start,
                end,
                energy: rel,
            }),
        }
    }
    (sections, drops)
}

/// Decode, resample to 48 kHz and analyse a whole file. `progress` gets 0..1.
pub fn analyze_file(path: &Path, mut progress: impl FnMut(f32)) -> Result<Analysis, DecodeError> {
    let mut dec = FileDecoder::open(path)?;
    let total = dec.info.frames.unwrap_or(0).max(1) as f32;
    let mut rs = StreamResampler::new(dec.info.sample_rate, RATE, 2);
    let mut an = Analyzer::new();
    let (mut music, mut haptic, mut out) = (Vec::new(), Vec::new(), Vec::new());
    let mut last_report = 0.0;
    while dec.next_stereo(&mut music, &mut haptic)?.is_some() {
        out.clear();
        // Analyse the haptic feed: it has LFE folded in for multichannel.
        rs.process(&haptic, &mut out);
        an.push(&out);
        let p = (dec.position() as f32 / total).min(1.0);
        if p - last_report > 0.02 {
            progress(p);
            last_report = p;
        }
    }
    out.clear();
    rs.finish(&mut out);
    an.push(&out);
    progress(1.0);
    Ok(an.finish())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::testsignals::kick;

    const R: f32 = RATE as f32;

    fn secs(t: f64) -> usize {
        (t * RATE as f64) as usize
    }

    /// Snare: band-limited noise burst with a 190 Hz body.
    fn snare(out: &mut [[f32; 2]], start: usize, gain: f32) {
        let mut seed = 12345u32 ^ start as u32;
        let mut bp = Biquad::bandpass(R, 3000.0, 0.7);
        for i in 0..secs(0.12) {
            let Some(o) = out.get_mut(start + i) else {
                break;
            };
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let noise = (seed >> 9) as f32 / (1u32 << 23) as f32 * 2.0 - 1.0;
            let t = i as f32 / R;
            let env = (-t / 0.04).exp();
            let s = (bp.process(noise) * 1.5 + (std::f32::consts::TAU * 190.0 * t).sin() * 0.5)
                * env
                * gain;
            o[0] += s;
            o[1] += s;
        }
    }

    fn hat(out: &mut [[f32; 2]], start: usize, gain: f32) {
        let mut seed = 777u32 ^ start as u32;
        let mut hp = Biquad::highpass(R, 8000.0, 0.7);
        for i in 0..secs(0.04) {
            let Some(o) = out.get_mut(start + i) else {
                break;
            };
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let noise = (seed >> 9) as f32 / (1u32 << 23) as f32 * 2.0 - 1.0;
            let env = (-(i as f32 / R) / 0.012).exp();
            let s = hp.process(noise) * env * gain;
            o[0] += s;
            o[1] += s;
        }
    }

    pub(crate) struct Track {
        pub(crate) audio: Vec<[f32; 2]>,
        pub(crate) kicks: Vec<f64>,
        pub(crate) snares: Vec<f64>,
        pub(crate) hats: Vec<f64>,
    }

    /// Four-on-the-floor kick, snare on 2 and 4, hats on the off-beats.
    pub(crate) fn drum_track(bpm: f64, bars: usize, offset: f64) -> Track {
        let beat = 60.0 / bpm;
        let len = offset + bars as f64 * 4.0 * beat + 1.0;
        let mut audio = vec![[0.0f32; 2]; secs(len)];
        let (mut kicks, mut snares, mut hats) = (vec![], vec![], vec![]);
        for b in 0..bars * 4 {
            let t = offset + b as f64 * beat;
            kick(&mut audio, secs(t), 0.8, 0.0);
            kicks.push(t);
            if b % 4 == 1 || b % 4 == 3 {
                snare(&mut audio, secs(t), 0.5);
                snares.push(t);
            }
            let th = t + beat / 2.0;
            hat(&mut audio, secs(th), 0.35);
            hats.push(th);
        }
        Track {
            audio,
            kicks,
            snares,
            hats,
        }
    }

    fn analyse(audio: &[[f32; 2]]) -> Analysis {
        let mut a = Analyzer::new();
        let flat: Vec<f32> = audio.iter().flatten().copied().collect();
        for c in flat.chunks(4096) {
            a.push(c);
        }
        a.finish()
    }

    /// (recall, precision, mean abs error s) of detected vs truth within tol.
    pub(crate) fn score(det: &[f64], truth: &[f64], tol: f64) -> (f64, f64, f64) {
        let mut hit = 0;
        let mut err = 0.0;
        for &t in truth {
            if let Some(d) = det.iter().map(|&d| (d - t).abs()).min_by(f64::total_cmp)
                && d <= tol
            {
                hit += 1;
                err += d;
            }
        }
        let tp_det = det
            .iter()
            .filter(|&&d| truth.iter().any(|&t| (d - t).abs() <= tol))
            .count();
        (
            hit as f64 / truth.len().max(1) as f64,
            tp_det as f64 / det.len().max(1) as f64,
            if hit > 0 { err / hit as f64 } else { 1.0 },
        )
    }

    #[test]
    fn click_tracks_give_the_right_tempo() {
        for &bpm in &[90.0, 100.0, 120.0, 128.0, 140.0] {
            let t = drum_track(bpm, 16, 0.37);
            let a = analyse(&t.audio);
            assert!(
                (a.tempo as f64 - bpm).abs() < 1.5,
                "{bpm} BPM detected as {}",
                a.tempo
            );
        }
    }

    #[test]
    fn beats_land_on_the_kicks() {
        let t = drum_track(120.0, 16, 0.25);
        let a = analyse(&t.audio);
        let (recall, precision, err) = score(&a.beats, &t.kicks, 0.03);
        assert!(
            recall > 0.9 && precision > 0.9,
            "recall {recall} precision {precision}"
        );
        assert!(err < 0.015, "mean beat error {err}");
    }

    #[test]
    fn downbeat_is_the_bar_start() {
        // Accent the bar start so the downbeat is unambiguous.
        let mut t = drum_track(120.0, 12, 0.5);
        for bar in 0..12 {
            kick(&mut t.audio, secs(0.5 + bar as f64 * 2.0), 0.6, 0.0);
        }
        let a = analyse(&t.audio);
        let truth: Vec<f64> = (0..12).map(|b| 0.5 + b as f64 * 2.0).collect();
        let (recall, _, _) = score(&a.downbeats, &truth, 0.04);
        assert!(
            recall > 0.8,
            "downbeat recall {recall}: {:?}",
            &a.downbeats[..4]
        );
    }

    #[test]
    fn kick_snare_hat_are_classified() {
        let t = drum_track(110.0, 12, 0.3);
        let a = analyse(&t.audio);
        let of = |k: u8| -> Vec<f64> {
            a.onsets
                .iter()
                .filter(|o| o.is(k))
                .map(|o| o.time)
                .collect()
        };
        let (kr, kp, ke) = score(&of(KICK), &t.kicks, 0.025);
        let (sr, sp, _) = score(&of(SNARE), &t.snares, 0.025);
        let (hr, hp, _) = score(&of(HAT), &t.hats, 0.025);
        assert!(kr > 0.9 && kp > 0.85, "kick recall {kr} precision {kp}");
        assert!(ke < 0.01, "kick timing error {ke}");
        assert!(sr > 0.85 && sp > 0.8, "snare recall {sr} precision {sp}");
        assert!(hr > 0.85 && hp > 0.8, "hat recall {hr} precision {hp}");
    }

    #[test]
    fn drop_after_quiet_build_is_found() {
        // 8 quiet bars (hats only), then 8 loud bars with kick and bass.
        let bpm = 128.0;
        let beat = 60.0 / bpm;
        let bar = beat * 4.0;
        let mut audio = vec![[0.0f32; 2]; secs(16.0 * bar + 1.0)];
        for b in 0..64 {
            let t = b as f64 * beat;
            hat(&mut audio, secs(t + beat / 2.0), 0.15);
            if b < 32 {
                kick(&mut audio, secs(t), 0.12, 0.0);
            } else {
                kick(&mut audio, secs(t), 0.9, 0.0);
                for i in 0..secs(beat * 0.9) {
                    let s = (std::f32::consts::TAU * 50.0 * i as f32 / R).sin() * 0.4;
                    if let Some(o) = audio.get_mut(secs(t) + i) {
                        o[0] += s;
                        o[1] += s;
                    }
                }
            }
        }
        let a = analyse(&audio);
        let drop_t = 8.0 * bar;
        assert!(
            a.drops.iter().any(|&d| (d - drop_t).abs() < bar * 0.6),
            "drops {:?}, expected near {drop_t}",
            a.drops
        );
    }

    #[test]
    fn panned_kick_reports_pan() {
        let mut audio = vec![[0.0f32; 2]; secs(6.0)];
        for b in 0..10 {
            kick(&mut audio, secs(0.3 + b as f64 * 0.5), 0.8, 0.8);
        }
        let a = analyse(&audio);
        let kicks: Vec<&Onset> = a.onsets.iter().filter(|o| o.is(KICK)).collect();
        assert!(kicks.len() >= 8);
        // pan 0.8 in kick() attenuates the left side: positive (right) pan.
        assert!(
            kicks.iter().all(|o| o.pan > 0.3),
            "{:?}",
            kicks.iter().map(|o| o.pan).collect::<Vec<_>>()
        );
    }

    #[test]
    fn silence_is_harmless() {
        let a = analyse(&vec![[0.0; 2]; secs(5.0)]);
        assert!(a.onsets.is_empty());
        assert_eq!(a.bass_loudness, 0.0);
    }
}
