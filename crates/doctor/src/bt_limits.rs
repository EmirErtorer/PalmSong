//! `doctor bt limits`: how much the Mac can send to the controller, with and
//! without Game Mode.
//!
//! macOS talks to a Bluetooth controller at fixed moments, every 15 ms, with
//! one packet of up to 83 bytes each time. A vibration message takes two. Game
//! Mode makes the moments more frequent.

use std::path::Path;
use std::process::Command;
use std::time::Duration;

use anyhow::{Context, Result};
use dualsense::bt::{BtHid, FRAME, HAPTIC_RATE};
use dualsense::{HidApi, OutputState, Transport};
use engine::bt::BtConfig;
use engine::clock::now_ns;

use crate::bt_cmd::{Reading, Recorder, find, send, setup, shake};

const MS: u64 = 1_000_000;

/// Messages per second when sending silence as fast as macOS lets us. The
/// first half only fills the queue.
fn flood(hid: &mut BtHid, report: u8) -> Result<f64> {
    let silent = [[0i8; 2]; 2 * FRAME];
    let (t0, mut done) = (now_ns(), Vec::new());
    while now_ns() - t0 < 3000 * MS {
        if report == 0x31 {
            hid.send(&OutputState::default())?;
        } else {
            let r = hid.packets.haptics(&silent, 48);
            hid.write_raw(&r)?;
        }
        done.push(now_ns());
    }
    std::thread::sleep(Duration::from_millis(400));
    let late: Vec<u64> = done.into_iter().filter(|t| t - t0 > 1500 * MS).collect();
    let (Some(a), Some(b)) = (late.first(), late.last()) else { return Ok(0.0) };
    Ok((late.len() - 1) as f64 / ((b - a) as f64 / 1e9).max(1e-3))
}

fn size_of(report: u8) -> usize {
    78 + (report - 0x31) as usize * 64
}

/// Play a steady tone the way a song would be sent, and see how much arrives.
fn steady(api: &HidApi, hid: &mut BtHid) -> Result<()> {
    let cfg = BtConfig { lead: 4, ..Default::default() };
    let tone: Vec<[i8; 2]> = (0..4 * HAPTIC_RATE as usize)
        .map(|i| [((i as f64 * 110.0 / HAPTIC_RATE as f64 * std::f64::consts::TAU).sin() * 80.0) as i8; 2])
        .collect();
    let info = find(api)?;
    let rec = Recorder::start(api, &info)?;
    let t0 = now_ns() + cfg.head_ns() + 50 * MS;
    let log = send(hid, &tone, &cfg, t0, &[])?;
    let (r, _) = rec.finish();
    let worst = log.write_ns.iter().max().copied().unwrap_or(0) as f64 / MS as f64;
    let late = log.woke_ns.iter().max().copied().unwrap_or(0) as f64 / MS as f64;
    println!(
        "  a steady tone: {} of {} messages skipped, longest wait {worst:.0} ms, woken up {late:.1} ms late at worst, shaking {:.0}",
        log.dropped,
        log.dropped + log.packets,
        strength(&r, t0 + 500 * MS, t0 + 3800 * MS)
    );
    Ok(())
}

/// Mean change between neighbouring motion reports.
fn strength(r: &[Reading], from: u64, to: u64) -> f64 {
    let s = shake(r);
    let v: Vec<f64> = r.iter().zip(&s).filter(|(r, _)| (from..to).contains(&r.ns)).map(|(_, s)| *s).collect();
    v.iter().sum::<f64>() / v.len().max(1) as f64
}

fn rest(api: &HidApi) -> Result<(f64, f64)> {
    let info = find(api)?;
    let rec = Recorder::start(api, &info)?;
    std::thread::sleep(Duration::from_millis(1500));
    let (r, _) = rec.finish();
    let rate = match (r.first(), r.last()) {
        (Some(a), Some(b)) if b.ns > a.ns => (r.len() - 1) as f64 / ((b.ns - a.ns) as f64 / 1e9),
        _ => 0.0,
    };
    Ok((strength(&r, 0, u64::MAX), rate))
}

fn speeds(api: &HidApi, hid: &mut BtHid) -> Result<()> {
    let (_, rate) = rest(api)?;
    println!("  the controller reports {rate:.0} times a second");
    for report in [0x31, 0x32] {
        match flood(hid, report) {
            Ok(n) => println!(
                "  {:3} bytes: {n:5.1} messages a second, {:6.0} bytes a second",
                size_of(report),
                n * size_of(report) as f64
            ),
            Err(e) => println!("  {:3} bytes: refused ({e})", size_of(report)),
        }
    }
    steady(api, hid)
}

/// The full-screen window that turns Game Mode on. Closed when dropped.
pub(crate) struct GameMode;

impl GameMode {
    pub fn on(secs: u32, text: &str) -> Result<GameMode> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let app = root.join("target/GameModeTest.app");
        if !app.exists() {
            let ok = Command::new(root.join("tools/gamemode/build.sh")).output().context("building the window")?;
            anyhow::ensure!(ok.status.success(), "{}", String::from_utf8_lossy(&ok.stderr));
        }
        Command::new("open").arg(&app).args(["--args", &secs.to_string(), text]).status()?;
        std::thread::sleep(Duration::from_secs(4));
        Ok(GameMode)
    }
}

impl Drop for GameMode {
    fn drop(&mut self) {
        let _ = Command::new("pkill").args(["-x", "gamemode"]).status();
    }
}

pub fn run() -> Result<()> {
    let api = HidApi::new().context("hidapi init")?;
    let info = find(&api)?;
    let mut hid = BtHid::open(&api, &info)?;
    hid.full_reports().context("asking for motion sensor data")?;
    hid.send(&setup())?;
    println!("Put the controller on a table and leave it alone.");
    println!("Near the end a black full-screen window opens for about 20 seconds. It closes by itself.\n");
    std::thread::sleep(Duration::from_millis(2500));
    println!("How fast messages get through:");
    speeds(&api, &mut hid)?;

    println!("\nThe same in Game Mode:");
    let window = GameMode::on(30, "Measuring. Leave the controller on the table.")?;
    speeds(&api, &mut hid)?;
    drop(window);
    println!("\nDone. You can pick the controller up.");
    Ok(())
}
