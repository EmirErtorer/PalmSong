//! The colour of the voice over time: mel cepstra of the voice part, ten a
//! second, so that lines sung by different people can be told apart (see
//! `voices`). Kept in its own file beside the song map, so maps made before
//! it stay readable; a song prepared again gets one.

use std::sync::Arc;

use rustfft::{Fft, FftPlanner, num_complex::Complex32};
use serde::{Deserialize, Serialize};

/// Frames a second.
pub const RATE: f32 = 10.0;
/// Cepstral coefficients kept (c1 up; c0 is loudness, which says nothing
/// about who sings).
pub const COEFFS: usize = 12;
const WINDOW: usize = 2048;
const BANDS: usize = 40;
const LOW_HZ: f32 = 80.0;
const HIGH_HZ: f32 = 8000.0;
/// Stored as i8: a coefficient times this.
const SCALE: f32 = 6.0;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct VoicePrint {
    /// Per frame: the cepstrum, or all zero where the voice part is quiet.
    pub frames: Vec<[i8; COEFFS]>,
}

impl VoicePrint {
    /// The cepstrum of frame `i`, if the voice was heard there.
    pub fn at(&self, i: usize) -> Option<[f32; COEFFS]> {
        let f = self.frames.get(i)?;
        (f.iter().any(|&x| x != 0)).then(|| f.map(|x| x as f32 / SCALE))
    }
}

fn mel(hz: f32) -> f32 {
    2595.0 * (1.0 + hz / 700.0).log10()
}

/// Triangular mel filters over the bins of a `WINDOW`-point spectrum.
fn filters(rate: u32) -> Vec<Vec<(usize, f32)>> {
    let bin_hz = rate as f32 / WINDOW as f32;
    let (lo, hi) = (mel(LOW_HZ), mel(HIGH_HZ));
    let edge = |i: usize| {
        let m = lo + (hi - lo) * i as f32 / (BANDS + 1) as f32;
        700.0 * (10f32.powf(m / 2595.0) - 1.0)
    };
    (0..BANDS)
        .map(|b| {
            let (l, c, r) = (edge(b), edge(b + 1), edge(b + 2));
            ((l / bin_hz).floor() as usize..=(r / bin_hz).ceil() as usize)
                .filter_map(|k| {
                    let hz = k as f32 * bin_hz;
                    let w = if hz < c { (hz - l) / (c - l) } else { (r - hz) / (r - c) };
                    (w > 0.0).then_some((k, w))
                })
                .collect()
        })
        .collect()
}

/// The voice print of a mono voice part at `rate` Hz.
pub fn print(voice: &[f32], rate: u32) -> VoicePrint {
    let hop = (rate as f32 / RATE).round() as usize;
    let n = voice.len() / hop.max(1);
    let fft: Arc<dyn Fft<f32>> = FftPlanner::new().plan_fft_forward(WINDOW);
    let bank = filters(rate);
    let hann: Vec<f32> =
        (0..WINDOW).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / WINDOW as f32).cos()).collect();
    // Quiet frames (bleed, breaths) are left out against the part's loud ones.
    let rms: Vec<f32> = (0..n)
        .map(|i| {
            let s = &voice[(i * hop).min(voice.len())..((i * hop) + WINDOW).min(voice.len())];
            (s.iter().map(|x| x * x).sum::<f32>() / s.len().max(1) as f32).sqrt()
        })
        .collect();
    let mut sorted = rms.clone();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let loud = sorted.get(sorted.len() * 9 / 10).copied().unwrap_or(0.0);
    let mut buf = vec![Complex32::default(); WINDOW];
    let mut log_mel = [0f32; BANDS];
    let frames = (0..n)
        .map(|i| {
            if loud <= 0.0 || rms[i] < 0.2 * loud {
                return [0i8; COEFFS];
            }
            for (j, b) in buf.iter_mut().enumerate() {
                let x = voice.get(i * hop + j).copied().unwrap_or(0.0);
                *b = Complex32::new(x * hann[j], 0.0);
            }
            fft.process(&mut buf);
            for (band, out) in bank.iter().zip(log_mel.iter_mut()) {
                let e: f32 = band.iter().map(|&(k, w)| w * buf[k].norm_sqr()).sum();
                *out = (e + 1e-10).ln();
            }
            let mut c = [0i8; COEFFS];
            for (q, out) in c.iter_mut().enumerate() {
                let k = q + 1;
                let v: f32 = log_mel
                    .iter()
                    .enumerate()
                    .map(|(m, &x)| x * (std::f32::consts::PI * k as f32 * (m as f32 + 0.5) / BANDS as f32).cos())
                    .sum::<f32>()
                    * (2.0 / BANDS as f32).sqrt();
                // Never exactly zero, which means "not heard".
                *out = ((v * SCALE).round().clamp(-127.0, 127.0) as i8).max(-127).min(127);
                if *out == 0 {
                    *out = 1;
                }
            }
            c
        })
        .collect();
    VoicePrint { frames }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: &[f32], secs: f32, rate: u32) -> Vec<f32> {
        (0..(secs * rate as f32) as usize)
            .map(|i| {
                hz.iter()
                    .enumerate()
                    .map(|(k, h)| (std::f32::consts::TAU * h * i as f32 / rate as f32).sin() / (k + 1) as f32)
                    .sum::<f32>()
                    * 0.3
            })
            .collect()
    }

    #[test]
    fn different_sounds_print_differently() {
        let rate = 44_100;
        let dark = print(&tone(&[150.0, 300.0, 450.0], 2.0, rate), rate);
        let bright = print(&tone(&[600.0, 1800.0, 3000.0, 4200.0], 2.0, rate), rate);
        assert_eq!(dark.frames.len(), 20);
        let (a, b) = (dark.at(5).unwrap(), bright.at(5).unwrap());
        let d: f32 = a.iter().zip(&b).map(|(x, y)| (x - y).powi(2)).sum::<f32>().sqrt();
        let same: f32 = a.iter().zip(&dark.at(12).unwrap()).map(|(x, y)| (x - y).powi(2)).sum::<f32>().sqrt();
        assert!(d > 4.0 * same.max(0.5), "{d} vs {same}");
    }

    #[test]
    fn silence_is_not_heard() {
        let p = print(&vec![0.0; 44_100], 44_100);
        assert!(p.frames.iter().all(|f| *f == [0; COEFFS]));
        assert!(p.at(3).is_none());
        assert!(print(&[], 44_100).frames.is_empty());
    }
}
