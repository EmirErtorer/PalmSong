//! The tactile palette: a small set of named sensations for the voice coils,
//! used to find out which ones a person can reliably tell apart (and later
//! for the "Learn to feel" steps).
//!
//! Each sensation varies one thing at a time: frequency band, texture
//! (amplitude modulation), rhythm pattern, attack, position, or melody
//! movement. All are rendered at 48 kHz stereo (left coil, right coil) at a
//! comparable strength, so differences come from the quality, not loudness.
//! `doctor palette` plays them, renders them to WAV and runs the tests.

use crate::feel::RATE;

/// One sensation in the palette.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sensation {
    pub name: &'static str,
    /// What it varies, for grouping in tests: band, texture, pattern,
    /// attack, space or melody.
    pub group: &'static str,
    pub description: &'static str,
}

pub const SENSATIONS: &[Sensation] = &[
    Sensation { name: "thud", group: "band", description: "Low 55 Hz tone: a deep, soft push" },
    Sensation { name: "hum", group: "band", description: "Middle 110 Hz tone: a firm hum" },
    Sensation { name: "buzz", group: "band", description: "High 240 Hz tone: a fine buzz" },
    Sensation { name: "smooth", group: "texture", description: "150 Hz, steady: smooth" },
    Sensation { name: "rough", group: "texture", description: "150 Hz pulsing 30 times a second: rough, gritty" },
    Sensation { name: "flutter", group: "texture", description: "150 Hz pulsing 8 times a second: a flutter" },
    Sensation { name: "tap", group: "pattern", description: "One short sharp tap (Song mode drum hit)" },
    Sensation { name: "double", group: "pattern", description: "Two taps close together" },
    Sensation { name: "roll", group: "pattern", description: "Six fast taps" },
    Sensation { name: "hit", group: "attack", description: "Sudden start, fading away" },
    Sensation { name: "swell", group: "attack", description: "Grows slowly, then stops" },
    Sensation { name: "left", group: "space", description: "Left hand only" },
    Sensation { name: "right", group: "space", description: "Right hand only" },
    Sensation { name: "travel", group: "space", description: "Moves from the left hand to the right" },
    Sensation { name: "steps-up", group: "melody", description: "Five notes going up (Song mode voice)" },
    Sensation { name: "steps-down", group: "melody", description: "Five notes going down" },
    Sensation { name: "glide-up", group: "melody", description: "One note sliding up" },
    Sensation { name: "phrase", group: "melody", description: "A short sung phrase: up, hold, down, with syllable accents" },
];

pub fn find(name: &str) -> Option<&'static Sensation> {
    SENSATIONS.iter().find(|s| s.name == name)
}

/// Peak level of a steady sensation (similar strength across the palette).
const LEVEL: f32 = 0.45;
const TAU: f32 = std::f32::consts::TAU;

fn len(secs: f32) -> usize {
    (secs * RATE) as usize
}

/// Envelope with `attack` and `release` ramps (seconds) over `total`.
fn ramp_env(i: usize, total: usize, attack: f32, release: f32) -> f32 {
    let t = i as f32 / RATE;
    let rem = (total - i) as f32 / RATE;
    (t / attack.max(1e-4)).min(1.0) * (rem / release.max(1e-4)).min(1.0)
}

/// A steady tone at `f` Hz with optional amplitude modulation (rate Hz,
/// depth 0..1), same on both coils.
fn tone(f: f32, secs: f32, am_rate: f32, am_depth: f32) -> Vec<[f32; 2]> {
    let n = len(secs);
    (0..n)
        .map(|i| {
            let t = i as f32 / RATE;
            let am = 1.0 - am_depth * 0.5 * (1.0 - (TAU * am_rate * t).cos());
            let s = (TAU * f * t).sin() * am * ramp_env(i, n, 0.02, 0.04) * LEVEL;
            [s, s]
        })
        .collect()
}

/// The Song mode drum tap, starting at `at` seconds into a buffer.
fn add_tap(out: &mut [[f32; 2]], at: f32, amp: f32) {
    let start = len(at);
    let mut phase = 0.0f32;
    for i in 0..len(0.09) {
        let Some(o) = out.get_mut(start + i) else { break };
        let t = i as f32 / RATE;
        let f = 95.0 + 85.0 * (-t / 0.006).exp();
        let env = (1.0 - (-t / 0.0006).exp()) * (-t / 0.02).exp();
        phase += TAU * f / RATE;
        let s = phase.sin() * env * amp;
        o[0] += s;
        o[1] += s;
    }
}

