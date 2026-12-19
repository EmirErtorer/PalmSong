//! Light ticks under a finger on the touchpad, for each row of a list that passes. They're mixed
//! in after the music's haptics, so they're there whether a song plays or not.

use std::f32::consts::TAU;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::clock::{AtomicF32, now_ns};
use crate::feel::RATE;

// ---- What to adjust after trying it on a controller ----

/// How strong a tick of strength 1 is, next to the strongest the controller can do.
const STRENGTH: f32 = 0.22;
const HZ: f32 = 190.0;
/// How fast it's over (seconds).
const DECAY: f32 = 0.006;

const LENGTH: f32 = 6.0 * DECAY;
/// A tick that couldn't be played for this long is too late.
const LATE_NS: u64 = 150_000_000;
/// The controller stays ready this long for the next one.
const READY_NS: u64 = 2_000_000_000;

/// Asks for ticks, from any thread.
#[derive(Default)]
pub struct Ticks {
    strength: AtomicF32,
    asked_ns: AtomicU64,
}

impl Ticks {
    /// With a strength of 0 it only gets the controller ready.
    pub fn ask(&self, strength: f32) {
        self.strength.set(strength.clamp(0.0, 1.0));
        self.asked_ns.store(now_ns(), Ordering::Release);
    }

    /// Whether the controller should be ready for ticks.
    pub fn wanted(&self) -> bool {
        now_ns().saturating_sub(self.asked_ns.load(Ordering::Acquire)) < READY_NS
    }

    fn take(&self) -> Option<f32> {
        let strength = self.strength.get();
        if strength <= 0.0 {
            return None;
        }
        self.strength.set(0.0);
        (now_ns().saturating_sub(self.asked_ns.load(Ordering::Acquire)) < LATE_NS).then_some(strength)
    }
}

/// Plays them.
pub struct Ticker {
    t: f32,
    strength: f32,
}

impl Ticker {
    pub fn new() -> Ticker {
        Ticker { t: LENGTH, strength: 0.0 }
    }

    /// Adds the tick to both hands in a buffer with `channels` channels.
    pub fn mix(&mut self, ticks: &Ticks, out: &mut [f32], channels: usize, hands: [usize; 2]) {
        if let Some(s) = ticks.take() {
            (self.t, self.strength) = (0.0, s);
        }
        if self.t >= LENGTH {
            return;
        }
        for frame in out.chunks_exact_mut(channels.max(1)) {
            let v = STRENGTH * self.strength * (TAU * HZ * self.t).sin() * (-self.t / DECAY).exp();
            for h in hands {
                if let Some(x) = frame.get_mut(h) {
                    *x = (*x + v).clamp(-1.0, 1.0);
                }
            }
            self.t += 1.0 / RATE;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tick_is_light_short_and_played_once() {
        let (ticks, mut t) = (Ticks::default(), Ticker::new());
        let mut play = |ticks: &Ticks| {
            let mut out = vec![0.0f32; 4 * 4800];
            t.mix(ticks, &mut out, 4, [2, 3]);
            out
        };
        assert!(!ticks.wanted());
        ticks.ask(1.0);
        assert!(ticks.wanted());
        let out = play(&ticks);
        let peak = out.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(peak > 0.05 && peak < 0.25, "{peak}");
        assert!(out.chunks(4).all(|f| f[0] == 0.0 && f[1] == 0.0 && f[2] == f[3]));
        assert!(out[4 * 2400..].iter().all(|v| v.abs() < 1e-3), "it's over after 50 ms");
        assert!(play(&ticks).iter().all(|v| *v == 0.0));
        // Getting ready isn't felt.
        ticks.ask(0.0);
        assert!(play(&ticks).iter().all(|v| *v == 0.0));
    }
}
