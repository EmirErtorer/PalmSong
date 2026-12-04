//! Listening to sound that isn't known in advance: drum hits and loudness
//! from the past only, a few milliseconds after they happen. It uses the
//! same features and rules as the song analysis (`analysis`), with running
//! statistics in place of whole-song ones.
//!
//! The thresholds are stricter than there. They were chosen on ten songs whose
//! real drum hits are known from their separated drum track (`doctor listen
//! hits`): looking back only, everything looks a bit more like a hit.

use crate::analysis::{
    Analyzer, FFT_LAG_S, FPS, HAT, Hop, KICK, LOW_LAG_S, Onset, SNARE, classify, pan_of,
};

/// How far back the running statistics look.
const MEMORY: usize = (8.0 * FPS) as usize;
/// How often they're renewed (hops).
const RENEW: u32 = 24;
/// Peaks in different bands this close (hops) belong to one hit.
const SAME: u64 = 3;
/// Hops averaged for the local threshold (0.3 s) and the slow trend (50 ms).
const LOCAL: usize = 56;
const TREND: usize = 10;

/// The last `N` values, newest first by index.
struct Past {
    v: Vec<f32>,
    at: usize,
    len: usize,
}

impl Past {
    fn new(n: usize) -> Past {
        Past {
            v: vec![0.0; n],
            at: 0,
            len: 0,
        }
    }

    fn push(&mut self, x: f32) {
        self.at = (self.at + 1) % self.v.len();
        self.v[self.at] = x;
        self.len = (self.len + 1).min(self.v.len());
    }

    /// The value `back` steps ago (0 = the newest).
    fn get(&self, back: usize) -> f32 {
        if back >= self.len {
            return 0.0;
        }
        self.v[(self.at + self.v.len() - back) % self.v.len()]
    }

    fn mean(&self, n: usize) -> f32 {
        let n = n.min(self.len).max(1);
        (0..n).map(|i| self.get(i)).sum::<f32>() / n as f32
    }

    /// Percentiles of everything remembered, in ascending order.
    fn percentiles<const N: usize>(&self, scratch: &mut Vec<f32>, p: [f32; N]) -> [f32; N] {
        scratch.clear();
        scratch.extend((0..self.len).map(|i| self.get(i)));
        scratch.sort_unstable_by(f32::total_cmp);
        p.map(|p| match scratch.len() {
            0 => 0.0,
            n => scratch[((n - 1) as f32 * p).round() as usize],
        })
    }
}

/// One frequency band's onset strength, with its scale and threshold.
struct Band {
    raw: Past,
    /// Scaled strengths, for peak picking and for judging an onset.
    nov: Past,
    scale: f32,
    floor: f32,
    /// How far above the local mean a peak must be, and the least number of
    /// hops between two peaks.
    factor: f32,
    floor_frac: f32,
    gap: u64,
    last: u64,
}

impl Band {
    fn new(factor: f32, floor_frac: f32, gap_s: f64) -> Band {
        Band {
            raw: Past::new(MEMORY),
            nov: Past::new(64),
            scale: 1.0,
            floor: 0.1,
            factor,
            floor_frac,
            gap: (gap_s * FPS) as u64,
            last: 0,
        }
    }

    fn renew(&mut self, scratch: &mut Vec<f32>, least: f32) {
        let [p95, p98] = self.raw.percentiles(scratch, [0.95, 0.98]);
        self.scale = p98.max(least);
        self.floor = p95 / self.scale * self.floor_frac;
    }

    fn push(&mut self, x: f32) {
        self.raw.push(x);
        self.nov.push((x / self.scale).min(1.5));
    }

    /// Was the previous hop (number `hop`) a peak?
    fn peak(&mut self, hop: u64) -> bool {
        let v = self.nov.get(1);
        let is = v > self.nov.mean(LOCAL) * self.factor + self.floor
            && v >= self.nov.get(0)
            && (2..=4).all(|i| v >= self.nov.get(i))
            && hop - self.last >= self.gap;
        if is {
            self.last = hop;
        }
        is
    }

    /// The strongest value in the last few hops.
    fn near(&self) -> f32 {
        (0..4).map(|i| self.nov.get(i)).fold(0.0, f32::max)
    }
}

/// Remembers how strong the hits of one kind were lately.
#[derive(Clone, Copy, Default)]
struct Recent(f32);

impl Recent {
    /// Weak hits next to strong ones are bass notes or noise, not drums.
    fn accept(&mut self, v: f32, frac: f32) -> bool {
        let ok = v >= frac * self.0;
        self.0 = self.0.max(v);
        ok
    }