/// Melody voice notes: (start s, end s, frequency Hz, accent), as Song mode
/// plays them (gliding pitch, soft gate, accent on each syllable).
fn voice(notes: &[(f32, f32, f32, bool)], secs: f32) -> Vec<[f32; 2]> {
    let n = len(secs);
    let mut out = vec![[0.0f32; 2]; n];
    let glide = crate::dsp::coef(RATE, 0.012);
    let up = crate::dsp::coef(RATE, 0.008);
    let down = crate::dsp::coef(RATE, 0.06);
    let accent_decay = (-1.0 / (0.03 * RATE)).exp();
    let (mut log_f, mut gate, mut accent, mut phase) = (notes.first().map_or(7.0, |n| n.2.log2()), 0.0f32, 0.0f32, 0.0f32);
    let mut cur = usize::MAX;
    for (i, o) in out.iter_mut().enumerate() {
        let t = i as f32 / RATE;
        let idx = notes.iter().position(|nt| t >= nt.0 && t < nt.1);
        if let Some(k) = idx {
            if k != cur {
                cur = k;
                if notes[k].3 {
                    accent = 1.0;
                }
            }
            let target = notes[k].2.log2();
            log_f = target + glide * (log_f - target);
        }
        let g = if idx.is_some() { 1.0 } else { 0.0 };
        gate = g + (if g > gate { up } else { down }) * (gate - g);
        accent *= accent_decay;
        phase += TAU * log_f.exp2() / RATE;
        if phase > TAU {
            phase -= TAU;
        }
        // Slightly stronger than the in-song voice: here it plays alone.
        let s = phase.sin() * gate * LEVEL * (1.0 + 0.7 * accent);
        *o = [s, s];
    }
    out
}

/// Frequencies of the Song mode voice for an evenly spaced scale over its
/// default tactile range (70-280 Hz).
fn scale(steps: usize) -> Vec<f32> {
    (0..steps)
        .map(|k| 70.0 * 4f32.powf(k as f32 / (steps - 1) as f32))
        .collect()
}

