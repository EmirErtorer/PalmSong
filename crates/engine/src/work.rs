//! Long work in the background, kept out of the way of the music and the windows.

/// Threads for the heavy models: a quarter of the cores, and at least one, stay free.
pub fn threads() -> usize {
    threads_of(cores()).min(real_cores().unwrap_or(usize::MAX))
}

/// Cores without the second thread each has on most Intel and AMD processors: two threads of a
/// model on one core only get in each other's way. None if it can't be told, or doesn't matter.
#[cfg(target_os = "linux")]
fn real_cores() -> Option<usize> {
    let cpus = std::fs::read_dir("/sys/devices/system/cpu").ok()?.flatten();
    let siblings = cpus.filter_map(|c| std::fs::read_to_string(c.path().join("topology/thread_siblings_list")).ok());
    let cores = siblings.collect::<std::collections::HashSet<_>>().len();
    (cores > 0).then_some(cores)
}

#[cfg(windows)]
fn real_cores() -> Option<usize> {
    use windows_sys::Win32::System::SystemInformation::{
        GetLogicalProcessorInformation, RelationProcessorCore, SYSTEM_LOGICAL_PROCESSOR_INFORMATION,
    };
    const ONE: usize = size_of::<SYSTEM_LOGICAL_PROCESSOR_INFORMATION>();
    let mut bytes = 0u32;
    // SAFETY: with no room given it only says how much it needs.
    unsafe { GetLogicalProcessorInformation(std::ptr::null_mut(), &mut bytes) };
    let mut found = Vec::<SYSTEM_LOGICAL_PROCESSOR_INFORMATION>::with_capacity((bytes as usize).div_ceil(ONE));
    // SAFETY: the list has room for `bytes`, and the call says how many it filled.
    unsafe {
        if GetLogicalProcessorInformation(found.as_mut_ptr(), &mut bytes) == 0 {
            return None;
        }
        found.set_len(bytes as usize / ONE);
    }
    let cores = found.iter().filter(|i| i.Relationship == RelationProcessorCore).count();
    (cores > 0).then_some(cores)
}

#[cfg(not(any(windows, target_os = "linux")))]
fn real_cores() -> Option<usize> {
    None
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

/// The same for a whole program that only works in the background, with every thread it starts.
pub fn all_go_easy() {
    go_easy();
    #[cfg(windows)]
    // SAFETY: plain call on the current process.
    unsafe {
        use windows_sys::Win32::System::Threading::{
            BELOW_NORMAL_PRIORITY_CLASS, GetCurrentProcess, SetPriorityClass,
        };
        SetPriorityClass(GetCurrentProcess(), BELOW_NORMAL_PRIORITY_CLASS);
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
