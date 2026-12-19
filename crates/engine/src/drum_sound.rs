//! The song's own drums for Song mode. The drum hits say when a drum plays; the sound of the song
//! at that moment says what it feels like: a deep long kick, a dry knock, a snare that rings.

use crate::dsp::{Biquad, Envelope, Smoothed};
use crate::feel::RATE;

/// The longest a hit is felt (seconds).
const LONGEST: f32 = 0.25;
/// The quietest sound (full scale = 1) that is brought up to full strength.
const FAINTEST: f32 = 0.02;

/// One band of the song, heard only where a drum sticks out of it.
struct Band {
    level: Envelope,
    /// The level under the hits: it falls fast and rises slowly.
    under: f32,
    /// The same, when the last hit started.
    before: f32,
    /// The loudest hit so far, which counts as full strength. Forgotten over half a minute.
    loudest: f32,
    open: Smoothed,
    since: f32,
    amp: f32,
}

impl Band {
    fn new() -> Band {
        Band {
            level: Envelope::new(RATE, 0.001, 0.025),
            under: 0.0,
            before: 0.0,
            loudest: FAINTEST,
            open: Smoothed::new(RATE, 0.0, 0.002),
            since: LONGEST,
            amp: 0.0,
        }
    }

    fn hit(&mut self, amp: f32) {
        self.before = self.under;
        self.since = 0.0;
        self.amp = amp;
    }

    /// One sample: what the drum adds to the band, 1 for a loud hit.
    #[inline]
    fn tick(&mut self, x: f32) -> f32 {
        let level = self.level.process(x);
        let follow = if level < self.under { 0.02 } else { 0.3 };
        self.under += (level - self.under) / (follow * RATE);
        self.loudest = (self.loudest * (1.0 - 1.0 / (30.0 * RATE))).max(FAINTEST);
        if self.since < LONGEST {
            self.since += 1.0 / RATE;
            // What was there before the hit is taken out of it, so a drum over a loud bass ends
            // when the drum does (with some margin, as a bass isn't perfectly even).
            let rest = (1.3 * self.before / level.max(1e-6)).min(1.0);
            let end = ((LONGEST - self.since) / (0.5 * LONGEST)).clamp(0.0, 1.0);
            self.open.set((1.0 - rest * rest).sqrt() * end);
            self.loudest = self.loudest.max(level * self.open.target);
        } else {
            self.open.set(0.0);
        }
        x * self.open.tick() / self.loudest * self.amp
    }
}

pub struct DrumSound {
    low_hp: Biquad,
    low_lp: Biquad,
    deep: Biquad,
    deep_up: Biquad,
    body_hp: Biquad,
    body_lp: Biquad,
    crack: Biquad,
    crack_level: Envelope,
    grain: Biquad,
    noise: u32,
    kick: Band,
    body: Band,
    rattle: Band,
}

impl DrumSound {
    pub fn new() -> DrumSound {
        let q = std::f32::consts::FRAC_1_SQRT_2;
        DrumSound {
            low_hp: Biquad::highpass(RATE, 30.0, q),
            low_lp: Biquad::lowpass(RATE, 160.0, q),
            deep: Biquad::lowpass(RATE, 60.0, q),
            deep_up: Biquad::highpass(RATE, 50.0, q),
            body_hp: Biquad::highpass(RATE, 130.0, q),
            body_lp: Biquad::lowpass(RATE, 400.0, q),
            crack: Biquad::highpass(RATE, 1500.0, q),
            crack_level: Envelope::new(RATE, 0.001, 0.008),
            grain: Biquad::bandpass(RATE, 230.0, 0.7),
            noise: 1,
            kick: Band::new(),
            body: Band::new(),
            rattle: Band::new(),
        }
    }

    pub fn kick(&mut self, amp: f32) {
        self.kick.hit(amp);
    }

    pub fn snare(&mut self, amp: f32) {
        self.body.hit(amp);
        self.rattle.hit(amp);
    }

    /// One sample of the song in, the drums out.
    #[inline]
    pub fn tick(&mut self, mix: f32) -> f32 {
        let low = self.low_lp.process(self.low_hp.process(mix));
        // The controller hardly plays the deepest kicks: they're felt an octave up as well.
        let up = self.deep_up.process(self.deep.process(low).abs());
        let kick = self.kick.tick(low + up);
        let body = self.body.tick(self.body_lp.process(self.body_hp.process(mix)));
        // The rattle of a snare is far too high to feel, so it becomes a rough low one that lasts
        // just as long.
        self.noise = self.noise.wrapping_mul(1664525).wrapping_add(1013904223);
        let noise = (self.noise >> 9) as f32 / (1u32 << 23) as f32 * 2.0 - 1.0;
        let level = self.crack_level.process(self.crack.process(mix));
        let rattle = self.rattle.tick(self.grain.process(noise) * 4.0 * level);
        kick + 0.55 * body + 0.45 * rattle
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Feeds a decaying tone that starts at 0.5 s over a steady bass, and gives back the loudness
    /// in 50 ms steps from the hit on.
    fn felt(hz: f32, decay: f32, bass: f32) -> Vec<f32> {
        let mut d = DrumSound::new();
        let out: Vec<f32> = (0..RATE as usize)
            .map(|i| {
                let t = i as f32 / RATE;
                if i == RATE as usize / 2 {
                    d.kick(1.0);
                }
                let tone = |f: f32| (std::f32::consts::TAU * f * t).sin();
                let hit = if t >= 0.5 { tone(hz) * 0.5 * (-(t - 0.5) / decay).exp() } else { 0.0 };
                d.tick(hit + tone(50.0) * bass)
            })
            .collect();
        assert!(out[..RATE as usize / 2].iter().all(|x| *x == 0.0), "nothing is felt before the hit");
        out[RATE as usize / 2..]
            .chunks(RATE as usize / 20)
            .map(|c| (c.iter().map(|x| x * x).sum::<f32>() / c.len() as f32).sqrt())
            .collect()
    }

    #[test]
    fn a_long_kick_is_felt_longer_than_a_dry_one() {
        let (long, dry) = (felt(60.0, 0.2, 0.0), felt(60.0, 0.02, 0.0));
        assert!(long[0] > 0.3 && dry[0] > 0.1, "{long:?} {dry:?}");
        assert!(long[2] > dry[2] * 8.0, "{long:?} {dry:?}");
        assert!(long[6] < 1e-3, "every hit ends: {long:?}");
    }

    #[test]
    fn the_bass_under_a_kick_is_left_out() {
        let over_bass = felt(60.0, 0.02, 0.2);
        assert!(over_bass[3] < 0.1 * over_bass[0], "{over_bass:?}");
    }
}