    fn fade(&mut self) {
        // Halves in about 1.4 s.
        self.0 *= 0.9974;
    }
}

/// Finds hits and loudness in a live 48 kHz stereo signal.
pub struct Ear {
    an: Analyzer,
    low: Band,
    mid: Band,
    high: Band,
    mid_flux: Past,
    high_flux: Past,
    low_e: Past,
    /// RMS of the bass and of everything, where there is sound.
    bass_rms: Past,
    full_rms: Past,
    scratch: Vec<f32>,
    hop: u64,
    recent: [Recent; 3],
    bass_loudness: f32,
}

impl Default for Ear {
    fn default() -> Self {
        Self::new()
    }
}

impl Ear {
    pub fn new() -> Ear {
        Ear {
            an: Analyzer::new(),
            low: Band::new(3.5, 0.2, 0.1),
            mid: Band::new(2.2, 0.2, 0.06),
            high: Band::new(2.5, 0.08, 0.05),
            mid_flux: Past::new(64),
            high_flux: Past::new(64),
            low_e: Past::new(4),
            bass_rms: Past::new(MEMORY),
            full_rms: Past::new(MEMORY),
            scratch: Vec::with_capacity(MEMORY),
            hop: 0,
            recent: [Recent::default(); 3],
            bass_loudness: 0.0,
        }
    }

    /// The loudness to aim the auto-gain at (like `Analysis::bass_loudness`).
    /// 0 until something was heard.
    pub fn bass_loudness(&self) -> f32 {
        self.bass_loudness
    }

    /// Listen to more sound (interleaved stereo at 48 kHz). `hit` gets every
    /// hit found, its time counted in seconds from the first sample.
    pub fn push(&mut self, stereo: &[f32], mut hit: impl FnMut(Onset)) {
        self.an.push(stereo);
        let mut an = std::mem::take(&mut self.an);
        an.take_hops(|h| {
            if let Some(o) = self.hear(h) {
                hit(o);
            }
        });
        self.an = an;
    }

    fn hear(&mut self, h: &Hop) -> Option<Onset> {
        self.hop += 1;
        if h.rms > 1e-3 {
            self.bass_rms.push(h.bass_e.sqrt());
            self.full_rms.push(h.rms);
        }
        // The same measures as `analysis::finish`, looking back only.
        let before = self.low_e.get(0).min(self.low_e.get(1));
        self.low_e.push(h.low_e);
        let rise = ((1e-7 + h.low_e).ln() - (1e-7 + before).ln()).max(0.0);
        self.low.push(rise * h.low_e.sqrt().min(1.0).powf(0.25));
        self.mid_flux.push(h.mid_flux);
        self.high_flux.push(h.high_flux);
        self.mid
            .push((h.mid_flux - 0.5 * self.mid_flux.mean(TREND)).max(0.0));
        self.high
            .push((h.high_flux - 0.5 * self.high_flux.mean(TREND)).max(0.0));
        self.recent.iter_mut().for_each(Recent::fade);
        // At first there's little to compare with: renew at every hop.
        if self.hop < 4 * RENEW as u64 || self.hop.is_multiple_of(RENEW as u64) {
            self.renew();
        }
        // A peak is only known one hop later. By then the other bands have had
        // time to react as well.
        let prev = self.hop - 1;
        let peaks = [
            self.low.peak(prev),
            self.mid.peak(prev),
            self.high.peak(prev),
        ];
        if h.rms < 1e-4 || peaks == [false; 3] {
            return None;
        }
        self.judge(h, prev, peaks)
    }

    fn renew(&mut self) {
        let s = &mut self.scratch;
        // Below these, a band is as good as silent.
        self.low.renew(s, 0.05);
        self.mid.renew(s, 0.5);
        self.high.renew(s, 0.5);
        let [bass] = self.bass_rms.percentiles(s, [0.9]);
        let [full] = self.full_rms.percentiles(s, [0.9]);
        // Speech has hardly any bass. It mustn't be pushed up to the strength
        // of music.
        self.bass_loudness = bass.max(0.3 * full);
    }

