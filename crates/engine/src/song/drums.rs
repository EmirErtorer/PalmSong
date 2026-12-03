//! Which drum was hit: kick, snare and hi-hat on the separated drum stem.
//!
//! The full-mix detector in `analysis` tells drums apart by how much each
//! frequency band jumps. On a clean drum stem that isn't enough: a kick's
//! click jumps in the middle like a snare, a snare's body jumps in the bass
//! like a kick, and both end up with both labels.
//!
//! Here the stem's spectrogram is explained as a sum of three drums, each
//! with its own shape over frequency and the 80 ms after the hit (convolutive
//! non-negative matrix factorisation, Smaragdis 2004). The shapes start as a
//! generic kick, snare and hat and adapt to the song's own drums. Peaks in
//! how strongly each drum is used are the hits, after taking out what one
//! drum leaks into another and the ringing of earlier hits.

use rustfft::{FftPlanner, num_complex::Complex32};

use crate::analysis::{HAT, KICK, Onset, SNARE};

const FFT_LEN: usize = 1024;
const HOP: usize = 256;
/// Length of a drum's shape in hops (about 80 ms).
const SHAPE: usize = 14;
/// Kick, snare, hat.
const DRUMS: usize = 3;
const KICKS: usize = 0;
const SNARES: usize = 1;
const HATS: usize = 2;
const KINDS: [u8; DRUMS] = [KICK, SNARE, HAT];

const ITERATIONS: usize = 30;
/// How far the shapes may move from the generic ones, 0..1.
const ADAPT: f32 = 0.6;

// A peak is a hit when it's tall enough next to ...
/// ... the normal loud hits of its own drum,
const OWN: [f32; DRUMS] = [0.25, 0.25, 0.2];
/// ... the loudest drum at that moment,
const MOMENT: [f32; DRUMS] = [0.1, 0.13, 0.1];
/// ... and the loudest drum of the song.
const SONG: [f32; DRUMS] = [0.1, 0.1, 0.02];
/// A hit at least doubles the level of its drum's frequencies; a held,
/// noisy tail doesn't.
const JUMP: f32 = 2.0;
/// Ringing: how much of an earlier hit of the same drum, or another one,
/// a new hit has to rise above, and how fast that fades (seconds).
const RING_SAME: f32 = 0.85;
const RING_OTHER: f32 = 0.1;
const RING_FADE: f32 = 0.1;
/// The leak of one drum into another is this percentile of their ratio at
/// loud hits (most kicks have no snare under them), with some margin.
const LEAK_PERCENTILE: f32 = 0.2;
const LEAK_MARGIN: f32 = 1.2;
/// Snares hardly reach down to the kick, so a bigger ratio than this means
/// the two are played together.
const LEAK_INTO_KICK_MAX: f32 = 0.08;

/// Rows of one value per hop.
type Rows = Vec<Vec<f32>>;

/// Band edges in FFT bins: single bins at the bottom, then about a quarter
/// octave each, up to 16 kHz.
fn band_edges(rate: f32) -> Vec<usize> {
    let bin = rate / FFT_LEN as f32;
    let top = (16_000.0 / bin) as usize;
    let mut e = vec![1usize];
    while *e.last().unwrap() < top {
        let a = *e.last().unwrap();
        e.push(((a as f32 * 1.19).round() as usize).max(a + 1));
    }
    e
}

/// Magnitude per band and hop (hop `t` is centred on sample `t * HOP`), and
/// the centre frequency of each band.
fn spectrogram(x: &[f32], rate: f32) -> (Rows, Vec<f32>) {
    let edges = band_edges(rate);
    let bands = edges.len() - 1;
    let fft = FftPlanner::<f32>::new().plan_fft_forward(FFT_LEN);
    let window: Vec<f32> = (0..FFT_LEN)
        .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / FFT_LEN as f32).cos())
        .collect();
    let hops = x.len() / HOP + 1;
    let mut v = vec![vec![0.0f32; hops]; bands];
    let mut buf = vec![Complex32::default(); FFT_LEN];
    let mut scratch = vec![Complex32::default(); fft.get_inplace_scratch_len()];
    for t in 0..hops {
        for (i, (b, w)) in buf.iter_mut().zip(&window).enumerate() {
            let s = (t * HOP + i)
                .checked_sub(FFT_LEN / 2)
                .and_then(|j| x.get(j))
                .copied()
                .unwrap_or(0.0);
            *b = Complex32::new(s * w, 0.0);
        }
        fft.process_with_scratch(&mut buf, &mut scratch);
        for (row, e) in v.iter_mut().zip(edges.windows(2)) {
            row[t] = buf[e[0]..e[1]]
                .iter()
                .map(|z| z.norm_sqr())
                .sum::<f32>()
                .sqrt();
        }
    }
    let hz = edges
        .windows(2)
        .map(|e| 0.5 * (e[0] + e[1]) as f32 * rate / FFT_LEN as f32)
        .collect();
    (v, hz)
}

