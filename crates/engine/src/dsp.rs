//! Real-time DSP building blocks. Everything here is allocation-free after
//! construction and safe to run inside an audio callback.

use std::f32::consts::{PI, TAU};

/// Transposed direct form II biquad (RBJ cookbook coefficients).
#[derive(Clone, Copy, Debug, Default)]
pub struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl Biquad {
    fn from_coefs(b0: f32, b1: f32, b2: f32, a0: f32, a1: f32, a2: f32) -> Biquad {
        Biquad {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: a1 / a0,
            a2: a2 / a0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    pub fn lowpass(fs: f32, f: f32, q: f32) -> Biquad {
        let w = TAU * f / fs;
        let (s, c) = w.sin_cos();
        let alpha = s / (2.0 * q);
        Biquad::from_coefs(
            (1.0 - c) / 2.0,
            1.0 - c,
            (1.0 - c) / 2.0,
            1.0 + alpha,
            -2.0 * c,
            1.0 - alpha,
        )
    }

    pub fn highpass(fs: f32, f: f32, q: f32) -> Biquad {
        let w = TAU * f / fs;
        let (s, c) = w.sin_cos();
        let alpha = s / (2.0 * q);
        Biquad::from_coefs(
            (1.0 + c) / 2.0,
            -(1.0 + c),
            (1.0 + c) / 2.0,
            1.0 + alpha,
            -2.0 * c,
            1.0 - alpha,
        )
    }

    /// Constant 0 dB peak gain band-pass.
    pub fn bandpass(fs: f32, f: f32, q: f32) -> Biquad {
        let w = TAU * f / fs;
        let (s, c) = w.sin_cos();
        let alpha = s / (2.0 * q);
        Biquad::from_coefs(alpha, 0.0, -alpha, 1.0 + alpha, -2.0 * c, 1.0 - alpha)
    }

    pub fn peaking(fs: f32, f: f32, q: f32, gain_db: f32) -> Biquad {
        let a = 10f32.powf(gain_db / 40.0);
        let w = TAU * f / fs;
        let (s, c) = w.sin_cos();
        let alpha = s / (2.0 * q);
        Biquad::from_coefs(
            1.0 + alpha * a,
            -2.0 * c,
            1.0 - alpha * a,
            1.0 + alpha / a,
            -2.0 * c,
            1.0 - alpha / a,
        )
    }

    /// Replace the coefficients, keeping the filter state (for live changes).
    pub fn retune(&mut self, other: Biquad) {
        self.b0 = other.b0;
        self.b1 = other.b1;
        self.b2 = other.b2;
        self.a1 = other.a1;
        self.a2 = other.a2;
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }

    pub fn reset(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }

    /// Magnitude response at `f` (for tests and plots).
    pub fn magnitude(&self, fs: f32, f: f32) -> f32 {
        let w = TAU * f / fs;
        let (c1, s1) = (w.cos(), -w.sin());
        let (c2, s2) = ((2.0 * w).cos(), -(2.0 * w).sin());
        let nr = self.b0 + self.b1 * c1 + self.b2 * c2;
        let ni = self.b1 * s1 + self.b2 * s2;
        let dr = 1.0 + self.a1 * c1 + self.a2 * c2;
        let di = self.a1 * s1 + self.a2 * s2;
        ((nr * nr + ni * ni) / (dr * dr + di * di)).sqrt()
    }
}

const BUTTERWORTH_Q: f32 = std::f32::consts::FRAC_1_SQRT_2;

/// 4th-order Linkwitz-Riley filter (two cascaded Butterworth biquads),
/// 24 dB/octave, -6 dB at the crossover frequency.
#[derive(Clone, Copy, Debug, Default)]
pub struct Lr4 {
    a: Biquad,
    b: Biquad,
}

impl Lr4 {
    pub fn lowpass(fs: f32, f: f32) -> Lr4 {
        let s = Biquad::lowpass(fs, f, BUTTERWORTH_Q);
        Lr4 { a: s, b: s }
    }

    pub fn highpass(fs: f32, f: f32) -> Lr4 {
        let s = Biquad::highpass(fs, f, BUTTERWORTH_Q);
        Lr4 { a: s, b: s }
    }

    pub fn retune(&mut self, other: Lr4) {
        self.a.retune(other.a);
        self.b.retune(other.b);
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        self.b.process(self.a.process(x))
    }

    pub fn reset(&mut self) {
        self.a.reset();
        self.b.reset();
    }

    pub fn magnitude(&self, fs: f32, f: f32) -> f32 {
        self.a.magnitude(fs, f) * self.b.magnitude(fs, f)
    }
}

/// Splits a signal into low and high bands that sum back to an all-pass.
#[derive(Clone, Copy, Debug, Default)]
pub struct Crossover {
    lp: Lr4,
    hp: Lr4,
    fs: f32,
    f: f32,
}

impl Crossover {
    pub fn new(fs: f32, f: f32) -> Crossover {
        Crossover {
            lp: Lr4::lowpass(fs, f),
            hp: Lr4::highpass(fs, f),
            fs,
            f,
        }
    }

    pub fn set_freq(&mut self, f: f32) {
        if (f - self.f).abs() > 0.01 {
            self.f = f;
            self.lp.retune(Lr4::lowpass(self.fs, f));
            self.hp.retune(Lr4::highpass(self.fs, f));
        }
    }

    pub fn freq(&self) -> f32 {
        self.f
    }

    /// Returns (low, high).
    #[inline]
    pub fn split(&mut self, x: f32) -> (f32, f32) {
        (self.lp.process(x), self.hp.process(x))
    }

    pub fn reset(&mut self) {
        self.lp.reset();
        self.hp.reset();
    }
}

/// One-pole smoothing coefficient for a time constant in seconds.
#[inline]
pub fn coef(fs: f32, seconds: f32) -> f32 {
    if seconds <= 0.0 {
        0.0
    } else {
        (-1.0 / (seconds * fs)).exp()
    }
}

/// Peak envelope follower with separate attack and release.
#[derive(Clone, Copy, Debug, Default)]
pub struct Envelope {
    att: f32,
    rel: f32,
    pub value: f32,
}

impl Envelope {
    pub fn new(fs: f32, attack: f32, release: f32) -> Envelope {
        Envelope {
            att: coef(fs, attack),
            rel: coef(fs, release),
            value: 0.0,
        }
    }

    pub fn set_times(&mut self, fs: f32, attack: f32, release: f32) {
        self.att = coef(fs, attack);
        self.rel = coef(fs, release);
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let x = x.abs();
        let c = if x > self.value { self.att } else { self.rel };
        self.value = x + c * (self.value - x);
        self.value
    }
}

/// A parameter that glides to its target instead of jumping.
#[derive(Clone, Copy, Debug)]
pub struct Smoothed {
    pub value: f32,
    pub target: f32,
    c: f32,
}

impl Smoothed {
    pub fn new(fs: f32, value: f32, seconds: f32) -> Smoothed {
        Smoothed {
            value,
            target: value,
            c: coef(fs, seconds),
        }
    }

    pub fn set(&mut self, target: f32) {
        self.target = target;
    }

    pub fn jump(&mut self, v: f32) {
        self.value = v;
        self.target = v;
    }

    #[inline]
    pub fn tick(&mut self) -> f32 {
        self.value = self.target + self.c * (self.value - self.target);
        self.value
    }
}

pub fn db_to_gain(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

pub fn gain_to_db(g: f32) -> f32 {
    20.0 * g.max(1e-9).log10()
}

/// Feed-forward RMS compressor with soft knee.
#[derive(Clone, Copy, Debug)]
pub struct Compressor {
    pub threshold_db: f32,
    pub ratio: f32,
    pub knee_db: f32,
    pub makeup_db: f32,
    rms_c: f32,
    att: f32,
    rel: f32,
    ms: f32,
    gr_db: f32,
}

impl Compressor {
    pub fn new(fs: f32, threshold_db: f32, ratio: f32, attack: f32, release: f32) -> Compressor {
        Compressor {
            threshold_db,
            ratio,
            knee_db: 6.0,
            makeup_db: 0.0,
            rms_c: coef(fs, 0.01),
            att: coef(fs, attack),
            rel: coef(fs, release),
            ms: 0.0,
            gr_db: 0.0,
        }
    }

    /// Gain reduction in dB for a detector level in dB.
    pub fn static_curve(&self, level_db: f32) -> f32 {
        let over = level_db - self.threshold_db;
        let k = self.knee_db;
        let slope = 1.0 - 1.0 / self.ratio;
        if over <= -k / 2.0 {
            0.0
        } else if over >= k / 2.0 {
            over * slope
        } else {
            slope * (over + k / 2.0).powi(2) / (2.0 * k)
        }
    }

    /// Gain to apply for a stereo detector input (max of channels).
    #[inline]
    pub fn gain(&mut self, detector: f32) -> f32 {
        self.ms = detector * detector + self.rms_c * (self.ms - detector * detector);
        let level_db = 10.0 * self.ms.max(1e-12).log10();
        let target = self.static_curve(level_db);
        let c = if target > self.gr_db {
            self.att
        } else {
            self.rel
        };
        self.gr_db = target + c * (self.gr_db - target);
        db_to_gain(self.makeup_db - self.gr_db)
    }

    pub fn reduction_db(&self) -> f32 {
        self.gr_db
    }
}

pub const LIMITER_MAX_LOOKAHEAD: usize = 256;

/// Stereo lookahead peak limiter. The output never exceeds `ceiling`.
#[derive(Clone, Debug)]
pub struct Limiter {
    pub ceiling: f32,
    buf: [[f32; 2]; LIMITER_MAX_LOOKAHEAD],
    peaks: [f32; LIMITER_MAX_LOOKAHEAD],
    lookahead: usize,
    pos: usize,
    gain: f32,
    rel: f32,
}

impl Limiter {
    pub fn new(fs: f32, ceiling: f32, lookahead_s: f32, release_s: f32) -> Limiter {
        let lookahead = ((lookahead_s * fs) as usize).clamp(1, LIMITER_MAX_LOOKAHEAD);
        Limiter {
            ceiling,
            buf: [[0.0; 2]; LIMITER_MAX_LOOKAHEAD],
            peaks: [0.0; LIMITER_MAX_LOOKAHEAD],
            lookahead,
            pos: 0,
            gain: 1.0,
            rel: coef(fs, release_s),
        }
    }

    pub fn latency(&self) -> usize {
        self.lookahead
    }

    #[inline]
    pub fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        let peak = l.abs().max(r.abs());
        self.buf[self.pos] = [l, r];
        self.peaks[self.pos] = peak;
        // Gain needed so the loudest sample in the window fits the ceiling.
        let mut window_peak = 0.0f32;
        for &p in &self.peaks[..self.lookahead] {
            window_peak = window_peak.max(p);
        }
        let need = if window_peak > self.ceiling {
            self.ceiling / window_peak
        } else {
            1.0
        };
        if need < self.gain {
            // Reach the needed gain by the time the peak leaves the delay.
            self.gain = need.min(self.gain - (self.gain - need) / self.lookahead as f32 * 4.0);
            self.gain = self.gain.max(need);
        } else {
            self.gain = need + self.rel * (self.gain - need);
        }
        let out_idx = (self.pos + 1) % self.lookahead;
        let [ol, or] = self.buf[out_idx];
        self.pos = out_idx;
        // The hard clamp only engages if the ramp above was too slow.
        (
            (ol * self.gain).clamp(-self.ceiling, self.ceiling),
            (or * self.gain).clamp(-self.ceiling, self.ceiling),
        )
    }

    pub fn gain(&self) -> f32 {
        self.gain
    }

    pub fn reset(&mut self) {
        self.buf = [[0.0; 2]; LIMITER_MAX_LOOKAHEAD];
        self.peaks = [0.0; LIMITER_MAX_LOOKAHEAD];
        self.gain = 1.0;
    }
}

/// Smooth saturation above `knee` that approaches `ceiling` asymptotically.
/// Below `knee` the signal is untouched, so it stays transparent for music.
#[inline]
pub fn soft_clip(x: f32, knee: f32, ceiling: f32) -> f32 {
    let a = x.abs();
    if a <= knee {
        return x;
    }
    let room = ceiling - knee;
    let y = knee + room * ((a - knee) / room).tanh();
    y.copysign(x)
}

/// Raised-cosine fade gain stepping from 0 to 1 over `len` samples.
#[derive(Clone, Copy, Debug)]
pub struct Fade {
    pos: f32,
    step: f32,
    dir: f32,
}

impl Fade {
    pub fn new(fs: f32, seconds: f32) -> Fade {
        Fade {
            pos: 0.0,
            step: 1.0 / (seconds * fs).max(1.0),
            dir: 0.0,
        }
    }

    pub fn fade_in(&mut self) {
        self.dir = 1.0;
    }

    pub fn fade_out(&mut self) {
        self.dir = -1.0;
    }

    pub fn is_silent(&self) -> bool {
        self.pos <= 0.0 && self.dir <= 0.0
    }

    pub fn is_open(&self) -> bool {
        self.pos >= 1.0
    }

    #[inline]
    pub fn tick(&mut self) -> f32 {
        self.pos = (self.pos + self.dir * self.step).clamp(0.0, 1.0);
        0.5 - 0.5 * (PI * self.pos).cos()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FS: f32 = 48_000.0;

    #[test]
    fn lr4_is_minus_6db_at_crossover_and_24db_per_octave() {
        let lp = Lr4::lowpass(FS, 100.0);
        let hp = Lr4::highpass(FS, 100.0);
        assert!((gain_to_db(lp.magnitude(FS, 100.0)) + 6.02).abs() < 0.1);
        assert!((gain_to_db(hp.magnitude(FS, 100.0)) + 6.02).abs() < 0.1);
        // Two octaves above: about -48 dB (asymptotically 24 dB/oct).
        let two_oct = gain_to_db(lp.magnitude(FS, 400.0));
        assert!(two_oct < -44.0 && two_oct > -52.0, "{two_oct}");
        // Passband flat.
        assert!(gain_to_db(lp.magnitude(FS, 20.0)).abs() < 0.2);
    }

    #[test]
    fn crossover_bands_sum_flat() {
        // LR4 low + high is an all-pass: measure the sum's response with sines.
        for &f in &[30.0, 60.0, 100.0, 150.0, 400.0, 2000.0] {
            let mut x = Crossover::new(FS, 100.0);
            let n = 48_000;
            let mut peak = 0.0f32;
            for i in 0..n {
                let s = (TAU * f * i as f32 / FS).sin();
                let (lo, hi) = x.split(s);
                if i > n / 2 {
                    peak = peak.max((lo + hi).abs());
                }
            }
            assert!((gain_to_db(peak)).abs() < 0.1, "{f} Hz: {peak}");
        }
    }

    #[test]
    fn limiter_never_exceeds_ceiling() {
        let mut lim = Limiter::new(FS, 0.9, 0.002, 0.08);
        let mut maxo = 0.0f32;
        for i in 0..48_000 {
            let burst = if (i / 4000) % 2 == 0 { 3.0 } else { 0.3 };
            let s = (TAU * 70.0 * i as f32 / FS).sin() * burst;
            let (l, r) = lim.process(s, -s);
            maxo = maxo.max(l.abs()).max(r.abs());
        }
        assert!(maxo <= 0.9 + 1e-6, "{maxo}");
    }

    #[test]
    fn limiter_is_transparent_below_ceiling() {
        let mut lim = Limiter::new(FS, 0.9, 0.002, 0.08);
        let d = lim.latency();
        let input: Vec<f32> = (0..4800)
            .map(|i| (TAU * 50.0 * i as f32 / FS).sin() * 0.5)
            .collect();
        let out: Vec<f32> = input.iter().map(|&s| lim.process(s, s).0).collect();
        for i in d..input.len() {
            assert!((out[i] - input[i - d + 1]).abs() < 1e-6);
        }
    }

    #[test]
    fn compressor_follows_ratio_above_threshold() {
        let c = Compressor::new(FS, -20.0, 4.0, 0.005, 0.1);
        // 20 dB over threshold at 4:1 -> 15 dB reduction (outside the knee).
        assert!((c.static_curve(0.0) - 15.0).abs() < 1e-4);
        assert_eq!(c.static_curve(-40.0), 0.0);
    }

    #[test]
    fn soft_clip_is_transparent_below_knee_and_bounded() {
        assert_eq!(soft_clip(0.5, 0.9, 1.0), 0.5);
        assert!(soft_clip(5.0, 0.9, 1.0) <= 1.0);
        assert!(soft_clip(-5.0, 0.9, 1.0) >= -1.0);
        assert!(soft_clip(0.95, 0.9, 1.0) < 0.95);
    }

    #[test]
    fn fade_is_smooth_and_reaches_ends() {
        let mut f = Fade::new(FS, 0.02);
        f.fade_in();
        let mut last = 0.0;
        for _ in 0..1000 {
            let g = f.tick();
            assert!(g >= last && g - last < 0.01);
            last = g;
        }
        assert!(f.is_open());
        f.fade_out();
        for _ in 0..1000 {
            f.tick();
        }
        assert!(f.is_silent());
    }
}
