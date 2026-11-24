//! Melody tracking on the vocal stem: probabilistic YIN (pYIN, Mauch and
//! Dixon 2014), then note segmentation.
//!
//! Stage 1 runs YIN on each 10 ms frame and turns the dips of the cumulative
//! mean normalised difference into pitch candidates with probabilities,
//! weighting many thresholds by a Beta(2, 18) prior. Stage 2 is a hidden
//! Markov model over 20-cent pitch bins, each voiced or unvoiced, decoded with
//! Viterbi: it keeps the line smooth, rejects octave jumps and decides where
//! the voice is singing. The vocal stem's own loudness feeds the voicing so
//! quiet bleed from other instruments isn't read as singing.
//!
//! The constants follow librosa's `pyin` defaults except for the 20-cent
//! resolution (librosa uses 10), which halves the decoding work without
//! losing anything the hands could feel.

use std::sync::Arc;

use rustfft::num_complex::Complex32;
use rustfft::{Fft, FftPlanner};
use serde::{Deserialize, Serialize};

/// Frames per second of every melody array.
pub const FRAME_RATE: f32 = 100.0;
/// Lowest and highest pitch tracked (Hz): C2 to about C#6.
pub const FMIN: f32 = 65.0;
pub const FMAX: f32 = 1100.0;
const BINS_PER_SEMITONE: usize = 5;
const FRAME_LEN: usize = 2048;
const WIN_LEN: usize = 1024;
const FFT_LEN: usize = 4096;
const N_THRESHOLDS: usize = 100;
const BETA_A: f64 = 2.0;
const BETA_B: f64 = 18.0;
const BOLTZMANN: f32 = 2.0;
const NO_TROUGH_PROB: f32 = 0.01;
/// Fastest pitch movement allowed between frames (octaves per second).
const MAX_OCTAVES_PER_S: f32 = 35.92;
const SWITCH_PROB: f32 = 0.01;
/// Voicing fades in between these levels (dB below the vocal's loud level).
const GATE_LO_DB: f32 = -42.0;
const GATE_HI_DB: f32 = -30.0;

/// A sung note.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct Note {
    pub start: f64,
    pub end: f64,
    /// MIDI pitch (60 = middle C), fractional: the note's median.
    pub midi: f32,
    /// 0..1 loudness relative to the song's loud singing.
    pub level: f32,
    /// True when the voice attacked this note (a new syllable or a jump
    /// after silence), false when it glided or stepped into it legato.
    pub attack: bool,
}

/// The melody line of a song.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Melody {
    /// Per frame (`FRAME_RATE`): MIDI pitch, 0 where nobody sings.
    pub midi: Vec<f32>,
    /// Per frame: 0..1 vocal loudness relative to the loud parts.
    pub level: Vec<f32>,
    pub notes: Vec<Note>,
    /// Singing range: 10th and 90th percentile of note pitch, by duration.
    /// Backing vocals and ad-libs an octave up (a few seconds in a song)
    /// stay outside it, so the lead voice keeps the full tactile spread.
    pub low: f32,
    pub high: f32,
}

impl Melody {
    /// Fraction of frames where the voice sings.
    pub fn voiced_fraction(&self) -> f32 {
        if self.midi.is_empty() {
            return 0.0;
        }
        self.midi.iter().filter(|&&m| m > 0.0).count() as f32 / self.midi.len() as f32
    }

    /// Index of the first note ending after `t`.
    pub fn note_index(&self, t: f64) -> usize {
        self.notes.partition_point(|n| n.end <= t)
    }

    /// Pitch at `t` (MIDI, 0 when unvoiced), linearly interpolated between
    /// voiced frames.
    pub fn midi_at(&self, t: f64) -> f32 {
        let x = t * FRAME_RATE as f64;
        if x < 0.0 {
            return 0.0;
        }
        let i = x as usize;
        let (Some(&a), Some(&b)) = (self.midi.get(i), self.midi.get(i + 1)) else {
            return 0.0;
        };
        if a <= 0.0 || b <= 0.0 {
            return a.max(0.0);
        }
        let f = (x - i as f64) as f32;
        a + (b - a) * f
    }

    pub fn level_at(&self, t: f64) -> f32 {
        let x = t * FRAME_RATE as f64;
        if x < 0.0 {
            return 0.0;
        }
        let i = x as usize;
        let (Some(&a), Some(&b)) = (self.level.get(i), self.level.get(i + 1)) else {
            return 0.0;
        };
        let f = (x - i as f64) as f32;
        a + (b - a) * f
    }
}

pub fn hz_to_midi(f: f32) -> f32 {
    69.0 + 12.0 * (f / 440.0).log2()
}

pub fn midi_to_hz(m: f32) -> f32 {
    440.0 * 2f32.powf((m - 69.0) / 12.0)
}

