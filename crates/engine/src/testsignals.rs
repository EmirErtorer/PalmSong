//! Haptic test signals at 48 kHz, stereo (left actuator, right actuator).
//! Used by `doctor` and the Diagnostics page.

use std::f32::consts::TAU;

pub const RATE: u32 = 48_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TestSignal {
    LeftPulse,
    RightPulse,
    Sweep,
    Beat120,
    BassLoop,
}

impl TestSignal {
    pub const ALL: [TestSignal; 5] = [
        TestSignal::LeftPulse,
        TestSignal::RightPulse,
        TestSignal::Sweep,
        TestSignal::Beat120,
        TestSignal::BassLoop,
    ];

    pub fn name(self) -> &'static str {
        match self {
            TestSignal::LeftPulse => "left-pulse",
            TestSignal::RightPulse => "right-pulse",
            TestSignal::Sweep => "sweep",
            TestSignal::Beat120 => "beat-120",
            TestSignal::BassLoop => "bass-loop",
        }
    }

    pub fn from_name(s: &str) -> Option<TestSignal> {
        TestSignal::ALL.into_iter().find(|t| t.name() == s)
    }

    pub fn render(self) -> Vec<[f32; 2]> {
        let mut v = match self {
            TestSignal::LeftPulse => pulses(true, false),
            TestSignal::RightPulse => pulses(false, true),
            TestSignal::Sweep => sweep(20.0, 400.0, 6.0),
            TestSignal::Beat120 => beat(120.0, 8.0),
            TestSignal::BassLoop => bass_loop(2),
        };
        normalize(&mut v, 0.95);
        v
    }
}

/// Scale down so the peak is at most `ceiling`.
pub fn normalize(v: &mut [[f32; 2]], ceiling: f32) {
    let peak = v.iter().flatten().fold(0.0f32, |m, &x| m.max(x.abs()));
    if peak > ceiling {
        let g = ceiling / peak;
        v.iter_mut().flatten().for_each(|x| *x *= g);
    }
}

fn secs(n: f32) -> usize {
    (n * RATE as f32) as usize
}

/// Short raised-cosine fade so bursts start and stop without a click.
fn edge_gain(i: usize, len: usize, fade: usize) -> f32 {
    let f = fade.min(len / 2).max(1);
    if i < f {
        0.5 - 0.5 * (std::f32::consts::PI * i as f32 / f as f32).cos()
    } else if i + f > len {
        let j = len - i;
        0.5 - 0.5 * (std::f32::consts::PI * j as f32 / f as f32).cos()
    } else {
        1.0
    }
}

/// Three 150 ms bursts of 80 Hz on one side.
fn pulses(left: bool, right: bool) -> Vec<[f32; 2]> {
    let mut out = vec![[0.0; 2]; secs(2.4)];
    let burst = secs(0.15);
    for k in 0..3 {
        let start = secs(0.2 + k as f32 * 0.7);
        for i in 0..burst {
            let s = (TAU * 80.0 * i as f32 / RATE as f32).sin() * 0.9 * edge_gain(i, burst, 96);
            let o = &mut out[start + i];
            if left {
                o[0] = s;
            }
            if right {
                o[1] = s;
            }
        }
    }
    out
}

/// Logarithmic sine sweep on both actuators.
pub fn sweep(f0: f32, f1: f32, dur: f32) -> Vec<[f32; 2]> {
    let n = secs(dur);
    let k = (f1 / f0).ln();
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let t = i as f32 / RATE as f32;
        // phase of an exponential sweep
        let phase = TAU * f0 * dur / k * ((k * t / dur).exp() - 1.0);
        let s = phase.sin() * 0.8 * edge_gain(i, n, 480);
        out.push([s, s]);
    }
    out
}

/// A synthetic kick: pitch falls from 110 Hz to 45 Hz with a fast decay.
pub fn kick(out: &mut [[f32; 2]], start: usize, gain: f32, pan: f32) {
    let len = secs(0.18);
    let mut phase = 0.0f32;
    for i in 0..len {
        let Some(o) = out.get_mut(start + i) else {
            break;
        };
        let t = i as f32 / RATE as f32;
        let f = 45.0 + 65.0 * (-t / 0.03).exp();
        phase += TAU * f / RATE as f32;
        let env = (-t / 0.055).exp() * edge_gain(i, len, 48);
        let s = phase.sin() * env * gain;
        o[0] += s * (1.0 - pan.max(0.0));
        o[1] += s * (1.0 + pan.min(0.0));
    }
}

/// Kicks at `bpm`, accent on the downbeat.
fn beat(bpm: f32, dur: f32) -> Vec<[f32; 2]> {
    let mut out = vec![[0.0; 2]; secs(dur)];
    let step = 60.0 / bpm;
    let mut t = 0.1;
    let mut k = 0;
    while t < dur - 0.2 {
        let g = if k % 4 == 0 { 1.0 } else { 0.7 };
        kick(&mut out, secs(t), g, 0.0);
        t += step;
        k += 1;
    }
    out
}

/// Two bars of a sub bassline (A1, F1, G1) with kicks, at 100 BPM.
pub fn bass_loop(repeats: usize) -> Vec<[f32; 2]> {
    let beat = 60.0 / 100.0;
    let bar = beat * 4.0;
    let notes: [(f32, f32, f32); 6] = [
        (0.0, 1.5, 55.0),
        (1.5, 0.5, 55.0),
        (2.0, 2.0, 43.65),
        (4.0, 1.5, 49.0),
        (5.5, 0.5, 49.0),
        (6.0, 2.0, 41.2),
    ];
    let total = bar * 2.0 * repeats as f32;
    let mut out = vec![[0.0; 2]; secs(total + 0.2)];
    for r in 0..repeats {
        let base = r as f32 * bar * 2.0;
        for &(at, len_beats, f) in &notes {
            let start = secs(base + at * beat);
            let len = secs(len_beats * beat * 0.95);
            for i in 0..len {
                let t = i as f32 / RATE as f32;
                let env = (-t / 0.6).exp() * 0.7 + 0.3;
                let s = (TAU * f * t).sin() * 0.55 * env * edge_gain(i, len, 240);
                if let Some(o) = out.get_mut(start + i) {
                    o[0] += s;
                    o[1] += s;
                }
            }
        }
        for b in 0..8 {
            kick(&mut out, secs(base + b as f32 * beat), 0.6, 0.0);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn left_pulse_is_left_only() {
        let s = TestSignal::LeftPulse.render();
        assert!(s.iter().any(|f| f[0].abs() > 0.5));
        assert!(s.iter().all(|f| f[1] == 0.0));
    }

    #[test]
    fn signals_stay_in_range() {
        for t in TestSignal::ALL {
            let s = t.render();
            let peak = s.iter().flatten().fold(0.0f32, |m, &v| m.max(v.abs()));
            assert!(peak <= 1.0, "{} peaks at {peak}", t.name());
            assert!(peak > 0.3, "{} is too quiet", t.name());
        }
    }
}