/// Render a sensation by name (None if unknown).
pub fn render(name: &str) -> Option<Vec<[f32; 2]>> {
    Some(match name {
        "thud" => tone(55.0, 1.0, 0.0, 0.0),
        "hum" => tone(110.0, 1.0, 0.0, 0.0),
        "buzz" => tone(240.0, 1.0, 0.0, 0.0),
        "smooth" => tone(150.0, 1.2, 0.0, 0.0),
        "rough" => tone(150.0, 1.2, 30.0, 1.0),
        "flutter" => tone(150.0, 1.2, 8.0, 1.0),
        "tap" => {
            let mut v = vec![[0.0; 2]; len(0.4)];
            add_tap(&mut v, 0.05, 0.9);
            v
        }
        "double" => {
            let mut v = vec![[0.0; 2]; len(0.5)];
            add_tap(&mut v, 0.05, 0.9);
            add_tap(&mut v, 0.17, 0.9);
            v
        }
        "roll" => {
            let mut v = vec![[0.0; 2]; len(0.6)];
            for k in 0..6 {
                add_tap(&mut v, 0.05 + k as f32 * 0.05, 0.8);
            }
            v
        }
        "hit" => {
            let n = len(0.8);
            (0..n)
                .map(|i| {
                    let t = i as f32 / RATE;
                    let s = (TAU * 150.0 * t).sin() * (-t / 0.18).exp() * (t / 0.002).min(1.0) * LEVEL * 1.4;
                    [s, s]
                })
                .collect()
        }
        "swell" => {
            let n = len(1.0);
            (0..n)
                .map(|i| {
                    let t = i as f32 / RATE;
                    let env = if t < 0.8 { (t / 0.8).powi(2) } else { ((1.0 - t) / 0.2).max(0.0) };
                    let s = (TAU * 150.0 * t).sin() * env * LEVEL;
                    [s, s]
                })
                .collect()
        }
        "left" => tone(120.0, 0.8, 0.0, 0.0).into_iter().map(|f| [f[0], 0.0]).collect(),
        "right" => tone(120.0, 0.8, 0.0, 0.0).into_iter().map(|f| [0.0, f[1]]).collect(),
        "travel" => {
            let v = tone(120.0, 1.5, 0.0, 0.0);
            let n = v.len() as f32;
            v.into_iter()
                .enumerate()
                .map(|(i, f)| {
                    let a = i as f32 / n * std::f32::consts::FRAC_PI_2;
                    [f[0] * a.cos() * 1.3, f[1] * a.sin() * 1.3]
                })
                .collect()
        }
        "steps-up" | "steps-down" => {
            let mut f = scale(5);
            if name == "steps-down" {
                f.reverse();
            }
            let notes: Vec<_> = f
                .iter()
                .enumerate()
                .map(|(k, &hz)| (0.05 + k as f32 * 0.4, 0.05 + k as f32 * 0.4 + 0.34, hz, true))
                .collect();
            voice(&notes, 2.2)
        }
        "glide-up" => {
            // A continuous slide: many tiny legato notes.
            let notes: Vec<_> = (0..100)
                .map(|k| {
                    let a = 0.05 + k as f32 * 0.015;
                    (a, a + 0.015, 70.0 * 4f32.powf(k as f32 / 99.0), k == 0)
                })
                .collect();
            voice(&notes, 1.8)
        }
        "phrase" => {
            let f = scale(9);
            let notes = [
                (0.05, 0.30, f[2], true),
                (0.30, 0.55, f[4], true),
                (0.55, 1.20, f[6], true),
                (1.20, 1.40, f[5], false),
                (1.45, 1.70, f[4], true),
                (1.70, 2.30, f[2], true),
            ];
            voice(&notes, 2.5)
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rms(v: &[[f32; 2]], ch: usize) -> f32 {
        (v.iter().map(|f| f[ch] * f[ch]).sum::<f32>() / v.len().max(1) as f32).sqrt()
    }

    #[test]
    fn every_sensation_renders_within_limits() {
        for s in SENSATIONS {
            let v = render(s.name).unwrap_or_else(|| panic!("{} missing", s.name));
            assert!(!v.is_empty());
            let peak = v.iter().flatten().fold(0.0f32, |m, &x| m.max(x.abs()));
            assert!(peak > 0.1 && peak < 0.95, "{}: peak {peak}", s.name);
            // Starts and ends quietly (no click at the edges).
            assert!(v[0][0].abs() < 0.05 && v[v.len() - 1][0].abs() < 0.05, "{}", s.name);
        }
        assert!(render("nope").is_none());
    }

    #[test]
    fn steady_tones_have_similar_strength() {
        let levels: Vec<f32> = ["thud", "hum", "buzz", "smooth"]
            .iter()
            .map(|n| rms(&render(n).unwrap(), 0))
            .collect();
        let (lo, hi) = levels
            .iter()
            .fold((f32::MAX, 0.0f32), |(a, b), &x| (a.min(x), b.max(x)));
        assert!(hi / lo < 1.1, "{levels:?}");
    }

    #[test]
    fn space_sensations_use_the_right_hand() {
        let l = render("left").unwrap();
        assert!(rms(&l, 0) > 0.2 && rms(&l, 1) == 0.0);
        let r = render("right").unwrap();
        assert!(rms(&r, 1) > 0.2 && rms(&r, 0) == 0.0);
        let t = render("travel").unwrap();
        let n = t.len();
        assert!(rms(&t[..n / 4], 0) > 3.0 * rms(&t[..n / 4], 1));
        assert!(rms(&t[3 * n / 4..], 1) > 3.0 * rms(&t[3 * n / 4..], 0));
    }

    #[test]
    fn steps_up_rise_and_steps_down_fall() {
        let crossings = |v: &[[f32; 2]]| {
            v.windows(2).filter(|w| w[0][0] <= 0.0 && w[1][0] > 0.0).count() as f32
                / (v.len() as f32 / RATE)
        };
        let up = render("steps-up").unwrap();
        let first = crossings(&up[len(0.15)..len(0.35)]);
        let last = crossings(&up[len(1.75)..len(1.95)]);
        assert!((first - 70.0).abs() < 5.0 && (last - 280.0).abs() < 8.0, "{first} -> {last}");
        let down = render("steps-down").unwrap();
        assert!(crossings(&down[len(0.15)..len(0.35)]) > crossings(&down[len(1.75)..len(1.95)]) * 3.0);
    }
}