/// Regularised incomplete beta function I_x(a, b) for integer-friendly
/// parameters, by numerical integration (only used once, for the prior).
fn beta_cdf(x: f64, a: f64, b: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let pdf = |t: f64| t.powf(a - 1.0) * (1.0 - t).powf(b - 1.0);
    let n = 2000;
    let integrate = |hi: f64| {
        // Simpson's rule.
        let h = hi / n as f64;
        let mut s = pdf(0.0) + pdf(hi);
        for k in 1..n {
            let w = if k % 2 == 1 { 4.0 } else { 2.0 };
            s += w * pdf(k as f64 * h);
        }
        s * h / 3.0
    };
    integrate(x) / integrate(1.0)
}

/// Probability mass of each of the `N_THRESHOLDS` thresholds.
fn threshold_prior() -> (Vec<f32>, Vec<f32>) {
    let thresholds: Vec<f64> = (0..=N_THRESHOLDS)
        .map(|i| i as f64 / N_THRESHOLDS as f64)
        .collect();
    let cdf: Vec<f64> = thresholds.iter().map(|&t| beta_cdf(t, BETA_A, BETA_B)).collect();
    let probs = cdf.windows(2).map(|w| (w[1] - w[0]) as f32).collect();
    let upper = thresholds[1..].iter().map(|&t| t as f32).collect();
    (upper, probs)
}

/// Pitch candidates of one frame: (frequency, probability).
type Candidates = Vec<(f32, f32)>;

struct Yin {
    fft: Arc<dyn Fft<f32>>,
    buf: Vec<Complex32>,
    scratch: Vec<Complex32>,
    tau_min: usize,
    tau_max: usize,
    rate: f32,
    thresholds: Vec<f32>,
    beta: Vec<f32>,
    cmnd: Vec<f32>,
}

impl Yin {
    fn new(rate: f32) -> Yin {
        let mut planner = FftPlanner::new();
        let fft = planner.plan_fft_forward(FFT_LEN);
        let scratch = vec![Complex32::default(); fft.get_inplace_scratch_len()];
        let tau_min = (rate / FMAX).floor() as usize;
        let tau_max = ((rate / FMIN).ceil() as usize).min(FRAME_LEN - WIN_LEN);
        let (thresholds, beta) = threshold_prior();
        Yin {
            fft,
            buf: vec![Complex32::default(); FFT_LEN],
            scratch,
            tau_min,
            tau_max,
            rate,
            thresholds,
            beta,
            cmnd: vec![0.0; tau_max + 2],
        }
    }

    /// Cumulative mean normalised difference of `frame` (FRAME_LEN samples).
    fn difference(&mut self, frame: &[f32]) {
        // r(tau) = sum_{j < W} x[j] x[j + tau] by FFT correlation. Both
        // sequences ride in one complex FFT: z = a + i b.
        for (k, z) in self.buf.iter_mut().enumerate() {
            let a = if k < WIN_LEN { frame[k] } else { 0.0 };
            let b = if k < FRAME_LEN { frame[k] } else { 0.0 };
            *z = Complex32::new(a, b);
        }
        self.fft.process_with_scratch(&mut self.buf, &mut self.scratch);
        // Separate A and B, form conj(A) * B, and inverse transform with a
        // forward FFT of the conjugate.
        let n = FFT_LEN;
        let z = self.buf.clone();
        for k in 0..n {
            let zk = z[k];
            let zn = z[(n - k) % n].conj();
            let a = (zk + zn) * 0.5;
            let b = (zk - zn) * Complex32::new(0.0, -0.5);
            self.buf[k] = (a.conj() * b).conj();
        }
        self.fft.process_with_scratch(&mut self.buf, &mut self.scratch);
        let inv = 1.0 / n as f32;
        // Energy terms by running sums.
        let e0: f32 = frame[..WIN_LEN].iter().map(|x| x * x).sum();
        let mut e_tau = e0;
        self.cmnd[0] = 1.0;
        let mut running = 0.0f32;
        for tau in 1..=self.tau_max {
            let out = frame[tau - 1];
            let inn = frame[tau - 1 + WIN_LEN];
            e_tau += inn * inn - out * out;
            let r = self.buf[tau].re * inv; // conj of the result: real part unchanged
            let d = (e0 + e_tau - 2.0 * r).max(0.0);
            running += d;
            self.cmnd[tau] = if running > 0.0 {
                d * tau as f32 / running
            } else {
                1.0
            };
        }
    }

