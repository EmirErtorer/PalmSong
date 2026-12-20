//! The log file, and a text about this computer and what went wrong that can
//! be pasted into a bug report. Nothing is ever sent.

use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use parking_lot::Mutex;
use serde::Serialize;

use crate::state::AppState;

const NOW: &str = "palmsong.log";
const LAST: &str = "palmsong-last.log";
/// How much of each log goes into a report.
const LINES: usize = 150;
/// A log stops growing here.
const FULL: u64 = 5_000_000;

static LOG: OnceLock<(PathBuf, Mutex<(File, u64)>)> = OnceLock::new();

/// Writes to the terminal, and to the log file once it's open.
struct Both;

impl Write for Both {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        let _ = io::stderr().write_all(b);
        if let Some((_, f)) = LOG.get() {
            let mut f = f.lock();
            if f.1 < FULL {
                f.1 += b.len() as u64;
                let _ = f.0.write_all(b);
            }
        }
        Ok(b.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub fn start_logging() {
    // Reading files says a lot that's only useful while developing.
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or(
        "info,symphonia=warn,symphonia_bundle_mp3=warn,symphonia_core=warn,symphonia_metadata=warn",
    ))
    .target(env_logger::Target::Pipe(Box::new(Both)))
    .init();
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |i| {
        log::error!("PANIC {i}\n{}", std::backtrace::Backtrace::force_capture());
        usual(i);
    }));
}

/// From now on the log is also kept in this folder; the one of the last time
/// stays beside it.
pub fn keep_log(dir: &Path) {
    let file = dir.join(NOW);
    let _ = std::fs::create_dir_all(dir);
    let _ = std::fs::rename(&file, dir.join(LAST));
    match File::create(&file) {
        Ok(f) => {
            let _ = LOG.set((dir.to_path_buf(), Mutex::new((f, 0))));
            log::info!("PalmSong {} starts", env!("CARGO_PKG_VERSION"));
        }
        Err(e) => log::warn!("no log file: {e}"),
    }
}

fn tail(p: &Path) -> String {
    let text = std::fs::read(p).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(LINES)..].join("\n")
}

/// Without the account's name in paths.
fn without_home(text: &str) -> String {
    match std::env::var(if cfg!(windows) { "USERPROFILE" } else { "HOME" }) {
        Ok(h) if h.len() > 1 => text.replace(&h, "~"),
        _ => text.to_string(),
    }
}

fn system() -> String {
    let run = |cmd: &str, args: &[&str]| {
        let out = std::process::Command::new(cmd).args(args).output().ok()?;
        Some(String::from_utf8_lossy(&out.stdout).trim().to_string()).filter(|s| !s.is_empty())
    };
    let version = match std::env::consts::OS {
        "macos" => crate::updates::system_version()
            .zip(run("sysctl", &["-n", "hw.model"]))
            .map(|(v, m)| format!("{v}, {m}")),
        "linux" => std::fs::read_to_string("/etc/os-release").ok().and_then(|s| {
            s.lines().find_map(|l| l.strip_prefix("PRETTY_NAME=").map(|v| v.trim_matches('"').to_string()))
        }),
        _ => crate::updates::system_version(),
    };
    format!("{} {} ({})", std::env::consts::OS, version.unwrap_or_default(), std::env::consts::ARCH)
}

/// The system's own report of the latest crash this week: why and where.
#[cfg(target_os = "macos")]
fn last_crash() -> Option<String> {
    let dir = PathBuf::from(std::env::var("HOME").ok()?).join("Library/Logs/DiagnosticReports");
    let (_, path) = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|e| {
            let n = e.file_name().to_string_lossy().to_lowercase();
            n.starts_with("palmsong") && n.ends_with(".ips")
        })
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .filter(|(t, _)| t.elapsed().unwrap_or_default().as_secs() < 7 * 86_400)
        .max()?;
    let text = std::fs::read_to_string(&path).ok()?;
    let v: serde_json::Value = serde_json::from_str(text.split_once('\n')?.1).ok()?;
    let thread = &v["threads"][v["faultingThread"].as_u64()? as usize];
    let frames = thread["frames"].as_array()?.iter().take(16).map(|f| {
        let image = &v["usedImages"][f["imageIndex"].as_u64().unwrap_or(0) as usize]["name"];
        format!("  {} {}", image.as_str().unwrap_or("?"), f["symbol"].as_str().unwrap_or("?"))
    });
    Some(format!(
        "{}\n{} {}\n{}",
        v["captureTime"].as_str().unwrap_or(""),
        v["exception"],
        v["termination"]["indicator"].as_str().unwrap_or(""),
        frames.collect::<Vec<_>>().join("\n")
    ))
}

