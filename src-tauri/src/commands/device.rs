//! The controller.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait};
use engine::device::{DeviceCmd, DeviceStatus, TestRoute};
use engine::testsignals::TestSignal;
use engine::tour::Instrument;
use engine::{PlayerStatus, tour};
use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::state::{AppState, CmdResult};

#[tauri::command]
pub fn device_test(st: State<'_, AppState>, signal: String, route: TestRoute) -> CmdResult<()> {
    let sig = TestSignal::from_name(&signal).ok_or_else(|| format!("unknown signal {signal}"))?;
    st.engine.device_cmd(DeviceCmd::PlayTest(sig, route));
    Ok(())
}

/// Installs the udev rule that lets the signed-in user open the controller. The system asks for the
/// password itself.
#[tauri::command(async)]
pub fn controller_allow() -> CmdResult<()> {
    #[cfg(target_os = "linux")]
    {
        use std::io::Write;
        use std::process::{Command, Stdio};
        const RULE: &str = include_str!("../../linux/70-palmsong-dualsense.rules");
        // With `change` the rule also counts for a controller that's plugged in already.
        const INSTALL: &str = "cat > /etc/udev/rules.d/70-palmsong-dualsense.rules \
            && udevadm control --reload-rules \
            && udevadm trigger --action=change --subsystem-match=hidraw";
        let mut p = Command::new("pkexec")
            .args(["sh", "-c", INSTALL])
            .stdin(Stdio::piped())
            .spawn()
            .map_err(|_| "This system has no way to ask for your password (pkexec is missing).".to_string())?;
        if let Some(mut to) = p.stdin.take() {
            // Fails when the password window is closed; the exit code tells that too.
            let _ = to.write_all(RULE.as_bytes());
        }
        match p.wait().map_err(|e| e.to_string())?.code() {
            Some(0) => Ok(()),
            // pkexec's own codes: dismissed, and not authorised.
            Some(126 | 127) => Err("The password wasn't given, so nothing changed.".into()),
            _ => Err("The rule couldn't be installed.".into()),
        }
    }
    #[cfg(not(target_os = "linux"))]
    Err("Only Linux needs this.".into())
}

#[tauri::command]
pub fn device_blink(st: State<'_, AppState>) {
    st.engine.device_cmd(DeviceCmd::Blink);
}

/// One kind of instrument on the controller, as it feels in a song. Returns its strength for the
/// left and right hand, 100 values per second.
#[tauri::command(async)]
pub fn tour_play(st: State<'_, AppState>, instrument: Instrument) -> [Vec<f32>; 2] {
    let samples = tour::render(instrument, &st.engine.params());
    let shape = tour::envelope(&samples);
    let name = instrument.name().to_owned();
    st.engine.device_cmd(DeviceCmd::PlaySamples(name, Arc::new(samples)));
    shape
}

/// The page waits for a button of the controller to be chosen for something, or not any more.
#[tauri::command]
pub fn pads(st: State<'_, AppState>, on: bool) {
    st.pads.store(on, Ordering::Relaxed);
}

/// A light tick in both hands, for a row that passes under a finger on the touchpad. With a
/// strength of 0 the controller only gets ready for it.
#[tauri::command]
pub fn tick(st: State<'_, AppState>, strength: f32) {
    st.engine.player.shared.ticks.ask(strength);
}

/// The welcome is open: music stops, and the buttons of the controller go to
/// it (as `pad` events).
#[tauri::command(async)]
pub fn touring(st: State<'_, AppState>, on: bool) {
    if on && !st.touring.swap(on, Ordering::Relaxed) {
        st.engine.stop_listening();
        st.engine.pause();
    }
    st.touring.store(on, Ordering::Relaxed);
    if !on {
        st.engine.device_cmd(DeviceCmd::StopTest);
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioDeviceInfo {
    pub name: String,
    pub max_channels: u16,
    pub rates: Vec<String>,
    pub is_default: bool,
    pub is_controller: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HidInfo {
    pub product: Option<String>,
    pub product_id: String,
    pub link: dualsense::Link,
    pub interface: i32,
    pub path: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Diagnostics {
    pub hid: Vec<HidInfo>,
    pub audio: Vec<AudioDeviceInfo>,
    pub device: DeviceStatus,
    pub player: PlayerStatus,
    pub hid_error: Option<String>,
}

/// Everything `doctor report` shows, for the Check page. Off the main thread, since a slow Core
/// Audio or HID call must not freeze the window; the device thread lists HID, as opening it twice
/// deadlocks.
#[tauri::command]
pub async fn diagnostics(app: AppHandle) -> Result<Diagnostics, String> {
    tauri::async_runtime::spawn_blocking(move || diagnostics_blocking(&app.state::<AppState>()))
        .await
        .map_err(|e| e.to_string())
}

pub fn diagnostics_blocking(st: &AppState) -> Diagnostics {
    let mut hid = Vec::new();
    let mut hid_error = None;
    let (tx, rx) = crossbeam_channel::bounded(1);
    st.engine.device_cmd(DeviceCmd::ListHid(tx));
    match rx.recv_timeout(Duration::from_secs(3)) {
        Ok(list) => {
            for c in list {
                hid.push(HidInfo {
                    product: c.product,
                    product_id: format!("0x{:04x}", c.product_id),
                    link: c.link,
                    interface: c.interface,
                    path: c.path,
                });
            }
        }
        Err(_) => hid_error = Some("the controller thread didn't answer".into()),
    }
    let host = cpal::default_host();
    let default_name = host.default_output_device().and_then(|d| d.description().ok()).map(|d| d.name().to_string());
    let mut audio = Vec::new();
    if let Ok(devs) = host.output_devices() {
        for d in devs {
            let name = d.description().map(|x| x.name().to_string()).unwrap_or_default();
            let mut max_channels = 0;
            let mut rates = Vec::new();
            if let Ok(cfgs) = d.supported_output_configs() {
                for c in cfgs {
                    max_channels = max_channels.max(c.channels());
                    let r = if c.min_sample_rate() == c.max_sample_rate() {
                        format!("{}", c.min_sample_rate())
                    } else {
                        format!("{}–{}", c.min_sample_rate(), c.max_sample_rate())
                    };
                    if !rates.contains(&r) {
                        rates.push(r);
                    }
                }
            }
            audio.push(AudioDeviceInfo {
                is_default: Some(&name) == default_name.as_ref(),
                is_controller: engine::player::is_controller_name(&name),
                name,
                max_channels,
                rates,
            });
        }
    }
    Diagnostics { hid, audio, device: st.engine.device_status(), player: st.engine.status(), hid_error }
}