    /// pYIN stage 1 on one frame.
    fn candidates(&mut self, frame: &[f32]) -> Candidates {
        self.difference(frame);
        let lo = self.tau_min.max(1);
        let hi = self.tau_max;
        let c = &self.cmnd;
        // Troughs (local minima) inside the search range.
        let mut troughs: Vec<usize> = Vec::new();
        for tau in lo..hi {
            let left = c[tau - 1];
            let right = c[tau + 1];
            if c[tau] < left && c[tau] <= right {
                troughs.push(tau);
            }
        }
        if troughs.is_empty() {
            return Vec::new();
        }
        let global = *troughs
            .iter()
            .min_by(|a, b| c[**a].total_cmp(&c[**b]))
            .unwrap();
        let nt = troughs.len();
        let mut probs = vec![0.0f32; nt];
        let norm = |n: usize| {
            let l = BOLTZMANN;
            (1.0 - (-l).exp()) / (1.0 - (-l * n as f32).exp())
        };
        for (thr, &beta) in self.thresholds.iter().zip(&self.beta) {
            // Troughs below this threshold, in order: the first gets the most
            // weight (Boltzmann over their positions).
            let below: Vec<usize> = (0..nt).filter(|&k| c[troughs[k]] < *thr).collect();
            if below.is_empty() {
                // No dip below the threshold: a little mass on the global min.
                let g = troughs.iter().position(|&t| t == global).unwrap();
                probs[g] += NO_TROUGH_PROB * beta;
                continue;
            }
            let z = norm(below.len());
            for (pos, &k) in below.iter().enumerate() {
                probs[k] += beta * z * (-BOLTZMANN * pos as f32).exp();
            }
        }
        troughs
            .iter()
            .zip(&probs)
            .filter(|(_, p)| **p > 1e-6)
            .map(|(&tau, &p)| {
                // Parabolic interpolation for sub-sample lag.
                let (a, b, cc) = (c[tau - 1], c[tau], c[tau + 1]);
                let den = a - 2.0 * b + cc;
                let shift = if den.abs() > 1e-9 {
                    (0.5 * (a - cc) / den).clamp(-1.0, 1.0)
                } else {
                    0.0
                };
                (self.rate / (tau as f32 + shift), p)
            })
            .collect()
    }
}