/// The generic drums, each `[band][hop]` and summing to 1: a kick is a deep
/// thump with a short click, a snare a body near 200 Hz with noise that
/// lasts, a hat only high noise.
fn generic_shapes(hz: &[f32], hop_s: f32) -> Vec<Rows> {
    let bump = |f: f32, centre: f32, octaves: f32| {
        (-(f / centre).log2().powi(2) / (2.0 * octaves * octaves)).exp()
    };
    let above = |f: f32, corner: f32| 1.0 / (1.0 + (corner / f).powi(4));
    let level = |drum: usize, f: f32, t: f32| {
        let fade = |tau: f32| (-t / tau).exp();
        match drum {
            KICKS => bump(f, 65.0, 0.6) * fade(0.09) + 0.12 * above(f, 200.0) * fade(0.006),
            SNARES => 0.6 * bump(f, 210.0, 0.45) * fade(0.06) + 0.35 * above(f, 900.0) * fade(0.07),
            _ => above(f, 6500.0) * fade(0.04),
        }
    };
    (0..DRUMS)
        .map(|d| {
            let mut w: Rows = hz
                .iter()
                .map(|&f| {
                    (0..SHAPE)
                        .map(|t| level(d, f, t as f32 * hop_s) + 1e-4)
                        .collect()
                })
                .collect();
            let sum: f32 = w.iter().flatten().sum();
            w.iter_mut().flatten().for_each(|x| *x /= sum);
            w
        })
        .collect()
}

fn percentile(v: &[f32], p: f32) -> f32 {
    if v.is_empty() {
        return 0.0;
    }
    let mut s = v.to_vec();
    s.sort_by(f32::total_cmp);
    s[((s.len() - 1) as f32 * p).round() as usize]
}

/// How strongly each drum is used at each hop, and how loud each drum's own
/// frequencies are there.
fn separate(x: &[f32], rate: f32) -> (Rows, Rows) {
    let (v, hz) = spectrogram(x, rate);
    let (bands, hops) = (v.len(), v[0].len());
    let generic = generic_shapes(&hz, HOP as f32 / rate);
    let mut w = generic.clone();
    let total: Vec<f32> = (0..hops).map(|t| v.iter().map(|b| b[t]).sum()).collect();
    let mut h: Rows = vec![total.iter().map(|e| e / DRUMS as f32 + 1e-6).collect(); DRUMS];
    let eps = 1e-7 + 1e-4 * percentile(&total, 0.95) / bands as f32;

    // What's there over what the three drums explain. The extra hops past
    // the end stay 0, so a shape reaching past the end counts for nothing.
    let mut ratio = vec![vec![0.0f32; hops + SHAPE]; bands];
    let explain = |w: &[Rows], h: &Rows, ratio: &mut Rows| {
        for (b, r) in ratio.iter_mut().enumerate() {
            let r = &mut r[..hops];
            r.fill(eps);
            for (wd, hd) in w.iter().zip(h) {
                for (tau, &c) in wd[b].iter().enumerate().take(hops) {
                    r[tau..].iter_mut().zip(hd).for_each(|(o, a)| *o += c * a);
                }
            }
            r.iter_mut()
                .zip(&v[b])
                .for_each(|(o, x)| *o = (x + eps) / *o);
        }
    };
    for it in 0..ITERATIONS {
        explain(&w, &h, &mut ratio);
        for (wd, hd) in w.iter().zip(&mut h) {
            let mut gain = vec![0.0f32; hops];
            for (wb, r) in wd.iter().zip(&ratio) {
                for (tau, &c) in wb.iter().enumerate() {
                    gain.iter_mut()
                        .zip(&r[tau..])
                        .for_each(|(o, r)| *o += c * r);
                }
            }
            hd.iter_mut().zip(&gain).for_each(|(a, g)| *a *= g);
        }
        // Let the generic shapes settle who's who before they adapt.
        if it < 4 {
            continue;
        }
        explain(&w, &h, &mut ratio);
        for ((wd, gd), hd) in w.iter_mut().zip(&generic).zip(&h) {
            for (wb, r) in wd.iter_mut().zip(&ratio) {
                for (tau, c) in wb.iter_mut().enumerate().take(hops) {
                    let (mut num, mut den) = (0.0f32, 1e-9f32);
                    for (r, a) in r[tau..hops].iter().zip(hd) {
                        num += r * a;
                        den += a;
                    }
                    *c *= num / den;
                }
            }
            let sum: f32 = wd.iter().flatten().sum::<f32>().max(1e-9);
            for (c, g) in wd.iter_mut().flatten().zip(gd.iter().flatten()) {
                *c = ADAPT * *c / sum + (1.0 - ADAPT) * g;
            }
        }
    }
    let own = w
        .iter()
        .map(|wd| {
            let weight: Vec<f32> = wd.iter().map(|b| b.iter().sum()).collect();
            (0..hops)
                .map(|t| weight.iter().zip(&v).map(|(c, b)| c * b[t]).sum())
                .collect()
        })
        .collect();
    (h, own)
}

