//! The controller thread: hot-plug, the 4-channel haptic audio stream, the
//! HID haptics enable (re-sent every second), the rumble fallback, lights
//! and triggers, and input reports with arrival timestamps.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use crossbeam_channel::{Receiver, Sender};
use dualsense::{
    ChargeState, HidApi, InputState, Link, OutputState, Transport, TriggerEffect, UsbHid,
    VibrationMode,
};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::clock::now_ns;
use crate::lights::{LightEngine, LightInputs, LightSettings, TriggerSettings};
use crate::player::{HAPTIC_RATE, HapticCoreHandle, PlayState, Shared, is_controller_name};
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
    pub haptic_stream: bool,
    pub bluetooth_only: bool,
    pub reports_per_sec: f32,
    pub error: Option<String>,
    pub test_playing: Option<String>,
    /// Body colour read from the factory serial, if the controller says.
    pub colour: Option<dualsense::BodyColour>,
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
    StopTest,
    /// Game mode drives the lightbar / triggers directly while set.
    LightOverride(Option<(u8, u8, u8)>),
    TriggerOverride(Option<(TriggerEffect, TriggerEffect)>),
    SubscribeInput(Option<Sender<InputEvent>>),
    Blink,
    /// Answer with the controllers HID can see. Asked here because the HID
    /// library isn't safe to use from two places at once: a second HidApi
    /// next to this thread's deadlocked the app's main thread.
    ListHid(Sender<Vec<dualsense::ControllerInfo>>),
}

struct TestPlayback {
    samples: Arc<Vec<[f32; 2]>>,
    pos: usize,
    route: TestRoute,
}

type TestHandle = Arc<Mutex<Option<TestPlayback>>>;

