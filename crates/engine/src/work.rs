//! Long work in the background, kept out of the way of the music and the windows.

/// Threads for the heavy models: a quarter of the cores, and at least one, stay free.
pub fn threads() -> usize {
    threads_of(cores())
}

/// Threads for what nobody waits for: half the cores.
pub fn few_threads() -> usize {
    (cores() / 2).clamp(1, 4)
}

fn cores() -> usize {
    std::thread::available_parallelism().map_or(4, |n| n.get())
}

fn threads_of(cores: usize) -> usize {
    (cores - cores.div_ceil(4)).clamp(1, 8)
}

/// Lets everything else go first from now on, for a thread that only works in the background.
/// macOS does this by itself, and would move the thread to its slow cores if asked.
pub fn go_easy() {
    #[cfg(target_os = "linux")]
    // SAFETY: plain call; 0 is the calling thread on Linux, and threads it starts are the same.
    unsafe {
        libc::setpriority(libc::PRIO_PROCESS, 0, 10);
    }
    #[cfg(windows)]
    // SAFETY: plain calls on the current thread.
    unsafe {
        use windows_sys::Win32::System::Threading::{
            GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
        };
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
    }
}

/// Gives the system back the memory a heavy model used. Linux keeps it, hundreds of megabytes.
pub fn tidy_memory() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: plain call, safe at any time.
    unsafe {
        libc::malloc_trim(0);
    }
}

#[cfg(test)]
mod tests {
    use super::threads_of;

    #[test]
    fn some_cores_stay_free() {
        assert_eq!([1, 2, 4, 6, 8, 16].map(threads_of), [1, 1, 3, 4, 6, 8]);
    }
}
