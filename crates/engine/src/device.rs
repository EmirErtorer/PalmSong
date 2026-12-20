//! The controller thread: hot-plug, the 4-channel haptic audio stream, the HID haptics enable
//! (re-sent every second), the rumble fallback, lights and triggers, and input reports with
//! arrival times.
//!
//! A cable always wins over Bluetooth, where `bt_out` sends everything and this thread only tells
//! it what.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use crossbeam_channel::{Receiver, Sender};
use dualsense::{
    ChargeState, ControllerInfo, HidApi, InputState, Link, OutputState, Transport, TriggerEffect, UsbHid,
    VibrationMode, bt::BtHid,
};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::bt_out::{BtOutput, LinkSpeed};
use crate::clock::now_ns;
use crate::lights::{LightEngine, LightInputs, LightSettings, TriggerSettings};
use crate::player::{HAPTIC_RATE, HapticCoreHandle, Live, NONE_HELD, PlayState, Shared, is_controller_name};
use crate::testsignals::TestSignal;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum HapticsPath {
    /// USB audio channels 3/4 (HD haptics). Default.
    #[default]
    Audio,
    /// Classic rumble emulation via HID reports (fallback).
    Rumble,
    Off,
}

/// Where a Diagnostics test signal goes.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum TestRoute {
    /// Voice coils via audio channels 3/4.
    Audio,
    /// Rumble emulation.
    Rumble,
    /// Channels 1/2 (speaker / headset), to prove the channel mapping.
    Front,
}

#[derive(Clone, Debug, Serialize, Default)]
pub struct DeviceStatus {
    pub connected: bool,
    pub link: Option<Link>,
    pub product: Option<String>,
    pub edge: bool,
    pub battery: Option<u8>,
    pub charging: Option<String>,
    pub firmware: Option<String>,
    pub rumble_v2: bool,
    pub audio_device: Option<String>,
    pub audio_channels: u16,
    pub path: HapticsPath,
    /// The voice coils get the full signal: the audio stream over USB, or
    /// the fast link over Bluetooth. Otherwise it's rumble at best.
    pub haptic_stream: bool,
    pub reports_per_sec: f32,
    /// It's there, but the system doesn't let this user open it (Linux, without the udev rule).
    pub blocked: bool,
    pub error: Option<String>,
    pub test_playing: Option<String>,
    /// Body colour read from the factory serial, if the controller says.
    pub colour: Option<dualsense::BodyColour>,
    /// Tells this controller from others, the same over the cable and Bluetooth.
    pub id: Option<String>,
}

/// A controller's id, from its Bluetooth address however that's written (a hash: the address itself
/// isn't needed anywhere).
fn id_of(address: &str) -> Option<String> {
    let hex: String = address.chars().filter(char::is_ascii_hexdigit).collect::<String>().to_uppercase();
    let real = hex.len() == 12 && hex.bytes().any(|b| b != b'0');
    real.then(|| blake3::hash(hex.as_bytes()).to_hex()[..12].to_string())
}

/// Whether the system keeps this user from opening the controller. Only Linux does: its device file
/// belongs to root until a udev rule says otherwise.
fn not_allowed(info: &ControllerInfo) -> bool {
    cfg!(target_os = "linux")
        && std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&info.path)
            .is_err_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied)
}

#[derive(Clone, Copy, Debug)]
pub struct InputEvent {
    pub state: InputState,
    /// Host time (ns) when the report arrived.
    pub at_ns: u64,
}

