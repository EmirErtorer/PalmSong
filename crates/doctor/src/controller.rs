//! The controller on its own: what it reports, its lights, triggers and motors.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use clap::ValueEnum;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use dualsense::{HidApi, OutputState, Transport, UsbHid, VibrationMode, triggers};
use engine::testsignals::{RATE, TestSignal};

#[derive(Clone, Copy, ValueEnum, PartialEq, Eq, Debug)]
pub(crate) enum Path {
    /// Core Audio 4-channel device, haptics on channels 3/4.
    Audio,
    /// Classic rumble emulation through HID output reports.
    Rumble,
    /// Channels 1/2 of the controller device (speaker/headset): diagnostic only.
    Front,
}

#[derive(Clone, Copy, ValueEnum, Debug)]
pub enum TriggerArg {
    Off,
    Feedback,
    Vibration,
    Weapon,
}

pub fn with_controller(f: impl FnOnce(&mut UsbHid) -> Result<()>) -> Result<()> {
    let api = HidApi::new().context("hidapi init")?;
    let mut c = UsbHid::open_first(&api).context("open controller")?;
    f(&mut c)
}

/// USB starts with the lightbar off; fade out the firmware default so our
/// colour takes over (Linux `dualsense_reset_leds`).
pub fn prepare_lightbar(c: &mut UsbHid) -> Result<()> {
    c.send(&OutputState { lightbar_setup_fade_out: true, ..Default::default() })?;
    std::thread::sleep(Duration::from_millis(20));
    Ok(())
}

pub fn report() -> Result<()> {
    println!("== HID ==");
    let api = HidApi::new().context("hidapi init")?;
    let list = dualsense::enumerate(&api);
    if list.is_empty() {
        println!("no DualSense found over HID (check the cable is a data cable)");
    }
    for c in &list {
        println!(
            "found {} pid=0x{:04x} link={:?} interface={} serial={:?} path={}",
            c.product.as_deref().unwrap_or("?"),
            c.product_id,
            c.link,
            c.interface,
            c.serial,
            c.path
        );
    }
    if let Some(info) = list.iter().find(|c| c.link == dualsense::Link::Usb) {
        match UsbHid::open(&api, info) {
            Ok(mut c) => {
                match c.firmware() {
                    Ok(fw) => {
                        println!(
                            "firmware: built {} {} hw=0x{:08x} fw=0x{:08x} update=0x{:04x} rumble_v2={}",
                            fw.build_date,
                            fw.build_time,
                            fw.hardware,
                            fw.firmware_version,
                            fw.update_version,
                            fw.rumble_v2()
                        );
                        match c.body_colour(&fw) {
                            Some(col) => println!("body colour: {} (code {})", col.name.unwrap_or("unknown"), col.code),
                            None => println!("body colour: not reported (older firmware?)"),
                        }
                    }
                    Err(e) => println!("firmware read failed: {e}"),
                }
                match c.mac() {
                    Ok(m) => println!("bluetooth address: {m}"),
                    Err(e) => println!("pairing info read failed: {e}"),
                }
                let mut got = false;
                let t0 = Instant::now();
                while t0.elapsed() < Duration::from_millis(500) {
                    if let Some(s) = c.read(100)? {
                        println!(
                            "battery: {}% {:?}, usb_data={}, headphones={}, mic={}",
                            s.battery_percent, s.charge, s.usb_data, s.headphones, s.mic_plugged
                        );
                        got = true;
                        break;
                    }
                }
                if !got {
                    println!("no input report within 500 ms (Input Monitoring permission may be needed)");
                }
            }
            Err(e) => println!("open failed: {e}"),
        }
    }
    println!();
    audio_devices(true)?;
    Ok(())
}

pub(crate) struct AudioDev {
    pub device: cpal::Device,
    pub name: String,
    pub max_channels: u16,
}

/// Core Audio output devices, optionally printed as a report.
pub(crate) fn audio_devices(print: bool) -> Result<Vec<AudioDev>> {
    if print {
        println!("== Core Audio outputs ==");
    }
    let host = cpal::default_host();
    let default_name = host.default_output_device().and_then(|d| d.description().ok()).map(|d| d.name().to_string());
    let mut out = Vec::new();
    for d in host.output_devices()? {
        let name = d.description().map(|x| x.name().to_string()).unwrap_or_else(|_| "?".into());
        let mut max_channels = 0;
        let mut lines = Vec::new();
        if let Ok(cfgs) = d.supported_output_configs() {
            for c in cfgs {
                max_channels = max_channels.max(c.channels());
                lines.push(format!(
                    "{}ch {}-{} Hz {:?}",
                    c.channels(),
                    c.min_sample_rate(),
                    c.max_sample_rate(),
                    c.sample_format()
                ));
            }
        }
        lines.dedup();
        let mark = if Some(&name) == default_name.as_ref() { " (default)" } else { "" };
        if print {
            println!("- {name}{mark}: max {max_channels} ch");
        }
        for l in &lines {
            if print {
                println!("    {l}");
            }
        }
        out.push(AudioDev { device: d, name, max_channels });
    }
    Ok(out)
}

