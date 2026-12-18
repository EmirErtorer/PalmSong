//! Host time (the same clock the sound system stamps callbacks with) and the
//! music clock that the haptic output follows.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
pub use mac::*;
#[cfg(not(target_os = "macos"))]
mod other;
#[cfg(not(target_os = "macos"))]
pub use other::*;

/// When the sound in an output callback will be heard, on the host clock.
/// On the Mac cpal already stamps callbacks with host time. Elsewhere its
/// stamps count from when that stream started, so this moves them onto the
/// host clock through the callback's own time, read at its start.
pub fn heard_at_ns(info: &cpal::OutputCallbackInfo) -> u64 {
    let ts = info.timestamp();
    if cfg!(target_os = "macos") {
        return ts.playback.as_nanos() as u64;
    }
    let ahead = ts.playback.saturating_duration_since(ts.callback);
    now_ns() + ahead.as_nanos() as u64
}

/// An f32 stored in an AtomicU32.
#[derive(Default, Debug)]
pub struct AtomicF32(std::sync::atomic::AtomicU32);

impl AtomicF32 {
    pub fn new(v: f32) -> Self {
        AtomicF32(std::sync::atomic::AtomicU32::new(v.to_bits()))
    }
    #[inline]
    pub fn get(&self) -> f32 {
        f32::from_bits(self.0.load(Ordering::Relaxed))
    }
    #[inline]
    pub fn set(&self, v: f32) {
        self.0.store(v.to_bits(), Ordering::Relaxed)
    }
}

#[derive(Default, Debug)]
pub struct AtomicF64(AtomicU64);

impl AtomicF64 {
    pub fn new(v: f64) -> Self {
        AtomicF64(AtomicU64::new(v.to_bits()))
    }
    #[inline]
    pub fn get(&self) -> f64 {
        f64::from_bits(self.0.load(Ordering::Acquire))
    }
    #[inline]
    pub fn set(&self, v: f64) {
        self.0.store(v.to_bits(), Ordering::Release)
    }
}

/// Which track time is audible at which host time, published by the music
/// output callback. A seqlock keeps the pair consistent without locks.
pub struct MusicClock {
    /// Track seconds per second: below 1 the song plays slower. Changes only
    /// while nothing runs.
    pub speed: AtomicF64,
    seq: AtomicU64,
    secs: AtomicU64,
    anchor_ns: AtomicU64,
    running: AtomicBool,
}

impl Default for MusicClock {
    fn default() -> Self {
        MusicClock {
            speed: AtomicF64::new(1.0),
            seq: AtomicU64::new(0),
            secs: AtomicU64::new(0),
            anchor_ns: AtomicU64::new(0),
            running: AtomicBool::new(false),
        }
    }
}

impl MusicClock {
    /// Called from the music callback: `secs` of track time is heard at
    /// host time `anchor_ns`. `running` = time is advancing.
    pub fn publish(&self, secs: f64, anchor_ns: u64, running: bool) {
        self.seq.fetch_add(1, Ordering::AcqRel);
        self.secs.store(secs.to_bits(), Ordering::Relaxed);
        self.anchor_ns.store(anchor_ns, Ordering::Relaxed);
        self.running.store(running, Ordering::Relaxed);
        self.seq.fetch_add(1, Ordering::AcqRel);
    }

    /// Returns (secs at anchor, anchor ns, running).
    pub fn read(&self) -> Option<(f64, u64, bool)> {
        for _ in 0..8 {
            let a = self.seq.load(Ordering::Acquire);
            if a & 1 == 1 {
                std::hint::spin_loop();
                continue;
            }
            let secs = f64::from_bits(self.secs.load(Ordering::Relaxed));
            let anchor = self.anchor_ns.load(Ordering::Relaxed);
            let running = self.running.load(Ordering::Relaxed);
            if self.seq.load(Ordering::Acquire) == a {
                return (anchor != 0).then_some((secs, anchor, running));
            }
        }
        None
    }

    /// Track time audible at host time `ns`.
    pub fn time_at(&self, ns: u64) -> Option<f64> {
        let (secs, anchor, running) = self.read()?;
        if !running {
            return Some(secs);
        }
        Some(secs + (ns as f64 - anchor as f64) * 1e-9 * self.speed.get())
    }

    pub fn reset(&self) {
        self.publish(0.0, 0, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_alarm_never_ends_early() {
        let a = Alarm::new();
        for ms in [0, 1, 7, 20] {
            let due = now_ns() + ms * 1_000_000;
            a.wait_until(due);
            let late = now_ns() - due;
            // Generous: other tests run at the same time.
            assert!(late < 100_000_000, "{late} ns late");
        }
        a.wait_until(0);
    }

    #[test]
    fn clock_extrapolates_only_while_running() {
        let c = MusicClock::default();
        assert!(c.time_at(5).is_none());
        c.publish(10.0, 1_000_000_000, true);
        assert!((c.time_at(1_500_000_000).unwrap() - 10.5).abs() < 1e-9);
        c.speed.set(0.5);
        assert!((c.time_at(1_500_000_000).unwrap() - 10.25).abs() < 1e-9);
        c.publish(10.0, 1_000_000_000, false);
        assert_eq!(c.time_at(9_000_000_000).unwrap(), 10.0);
    }

    #[test]
    fn host_clock_is_monotonic_nanoseconds() {
        let a = now_ns();
        std::thread::sleep(std::time::Duration::from_millis(20));
        let d = now_ns() - a;
        assert!(d > 15_000_000 && d < 200_000_000, "{d}");
    }
}