pub enum DeviceCmd {
    SetPath(HapticsPath),
    SetLowPass(bool),
    SetLights(LightSettings),
    SetTriggers(TriggerSettings),
    PlayTest(TestSignal, TestRoute),
    /// Play these samples (48 kHz) on the two sides, as rumble if there's no
    /// other way. The name shows as `test_playing`.
    PlaySamples(String, Arc<Vec<[f32; 2]>>),
    StopTest,
    /// Game mode drives the lightbar / triggers directly while set.
    LightOverride(Option<(u8, u8, u8)>),
    TriggerOverride(Option<(TriggerEffect, TriggerEffect)>),
    SubscribeInput(Option<Sender<InputEvent>>),
    Blink,
    /// Answer with the controllers HID can see. Asked here because a second HidApi next to this
    /// thread's deadlocked the app's main thread.
    ListHid(Sender<Vec<ControllerInfo>>),
    /// The app is closing: stop the motors, then answer.
    Quiet(Sender<()>),
}

pub(crate) struct TestPlayback {
    pub samples: Arc<Vec<[f32; 2]>>,
    pub pos: usize,
    pub route: TestRoute,
}

pub(crate) type TestHandle = Arc<Mutex<Option<TestPlayback>>>;

struct ControllerStream {
    _stream: cpal::Stream,
    failed: Arc<AtomicBool>,
}

/// The controller's sound output and how many channels it has.
fn controller_output(host: &cpal::Host) -> Option<(cpal::Device, String, u16)> {
    host.output_devices().ok()?.find_map(|d| {
        let name = d.description().map(|x| x.name().to_string()).unwrap_or_default();
        if !is_controller_name(&name) {
            return None;
        }
        // ALSA has a dozen names for the same card. This one is the card itself, with our samples
        // turned into what it takes, so it claims any number of channels: it has 4.
        if cfg!(target_os = "linux") {
            return d.id().is_ok_and(|id| id.id().starts_with("plughw:")).then_some((d, name, 4));
        }
        let channels = d.supported_output_configs().map(|c| c.map(|r| r.channels()).max().unwrap_or(0)).unwrap_or(0);
        Some((d, name, channels))
    })
}

/// ALSA would pick long blocks for the bare card: 10 ms ones, two of them waiting.
const BLOCKS: cpal::BufferSize =
    if cfg!(target_os = "linux") { cpal::BufferSize::Fixed(HAPTIC_RATE / 100) } else { cpal::BufferSize::Default };

/// The open controller.
enum Conn {
    Usb(UsbHid),
    /// One handle to read from; the output thread has its own to write to.
    Bt {
        input: BtHid,
        out: BtOutput,
    },
}

impl Conn {
    fn read(&mut self, timeout_ms: i32) -> dualsense::transport::Result<Option<InputState>> {
        match self {
            Conn::Usb(h) => h.read(timeout_ms),
            Conn::Bt { input, .. } => input.read(timeout_ms),
        }
    }

    fn send(&mut self, s: &OutputState) -> Result<(), String> {
        match self {
            Conn::Usb(h) => h.send(s).map_err(|e| e.to_string()),
            Conn::Bt { out, .. } if out.failed() => Err("the Bluetooth link is gone".into()),
            Conn::Bt { out, .. } => {
                out.send(s);
                Ok(())
            }
        }
    }
}

/// How often to look for a cable while on Bluetooth.
const CABLE_SCAN: Duration = Duration::from_secs(3);
/// How often to judge the speed of the Bluetooth link.
const SPEED_WINDOW: Duration = Duration::from_millis(400);

pub struct DeviceManager {
    tx: Sender<DeviceCmd>,
    pub status: Arc<Mutex<DeviceStatus>>,
    pub last_input: Arc<Mutex<Option<InputState>>>,
}

