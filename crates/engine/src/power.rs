//! Keeping long background work polite: no draining the battery, and no
//! falling asleep halfway while the Mac is plugged in.

#[cfg(unix)]
use std::process::{Child, Command, Stdio};

/// Below this, on battery, background work waits for the charger.
const LOW_BATTERY: u32 = 30;

/// On battery power and running low. False when it can't be told.
#[cfg(target_os = "macos")]
pub fn battery_low() -> bool {
    Command::new("/usr/bin/pmset")
        .args(["-g", "batt"])
        .stdin(Stdio::null())
        .output()
        .is_ok_and(|o| is_low(&String::from_utf8_lossy(&o.stdout)))
}

#[cfg(target_os = "macos")]
fn is_low(report: &str) -> bool {
    let percent = report
        .split_once('%')
        .and_then(|(before, _)| before.rsplit(|c: char| !c.is_ascii_digit()).next())
        .and_then(|n| n.parse::<u32>().ok());
    report.contains("'Battery Power'") && percent.is_some_and(|p| p < LOW_BATTERY)
}

/// On battery power and running low. False when it can't be told.
#[cfg(target_os = "linux")]
pub fn battery_low() -> bool {
    let Ok(dir) = std::fs::read_dir("/sys/class/power_supply") else {
        return false;
    };
    let read = |p: std::path::PathBuf| std::fs::read_to_string(p).map(|s| s.trim().to_string()).unwrap_or_default();
    dir.flatten().any(|e| {
        let p = e.path();
        read(p.join("type")) == "Battery"
            && read(p.join("status")) == "Discharging"
            && read(p.join("capacity")).parse::<u32>().is_ok_and(|c| c < LOW_BATTERY)
    })
}

/// On battery power and running low. False when it can't be told.
#[cfg(windows)]
pub fn battery_low() -> bool {
    use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    // SAFETY: all zeros is a valid status, and the call fills it.
    let mut st: SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
    // SAFETY: the struct outlives the call.
    if unsafe { GetSystemPowerStatus(&mut st) } == 0 {
        return false;
    }
    // ACLineStatus 0 = on battery; BatteryLifePercent 255 = unknown.
    st.ACLineStatus == 0 && st.BatteryLifePercent != 255 && (st.BatteryLifePercent as u32) < LOW_BATTERY
}

/// While this exists, the computer doesn't go to sleep on its own (on the
/// Mac only on mains power). It ends with the app even after a crash.
#[cfg(target_os = "macos")]
pub struct KeepAwake(Child);

#[cfg(target_os = "macos")]
impl KeepAwake {
    pub fn start() -> Option<KeepAwake> {
        Command::new("/usr/bin/caffeinate")
            .args(["-s", "-w", &std::process::id().to_string()])
            .stdin(Stdio::null())
            .spawn()
            .ok()
            .map(KeepAwake)
    }
}

/// While this exists, the computer doesn't go to sleep on its own. A
/// systemd inhibitor held by a helper that ends with the app.
#[cfg(target_os = "linux")]
pub struct KeepAwake(Child);

#[cfg(target_os = "linux")]
impl KeepAwake {
    pub fn start() -> Option<KeepAwake> {
        Command::new("systemd-inhibit")
            .args(["--what=sleep:idle", "--who=PalmSong", "--why=Preparing songs", "--mode=block"])
            .args(["tail", &format!("--pid={}", std::process::id()), "-f", "/dev/null"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .ok()
            .map(KeepAwake)
    }
}

#[cfg(unix)]
impl Drop for KeepAwake {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// While this exists, the computer doesn't go to sleep on its own. Windows
/// drops the request with the process.
#[cfg(windows)]
pub struct KeepAwake(windows_sys::Win32::Foundation::HANDLE);

// SAFETY: a power request handle may be used and closed from any thread.
#[cfg(windows)]
unsafe impl Send for KeepAwake {}

#[cfg(windows)]
impl KeepAwake {
    pub fn start() -> Option<KeepAwake> {
        use windows_sys::Win32::System::Power::{PowerCreateRequest, PowerRequestSystemRequired, PowerSetRequest};
        use windows_sys::Win32::System::Threading::{
            POWER_REQUEST_CONTEXT_SIMPLE_STRING, REASON_CONTEXT, REASON_CONTEXT_0,
        };
        let mut why: Vec<u16> = "Preparing songs\0".encode_utf16().collect();
        let ctx = REASON_CONTEXT {
            Version: 0,
            Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING,
            Reason: REASON_CONTEXT_0 { SimpleReasonString: why.as_mut_ptr() },
        };
        // SAFETY: the context and its string outlive the call.
        let h = unsafe { PowerCreateRequest(&ctx) };
        // INVALID_HANDLE_VALUE is -1.
        if h.is_null() || h as isize == -1 {
            return None;
        }
        // SAFETY: a fresh request handle.
        if unsafe { PowerSetRequest(h, PowerRequestSystemRequired) } == 0 {
            // SAFETY: closes the handle opened above.
            unsafe { windows_sys::Win32::Foundation::CloseHandle(h) };
            return None;
        }
        Some(KeepAwake(h))
    }
}

#[cfg(windows)]
impl Drop for KeepAwake {
    fn drop(&mut self) {
        // SAFETY: closing the request ends it.
        unsafe { windows_sys::Win32::Foundation::CloseHandle(self.0) };
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::is_low;

    #[test]
    fn reads_the_battery_report() {
        let on = |source: &str, p: u32| {
            format!(
                "Now drawing from '{source}'\n -InternalBattery-0 (id=31195235)\t{p}%; discharging; 7:43 remaining present: true\n"
            )
        };
        assert!(is_low(&on("Battery Power", 29)));
        assert!(!is_low(&on("Battery Power", 100)));
        assert!(!is_low(&on("AC Power", 5)));
        assert!(!is_low("Now drawing from 'AC Power'\n"));
        assert!(!is_low(""));
    }
}