/// Short-time RMS per frame (centred on the frame time).
fn frame_rms(x: &[f32], hop: usize, frames: usize) -> Vec<f32> {
    let half = WIN_LEN / 2;
    (0..frames)
        .map(|f| {
            let c = f * hop;
            let a = c.saturating_sub(half);
            let b = (c + half).min(x.len());
            if b <= a {
                return 0.0;
            }
            (x[a..b].iter().map(|v| v * v).sum::<f32>() / (b - a) as f32).sqrt()
        })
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

fn smoothstep(lo: f32, hi: f32, x: f32) -> f32 {
    let t = ((x - lo) / (hi - lo)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Track the melody of a mono vocal signal at `rate` Hz.
pub fn track(x: &[f32], rate: u32, mut progress: impl FnMut(f32)) -> Melody {
    let rate_f = rate as f32;
    let hop = (rate_f / FRAME_RATE).round() as usize;
    let frames = x.len().div_ceil(hop.max(1));
    if frames == 0 {
        return Melody::default();
    }
    // Levels and the voicing gate.
    let rms = frame_rms(x, hop, frames);
    let loud = percentile(&rms, 0.95).max(1e-6);
    let level: Vec<f32> = rms.iter().map(|r| (r / loud).min(1.0)).collect();
    let gate: Vec<f32> = rms
        .iter()
        .map(|r| {
            let db = 20.0 * (r / loud).max(1e-9).log10();
            smoothstep(GATE_LO_DB, GATE_HI_DB, db)
        })
        .collect();

    // Stage 1: candidates per frame.
    let mut yin = Yin::new(rate_f);
    let mut frame = vec![0.0f32; FRAME_LEN];
    let mut cands: Vec<Candidates> = Vec::with_capacity(frames);
    for (f, &g) in gate.iter().enumerate() {
        // Frame centred on the frame time, zero-padded at the edges.
        let start = (f * hop) as isize - (WIN_LEN / 2) as isize;
        for (k, v) in frame.iter_mut().enumerate() {
            let i = start + k as isize;
            *v = if i >= 0 && (i as usize) < x.len() { x[i as usize] } else { 0.0 };
        }
        cands.push(if g > 0.0 { yin.candidates(&frame) } else { Vec::new() });
        if f % 2000 == 0 {
            progress(0.7 * f as f32 / frames as f32);
        }
    }

    // Stage 2: HMM over pitch bins x {voiced, unvoiced}.
    let n_bins = (12.0 * BINS_PER_SEMITONE as f32 * (FMAX / FMIN).log2()).ceil() as usize + 1;
    let bin_of = |f: f32| -> Option<usize> {
        let b = (12.0 * BINS_PER_SEMITONE as f32 * (f / FMIN).log2()).round();
        (b >= 0.0 && (b as usize) < n_bins).then_some(b as usize)
    };
    let max_step = ((MAX_OCTAVES_PER_S * 12.0 / FRAME_RATE).round() as usize).max(1)
        * BINS_PER_SEMITONE;
    // Triangular transition weights over [-max_step, max_step], normalised.
    let tri: Vec<f32> = (0..=2 * max_step)
        .map(|k| (max_step + 1) as f32 - (k as f32 - max_step as f32).abs())
        .collect();
    let tri_sum: f32 = tri.iter().sum();
    let log_tri: Vec<f32> = tri.iter().map(|w| (w / tri_sum).ln()).collect();
    let log_stay = (1.0 - SWITCH_PROB).ln();
    let log_switch = SWITCH_PROB.ln();

    let n_states = 2 * n_bins; // [0, n_bins): voiced, [n_bins, 2n): unvoiced
    let mut obs = vec![0.0f32; n_states];
    let mut prev = vec![(1.0 / n_states as f32).ln(); n_states];
    let mut cur = vec![0.0f32; n_states];
    let mut back: Vec<u16> = vec![0; frames * n_states];
    for f in 0..frames {
        // Observation probabilities.
        obs.iter_mut().for_each(|o| *o = 0.0);
        let mut voiced_p = 0.0f32;
        for &(freq, p) in &cands[f] {
            if let Some(b) = bin_of(freq) {
                obs[b] += p;
                voiced_p += p;
            }
        }
        let g = gate[f];
        let scale = if voiced_p > 0.0 { (voiced_p.min(1.0) * g) / voiced_p } else { 0.0 };
        let voiced_p = voiced_p.min(1.0) * g;
        for o in obs[..n_bins].iter_mut() {
            *o *= scale;
        }
        let un = (1.0 - voiced_p) / n_bins as f32;
        for o in obs[n_bins..].iter_mut() {
            *o = un;
        }
        // Viterbi step. Voiced bin b can come from voiced bins near b (stay
        // voiced) or from the unvoiced copy of those bins (switch on); same
        // for unvoiced, with the voicing roles swapped.
        let bk = &mut back[f * n_states..(f + 1) * n_states];
        for b in 0..n_bins {
            let lo = b.saturating_sub(max_step);
            let hi = (b + max_step).min(n_bins - 1);
            let (mut bv, mut bvi) = (f32::NEG_INFINITY, 0usize);
            let (mut bu, mut bui) = (f32::NEG_INFINITY, 0usize);
            for s in lo..=hi {
                let w = log_tri[s + max_step - b];
                let from_v = prev[s] + w;
                let from_u = prev[n_bins + s] + w;
                // Into voiced b.
                let a = from_v + log_stay;
                if a > bv {
                    bv = a;
                    bvi = s;
                }
                let a = from_u + log_switch;
                if a > bv {
                    bv = a;
                    bvi = n_bins + s;
                }
                // Into unvoiced b.
                let a = from_u + log_stay;
                if a > bu {
                    bu = a;
                    bui = n_bins + s;
                }
                let a = from_v + log_switch;
                if a > bu {
                    bu = a;
                    bui = s;
                }
            }
            cur[b] = bv + obs[b].max(1e-30).ln();
            bk[b] = bvi as u16;
            cur[n_bins + b] = bu + obs[n_bins + b].max(1e-30).ln();
            bk[n_bins + b] = bui as u16;
        }
        // Renormalise to keep numbers in range.
        let m = cur.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        for (p, c) in prev.iter_mut().zip(&cur) {
            *p = c - m;
        }
        if f % 2000 == 0 {
            progress(0.7 + 0.25 * f as f32 / frames as f32);
        }
    }
    // Backtrack.
    let mut state = (0..n_states)
        .max_by(|a, b| prev[*a].total_cmp(&prev[*b]))
        .unwrap();
    let mut path = vec![0usize; frames];
    for f in (0..frames).rev() {
        path[f] = state;
        state = back[f * n_states + state] as usize;
    }
    let bin_midi = |b: usize| hz_to_midi(FMIN) + b as f32 / BINS_PER_SEMITONE as f32;
    let mut midi: Vec<f32> = path
        .iter()
        .map(|&s| if s < n_bins { bin_midi(s) } else { 0.0 })
        .collect();
    // Refine each voiced frame to its nearest candidate (sub-bin accuracy).
    for (f, m) in midi.iter_mut().enumerate() {
        if *m > 0.0 {
            let best = cands[f]
                .iter()
                .map(|&(fr, _)| hz_to_midi(fr))
                .min_by(|a, b| (a - *m).abs().total_cmp(&(b - *m).abs()));
            if let Some(c) = best
                && (c - *m).abs() < 0.5
            {
                *m = c;
            }
        }
    }
    clean_contour(&mut midi);
    let mut notes = segment(&midi, &level);
    prune_outliers(&mut notes, &mut midi);
    let (low, high) = range(&notes);
    progress(1.0);
    Melody {
        midi,
        level,
        notes,
        low,
        high,
    }
}

/// Remove voiced runs shorter than 50 ms and median-filter each run over
/// 5 frames, which removes one-frame glitches but keeps vibrato and steps.
fn clean_contour(midi: &mut [f32]) {
    let n = midi.len();
    let mut i = 0;
    while i < n {
        if midi[i] <= 0.0 {
            i += 1;
            continue;
        }
        let mut j = i;
        while j < n && midi[j] > 0.0 {
            j += 1;
        }
        if j - i < 5 {
            midi[i..j].iter_mut().for_each(|m| *m = 0.0);
        } else {
            let run = midi[i..j].to_vec();
            for k in 0..run.len() {
                let a = k.saturating_sub(2);
                let b = (k + 3).min(run.len());
                let mut w = run[a..b].to_vec();
                w.sort_by(|x, y| x.total_cmp(y));
                midi[i + k] = w[w.len() / 2];
            }
        }
        i = j;
    }
}

/// Split the contour into notes. A note ends where the voice stops, where
/// the pitch settles on a new value (more than 0.7 semitone from the note's
/// running median for 40 ms or more), or at a re-attack (the vocal level
/// dips and rises again by 6 dB within 80 ms, a new syllable).
fn segment(midi: &[f32], level: &[f32]) -> Vec<Note> {
    let dt = 1.0 / FRAME_RATE as f64;
    let n = midi.len();
    let mut notes = Vec::new();
    let mut i = 0;
    while i < n {
        if midi[i] <= 0.0 {
            i += 1;
            continue;
        }
        let mut j = i;
        while j < n && midi[j] > 0.0 {
            j += 1;
        }
        // Voiced run [i, j): find boundaries inside it.
        let mut cuts = vec![i];
        let mut k = i;
        let mut start = i;
        while k < j {
            let med = median(&midi[start..=k]);
            // Pitch change that holds for 4 frames.
            let held = k + 4 <= j && (k..k + 4).all(|q| (midi[q] - med).abs() > 0.7);
            // Re-attack: level 6 dB under the recent peak, then back up.
            let reattack = k > start + 6 && {
                let peak = level[k.saturating_sub(8)..k].iter().copied().fold(0.0, f32::max);
                let dip = level[k];
                let next = level[k..(k + 8).min(j)].iter().copied().fold(0.0, f32::max);
                let local_min = level[k - 3..(k + 4).min(j)]
                    .iter()
                    .copied()
                    .fold(f32::MAX, f32::min);
                dip < peak * 0.5 && next > dip * 2.0 && dip <= local_min
            };
            if (held || reattack) && k - start >= 6 {
                cuts.push(k);
                start = k;
            }
            k += 1;
        }
        cuts.push(j);
        for (w, c) in cuts.windows(2).enumerate() {
            let (a, b) = (c[0], c[1]);
            if b <= a {
                continue;
            }
            let pitch = median(&midi[a..b]);
            let lvl = level[a..b].iter().copied().fold(0.0, f32::max);
            notes.push(Note {
                start: a as f64 * dt,
                end: b as f64 * dt,
                midi: pitch,
                level: lvl,
                // The first note of a run is an attack; later ones are
                // attacks only if they came from a re-attack (level dip).
                attack: w == 0 || level[a] < 0.6 * level[a.saturating_sub(5)..a].iter().copied().fold(0.0, f32::max),
            });
        }
        i = j;
    }
    // Merge notes shorter than 60 ms into the neighbour closest in pitch.
    let mut k = 0;
    while k < notes.len() {
        if notes[k].end - notes[k].start < 0.06 && notes.len() > 1 {
            let prev_ok = k > 0 && (notes[k].start - notes[k - 1].end).abs() < 1e-6;
            let next_ok = k + 1 < notes.len() && (notes[k + 1].start - notes[k].end).abs() < 1e-6;
            let target = match (prev_ok, next_ok) {
                (true, true) => {
                    if (notes[k - 1].midi - notes[k].midi).abs()
                        <= (notes[k + 1].midi - notes[k].midi).abs()
                    {
                        Some(k - 1)
                    } else {
                        Some(k + 1)
                    }
                }
                (true, false) => Some(k - 1),
                (false, true) => Some(k + 1),
                _ => None,
            };
            match target {
                Some(t) if t < k => {
                    notes[t].end = notes[k].end;
                    notes.remove(k);
                    continue;
                }
                Some(t) => {
                    notes[t].start = notes[k].start;
                    notes[t].attack |= notes[k].attack;
                    notes.remove(k);
                    continue;
                }
                None => {
                    // An isolated blip: drop it.
                    notes.remove(k);
                    continue;
                }
            }
        }
        k += 1;
    }
    // Join legato neighbours less than half a semitone apart: that's one
    // note with a wobble, not two.
    let mut k = 1;
    while k < notes.len() {
        let (a, b) = (notes[k - 1], notes[k]);
        if !b.attack && (b.start - a.end).abs() < 1e-6 && (b.midi - a.midi).abs() < 0.5 {
            let (da, db) = (a.end - a.start, b.end - b.start);
            notes[k - 1].midi = ((a.midi as f64 * da + b.midi as f64 * db) / (da + db)) as f32;
            notes[k - 1].end = b.end;
            notes[k - 1].level = a.level.max(b.level);
            notes.remove(k);
        } else {
            k += 1;
        }
    }
    notes
}

/// Remove notes that aren't the singer: bass or other instruments leaking
/// into the vocal stem show up as short dives far below (or jumps far
/// above) the line that come straight back, and as notes far under the
/// voice's range. Their frames are cleared from the contour too.
fn prune_outliers(notes: &mut Vec<Note>, midi: &mut [f32]) {
    if notes.len() < 3 {
        return;
    }
    let (low, _) = range(notes);
    let touching = |a: &Note, b: &Note| (b.start - a.end).abs() < 0.08;
    let mut drop = vec![false; notes.len()];
    for k in 0..notes.len() {
        let n = notes[k];
        // An excursion: short, more than 9 semitones from both neighbours on
        // the same side, while the neighbours are close to each other.
        if k > 0 && k + 1 < notes.len() && n.end - n.start < 0.4 {
            let (a, b) = (notes[k - 1], notes[k + 1]);
            if touching(&a, &n) && touching(&n, &b) {
                let da = n.midi - a.midi;
                let db = n.midi - b.midi;
                if da.abs() > 9.0 && db.abs() > 9.0 && da.signum() == db.signum() && (a.midi - b.midi).abs() < 5.0 {
                    drop[k] = true;
                }
            }
        }
        // Far under the voice's own range: an instrument, not the singer.
        if n.midi < low - 9.0 {
            drop[k] = true;
        }
    }
    let dt = 1.0 / FRAME_RATE as f64;
    let mut k = 0;
    notes.retain(|n| {
        let keep = !drop[k];
        k += 1;
        if !keep {
            let a = (n.start / dt).round() as usize;
            let b = ((n.end / dt).round() as usize).min(midi.len());
            if a < b {
                midi[a..b].iter_mut().for_each(|m| *m = 0.0);
            }
        }
        keep
    });
}

fn median(v: &[f32]) -> f32 {
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.total_cmp(b));
    s[s.len() / 2]
}

/// Make an instrument line sustained. Pitch tracking on brass or string
/// chords hops between the chord's notes, which breaks the line into short
/// fragments with gaps; felt as is, that's stutters and pauses that aren't
/// in the music. Gaps under 250 ms are bridged (the earlier note holds),
/// fragments under 150 ms join the neighbour closest in pitch, and only a
/// note after a real rest (250 ms or more) counts as an attack.
pub fn sustain(mel: &mut Melody) {
    const GAP: f64 = 0.25;
    const SHORT: f64 = 0.15;
    let dt = 1.0 / FRAME_RATE as f64;
    let notes = &mut mel.notes;
    // Bridge short gaps.
    for k in 1..notes.len() {
        let gap = notes[k].start - notes[k - 1].end;
        if gap < GAP {
            if gap > 0.0 {
                let a = (notes[k - 1].end / dt).round() as usize;
                let b = ((notes[k].start / dt).round() as usize).min(mel.midi.len());
                let m = notes[k - 1].midi;
                if a < b {
                    mel.midi[a..b].iter_mut().for_each(|x| *x = m);
                }
                notes[k - 1].end = notes[k].start;
            }
            notes[k].attack = false;
        } else {
            notes[k].attack = true;
        }
    }
    if let Some(n) = notes.first_mut() {
        n.attack = true;
    }
    // Fold short fragments into their closest touching neighbour.
    let mut k = 0;
    while k < notes.len() {
        if notes[k].end - notes[k].start < SHORT && notes.len() > 1 {
            let touches_prev = k > 0 && (notes[k].start - notes[k - 1].end).abs() < 1e-6;
            let touches_next = k + 1 < notes.len() && (notes[k + 1].start - notes[k].end).abs() < 1e-6;
            let into_prev = match (touches_prev, touches_next) {
                (true, true) => {
                    (notes[k - 1].midi - notes[k].midi).abs() <= (notes[k + 1].midi - notes[k].midi).abs()
                }
                (true, false) => true,
                (false, true) => false,
                _ => {
                    k += 1;
                    continue;
                }
            };
            let n = notes.remove(k);
            if into_prev {
                notes[k - 1].end = n.end;
                k -= 1;
            } else {
                notes[k].start = n.start;
                notes[k].attack |= n.attack;
            }
            continue;
        }
        k += 1;
    }
    // Keep the contour in line with the merged notes.
    for n in notes.iter() {
        let a = (n.start / dt).round() as usize;
        let b = ((n.end / dt).round() as usize).min(mel.midi.len());
        for x in mel.midi[a.min(b)..b].iter_mut() {
            if *x <= 0.0 || (*x - n.midi).abs() > 2.0 {
                *x = n.midi;
            }
        }
    }
}

/// 10th and 90th percentile of note pitch, weighted by duration.
fn range(notes: &[Note]) -> (f32, f32) {
    if notes.is_empty() {
        return (0.0, 0.0);
    }
    let mut v: Vec<(f32, f64)> = notes.iter().map(|n| (n.midi, n.end - n.start)).collect();
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    let total: f64 = v.iter().map(|x| x.1).sum();
    let at = |p: f64| {
        let mut acc = 0.0;
        for &(m, d) in &v {
            acc += d;
            if acc >= p * total {
                return m;
            }
        }
        v.last().unwrap().0
    };
    (at(0.1), at(0.9))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: u32 = 44_100;

    /// A voice-like tone: harmonics with falling amplitude, a slight
    /// vibrato, a soft attack per note, and a little noise.
    fn sing(notes: &[(f32, f32, f32)], vibrato: f32) -> Vec<f32> {
        // (start s, end s, midi); silence between.
        let end = notes.iter().map(|n| n.1).fold(0.0, f32::max) + 0.3;
        let mut x = vec![0.0f32; (end * SR as f32) as usize];
        let mut seed = 12345u32;
        for &(a, b, m) in notes {
            let f0 = midi_to_hz(m);
            let mut phase = 0.0f32;
            let i0 = (a * SR as f32) as usize;
            let i1 = (b * SR as f32) as usize;
            for (k, out) in x[i0..i1].iter_mut().enumerate() {
                let t = k as f32 / SR as f32;
                let f = f0 * 2f32.powf(vibrato / 12.0 * (std::f32::consts::TAU * 5.5 * t).sin());
                phase += std::f32::consts::TAU * f / SR as f32;
                let env = (t / 0.03).min(1.0) * ((b - a - t) / 0.03).clamp(0.0, 1.0);
                let mut s = 0.0;
                for h in 1..=8 {
                    s += (phase * h as f32).sin() / (h as f32).powf(1.2);
                }
                *out += 0.3 * env * s;
            }
        }
        for v in x.iter_mut() {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            *v += ((seed >> 9) as f32 / (1u32 << 23) as f32 - 0.5) * 0.002;
        }
        x
    }

    #[test]
    fn beta_prior_sums_to_one() {
        let (_, p) = threshold_prior();
        let s: f32 = p.iter().sum();
        assert!((s - 1.0).abs() < 1e-3, "{s}");
    }

    #[test]
    fn steady_tones_are_tracked_to_within_a_few_cents() {
        for m in [45.0f32, 52.0, 60.0, 67.0, 76.0, 84.0] {
            let x = sing(&[(0.1, 1.1, m)], 0.0);
            let mel = track(&x, SR, |_| {});
            let mid: Vec<f32> = mel.midi[30..90].to_vec();
            assert!(mid.iter().all(|&v| v > 0.0), "midi {m}: unvoiced frames");
            let err = mid.iter().map(|v| (v - m).abs()).fold(0.0, f32::max);
            assert!(err < 0.1, "midi {m}: worst error {err} semitones");
        }
    }

    #[test]
    fn a_melody_becomes_the_right_notes() {
        // C4 D4 E4 G4, rest, A3 with vibrato: like a sung phrase.
        let truth = [
            (0.2, 0.6, 60.0),
            (0.6, 1.0, 62.0),
            (1.0, 1.4, 64.0),
            (1.4, 2.0, 67.0),
            (2.4, 3.0, 57.0),
        ];
        let x = sing(&truth, 0.3);
        let mel = track(&x, SR, |_| {});
        assert_eq!(mel.notes.len(), truth.len(), "{:#?}", mel.notes);
        for (n, t) in mel.notes.iter().zip(&truth) {
            assert!((n.midi - t.2).abs() < 0.35, "{n:?} vs {t:?}");
            assert!((n.start - t.0 as f64).abs() < 0.05, "{n:?} vs {t:?}");
        }
        assert!(mel.notes[0].attack && mel.notes[4].attack);
        assert!((mel.low - 57.0).abs() < 0.5 && (mel.high - 67.0).abs() < 0.5);
    }

    #[test]
    fn bass_bleed_dives_and_low_notes_are_removed() {
        // A phrase around C4 with a short dive two octaves down in the
        // middle (bass leaking into the vocal stem) and a long low note.
        let note = |s: f64, e: f64, m: f32| Note { start: s, end: e, midi: m, level: 1.0, attack: false };
        let mut notes = vec![
            note(0.0, 0.5, 60.0),
            note(0.5, 1.0, 62.0),
            note(1.0, 1.2, 38.0), // dive
            note(1.2, 1.7, 61.0),
            note(1.7, 2.2, 64.0),
            note(2.5, 2.9, 40.0), // far under the range (a few % of the singing)
            note(2.9, 5.0, 62.0),
            note(5.0, 7.0, 60.0),
        ];
        let mut midi = vec![60.0f32; 700];
        prune_outliers(&mut notes, &mut midi);
        let kept: Vec<f32> = notes.iter().map(|n| n.midi).collect();
        assert_eq!(kept, vec![60.0, 62.0, 61.0, 64.0, 62.0, 60.0]);
        assert_eq!(midi[110], 0.0);
        assert_eq!(midi[270], 0.0);
        assert_eq!(midi[50], 60.0);
        // A real leap that stays (an octave jump into a long note) is kept.
        let mut notes = vec![note(0.0, 0.5, 60.0), note(0.5, 1.5, 72.0), note(1.5, 2.0, 71.0)];
        let mut midi = vec![60.0f32; 200];
        prune_outliers(&mut notes, &mut midi);
        assert_eq!(notes.len(), 3);
    }

    #[test]
    fn instrument_lines_become_sustained() {
        let note = |s: f64, e: f64, m: f32| Note { start: s, end: e, midi: m, level: 1.0, attack: true };
        let mut mel = Melody {
            midi: vec![0.0; 400],
            level: vec![1.0; 400],
            // A horn line broken by chord hopping: a fragment, small gaps.
            notes: vec![
                note(0.0, 0.5, 55.0),
                note(0.6, 0.68, 62.0), // 80 ms fragment after a 100 ms gap
                note(0.68, 1.2, 56.0),
                note(1.3, 2.0, 57.0),  // 100 ms gap: bridged, no new attack
                note(2.5, 3.0, 55.0),  // after a real rest: an attack
            ],
            low: 55.0,
            high: 57.0,
        };
        sustain(&mut mel);
        let spans: Vec<(f64, f64, bool)> = mel.notes.iter().map(|n| (n.start, n.end, n.attack)).collect();
        // The fragment joins the next note (closer in pitch); the gaps are
        // bridged without new attacks; the note after the rest attacks.
        assert_eq!(
            spans,
            vec![(0.0, 0.6, true), (0.6, 1.3, false), (1.3, 2.0, false), (2.5, 3.0, true)],
            "{:#?}",
            mel.notes
        );
        // The bridged gap is filled in the contour too.
        assert!(mel.midi[55] > 0.0 && mel.midi[125] > 0.0 && mel.midi[220] == 0.0);
    }

    #[test]
    fn silence_and_noise_are_unvoiced() {
        let x = vec![0.0f32; SR as usize];
        let mel = track(&x, SR, |_| {});
        assert_eq!(mel.voiced_fraction(), 0.0);
        let mut seed = 7u32;
        let noise: Vec<f32> = (0..SR)
            .map(|_| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                ((seed >> 9) as f32 / (1u32 << 23) as f32 - 0.5) * 0.5
            })
            .collect();
        let mel = track(&noise, SR, |_| {});
        assert!(mel.voiced_fraction() < 0.1, "{}", mel.voiced_fraction());
    }

    #[test]
    fn weak_fundamental_does_not_jump_an_octave() {
        // Fundamental 10x weaker than the 2nd harmonic: YIN should still
        // find the true period.
        let f0 = 150.0f32;
        let x: Vec<f32> = (0..SR)
            .map(|i| {
                let t = i as f32 / SR as f32;
                let w = std::f32::consts::TAU * f0 * t;
                0.03 * w.sin() + 0.3 * (2.0 * w).sin() + 0.2 * (3.0 * w).sin() + 0.1 * (4.0 * w).sin()
            })
            .collect();
        let mel = track(&x, SR, |_| {});
        let m = median(&mel.midi[20..80]);
        assert!((m - hz_to_midi(f0)).abs() < 0.3, "{m} vs {}", hz_to_midi(f0));
    }

    #[test]
    fn midi_at_interpolates_and_respects_silence() {
        let mel = Melody {
            midi: vec![0.0, 60.0, 62.0, 0.0],
            level: vec![0.0, 1.0, 1.0, 0.0],
            ..Default::default()
        };
        assert!((mel.midi_at(0.015) - 61.0).abs() < 1e-4);
        assert_eq!(mel.midi_at(0.005), 0.0);
        assert_eq!(mel.midi_at(10.0), 0.0);
    }
}
