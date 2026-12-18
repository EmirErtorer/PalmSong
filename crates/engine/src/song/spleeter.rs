//! Stem separation with Deezer's Spleeter (4 stems), run through ONNX Runtime.
//!
//! Spleeter works on the spectrum: four small networks (one per stem) each
//! guess how loud their stem is at every frequency and moment. Those guesses
//! become soft masks that always add up to one, and each mask is laid over
//! the song's own spectrum. So the four stems add back up to the song, and
//! the phase is the song's own.
//!
//! The transform is the one the networks were trained on: periodic Hann
//! window of 4096 samples, hop 1024, at 44.1 kHz. The networks see the lowest
//! 1536 of the 2049 frequency bins (up to 16.5 kHz, Spleeter's "16 kHz"
//! setup); above that each frame's average mask is used. They take 512
//! frames (about 12 s) at a time, as Spleeter itself does.
//!
//! The song goes through 512 frames at a time and finished samples are
//! handed on in order, so memory stays small whatever the song's length.

use std::sync::Arc;

use anyhow::{Result, bail};
use ort::session::Session;
use ort::value::Tensor;
use rustfft::num_complex::Complex32;
use rustfft::{Fft, FftPlanner};

use super::stems::RATE;

const N_FFT: usize = 4096;
const HOP: usize = 1024;
/// Frequency bins of the transform.
const BINS: usize = N_FFT / 2 + 1;
/// Bins the networks model.
pub const NET_BINS: usize = 1536;
/// Frames per network run.
const T: usize = 512;
/// Zeros before the song, so its first samples are covered by full windows.
const PAD: usize = N_FFT - HOP;
const EPS: f32 = 1e-10;

/// The networks in the order they're loaded: the order of the model files.
pub const STEMS: [&str; 4] = ["vocals", "drums", "bass", "other"];
/// Where each network's stem goes in the output frame (drums, bass, other,
/// vocals; see `stems::STEM_NAMES`).
const SLOT: [usize; 4] = [3, 0, 1, 2];

const _: () = assert!(RATE == 44_100);

/// Periodic Hann window.
fn window() -> Vec<f32> {
    (0..N_FFT).map(|n| 0.5 - 0.5 * (std::f64::consts::TAU * n as f64 / N_FFT as f64).cos() as f32).collect()
}

struct Transforms {
    fwd: Arc<dyn Fft<f32>>,
    inv: Arc<dyn Fft<f32>>,
    buf: Vec<Complex32>,
    scratch: Vec<Complex32>,
}

impl Transforms {
    fn new() -> Transforms {
        let mut p = FftPlanner::new();
        let fwd = p.plan_fft_forward(N_FFT);
        let inv = p.plan_fft_inverse(N_FFT);
        let n = fwd.get_inplace_scratch_len().max(inv.get_inplace_scratch_len());
        Transforms { fwd, inv, buf: vec![Complex32::default(); N_FFT], scratch: vec![Complex32::default(); n] }
    }

    /// Spectrum (the first `BINS` bins) of one windowed frame.
    fn forward(&mut self, frame: impl Iterator<Item = f32>, w: &[f32], out: &mut [Complex32]) {
        for ((b, x), w) in self.buf.iter_mut().zip(frame).zip(w) {
            *b = Complex32::new(x * w, 0.0);
        }
        self.fwd.process_with_scratch(&mut self.buf, &mut self.scratch);
        out.copy_from_slice(&self.buf[..BINS]);
    }

    /// Real signal of one frame from its half spectrum (unnormalised by the
    /// FFT; the caller divides by `N_FFT`).
    fn inverse(&mut self, spec: &[Complex32]) -> &[Complex32] {
        self.buf[..BINS].copy_from_slice(spec);
        for (b, s) in self.buf[BINS..].iter_mut().zip(spec[1..BINS - 1].iter().rev()) {
            *b = s.conj();
        }
        self.buf[0].im = 0.0;
        self.buf[BINS - 1].im = 0.0;
        self.inv.process_with_scratch(&mut self.buf, &mut self.scratch);
        &self.buf
    }
}

/// Run the four networks over a song. `sink` gets finished frames of
/// `[drums L, drums R, bass L, bass R, other L, other R, vocals L, vocals R]`
/// in order; `cancelled` is asked between network runs.
pub fn separate_streaming(
    nets: &mut [Session; 4],
    mix: &[Vec<f32>; 2],
    cancelled: impl Fn() -> bool,
    sink: impl FnMut(&[[f32; 8]]),
    progress: impl FnMut(f32),
) -> Result<()> {
    let run = |k: usize, mag: &[f32], out: &mut Vec<f32>| -> Result<()> {
        let input = Tensor::from_array(([2usize, 1, T, NET_BINS], mag.to_vec()))?;
        let outputs = nets[k].run(ort::inputs!["x" => input])?;
        let (shape, y) = outputs["y"].try_extract_tensor::<f32>()?;
        let dims: Vec<i64> = shape.iter().copied().collect();
        if dims != [2, 1, T as i64, NET_BINS as i64] {
            bail!("unexpected Spleeter output shape {dims:?}");
        }
        out.clear();
        out.extend_from_slice(y);
        Ok(())
    };
    separate_with(run, mix, cancelled, sink, progress)
}