struct ControllerStream {
    _stream: cpal::Stream,
    failed: Arc<AtomicBool>,
}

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
            hid: None,
            stream: None,
            rumble_v2: true,
            light_engine: LightEngine::new(),
            last_sent: None,
            motion_cal: dualsense::MotionCalibration::default(),
            orientation: crate::motion::Orientation::new(),
            last_motion: None,
        };
        std::thread::Builder::new()
            .name("controller".into())
            .spawn(move || worker.run(rx))
            .expect("spawn controller thread");
        DeviceManager {
            tx,
            status,
            last_input,
        }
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
    hid: Option<UsbHid>,
    stream: Option<ControllerStream>,
    rumble_v2: bool,
    light_engine: LightEngine,
    last_sent: Option<Sent>,
    /// Motion: the controller's calibration, the orientation filter, and
    /// when the last sample arrived (for its time step).
    motion_cal: dualsense::MotionCalibration,
    orientation: crate::motion::Orientation,
    last_motion: Option<Instant>,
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
        let dt = self
            .last_motion
            .map_or(0.004, |t| now.duration_since(t).as_secs_f32());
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
                if let Some(h) = self.hid.as_mut() {
                    let _ = match p {
                        HapticsPath::Audio => h.send(&OutputState::audio_haptics()),
                        _ => h.send(&OutputState {
                            vibration: Some(VibrationMode::Rumble {
                                left: 0,
                                right: 0,
                                v2: self.rumble_v2,
                            }),
                            ..Default::default()
                        }),
                    };
                }
            }
            DeviceCmd::SetLowPass(on) => {
                self.lowpass = on;
                let st = self.haptics_state();
                if let Some(h) = self.hid.as_mut() {
                    let _ = h.send(&st);
                }
            }
            DeviceCmd::SetLights(l) => self.lights = l,
            DeviceCmd::SetTriggers(t) => self.triggers = t,
            DeviceCmd::PlayTest(sig, route) => {
                *self.test.lock() = Some(TestPlayback {
                    samples: Arc::new(sig.render()),
                    pos: 0,
                    route,
                });
                self.status.lock().test_playing = Some(sig.name().to_string());
            }
            DeviceCmd::StopTest => {
                *self.test.lock() = None;
                self.status.lock().test_playing = None;
            }
            DeviceCmd::LightOverride(c) => self.light_override = c,
            DeviceCmd::TriggerOverride(t) => self.trigger_override = t,
            DeviceCmd::SubscribeInput(s) => self.input_sub = s,
            DeviceCmd::ListHid(_) => {}
            DeviceCmd::Blink => {
                if let Some(h) = self.hid.as_mut() {
                    for c in [(255, 0, 0), (0, 255, 0), (0, 0, 255)] {
                        let _ = h.send(&OutputState {
                            lightbar: Some(c),
                            ..Default::default()
                        });
                        std::thread::sleep(Duration::from_millis(250));
                    }
                    self.last_sent = None;
                }
            }
        }
    }

    fn connect(&mut self, api: &mut HidApi) {
        let _ = api.refresh_devices();
        let list = dualsense::enumerate(api);
        let Some(info) = list.first().cloned() else {
            let mut st = self.status.lock();
            st.connected = false;
            st.bluetooth_only = false;
            st.link = None;
            return;
        };
        if info.link == Link::Bluetooth {
            let mut st = self.status.lock();
            st.connected = false;
            st.bluetooth_only = true;
            st.link = Some(Link::Bluetooth);
            st.error =
                Some("Controller is on Bluetooth; plug in a USB-C data cable for haptics".into());
            return;
        }
        match UsbHid::open(api, &info) {
            Ok(mut h) => {
                let fw = h.firmware().ok();
                self.rumble_v2 = fw.as_ref().map(|f| f.rumble_v2()).unwrap_or(true);
                let colour = fw.as_ref().and_then(|f| h.body_colour(f));
                self.motion_cal = h.motion_calibration();
                self.orientation = crate::motion::Orientation::new();
                self.last_motion = None;
                let _ = h.send(&OutputState {
                    lightbar_setup_fade_out: true,
                    ..Default::default()
                });
                std::thread::sleep(Duration::from_millis(15));
                let _ = h.send(&self.haptics_state());
                {
                    let mut st = self.status.lock();
                    st.connected = true;
                    st.bluetooth_only = false;
                    st.link = Some(Link::Usb);
                    st.product = info.product.clone();
                    st.edge = info.edge;
                    st.firmware = fw
                        .as_ref()
                        .map(|f| format!("{} (update 0x{:04x})", f.build_date, f.update_version));
                    st.rumble_v2 = self.rumble_v2;
                    st.colour = colour;
                    st.error = None;
                }
                log::info!("controller connected over USB");
                self.hid = Some(h);
                self.last_sent = None;
            }
            Err(e) => {
                self.status.lock().error = Some(format!("open failed: {e}"));
            }
        }
    }

    fn disconnect(&mut self, why: &str) {
        log::info!("controller disconnected: {why}");
        self.drop_stream();
        self.hid = None;
        let mut st = self.status.lock();
        st.connected = false;
        st.link = None;
        st.battery = None;
        st.charging = None;
        st.audio_device = None;
        st.haptic_stream = false;
    }

    fn drop_stream(&mut self) {
        if self.stream.take().is_some() {
            self.shared
                .controller_active
                .store(false, Ordering::Release);
            let mut st = self.status.lock();
            st.haptic_stream = false;
        }
    }

    fn open_stream(&mut self) {
        let host = cpal::default_host();
        let Ok(devs) = host.output_devices() else {
            return;
        };
        let mut found = None;
        for d in devs {
            let name = d
                .description()
                .map(|x| x.name().to_string())
                .unwrap_or_default();
            if !is_controller_name(&name) {
                continue;
            }
            let ch = d
                .supported_output_configs()
                .map(|c| c.map(|r| r.channels()).max().unwrap_or(0))
                .unwrap_or(0);
            found = Some((d, name, ch));
            break;
        }
        let Some((dev, name, channels)) = found else {
            self.status.lock().audio_device = None;
            return;
        };
        {
            let mut st = self.status.lock();
            st.audio_device = Some(name.clone());
            st.audio_channels = channels;
        }
        if channels < 4 {
            self.status.lock().error = Some(format!(
                "controller audio has {channels} channels; haptics need 4. Use the Rumble path."
            ));
            return;
        }
        let cfg = cpal::StreamConfig {
            channels,
            sample_rate: HAPTIC_RATE,
            buffer_size: cpal::BufferSize::Default,
        };
        let failed = Arc::new(AtomicBool::new(false));
        let f2 = failed.clone();
        let core = self.core.clone();
        let test = self.test.clone();
        let ch = channels as usize;
        let built = dev.build_output_stream::<f32, _, _>(
            cfg,
            move |data: &mut [f32], info: &cpal::OutputCallbackInfo| {
                let ns = info.timestamp().playback.as_nanos() as u64;
                if let Some(mut t) = test.try_lock()
                    && let Some(tp) = t.as_mut()
                    && tp.route != TestRoute::Rumble
                {
                    let (l, r) = if tp.route == TestRoute::Audio {
                        (2, 3)
                    } else {
                        (0, 1)
                    };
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
                f2.store(true, Ordering::Release);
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
            let rms = |c: usize| {
                (block.iter().map(|f| f[c] * f[c]).sum::<f32>() / block.len().max(1) as f32).sqrt()
            };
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
        let f = self
            .light_engine
            .frame(&inp, a.as_deref(), &self.lights, &self.triggers, dt);
        let (left, right) = self.trigger_override.unwrap_or((f.left, f.right));
        Sent {
            color: self.light_override.unwrap_or(f.color),
            leds: f.player_leds,
            left,
            right,
        }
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
        let mut reports = 0u32;
        let mut report_window = Instant::now();
        loop {
            loop {
                match rx.try_recv() {
                    Ok(DeviceCmd::ListHid(reply)) => {
                        let _ = api.refresh_devices();
                        let _ = reply.send(dualsense::enumerate(&api));
                    }
                    Ok(c) => self.handle(c),
                    Err(crossbeam_channel::TryRecvError::Empty) => break,
                    Err(_) => return,
                }
            }
            if self.hid.is_none() {
                if last_scan.elapsed() > Duration::from_millis(1000) {
                    last_scan = Instant::now();
                    self.connect(&mut api);
                }
                if self.hid.is_none() {
                    std::thread::sleep(Duration::from_millis(20));
                    continue;
                }
            }

            // Input.
            let read = self.hid.as_mut().map(|h| h.read(4));
            match read {
                Some(Ok(Some(state))) => {
                    let at_ns = now_ns();
                    reports += 1;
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

            // Haptic audio stream.
            if self.path == HapticsPath::Audio {
                if self
                    .stream
                    .as_ref()
                    .is_some_and(|s| s.failed.load(Ordering::Acquire))
                {
                    self.drop_stream();
                }
                if self.stream.is_none() && last_stream_try.elapsed() > Duration::from_millis(1500)
                {
                    last_stream_try = Instant::now();
                    self.open_stream();
                }
            }

            let mut out = OutputState::default();
            let mut dirty = false;
            if last_assert.elapsed() > Duration::from_secs(1) {
                last_assert = Instant::now();
                if self.path == HapticsPath::Audio {
                    out = self.haptics_state();
                    dirty = true;
                }
            }
            if self.path == HapticsPath::Rumble && last_rumble.elapsed() >= Duration::from_millis(8)
            {
                last_rumble = Instant::now();
                let (l, r) = self.rumble_frame();
                out.vibration = Some(VibrationMode::Rumble {
                    left: l,
                    right: r,
                    v2: self.rumble_v2,
                });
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
                && let Some(h) = self.hid.as_mut()
                && let Err(e) = h.send(&out)
            {
                self.disconnect(&e.to_string());
            }
            if self.status.lock().test_playing.is_some() && self.test.lock().is_none() {
                self.status.lock().test_playing = None;
            }
        }
    }
}
