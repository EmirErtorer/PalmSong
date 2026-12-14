//! The Mac's mach clock, the one Core Audio stamps its callbacks with.

use std::sync::OnceLock;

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