/// The separation around the networks: `run(stem, magnitudes, out)` puts
/// one network's estimate for a split (same layout as the input) in `out`.
fn separate_with(
    mut run: impl FnMut(usize, &[f32], &mut Vec<f32>) -> Result<()>,
    mix: &[Vec<f32>; 2],
    cancelled: impl Fn() -> bool,
    mut sink: impl FnMut(&[[f32; 8]]),
    mut progress: impl FnMut(f32),
) -> Result<()> {
    let len = mix[0].len();
    if len == 0 {
        return Ok(());
    }
    let frames = (PAD + len).div_ceil(HOP);
    let splits = frames.div_ceil(T);
    let w = window();
    let mut tf = Transforms::new();
    // Padded input sample j (song sample j - PAD).
    let at = |c: usize, j: usize| -> f32 { if j >= PAD && j - PAD < len { mix[c][j - PAD] } else { 0.0 } };

    // One split's spectrum per channel, the networks' input and the masks.
    let mut spec = vec![vec![Complex32::default(); T * BINS]; 2];
    let mut mag = vec![0.0f32; 2 * T * NET_BINS];
    let mut est: Vec<Vec<f32>> = vec![Vec::new(); 4];
    let mut y = Vec::new();
    let mut broken = 0usize;
    let mut stem_spec = vec![Complex32::default(); BINS];
    let mut inv_total = vec![0.0f32; NET_BINS];
    // Overlap-add: padded samples from `base` on, per output channel (8),
    // and the summed squared window.
    let span = T * HOP + N_FFT;
    let mut acc = vec![[0.0f32; 8]; span];
    let mut wsum = vec![0.0f32; span];
    let mut base = 0usize;
    let mut block: Vec<[f32; 8]> = Vec::with_capacity(T * HOP);
    let mut emitted = 0usize;

    for s in 0..splits {
        let f0 = s * T;
        let n = (frames - f0).min(T);
        // Spectrum and magnitudes of this split (silent frames past the end).
        mag.fill(0.0);
        for c in 0..2 {
            for f in 0..n {
                let start = (f0 + f) * HOP;
                let out = &mut spec[c][f * BINS..(f + 1) * BINS];
                tf.forward((start..start + N_FFT).map(|j| at(c, j)), &w, out);
                let m = &mut mag[(c * T + f) * NET_BINS..(c * T + f + 1) * NET_BINS];
                for (m, z) in m.iter_mut().zip(out.iter()) {
                    *m = z.norm();
                }
            }
        }
        // The four networks.
        for k in 0..4 {
            if cancelled() {
                return Err(super::stems::Cancelled.into());
            }
            run(k, &mag, &mut y)?;
            est[k].clear();
            // A broken value must not wipe out every stem through the mask's
            // sum: it counts as no sound from that network.
            let before = broken;
            est[k].extend(y.iter().map(|v| {
                if v.is_finite() {
                    v * v
                } else {
                    broken += 1;
                    0.0
                }
            }));
            if broken > before && before == 0 {
                log::warn!("Spleeter's {} network gave broken values, counting them as silence", STEMS[k]);
            }
            progress((s as f32 + (k + 1) as f32 / 4.0) / splits as f32);
        }
        // Masks, applied to the song's spectrum, and back to sound.
        for (c, side) in spec.iter().enumerate() {
            for f in 0..n {
                let row = (c * T + f) * NET_BINS;
                let sp = &side[f * BINS..(f + 1) * BINS];
                let t0 = (f0 + f) * HOP - base;
                for (b, t) in inv_total.iter_mut().enumerate() {
                    *t = 1.0 / ((0..4).map(|q| est[q][row + b]).sum::<f32>() + EPS);
                }
                for k in 0..4 {
                    let mut mean = 0.0f32;
                    for b in 0..NET_BINS {
                        let m = (est[k][row + b] + EPS / 4.0) * inv_total[b];
                        mean += m;
                        stem_spec[b] = sp[b] * m;
                    }
                    let mean = mean / NET_BINS as f32;
                    for b in NET_BINS..BINS {
                        stem_spec[b] = sp[b] * mean;
                    }
                    let ch = 2 * SLOT[k] + c;
                    let y = tf.inverse(&stem_spec);
                    for i in 0..N_FFT {
                        acc[t0 + i][ch] += y[i].re / N_FFT as f32 * w[i];
                    }
                }
                if c == 0 {
                    for i in 0..N_FFT {
                        wsum[t0 + i] += w[i] * w[i];
                    }
                }
            }
        }
        // Samples before the next split's first frame are final.
        let last = s + 1 == splits;
        let done_to = if last { PAD + len } else { (f0 + T) * HOP };
        block.clear();
        for j in base..done_to {
            if j < PAD {
                continue;
            }
            let ws = wsum[j - base];
            let g = if ws > 1e-8 { 1.0 / ws } else { 0.0 };
            let mut fr = acc[j - base];
            for v in fr.iter_mut() {
                *v *= g;
            }
            block.push(fr);
        }
        sink(&block);
        emitted += block.len();
        if last {
            break;
        }
        // Slide the overlap-add buffers.
        let shift = done_to - base;
        acc.copy_within(shift.., 0);
        wsum.copy_within(shift.., 0);
        let keep = span - shift;
        acc[keep..].fill([0.0; 8]);
        wsum[keep..].fill(0.0);
        base = done_to;
    }
    debug_assert_eq!(emitted, len);
    progress(1.0);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stems_add_up_to_the_song_across_splits() {
        // Fake networks (each favours other bins) over a song of three
        // splits and an odd length: the masks add up to one, so the stems
        // must add up to the song, sample for sample, in order.
        let len = 2 * T * HOP + 12_345;
        let song: [Vec<f32>; 2] = std::array::from_fn(|c| {
            (0..len)
                .map(|i| ((i as f32 * (0.01 + 0.003 * c as f32)).sin() + (i as f32 * 0.21).cos() * 0.3) * 0.4)
                .collect()
        });
        let run = |k: usize, mag: &[f32], out: &mut Vec<f32>| -> Result<()> {
            out.clear();
            out.extend(mag.iter().enumerate().map(|(i, m)| m * (1.0 + ((i / 7 + k * 3) % 5) as f32)));
            Ok(())
        };
        let mut got: Vec<[f32; 8]> = Vec::new();
        let mut last = 0.0;
        separate_with(run, &song, || false, |b| got.extend_from_slice(b), |p| last = p).unwrap();
        assert_eq!(got.len(), len);
        assert_eq!(last, 1.0);
        let mut worst = 0.0f32;
        for (i, f) in got.iter().enumerate() {
            for c in 0..2 {
                let sum: f32 = (0..4).map(|s| f[2 * s + c]).sum();
                worst = worst.max((sum - song[c][i]).abs());
            }
        }
        assert!(worst < 1e-4, "{worst}");
        // The fake networks really split it: no stem is the whole song.
        let energy = |s: usize| got.iter().map(|f| f[2 * s] * f[2 * s]).sum::<f32>();
        let total: f32 = song[0].iter().map(|v| v * v).sum();
        assert!((0..4).all(|s| energy(s) < 0.8 * total && energy(s) > 0.0));
    }

    #[test]
    fn a_cancelled_split_stops() {
        let song: [Vec<f32>; 2] = [vec![0.1; 50_000], vec![0.1; 50_000]];
        let run = |_: usize, mag: &[f32], out: &mut Vec<f32>| -> Result<()> {
            out.clear();
            out.extend_from_slice(mag);
            Ok(())
        };
        let r = separate_with(run, &song, || true, |_| {}, |_| {});
        assert!(r.unwrap_err().is::<super::super::stems::Cancelled>());
    }

    #[test]
    fn the_transform_round_trips() {
        // Masks of one: the spectrum alone must give the signal back.
        let w = window();
        let mut tf = Transforms::new();
        let x: Vec<f32> = (0..N_FFT * 6).map(|i| ((i as f32 * 0.013).sin() + (i as f32 * 0.31).cos()) * 0.3).collect();
        let mut out = vec![0.0f32; x.len()];
        let mut ws = vec![0.0f32; x.len()];
        let mut spec = vec![Complex32::default(); BINS];
        for f in 0..(x.len() - N_FFT) / HOP + 1 {
            let s = f * HOP;
            tf.forward(x[s..s + N_FFT].iter().copied(), &w, &mut spec);
            let y = tf.inverse(&spec);
            for i in 0..N_FFT {
                out[s + i] += y[i].re / N_FFT as f32 * w[i];
                ws[s + i] += w[i] * w[i];
            }
        }
        // Fully covered samples (four overlapping frames).
        for i in N_FFT..x.len() - N_FFT {
            assert!((out[i] / ws[i] - x[i]).abs() < 1e-4, "{i}: {} vs {}", out[i] / ws[i], x[i]);
        }
    }
}