pub(crate) fn is_controller_audio(name: &str) -> bool {
    let n = name.to_lowercase();
    n.contains("dualsense") || n.contains("wireless controller")
}

pub fn blink() -> Result<()> {
    with_controller(|c| {
        prepare_lightbar(c)?;
        let steps: [(u8, u8, u8, u8); 4] =
            [(255, 0, 0, 0b00100), (0, 255, 0, 0b01010), (0, 0, 255, 0b10101), (255, 0, 255, 0b11111)];
        for (r, g, b, leds) in steps {
            c.send(&OutputState { lightbar: Some((r, g, b)), player_leds: Some(leds), ..Default::default() })?;
            println!("lightbar {r},{g},{b} leds {leds:05b}");
            std::thread::sleep(Duration::from_millis(600));
        }
        Ok(())
    })
}

pub fn motion(secs: f32) -> Result<()> {
    with_controller(|c| {
        let cal = c.motion_calibration();
        println!("calibration: {cal:?}");
        let t0 = Instant::now();
        let mut last = Instant::now() - Duration::from_secs(1);
        while t0.elapsed().as_secs_f32() < secs {
            if let Some(s) = c.read(50)?
                && last.elapsed() > Duration::from_millis(100)
            {
                last = Instant::now();
                let g = cal.gyro_dps(s.gyro);
                let a = cal.accel_g(s.accel);
                let mag = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
                println!(
                    "{:5.1}s gyro {:+7.1} {:+7.1} {:+7.1} deg/s | accel {:+5.2} {:+5.2} {:+5.2} g (|a| {:.2}) | raw g {:?} a {:?}",
                    t0.elapsed().as_secs_f32(),
                    g[0],
                    g[1],
                    g[2],
                    a[0],
                    a[1],
                    a[2],
                    mag,
                    s.gyro,
                    s.accel
                );
            }
        }
        Ok(())
    })
}

pub fn input(secs: f32) -> Result<()> {
    with_controller(|c| {
        let t0 = Instant::now();
        let mut n = 0u32;
        let mut last = None;
        while t0.elapsed().as_secs_f32() < secs {
            if let Some(s) = c.read(50)? {
                n += 1;
                let key = (s.buttons, s.l2 / 16, s.r2 / 16);
                if last != Some(key) {
                    println!(
                        "{:7.3}s buttons={:#06x} hat={} L2={:3} R2={:3} battery={}%",
                        t0.elapsed().as_secs_f32(),
                        s.buttons.mask(),
                        s.buttons.hat,
                        s.l2,
                        s.r2,
                        s.battery_percent
                    );
                    last = Some(key);
                }
            }
        }
        println!("{n} input reports in {secs}s ({:.0} Hz)", n as f32 / secs);
        Ok(())
    })
}

pub fn haptics(signal: &str, path: Path, gain: f32, lowpass: bool) -> Result<()> {
    let signals: Vec<TestSignal> = if signal == "all" {
        TestSignal::ALL.to_vec()
    } else {
        vec![TestSignal::from_name(signal).ok_or_else(|| anyhow!("unknown signal {signal}"))?]
    };
    let api = HidApi::new().context("hidapi init")?;
    let mut hid = UsbHid::open_first(&api).context("open controller over USB HID")?;
    let fw = hid.firmware().ok();
    let v2 = fw.as_ref().map(|f| f.rumble_v2()).unwrap_or(true);
    prepare_lightbar(&mut hid)?;

    match path {
        Path::Audio | Path::Front => {
            let devs = audio_devices(true)?;
            let dev = devs
                .into_iter()
                .find(|d| is_controller_audio(&d.name))
                .ok_or_else(|| anyhow!("controller audio device not found in Core Audio"))?;
            println!("\nusing audio device '{}' ({} ch max)", dev.name, dev.max_channels);
            if path == Path::Audio && dev.max_channels < 4 {
                bail!("device exposes {} channels; haptics need channels 3/4", dev.max_channels);
            }
            let mut on = OutputState::audio_haptics();
            on.haptic_low_pass = Some(lowpass);
            on.lightbar = Some((120, 0, 255));
            hid.send(&on)?;
            println!("HID: audio haptics enabled (rumble bits clear, haptics powered, lowpass={lowpass})");
            for s in signals {
                play_audio(&dev, s, path, gain, &mut hid, &on)?;
            }
        }
        Path::Rumble => {
            for s in signals {
                play_rumble(&mut hid, s, gain, v2)?;
            }
            hid.send(&OutputState::audio_haptics())?;
        }
    }
    hid.send(&OutputState { lightbar: Some((0, 40, 120)), ..Default::default() })?;
    Ok(())
}

pub fn play_audio(
    dev: &AudioDev,
    signal: TestSignal,
    path: Path,
    gain: f32,
    hid: &mut UsbHid,
    on: &OutputState,
) -> Result<()> {
    play_samples(dev, signal.render(), signal.name(), path, gain, hid, on, false)
}