#[cfg(not(target_os = "macos"))]
fn last_crash() -> Option<String> {
    None
}

#[derive(Serialize)]
pub struct Report {
    text: String,
    /// The folder with the log files.
    folder: Option<PathBuf>,
}

/// What's known of the controller, in words.
fn controller(d: &engine::device::DeviceStatus) -> String {
    if !d.connected {
        return match &d.error {
            Some(e) => format!("not connected, {e}"),
            None => "not connected".into(),
        };
    }
    let mut s =
        format!("{} over {}", d.product.as_deref().unwrap_or("?"), d.link.map_or("?".into(), |l| format!("{l:?}")));
    let mut add = |name: &str, what: Option<String>| {
        if let Some(w) = what {
            s += &format!(", {name} {w}");
        }
    };
    add("battery", d.battery.map(|b| format!("{b}%")));
    add("charging", d.charging.clone());
    add("firmware", d.firmware.clone());
    add("sound device", d.audio_device.as_ref().map(|a| format!("{a} with {} channels", d.audio_channels)));
    add("path", Some(format!("{:?}", d.path)));
    add("full haptics", Some(if d.haptic_stream { "yes" } else { "no" }.into()));
    add("reports a second", Some(format!("{:.0}", d.reports_per_sec)));
    add("problem", d.error.clone());
    s
}

pub fn make(st: &AppState) -> Report {
    let s = st.settings.lock().clone();
    let p = st.engine.status();
    let mut models: Vec<String> = std::fs::read_dir(&st.engine.models_dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| {
            format!(
                "  {} ({:.1} MB)",
                e.file_name().to_string_lossy(),
                e.metadata().map_or(0, |m| m.len()) as f64 / 1e6
            )
        })
        .collect();
    models.sort();
    let mut parts = vec![format!(
        "PalmSong {}{}\n{}\nController: {}\nMode: {:?} at {:.0}%, sync {} ms, sound to {}\nPlaying: {}, {} songs in the library\nModels:\n{}",
        env!("CARGO_PKG_VERSION"),
        if cfg!(debug_assertions) { " (debug)" } else { "" },
        system(),
        controller(&st.engine.device_status()),
        s.params.mode,
        s.params.master * 100.0,
        s.offset_ms,
        s.outputs.get(&s.output).map(|o| o.name.as_str()).unwrap_or("?"),
        // The file's kind, not its name.
        p.track
            .as_ref()
            .map(|t| format!("{}, {} Hz", t.codec.as_deref().unwrap_or("?"), t.sample_rate.unwrap_or_default()))
            .unwrap_or_else(|| "nothing".into()),
        st.library.lock().tracks.len(),
        if models.is_empty() { "  none".into() } else { models.join("\n") },
    )];
    if let Some(c) = last_crash() {
        parts.push(format!("Last crash\n{c}"));
    }
    let folder = LOG.get().map(|l| l.0.clone());
    if let Some(dir) = &folder {
        for (name, file) in [("Log", NOW), ("Log of the time before", LAST)] {
            let t = tail(&dir.join(file));
            if !t.is_empty() {
                parts.push(format!("{name}\n{t}"));
            }
        }
    }
    Report { text: without_home(&parts.join("\n\n")), folder }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_account_name_stays_out() {
        let home = std::env::var(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).unwrap();
        assert_eq!(without_home(&format!("read {home}/Music/a.mp3")), "read ~/Music/a.mp3");
    }

    #[test]
    fn only_the_end_of_a_long_log() {
        let f = std::env::temp_dir().join(format!("palmsong-log-{}", std::process::id()));
        std::fs::write(&f, (0..1000).map(|i| format!("line {i}\n")).collect::<String>()).unwrap();
        let t = tail(&f);
        assert!(t.lines().count() == LINES && t.ends_with("line 999"));
        let _ = std::fs::remove_file(&f);
    }
}
