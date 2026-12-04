//! Host time (the same mach clock Core Audio stamps callbacks with) and the
//! music clock that the haptic output follows.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

fn timebase() -> (u64, u64) {
    static TB: OnceLock<(u64, u64)> = OnceLock::new();
    *TB.get_or_init(|| {
        let mut info = mach2::mach_time::mach_timebase_info { numer: 0, denom: 0 };
        // SAFETY: plain FFI call that fills the struct.
        unsafe { mach2::mach_time::mach_timebase_info(&mut info) };
        (info.numer.max(1) as u64, info.denom.max(1) as u64)
    })
}

/// Nanoseconds on the host clock, comparable with cpal's `StreamInstant`.
pub fn now_ns() -> u64 {
    // SAFETY: no arguments, reads the monotonic clock.
    ticks_to_ns(unsafe { mach2::mach_time::mach_absolute_time() })
}

/// Core Audio's host time in nanoseconds.
pub fn ticks_to_ns(t: u64) -> u64 {
    let (n, d) = timebase();
    (t as u128 * n as u128 / d as u128) as u64
}

fn ticks(ns: u64) -> u64 {
    let (n, d) = timebase();
    (ns as u128 * d as u128 / n as u128) as u64
}

/// Sleep until the host clock reads `ns` (much more exact than a plain sleep
/// on a real-time thread).
pub fn sleep_until_ns(ns: u64) {
    if now_ns() < ns {
        // SAFETY: plain call; a deadline in the past returns at once.
        unsafe { mach2::mach_time::mach_wait_until(ticks(ns)) };
    }
}

/// Waits that end on time even while another window is full screen. macOS
/// then holds back the timers of programs behind it: an ordinary wait ends
/// about 110 ms late (worst 200), in a real-time thread as well. A timer
/// marked critical was never more than 0.2 ms late in the same test.
pub struct Alarm(libc::c_int);

impl Alarm {
    pub fn new() -> Alarm {
        // SAFETY: plain call. If it fails, `wait_until` falls back.
        Alarm(unsafe { libc::kqueue() })
    }

    /// Wait until `ns` on the host clock. Returns at once if that's over.
    pub fn wait_until(&self, ns: u64) {
        while now_ns() < ns {
            // SAFETY: all zeros is a valid event, and the queue and the
            // pointers outlive the call.
            let r = unsafe {
                let mut timer: libc::kevent64_s = std::mem::zeroed();
                timer.ident = 1;
                timer.filter = libc::EVFILT_TIMER;
                timer.flags = libc::EV_ADD | libc::EV_ONESHOT;
                timer.fflags = libc::NOTE_ABSOLUTE | libc::NOTE_CRITICAL | libc::NOTE_MACHTIME;
                timer.data = ticks(ns) as i64;
                let mut fired = timer;
                libc::kevent64(self.0, &timer, 1, &mut fired, 1, 0, std::ptr::null())
            };
            if r != 1 {
                return sleep_until_ns(ns);
            }
        }
    }
}

impl Default for Alarm {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for Alarm {
    fn drop(&mut self) {
        // SAFETY: closes the queue this struct opened.
        unsafe { libc::close(self.0) };
    }
}

/// Ask for real-time scheduling, for a thread that wakes every `period_ns`
/// and works briefly. Without it wake-ups can be milliseconds late.
pub fn make_thread_realtime(period_ns: u64) {
    use mach2::thread_policy::*;
    let mut p = thread_time_constraint_policy {
        period: ticks(period_ns) as u32,
        computation: ticks(500_000) as u32,
        constraint: ticks(2_000_000) as u32,
        preemptible: 1,
    };
    // SAFETY: the policy struct and its count match the flavour.
    let r = unsafe {
        thread_policy_set(
            mach2::mach_init::mach_thread_self(),
            THREAD_TIME_CONSTRAINT_POLICY,
            (&raw mut p).cast(),
            THREAD_TIME_CONSTRAINT_POLICY_COUNT,
        )
    };
    if r != 0 {
        log::warn!("no real-time scheduling ({r})");
    }
}

/// Undo [`make_thread_realtime`].
pub fn make_thread_normal() {
    use mach2::thread_policy::*;
    let mut p = thread_standard_policy { no_data: 0 };
    // SAFETY: this flavour takes no data.
    unsafe {
        thread_policy_set(
            mach2::mach_init::mach_thread_self(),
            THREAD_STANDARD_POLICY,
            (&raw mut p).cast(),
            THREAD_STANDARD_POLICY_COUNT,
        )
    };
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
#[derive(Default)]
pub struct MusicClock {
    seq: AtomicU64,
    secs: AtomicU64,
    anchor_ns: AtomicU64,
    running: AtomicBool,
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
        Some(secs + (ns as f64 - anchor as f64) * 1e-9)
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