impl DeviceManager {
    pub fn start(shared: Arc<Shared>, core: HapticCoreHandle) -> DeviceManager {
        let (tx, rx) = crossbeam_channel::unbounded();
        let status = Arc::new(Mutex::new(DeviceStatus::default()));
        let last_input = Arc::new(Mutex::new(None));
        let worker = Worker {
            shared,
            core,
            status: status.clone(),
            last_input: last_input.clone(),
            path: HapticsPath::Audio,
            lowpass: false,
            lights: LightSettings::default(),
            triggers: TriggerSettings::default(),
            light_override: None,
            trigger_override: None,
            input_sub: None,
            test: Arc::new(Mutex::new(None)),
            conn: None,
            rumbling: false,
            stream: None,
            #[cfg(target_os = "linux")]
            card: None,
            rumble_v2: true,
            light_engine: LightEngine::new(),
            last_sent: None,
            motion_cal: dualsense::MotionCalibration::default(),
            orientation: crate::motion::Orientation::new(),
            last_motion: None,
            link_speed: LinkSpeed::default(),
        };
        std::thread::Builder::new()
            .name("controller".into())
            .spawn(move || worker.run(rx))
            .expect("spawn controller thread");
        DeviceManager { tx, status, last_input }
    }

    pub fn send(&self, cmd: DeviceCmd) {
        let _ = self.tx.send(cmd);
    }