    /// What's the hit that peaked at `hop`?
    fn judge(&mut self, h: &Hop, hop: u64, peaks: [bool; 3]) -> Option<Onset> {
        let [low, mid, high]: [f32; 3] = std::array::from_fn(|b| {
            let band = [&self.low, &self.mid, &self.high][b];
            if peaks[b] {
                band.nov.get(1)
            } else if hop - band.last <= SAME {
                // Part of the same hit: a kick's click comes just after its
                // low end and is no snare of its own.
                band.near()
            } else {
                band.near() * 0.5
            }
        });
        let mut kinds = classify(peaks, low, mid, high);
        // Bright and thin: a hat, even with a little of it in the middle.
        if kinds == SNARE && mid < 0.55 * high {
            kinds = if peaks[2] { HAT } else { 0 };
        }
        for (i, (kind, v, frac)) in [
            (KICK, low, 0.5),
            (SNARE, mid.min(high * 1.5), 0.45),
            (HAT, high, 0.4),
        ]
        .into_iter()
        .enumerate()
        {
            if kinds & kind != 0 && !self.recent[i].accept(v, frac) {
                kinds &= !kind;
            }
        }
        if kinds == 0 {
            return None;
        }
        let (lag, pan) = if kinds & KICK != 0 {
            (LOW_LAG_S, pan_of(h.low_l, h.low_r))
        } else if kinds & SNARE != 0 {
            (FFT_LAG_S, pan_of(h.mid_l, h.mid_r))
        } else {
            (FFT_LAG_S, pan_of(h.high_l, h.high_r))
        };
        Some(Onset {
            time: (hop as f64 / FPS - lag).max(0.0),
            strength: (low.max(mid).max(high) / 1.2).clamp(0.0, 1.0),
            kinds,
            low,
            mid,
            high,
            pan,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::RATE;
    use crate::analysis::tests::{drum_track, score};

    /// Everything heard, and how late each hit was known (s).
    fn listen(ear: &mut Ear, audio: &[[f32; 2]]) -> (Vec<Onset>, f64) {
        let (mut hits, mut late, mut frames) = (Vec::new(), 0.0f64, 0);
        for c in audio.chunks(128) {
            frames += c.len();
            ear.push(c.as_flattened(), |o| {
                late = late.max(frames as f64 / RATE as f64 - o.time);
                hits.push(o);
            });
        }
        (hits, late)
    }

    #[test]
    fn hits_are_found_soon_after_they_happen() {
        for bpm in [90.0, 128.0, 170.0] {
            let t = drum_track(bpm, 16, 0.5);
            let (hits, late) = listen(&mut Ear::new(), &t.audio);
            let of =
                |k: u8| -> Vec<f64> { hits.iter().filter(|o| o.is(k)).map(|o| o.time).collect() };
            for (name, kind, truth) in [
                ("kick", KICK, &t.kicks),
                ("snare", SNARE, &t.snares),
                ("hat", HAT, &t.hats),
            ] {
                let (recall, precision, err) = score(&of(kind), truth, 0.03);
                assert!(
                    recall > 0.9 && precision > 0.9,
                    "{name} at {bpm}: {recall:.2} {precision:.2}"
                );
                assert!(err < 0.012, "{name} at {bpm}: {err} s off");
            }
            assert!(late < 0.025, "{late} s late");
        }
    }

    #[test]
    fn silence_has_no_hits_and_no_loudness() {
        let mut ear = Ear::new();
        let (hits, _) = listen(&mut ear, &vec![[0.0; 2]; RATE as usize * 3]);
        assert!(hits.is_empty());
        assert_eq!(ear.bass_loudness(), 0.0);
        // The first kick after it is felt.
        let t = drum_track(120.0, 2, 0.2);
        let (hits, _) = listen(&mut ear, &t.audio);
        let first = hits.iter().find(|o| o.is(KICK)).map(|o| o.time - 3.0);
        assert!(first.is_some_and(|f| (f - 0.2).abs() < 0.03), "{first:?}");
    }

    #[test]
    fn loudness_follows_the_music_but_not_speech() {
        let tone = |hz: f32, amp: f32, secs: usize| -> Vec<[f32; 2]> {
            (0..RATE as usize * secs)
                .map(|i| [(std::f32::consts::TAU * hz * i as f32 / RATE as f32).sin() * amp; 2])
                .collect()
        };
        let mut ear = Ear::new();
        listen(&mut ear, &tone(60.0, 0.1, 3));
        let quiet = ear.bass_loudness();
        assert!((0.05..0.09).contains(&quiet), "{quiet}");
        // A louder song: found within its first seconds.
        listen(&mut ear, &tone(60.0, 0.6, 3));
        assert!(ear.bass_loudness() > 4.0 * quiet, "{}", ear.bass_loudness());
        // No bass at all: the gain stays modest.
        let mut ear = Ear::new();
        listen(&mut ear, &tone(400.0, 0.3, 3));
        assert!(ear.bass_loudness() > 0.05, "{}", ear.bass_loudness());
    }
}
