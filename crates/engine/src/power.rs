//! Keeping long background work polite: no draining the battery, and no
//! falling asleep halfway while the Mac is plugged in.

use std::process::{Child, Command, Stdio};

/// Below this, on battery, background work waits for the charger.
const LOW_BATTERY: u32 = 30;

/// On battery power and running low. False when it can't be told.
pub fn battery_low() -> bool {
    Command::new("/usr/bin/pmset")
        .args(["-g", "batt"])
        .stdin(Stdio::null())
        .output()
        .is_ok_and(|o| is_low(&String::from_utf8_lossy(&o.stdout)))
}

fn is_low(report: &str) -> bool {
    let percent = report
        .split_once('%')
        .and_then(|(before, _)| before.rsplit(|c: char| !c.is_ascii_digit()).next())
        .and_then(|n| n.parse::<u32>().ok());
    report.contains("'Battery Power'") && percent.is_some_and(|p| p < LOW_BATTERY)
}

/// While this exists, a Mac on mains power doesn't go to sleep on its own.
/// On battery it has no effect. It ends with the app even after a crash.
pub struct KeepAwake(Child);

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

impl Drop for KeepAwake {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[cfg(test)]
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