    pub fn status(&self) -> DeviceStatus {
        self.status.lock().clone()
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Sent {
    color: (u8, u8, u8),
    leds: u8,
    left: TriggerEffect,
    right: TriggerEffect,
}

struct Worker {
    shared: Arc<Shared>,
    core: HapticCoreHandle,
    status: Arc<Mutex<DeviceStatus>>,
    last_input: Arc<Mutex<Option<InputState>>>,
    path: HapticsPath,
    lowpass: bool,
    lights: LightSettings,
    triggers: TriggerSettings,
    light_override: Option<(u8, u8, u8)>,
    trigger_override: Option<(TriggerEffect, TriggerEffect)>,
    input_sub: Option<Sender<InputEvent>>,
    test: TestHandle,
    conn: Option<Conn>,
    /// The motors are driven by rumble levels right now.
    rumbling: bool,
    stream: Option<ControllerStream>,
    /// Given back after the stream on it has ended.
    #[cfg(target_os = "linux")]
    card: Option<crate::borrow::Borrowed>,
    rumble_v2: bool,
    light_engine: LightEngine,
    last_sent: Option<Sent>,
    /// Motion: the controller's calibration, the orientation filter, and
    /// when the last sample arrived (for its time step).
    motion_cal: dualsense::MotionCalibration,
    orientation: crate::motion::Orientation,
    last_motion: Option<Instant>,
    link_speed: LinkSpeed,
}

fn charge_text(c: ChargeState) -> String {
    match c {
        ChargeState::Discharging => "discharging".into(),
        ChargeState::Charging => "charging".into(),
        ChargeState::Full => "full".into(),
        ChargeState::Error(e) => format!("error {e:#x}"),
    }
}

impl Worker {
    /// Update the orientation from one input report and publish it, with
    /// what's held on the buttons, sticks and triggers.
    fn feed_motion(&mut self, s: &InputState) {
        let now = Instant::now();
        let dt = self.last_motion.map_or(0.004, |t| now.duration_since(t).as_secs_f32());
        self.last_motion = Some(now);
        let g = self.motion_cal.gyro_dps(s.gyro);
        let a = self.motion_cal.accel_g(s.accel);
        self.orientation.update(g, a, dt);
        let q = self.orientation.quat();
        let m = &self.shared.meters;
        m.orient_w.set(q[0]);
        m.orient_x.set(q[1]);
        m.orient_y.set(q[2]);
        m.orient_z.set(q[3]);
        let held = s.buttons.mask() | (u32::from(s.buttons.hat.min(8)) << 16);
        m.buttons.store(held, std::sync::atomic::Ordering::Relaxed);
        let axis = |v: u8| (f32::from(v) - 127.5) / 127.5;
        m.sticks[0].set(axis(s.left_stick.0));
        m.sticks[1].set(-axis(s.left_stick.1));
        m.sticks[2].set(axis(s.right_stick.0));
        m.sticks[3].set(-axis(s.right_stick.1));
        m.triggers[0].set(f32::from(s.l2) / 255.0);
        m.triggers[1].set(f32::from(s.r2) / 255.0);
        for (i, t) in s.touch.iter().enumerate() {
            let (x, y) = if t.down {
                (
                    f32::from(t.x) / f32::from(dualsense::protocol::TOUCHPAD_W - 1),
                    f32::from(t.y) / f32::from(dualsense::protocol::TOUCHPAD_H - 1),
                )
            } else {
                (-1.0, -1.0)
            };
            m.touch[i * 2].set(x.min(1.0));
            m.touch[i * 2 + 1].set(y.min(1.0));
        }
    }

    fn haptics_state(&self) -> OutputState {
        let mut s = OutputState::audio_haptics();
        s.haptic_low_pass = Some(self.lowpass);
        s
    }

    fn handle(&mut self, cmd: DeviceCmd) {
        match cmd {
            DeviceCmd::SetPath(p) => {
                self.path = p;
                self.status.lock().path = p;
                if p != HapticsPath::Audio {
                    self.drop_stream();
                }
                self.rest();
            }
            DeviceCmd::SetLowPass(on) => {
                self.lowpass = on;
                self.send(&self.haptics_state());
            }
            DeviceCmd::SetLights(l) => self.lights = l,
            DeviceCmd::SetTriggers(t) => self.triggers = t,
            DeviceCmd::PlayTest(sig, route) => {
                // There's no controller speaker over Bluetooth.
                if route == TestRoute::Front && matches!(self.conn, Some(Conn::Bt { .. })) {
                    return;
                }
                *self.test.lock() = Some(TestPlayback { samples: Arc::new(sig.render()), pos: 0, route });
                self.status.lock().test_playing = Some(sig.name().to_string());
            }
            DeviceCmd::PlaySamples(name, samples) => {
                let coils = self.path == HapticsPath::Audio && (!self.on_bt() || self.hd());
                *self.test.lock() = Some(TestPlayback {
                    samples,
                    pos: 0,
                    route: if coils { TestRoute::Audio } else { TestRoute::Rumble },
                });
                self.status.lock().test_playing = Some(name);
            }
            DeviceCmd::StopTest => {
                *self.test.lock() = None;
                self.status.lock().test_playing = None;
            }
            DeviceCmd::LightOverride(c) => self.light_override = c,
            DeviceCmd::TriggerOverride(t) => self.trigger_override = t,
            DeviceCmd::SubscribeInput(s) => self.input_sub = s,
            DeviceCmd::ListHid(_) | DeviceCmd::Quiet(_) => {}
            DeviceCmd::Blink => {
                for c in [(255, 0, 0), (0, 255, 0), (0, 0, 255)] {
                    self.send(&OutputState { lightbar: Some(c), ..Default::default() });
                    std::thread::sleep(Duration::from_millis(250));
                }
                self.last_sent = None;
            }
        }
    }

    fn send(&mut self, s: &OutputState) {
        if let Some(c) = self.conn.as_mut() {
            let _ = c.send(s);
        }
    }

    /// Leave the motors as the path wants them when no rumble is playing.
    fn rest(&mut self) {
        self.rumbling = false;
        let s = match self.path {
            HapticsPath::Audio => self.haptics_state(),
            _ => OutputState {
                vibration: Some(VibrationMode::Rumble { left: 0, right: 0, v2: self.rumble_v2 }),
                ..Default::default()
            },
        };
        self.send(&s);
    }

    fn connect(&mut self, api: &mut HidApi) {
        let _ = api.refresh_devices();
        let Some(info) = dualsense::enumerate(api).first().cloned() else {
            self.status.lock().blocked = false;
            return;
        };
        let opened = match info.link {
            Link::Bluetooth => self.open_bt(api, &info),
            _ => self.open_usb(api, &info),
        };
        match opened {
            Ok(conn) => {
                self.conn = Some(conn);
                self.last_sent = None;
                self.last_motion = None;
                self.orientation = crate::motion::Orientation::new();
                self.send(&OutputState { lightbar_setup_fade_out: true, ..Default::default() });
                // It has to arrive before the first colour does.
                let wait = if info.link == Link::Bluetooth { 60 } else { 15 };
                std::thread::sleep(Duration::from_millis(wait));
                self.rest();
                let mut st = self.status.lock();
                st.connected = true;
                st.link = Some(info.link);
                st.product = info.product.clone();
                st.edge = info.edge;
                st.blocked = false;
                st.error = None;
                log::info!("controller connected over {:?}", info.link);
            }
            Err(e) => {
                let mut st = self.status.lock();
                st.blocked = not_allowed(&info);
                st.error = Some(format!("Couldn't open the controller: {e}"));
            }
        }
    }

    fn open_usb(&mut self, api: &HidApi, info: &ControllerInfo) -> dualsense::transport::Result<Conn> {
        let h = UsbHid::open(api, info)?;
        let fw = h.firmware().ok();
        let colour = fw.as_ref().and_then(|f| h.body_colour(f));
        self.motion_cal = h.motion_calibration();
        self.set_firmware(fw);
        let mut st = self.status.lock();
        st.colour = colour;
        st.id = h.mac().ok().and_then(|m| id_of(&m));
        drop(st);
        Ok(Conn::Usb(h))
    }

    fn open_bt(&mut self, api: &HidApi, info: &ControllerInfo) -> dualsense::transport::Result<Conn> {
        let input = BtHid::open(api, info)?;
        // This also switches it to reports with motion and touch.
        self.motion_cal = input.motion_calibration();
        let fw = input.firmware().ok();
        self.set_firmware(fw);
        // Over Bluetooth its serial number is its address.
        self.status.lock().id = info.serial.as_deref().and_then(id_of);
        let output = BtHid::open(api, info)?;
        self.link_speed = LinkSpeed::default();
        Ok(Conn::Bt { input, out: BtOutput::start(output, self.shared.clone(), self.core.clone(), self.test.clone()) })
    }

    fn set_firmware(&mut self, fw: Option<dualsense::transport::FirmwareInfo>) {
        self.rumble_v2 = fw.as_ref().is_none_or(|f| f.rumble_v2());
        let mut st = self.status.lock();
        st.rumble_v2 = self.rumble_v2;
        st.firmware = fw.map(|f| format!("{} (update 0x{:04x})", f.build_date, f.update_version));
    }

    fn disconnect(&mut self, why: &str) {
        log::info!("controller disconnected: {why}");
        self.drop_stream();
        #[cfg(target_os = "linux")]
        {
            self.card = None;
        }
        self.conn = None;
        self.rumbling = false;
        self.shared.meters.buttons.store(NONE_HELD, Ordering::Relaxed);
        let mut st = self.status.lock();
        st.connected = false;
        st.id = None;
        st.link = None;
        st.battery = None;
        st.charging = None;
        st.audio_device = None;
        st.haptic_stream = false;
        st.reports_per_sec = 0.0;
    }

    /// Whether the voice coils get the full signal, over either link.
    fn hd(&self) -> bool {
        self.stream.is_some() || (self.path == HapticsPath::Audio && self.link_speed.fast() && self.on_bt())
    }

    fn on_bt(&self) -> bool {
        matches!(self.conn, Some(Conn::Bt { .. }))
    }

    /// Whether rumble levels have to be sent now: it's the chosen path, the
    /// Bluetooth link is too slow for more, or it's what's being tested.
    fn wants_rumble(&self) -> bool {
        self.path == HapticsPath::Rumble
            || (self.path == HapticsPath::Audio && self.on_bt() && !self.hd())
            || self.test.lock().as_ref().is_some_and(|t| t.route == TestRoute::Rumble)
    }

    /// Follow the speed of the Bluetooth link.
    fn follow_speed(&mut self, reports_per_sec: f32) {
        self.link_speed.update(reports_per_sec);
        let hd = self.hd();
        let Some(Conn::Bt { out, .. }) = &self.conn else {
            return;
        };
        out.set_fast(hd);
        let was = std::mem::replace(&mut self.status.lock().haptic_stream, hd);
        if was != hd {
            log::info!(
                "Bluetooth: {} ({reports_per_sec:.0} reports/s, {} blocks skipped so far)",
                if hd { "fast, full haptics" } else { "normal, rumble" },
                out.dropped()
            );
            if hd {
                self.rest();
            }
        }
        // A test of the voice coils goes on as rumble.
        if !hd
            && let Some(t) = self.test.lock().as_mut()
            && t.route == TestRoute::Audio
        {
            t.route = TestRoute::Rumble;
        }
    }

    fn drop_stream(&mut self) {
        if self.stream.take().is_some() {
            self.shared.controller_active.store(false, Ordering::Release);
            let mut st = self.status.lock();
            st.haptic_stream = false;
        }
    }

    fn open_stream(&mut self) {
        let Some((dev, name, channels)) = controller_output(&cpal::default_host()) else {
            self.status.lock().audio_device = None;
            return;
        };
        {
            let mut st = self.status.lock();
            st.audio_device = Some(name.clone());
            st.audio_channels = channels;
        }
        if channels < 4 {
            self.status.lock().error =
                Some(format!("controller audio has {channels} channels; haptics need 4. Use the Rumble path."));
            return;
        }
        let cfg = cpal::StreamConfig { channels, sample_rate: HAPTIC_RATE, buffer_size: BLOCKS };
        let failed = Arc::new(AtomicBool::new(false));
        let f2 = failed.clone();
        let core = self.core.clone();
        let test = self.test.clone();
        let ch = channels as usize;
        let built = dev.build_output_stream::<f32, _, _>(
            cfg,
            move |data: &mut [f32], info: &cpal::OutputCallbackInfo| {
                let ns = crate::clock::heard_at_ns(info);
                if let Some(mut t) = test.try_lock()
                    && let Some(tp) = t.as_mut()
                    && tp.route != TestRoute::Rumble
                {
                    let (l, r) = if tp.route == TestRoute::Audio { (2, 3) } else { (0, 1) };
                    for frame in data.chunks_mut(ch) {
                        frame.fill(0.0);
                        if let Some(s) = tp.samples.get(tp.pos) {
                            frame[l] = s[0];
                            frame[r] = s[1];
                            tp.pos += 1;
                        }
                    }
                    if tp.pos >= tp.samples.len() {
                        *t = None;
                    }
                    return;
                }
                match core.try_lock() {
                    Some(mut c) => c.render(data, ch, 2, 3, ns),
                    None => data.fill(0.0),
                }
            },
            move |e| {
                log::warn!("controller stream error: {e}");
                if !crate::player::passing(&e) {
                    f2.store(true, Ordering::Release);
                }
            },
            None,
        );
        match built.and_then(|s| s.play().map(|_| s)) {
            Ok(s) => {
                self.shared.controller_active.store(true, Ordering::Release);
                self.stream = Some(ControllerStream { _stream: s, failed });
                let mut st = self.status.lock();
                st.haptic_stream = true;
                st.error = None;
                log::info!("haptic stream running on '{name}' ({channels} ch)");
            }
            Err(e) => {
                self.status.lock().error = Some(format!("haptic stream failed: {e}"));
            }
        }
    }

    /// Rumble motor values from the haptic output envelope (or a test).
    fn rumble_frame(&mut self) -> (u8, u8) {
        let to_motor = |x: f32| ((x * 1.6).clamp(0.0, 1.0) * 255.0) as u8;
        let mut t = self.test.lock();
        if let Some(tp) = t.as_mut()
            && tp.route == TestRoute::Rumble
        {
            let hop = (HAPTIC_RATE / 125) as usize;
            let end = (tp.pos + hop).min(tp.samples.len());
            let block = &tp.samples[tp.pos..end];
            tp.pos = end;
            let done = tp.pos >= tp.samples.len();
            let rms = |c: usize| (block.iter().map(|f| f[c] * f[c]).sum::<f32>() / block.len().max(1) as f32).sqrt();
            let v = (to_motor(rms(0) * 1.2), to_motor(rms(1) * 1.2));
            if done {
                *t = None;
            }
            return v;
        }
        drop(t);
        let m = &self.shared.meters;
        (to_motor(m.out_l.get()), to_motor(m.out_r.get()))
    }

    fn lights_frame(&mut self, dt: f32) -> Sent {
        let sh = &self.shared;
        let m = &sh.meters;
        let inp = LightInputs {
            playing: sh.state() == PlayState::Playing,
            position: sh.position(),
            level: m.out_l.get().max(m.out_r.get()),
            bass: m.bass.get(),
            kick: m.kick.get(),
        };
        let a = sh.analysis.load();
        let f = self.light_engine.frame(
            &inp,
            a.as_deref().filter(|_| sh.live() == Live::No),
            &self.lights,
            &self.triggers,
            dt,
        );
        let (left, right) = self.trigger_override.unwrap_or((f.left, f.right));
        Sent { color: self.light_override.unwrap_or(f.color), leds: f.player_leds, left, right }
    }

    fn run(mut self, rx: Receiver<DeviceCmd>) {
        let mut api = match HidApi::new() {
            Ok(a) => a,
            Err(e) => {
                self.status.lock().error = Some(format!("HID unavailable: {e}"));
                return;
            }
        };
        let mut last_scan = Instant::now() - Duration::from_secs(10);
        let mut last_assert = Instant::now();
        let mut last_rumble = Instant::now();
        let mut last_lights = Instant::now();
        let mut last_stream_try = Instant::now() - Duration::from_secs(10);
        #[cfg(target_os = "linux")]
        let mut last_borrow = last_stream_try;
        let mut reports = 0u32;
        let mut report_window = Instant::now();
        let mut speed_reports = 0u32;
        let mut speed_window = Instant::now();
        loop {
            loop {
                match rx.try_recv() {
                    Ok(DeviceCmd::ListHid(reply)) => {
                        let _ = api.refresh_devices();
                        let _ = reply.send(dualsense::enumerate(&api));
                    }
                    Ok(DeviceCmd::Quiet(reply)) => {
                        *self.test.lock() = None;
                        if self.rumbling {
                            self.path = HapticsPath::Off;
                            self.rest();
                            // Bluetooth sends it a moment later.
                            std::thread::sleep(Duration::from_millis(100));
                        }
                        let _ = reply.send(());
                        return;
                    }
                    Ok(c) => self.handle(c),
                    Err(crossbeam_channel::TryRecvError::Empty) => break,
                    Err(_) => return,
                }
            }
            if self.conn.is_none() {
                if last_scan.elapsed() > Duration::from_millis(1000) && !crate::alone() {
                    last_scan = Instant::now();
                    self.connect(&mut api);
                }
                if self.conn.is_none() {
                    std::thread::sleep(Duration::from_millis(20));
                    continue;
                }
            }

            if self.on_bt() && last_scan.elapsed() > CABLE_SCAN {
                last_scan = Instant::now();
                let _ = api.refresh_devices();
                if dualsense::enumerate(&api).first().is_some_and(|c| c.link == Link::Usb) {
                    self.disconnect("a cable is plugged in");
                    self.connect(&mut api);
                    continue;
                }
            }

            // Input.
            let read = self.conn.as_mut().map(|h| h.read(4));
            match read {
                Some(Ok(Some(state))) => {
                    let at_ns = now_ns();
                    reports += 1;
                    speed_reports += 1;
                    self.feed_motion(&state);
                    *self.last_input.lock() = Some(state);
                    if let Some(sub) = &self.input_sub
                        && sub.send(InputEvent { state, at_ns }).is_err()
                    {
                        self.input_sub = None;
                    }
                }
                Some(Ok(None)) => {}
                Some(Err(e)) => {
                    self.disconnect(&e.to_string());
                    continue;
                }
                None => {}
            }
            if report_window.elapsed() > Duration::from_secs(1) {
                let secs = report_window.elapsed().as_secs_f32();
                let li = *self.last_input.lock();
                let mut st = self.status.lock();
                st.reports_per_sec = reports as f32 / secs;
                if let Some(s) = li {
                    st.battery = Some(s.battery_percent);
                    st.charging = Some(charge_text(s.charge));
                }
                reports = 0;
                report_window = Instant::now();
            }

            if speed_window.elapsed() > SPEED_WINDOW {
                if self.on_bt() {
                    self.follow_speed(speed_reports as f32 / speed_window.elapsed().as_secs_f32());
                }
                speed_reports = 0;
                speed_window = Instant::now();
            }

            // Off the speakers' list whatever the hands get, or the music could come out of it.
            #[cfg(target_os = "linux")]
            if self.card.is_none() && !self.on_bt() && last_borrow.elapsed() > Duration::from_secs(1) {
                last_borrow = Instant::now();
                self.card = crate::borrow::controller();
            }

            // Haptic audio stream.
            if self.path == HapticsPath::Audio && !self.on_bt() {
                if self.stream.as_ref().is_some_and(|s| s.failed.load(Ordering::Acquire)) {
                    self.drop_stream();
                }
                if self.stream.is_none() && last_stream_try.elapsed() > Duration::from_millis(1500) {
                    last_stream_try = Instant::now();
                    self.open_stream();
                }
            }

            let mut out = OutputState::default();
            let mut dirty = false;
            if last_assert.elapsed() > Duration::from_secs(1) {
                last_assert = Instant::now();
                if self.path == HapticsPath::Audio && !self.rumbling {
                    out = self.haptics_state();
                    dirty = true;
                }
            }
            let rumble = self.wants_rumble();
            if self.rumbling && !rumble {
                self.rest();
            }
            if rumble && last_rumble.elapsed() >= Duration::from_millis(8) {
                self.rumbling = true;
                last_rumble = Instant::now();
                let (l, r) = self.rumble_frame();
                out.vibration = Some(VibrationMode::Rumble { left: l, right: r, v2: self.rumble_v2 });
                dirty = true;
            }
            if last_lights.elapsed() >= Duration::from_millis(16) {
                let dt = last_lights.elapsed().as_secs_f32();
                last_lights = Instant::now();
                let f = self.lights_frame(dt);
                if self.last_sent != Some(f) {
                    let prev = self.last_sent;
                    out.lightbar = Some(f.color);
                    out.player_leds = Some(f.leds);
                    if prev.is_none_or(|p| p.left != f.left || p.right != f.right) {
                        out.left_trigger = Some(f.left);
                        out.right_trigger = Some(f.right);
                    }
                    self.last_sent = Some(f);
                    dirty = true;
                }
            }
            if dirty
                && let Some(h) = self.conn.as_mut()
                && let Err(e) = h.send(&out)
            {
                self.disconnect(&e);
            }
            if self.status.lock().test_playing.is_some() && self.test.lock().is_none() {
                self.status.lock().test_playing = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::id_of;

    #[test]
    fn one_controller_has_one_id() {
        let id = id_of("A0:AB:51:0C:22:9F").unwrap();
        assert_eq!(id_of("a0-ab-51-0c-22-9f"), Some(id.clone()));
        assert_ne!(id_of("A0:AB:51:0C:22:9E"), Some(id));
        assert_eq!((id_of(""), id_of("00:00:00:00:00:00")), (None, None));
    }
}