/// Local maxima, at least 7 hops (40 ms) apart.
fn peaks(a: &[f32]) -> Vec<usize> {
    (0..a.len())
        .filter(|&t| {
            let (lo, hi) = (t.saturating_sub(6), (t + 7).min(a.len()));
            let first_max = |(i, v): (usize, &f32)| *v < a[t] || (*v == a[t] && lo + i >= t);
            a[t] > 1e-6 && a[lo..hi].iter().enumerate().all(first_max)
        })
        .collect()
}

/// The level of a drum's normal loud hits, ignoring the many tiny peaks.
fn loud(p: &[f32]) -> f32 {
    let top = percentile(p, 0.98);
    let big: Vec<f32> = p.iter().copied().filter(|v| *v > 0.1 * top).collect();
    percentile(&big, 0.6)
}

/// All drum hits in a drum stem, in time order. A hit has the label KICK,
/// SNARE or both, or HAT for a hat or cymbal on its own (one under a kick or
/// snare isn't felt). `low`, `mid` and `high` are the levels of kick, snare
/// and hat (1 = that drum's typical hit in this song).
pub fn detect(l: &[f32], r: &[f32], rate: u32) -> Vec<Onset> {
    let mono: Vec<f32> = l.iter().zip(r).map(|(a, b)| 0.5 * (a + b)).collect();
    if mono.len() < FFT_LEN || mono.iter().all(|v| v.abs() < 1e-5) {
        return Vec::new();
    }
    let hop_s = HOP as f32 / rate as f32;
    let (used, own) = separate(&mono, rate as f32);
    let hops = mono.len() / HOP + 1;
    // A hit can split over neighbouring hops, so add those up.
    let s: Rows = used
        .iter()
        .map(|a| {
            (0..hops)
                .map(|t| a[t.saturating_sub(1)..(t + 2).min(hops)].iter().sum())
                .collect()
        })
        .collect();
    let near = |d: usize, t: usize| max_of(&s[d][t.saturating_sub(3)..(t + 4).min(hops)]);
    let pk: Vec<Vec<usize>> = s.iter().map(|a| peaks(a)).collect();
    let top: Vec<f32> = (0..DRUMS)
        .map(|d| loud(&pk[d].iter().map(|&t| s[d][t]).collect::<Vec<_>>()))
        .collect();

    // What each of kick and snare leaks into the other in this song.
    let leak = |from: usize, to: usize| -> f32 {
        let ratios: Vec<f32> = pk[from]
            .iter()
            .filter(|&&t| s[from][t] > 0.5 * top[from] && s[from][t] > 0.5 * near(to, t))
            .map(|&t| near(to, t) / s[from][t])
            .collect();
        if ratios.len() < 4 {
            return 0.0;
        }
        LEAK_MARGIN * percentile(&ratios, LEAK_PERCENTILE)
    };
    let from_kick = leak(KICKS, SNARES);
    let from_snare = leak(SNARES, KICKS).min(LEAK_INTO_KICK_MAX);
    let level = |d: usize, t: usize| match d {
        KICKS => (s[d][t] - from_snare * near(SNARES, t)).max(0.0),
        SNARES => (s[d][t] - from_kick * near(KICKS, t)).max(0.0),
        _ => s[d][t],
    };
    let refs: Vec<f32> = (0..DRUMS)
        .map(|d| {
            // Hats by those played alone: a snare's noise isn't a loud hat.
            let alone =
                |t: usize| near(KICKS, t) < 0.2 * top[KICKS] && near(SNARES, t) < 0.2 * top[SNARES];
            let levels: Vec<f32> = pk[d]
                .iter()
                .filter(|&&t| d != HATS || alone(t))
                .map(|&t| level(d, t))
                .collect();
            loud(&levels).max(1e-9)
        })
        .collect();
    let song_ref = max_of(&refs);

    let ringing = |d: usize, t: usize| -> f32 {
        let back = (0.3 / hop_s) as usize;
        let mut level = 0.0f32;
        for (j, p) in pk.iter().enumerate() {
            let g = if j == d { RING_SAME } else { RING_OTHER };
            let before = p.partition_point(|&q| q + 3 < t);
            for &q in p[..before].iter().rev().take_while(|&&q| q + back >= t) {
                level = level.max(g * s[j][q] * (-((t - q) as f32 * hop_s) / RING_FADE).exp());
            }
        }
        level
    };
    let jumps = |d: usize, t: usize| -> bool {
        let after = max_of(&own[d][t.saturating_sub(1)..(t + 5).min(hops)]);
        let before = &own[d][t.saturating_sub(8)..t.saturating_sub(2).max(1)];
        after >= JUMP * before.iter().sum::<f32>() / before.len() as f32
    };
    let mut hits: Vec<(usize, usize, f32)> = Vec::new();
    for d in 0..DRUMS {
        for &t in &pk[d] {
            let a = level(d, t);
            let moment = (0..DRUMS).map(|j| near(j, t)).fold(0.0, f32::max);
            if a >= OWN[d] * refs[d]
                && a >= MOMENT[d] * moment
                && a >= SONG[d] * song_ref
                && a >= ringing(d, t)
                && jumps(d, t)
            {
                hits.push((t, d, a / refs[d]));
            }
        }
    }
    hits.sort_by_key(|h| (h.0, h.1));
    merge(&hits, l, r, rate)
}