/// Play a stereo buffer (48 kHz, left coil, right coil) on the controller
/// and wait until it's done.
#[allow(clippy::too_many_arguments)]
pub(crate) fn play_samples(
    dev: &AudioDev,
    samples: Vec<[f32; 2]>,
    name: &str,
    path: Path,
    gain: f32,
    hid: &mut UsbHid,
    on: &OutputState,
    quiet: bool,
) -> Result<()> {
    let samples = Arc::new(samples);
    let channels = if path == Path::Audio { dev.max_channels } else { 2 };
    let cfg = cpal::StreamConfig { channels, sample_rate: RATE, buffer_size: cpal::BufferSize::Default };
    let (lc, rc) = if path == Path::Audio { (2, 3) } else { (0, 1) };
    let pos = Arc::new(AtomicUsize::new(0));
    let done = Arc::new(AtomicBool::new(false));
    let callbacks = Arc::new(AtomicUsize::new(0));
    let (s2, p2, d2, c2) = (samples.clone(), pos.clone(), done.clone(), callbacks.clone());
    let ch = channels as usize;
    let stream = dev.device.build_output_stream::<f32, _, _>(
        cfg,
        move |data: &mut [f32], _info: &cpal::OutputCallbackInfo| {
            c2.fetch_add(1, Ordering::Relaxed);
            let mut p = p2.load(Ordering::Relaxed);
            for frame in data.chunks_mut(ch) {
                frame.fill(0.0);
                if let Some(s) = s2.get(p) {
                    frame[lc] = s[0] * gain;
                    frame[rc] = s[1] * gain;
                    p += 1;
                } else {
                    d2.store(true, Ordering::Relaxed);
                }
            }
            p2.store(p, Ordering::Relaxed);
        },
        |e| eprintln!("stream error: {e}"),
        None,
    )?;
    stream.play()?;
    if !quiet {
        println!("playing {} ({:.1}s) on channels {}/{}", name, samples.len() as f32 / RATE as f32, lc + 1, rc + 1);
    }
    let t0 = Instant::now();
    let mut last_assert = Instant::now();
    while !done.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(50));
        if last_assert.elapsed() > Duration::from_secs(1) {
            hid.send(on)?;
            last_assert = Instant::now();
        }
        if t0.elapsed() > Duration::from_secs(30) {
            bail!("playback stalled");
        }
    }
    std::thread::sleep(Duration::from_millis(150));
    drop(stream);
    if !quiet {
        println!(
            "  done: {} frames in {:.2}s, {} callbacks",
            pos.load(Ordering::Relaxed),
            t0.elapsed().as_secs_f32(),
            callbacks.load(Ordering::Relaxed)
        );
    }
    Ok(())
}

/// Envelope of the test signal sent as rumble motor values at 100 Hz.
pub fn play_rumble(hid: &mut UsbHid, signal: TestSignal, gain: f32, v2: bool) -> Result<()> {
    let samples = signal.render();
    let hop = (RATE / 100) as usize;
    println!("rumble {} ({:.1}s) at 100 Hz, v2={v2}", signal.name(), samples.len() as f32 / RATE as f32);
    let t0 = Instant::now();
    for (i, block) in samples.chunks(hop).enumerate() {
        let rms = |c: usize| (block.iter().map(|f| f[c] * f[c]).sum::<f32>() / block.len() as f32).sqrt();
        let to_motor = |x: f32| ((x * 1.414 * gain).clamp(0.0, 1.0) * 255.0) as u8;
        hid.send(&OutputState {
            vibration: Some(VibrationMode::Rumble { left: to_motor(rms(0)), right: to_motor(rms(1)), v2 }),
            ..Default::default()
        })?;
        let due = Duration::from_millis(10 * (i as u64 + 1));
        if let Some(wait) = due.checked_sub(t0.elapsed()) {
            std::thread::sleep(wait);
        }
    }
    hid.send(&OutputState { vibration: Some(VibrationMode::Rumble { left: 0, right: 0, v2 }), ..Default::default() })?;
    Ok(())
}

/// Set the lightbar colour.
pub fn lightbar(r: u8, g: u8, b: u8) -> Result<()> {
    with_controller(|c| {
        prepare_lightbar(c)?;
        c.send(&OutputState { lightbar: Some((r, g, b)), ..Default::default() })?;
        println!("lightbar set to {r},{g},{b}");
        Ok(())
    })
}

/// The same effect on both triggers.
pub fn trigger(effect: TriggerArg, strength: u8) -> Result<()> {
    with_controller(|c| {
        let e = match effect {
            TriggerArg::Off => triggers::off(),
            TriggerArg::Feedback => triggers::feedback(2, strength),
            TriggerArg::Vibration => triggers::vibration(2, strength, 30),
            TriggerArg::Weapon => triggers::weapon(3, 6, strength),
        };
        c.send(&OutputState { left_trigger: Some(e), right_trigger: Some(e), ..Default::default() })?;
        println!("triggers: {effect:?} (mode 0x{:02x}, params {:02x?})", e.mode, e.params);
        Ok(())
    })
}
