//! Host time, exact waits and real-time threads on Windows and Linux. The host clock is the
//! system's monotonic one (`CLOCK_MONOTONIC`, or the performance counter); `heard_at_ns` moves
//! output callbacks onto it.

/// Nanoseconds on the host clock. Never zero.
#[cfg(not(windows))]
pub fn now_ns() -> u64 {
    let mut ts = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: plain FFI call that fills the struct.
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts) };
    ts.tv_sec as u64 * 1_000_000_000 + ts.tv_nsec as u64
}

/// Nanoseconds on the host clock. Never zero.
#[cfg(windows)]
pub fn now_ns() -> u64 {
    use std::sync::OnceLock;
    use windows_sys::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
    static FREQ: OnceLock<u64> = OnceLock::new();
    let freq = *FREQ.get_or_init(|| {
        let mut f = 0i64;
        // SAFETY: plain FFI call that fills the integer.
        unsafe { QueryPerformanceFrequency(&mut f) };
        f.max(1) as u64
    });
    let mut c = 0i64;
    // SAFETY: plain FFI call that fills the integer.
    unsafe { QueryPerformanceCounter(&mut c) };
    (c as u128 * 1_000_000_000 / freq as u128) as u64 + 1
}

/// Sleep until the host clock reads `ns`.
#[cfg(not(windows))]
pub fn sleep_until_ns(ns: u64) {
    let ts =
        libc::timespec { tv_sec: (ns / 1_000_000_000) as libc::time_t, tv_nsec: (ns % 1_000_000_000) as libc::c_long };
    // An absolute wait on the same clock: a deadline in the past returns at
    // once, and a signal just means waiting again.
    // SAFETY: the timespec outlives the call.
    while now_ns() < ns
        && unsafe { libc::clock_nanosleep(libc::CLOCK_MONOTONIC, libc::TIMER_ABSTIME, &ts, std::ptr::null_mut()) }
            == libc::EINTR
    {}
}

/// Sleep until the host clock reads `ns`. A high-resolution waitable timer
/// gets within about half a millisecond; the rest is a short spin.
#[cfg(windows)]
pub fn sleep_until_ns(ns: u64) {
    use windows_sys::Win32::System::Threading::{
        CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CreateWaitableTimerExW, INFINITE, SetWaitableTimer, TIMER_ALL_ACCESS,
        WaitForSingleObject,
    };
    const SPIN_NS: u64 = 500_000;
    let now = now_ns();
    if now >= ns {
        return;
    }
    if ns - now > SPIN_NS {
        thread_local! {
            static TIMER: windows_sys::Win32::Foundation::HANDLE = unsafe {
                // SAFETY: no name or security attributes; checked for null below.
                CreateWaitableTimerExW(std::ptr::null(), std::ptr::null(), CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS)
            };
        }
        // Negative = relative, in 100 ns units.
        let due = -(((ns - now - SPIN_NS) / 100) as i64);
        let waited = TIMER.with(|&t| {
            // SAFETY: the timer handle lives as long as this thread.
            !t.is_null()
                && unsafe { SetWaitableTimer(t, &due, 0, None, std::ptr::null(), 0) } != 0
                && unsafe { WaitForSingleObject(t, INFINITE) } == 0
        });
        if !waited {
            std::thread::sleep(std::time::Duration::from_nanos(ns.saturating_sub(now_ns()).saturating_sub(SPIN_NS)));
        }
    }
    while now_ns() < ns {
        std::hint::spin_loop();
    }
}

/// Waits that end on time. An exact sleep is enough: Windows and Linux don't hold back background
/// programs' timers as macOS does.
#[derive(Default)]
pub struct Alarm;

impl Alarm {
    pub fn new() -> Alarm {
        Alarm
    }

    /// Wait until `ns` on the host clock. Returns at once if that's over.
    pub fn wait_until(&self, ns: u64) {
        sleep_until_ns(ns);
    }
}

/// Ask for real-time scheduling, for a thread that wakes every `period_ns` and works briefly.
/// Without the user's real-time limit on Linux (most desktops give it to the audio group) the
/// thread stays normal and may wake a little late.
#[cfg(not(windows))]
pub fn make_thread_realtime(_period_ns: u64) {
    let p = libc::sched_param { sched_priority: 20 };
    // SAFETY: plain call on the current thread.
    let r = unsafe { libc::pthread_setschedparam(libc::pthread_self(), libc::SCHED_FIFO, &p) };
    if r != 0 {
        log::warn!("no real-time scheduling ({r})");
    }
}

/// Undo [`make_thread_realtime`].
#[cfg(not(windows))]
pub fn make_thread_normal() {
    let p = libc::sched_param { sched_priority: 0 };
    // SAFETY: plain call on the current thread.
    unsafe { libc::pthread_setschedparam(libc::pthread_self(), libc::SCHED_OTHER, &p) };
}

#[cfg(windows)]
thread_local! {
    static MMCSS: std::cell::Cell<windows_sys::Win32::Foundation::HANDLE> = const { std::cell::Cell::new(std::ptr::null_mut()) };
}

/// Ask for real-time scheduling: the "Pro Audio" multimedia class, which
/// Windows gives audio threads.
#[cfg(windows)]
pub fn make_thread_realtime(_period_ns: u64) {
    use windows_sys::Win32::System::Threading::AvSetMmThreadCharacteristicsW;
    // Windows refuses a second request from the same thread.
    if MMCSS.with(|c| !c.get().is_null()) {
        return;
    }
    let name: Vec<u16> = "Pro Audio\0".encode_utf16().collect();
    let mut index = 0u32;
    // SAFETY: the name is null-terminated and outlives the call.
    let h = unsafe { AvSetMmThreadCharacteristicsW(name.as_ptr(), &mut index) };
    if h.is_null() {
        log::warn!("no real-time scheduling");
    }
    MMCSS.with(|c| c.set(h));
}

/// Undo [`make_thread_realtime`].
#[cfg(windows)]
pub fn make_thread_normal() {
    use windows_sys::Win32::System::Threading::AvRevertMmThreadCharacteristics;
    MMCSS.with(|c| {
        let h = c.replace(std::ptr::null_mut());
        if !h.is_null() {
            // SAFETY: the handle came from AvSetMmThreadCharacteristicsW on this thread.
            unsafe { AvRevertMmThreadCharacteristics(h) };
        }
    });
}