fn max_of(v: &[f32]) -> f32 {
    v.iter().copied().fold(0.0, f32::max)
}

/// Join the drums struck together (within 35 ms) into one onset at the time
/// of the loudest, and give it a strength and a side. Levels become relative
/// to the drum's typical hit in this song.
fn merge(hits: &[(usize, usize, f32)], l: &[f32], r: &[f32], rate: u32) -> Vec<Onset> {
    let typical: [f32; DRUMS] = std::array::from_fn(|d| {
        let lv: Vec<f32> = hits.iter().filter(|h| h.1 == d).map(|h| h.2).collect();
        percentile(&lv, 0.5).max(1e-9)
    });
    let together = (0.035 * rate as f32 / HOP as f32) as usize;
    let mut groups: Vec<(usize, [f32; DRUMS])> = Vec::new();
    for &(t, d, a) in hits {
        let a = a / typical[d];
        match groups
            .last_mut()
            .filter(|g| t - g.0 <= together && g.1[d] == 0.0)
        {
            Some(g) => {
                if a > max_of(&g.1) && d != HATS {
                    g.0 = t;
                }
                g.1[d] = a;
            }
            None => {
                let mut lv = [0.0; DRUMS];
                lv[d] = a;
                groups.push((t, lv));
            }
        }
    }
    groups
        .into_iter()
        .map(|(t, lv)| {
            let mut kinds = 0;
            for d in 0..HATS {
                if lv[d] > 0.0 {
                    kinds |= KINDS[d];
                }
            }
            if kinds == 0 {
                kinds = HAT;
            }
            // A typical kick or snare is 0.85, so accents can stand out and
            // ghost notes stay soft. Hats stay below any clear kick or snare.
            let strength = if kinds == HAT {
                (0.5 * lv[HATS].sqrt()).min(0.6)
            } else {
                (0.85 * lv[KICKS].max(lv[SNARES]).sqrt()).min(1.0)
            };
            let from = (t * HOP).min(l.len());
            let to = (from + (0.03 * rate as f32) as usize).min(l.len());
            let energy = |x: &[f32]| x[from..to].iter().map(|v| v * v).sum::<f32>();
            let (el, er) = (energy(l), energy(r));
            Onset {
                time: (t * HOP) as f64 / rate as f64,
                strength,
                kinds,
                low: lv[KICKS],
                mid: lv[SNARES],
                high: lv[HATS],
                pan: if el + er > 1e-12 {
                    (er - el) / (el + er)
                } else {
                    0.0
                },
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 44_100;

    struct Noise(u32);
    impl Noise {
        fn next(&mut self) -> f32 {
            self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (self.0 >> 8) as f32 / (1u32 << 23) as f32 - 1.0
        }
    }

    /// Add `sound(seconds since the hit, noise, high noise)` at `at`.
    fn add(x: &mut [f32], at: f64, sound: impl Fn(f32, f32, f32) -> f32) {
        let start = (at * RATE as f64) as usize;
        let (mut n, mut last) = (Noise(7 + start as u32), 0.0);
        for (i, v) in x[start..].iter_mut().take(RATE as usize / 2).enumerate() {
            let w = n.next();
            *v += sound(i as f32 / RATE as f32, w, 0.5 * (w - last));
            last = w;
        }
    }
    fn sine(f: f32, t: f32) -> f32 {
        (std::f32::consts::TAU * f * t).sin()
    }
    fn kick(x: &mut [f32], at: f64, crack: f32) {
        add(x, at, |t, w, _| {
            0.8 * sine(58.0, t) * (-t / 0.1).exp() + crack * w * (-t / 0.004).exp()
        });
    }
    fn snare(x: &mut [f32], at: f64) {
        add(x, at, |t, w, _| {
            (0.35 * sine(190.0, t) + 0.35 * w) * (-t / 0.07).exp()
        });
    }
    fn hat(x: &mut [f32], at: f64) {
        add(x, at, |t, _, h| 0.15 * h * (-t / 0.03).exp());
    }

    /// Kick on 1 and 3, snare on 2 and 4, hats between, at 120 BPM.
    fn beat(secs: f64, crack: f32) -> Vec<f32> {
        let mut x = vec![0.0; (secs * RATE as f64) as usize];
        for i in 0..((secs - 1.0) / 0.5) as usize {
            let t = 0.25 + i as f64 * 0.5;
            if i % 2 == 0 {
                kick(&mut x, t, crack)
            } else {
                snare(&mut x, t)
            }
            hat(&mut x, t + 0.25);
        }
        x
    }

    /// The label at each half beat must be exactly kick, hat, snare, hat ...
    fn check_beat(x: &[f32]) {
        let on = detect(x, x, RATE);
        for (i, o) in on.iter().enumerate() {
            let want = [KICK, HAT, SNARE, HAT][i % 4];
            assert_eq!(o.kinds, want, "hit {i} at {:.3}", o.time);
            assert!(
                (o.time - (0.25 + i as f64 * 0.25)).abs() < 0.012,
                "hit {i} at {:.3}",
                o.time
            );
        }
        assert_eq!(on.len(), 4 * (x.len() / RATE as usize - 1));
    }

    #[test]
    fn each_drum_gets_its_own_label() {
        check_beat(&beat(13.0, 0.05));
    }

    #[test]
    fn a_kick_with_a_loud_click_is_still_a_kick() {
        check_beat(&beat(13.0, 0.5));
    }

    #[test]
    fn a_kick_under_a_snare_gets_both_labels() {
        let mut x = beat(13.0, 0.05);
        kick(&mut x, 4.75, 0.05); // on a snare
        let on = detect(&x, &x, RATE);
        let o = on.iter().find(|o| (o.time - 4.75).abs() < 0.015).unwrap();
        assert_eq!(o.kinds, KICK | SNARE);
        assert_eq!(on.iter().filter(|o| o.kinds == KICK | SNARE).count(), 1);
    }

    #[test]
    fn a_long_noisy_tail_is_one_hit() {
        let mut x = vec![0.0; 10 * RATE as usize];
        for i in 0..8 {
            // A gated snare: the noise holds for 0.2 s, then stops.
            add(&mut x, 0.5 + i as f64, |t, w, _| {
                if t < 0.2 {
                    0.35 * sine(190.0, t) * (-t / 0.07).exp() + 0.3 * w
                } else {
                    0.0
                }
            });
        }
        let on = detect(&x, &x, RATE);
        assert_eq!(on.iter().filter(|o| o.is(SNARE)).count(), 8, "{on:?}");
    }

    #[test]
    fn silence_and_scraps_have_no_hits() {
        assert!(detect(&[], &[], RATE).is_empty());
        assert!(detect(&[0.0; 300], &[0.0; 300], RATE).is_empty());
        let quiet = vec![0.0; 3 * RATE as usize];
        assert!(detect(&quiet, &quiet, RATE).is_empty());
    }

    #[test]
    fn the_side_follows_the_louder_channel() {
        let x = beat(9.0, 0.05);
        let soft: Vec<f32> = x.iter().map(|v| 0.3 * v).collect();
        assert!(detect(&soft, &x, RATE).iter().all(|o| o.pan > 0.5));
    }
}
