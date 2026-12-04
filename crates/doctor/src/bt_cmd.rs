//! `doctor bt`: can this Mac send the voice coil signal over Bluetooth, how
//! late and how evenly does it arrive, and what does it feel like?
//!
//! The controller measures for us: its motion sensors feel its own vibration,
//! so delays and gaps come from the input reports instead of from guessing.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use dualsense::bt::{self, BtHid, HAPTIC_RATE};
use dualsense::{ControllerInfo, HidApi, Link, OutputState, Transport, VibrationMode, enumerate};
use crate::bt_limits::GameMode;
use engine::bt::{BtConfig, SendLog, encode, schedule, stream};
use engine::clock::now_ns;
use engine::feel::{FeelMode, FeelParams};

const MS: u64 = 1_000_000;

#[derive(clap::Subcommand)]
pub enum BtCmd {
    /// Measure: does it arrive, how late, any gaps, which settings are best?
    /// Takes about a minute and a half. Leave the controller on a table.
    Check {
        /// Without Game Mode's full-screen window (a third gets lost)
        #[arg(long)]
        windowed: bool,
    },
    /// Find out how much the Mac can send, with and without Game Mode. About
    /// 40 seconds. Leave the controller on a table.
    Limits,
    /// Feel it: each hand, a sweep, then a piece of a song with the music.
    Feel {
        /// A song (without one, only the test vibrations)
        song: Option<PathBuf>,
        #[arg(long, default_value_t = 30.0)]
        start: f64,
        #[arg(long, default_value_t = 25.0)]
        secs: f64,
        #[arg(long, default_value_t = 0.35)]
        volume: f32,
        /// Frames per packet (1 or 2); settings come from `check` otherwise
        #[arg(long)]
        frames: Option<usize>,
        /// Packets sent ahead
        #[arg(long)]
        lead: Option<usize>,
        /// Controller buffer setting (16 to 127)
        #[arg(long)]
        buffer: Option<u8>,
        /// Send this much earlier (ms) to make up for the delay
        #[arg(long)]
        delay_ms: Option<f64>,
        /// Without Game Mode's full-screen window (a third gets lost)
        #[arg(long)]
        windowed: bool,
    },
    /// Without a controller: what would be sent for a song, and how much of
    /// the radio it takes.
    Plan {
        song: PathBuf,
        #[arg(long, default_value_t = 30.0)]
        start: f64,
        #[arg(long, default_value_t = 60.0)]
        secs: f64,
    },
}

pub fn run(cmd: BtCmd) -> Result<()> {
    match cmd {
        BtCmd::Check { windowed } => check(windowed),
        BtCmd::Limits => crate::bt_limits::run(),
        BtCmd::Feel { song, start, secs, volume, frames, lead, buffer, delay_ms, windowed } => {
            let mut set = Settings::load();
            set.cfg.frames = frames.unwrap_or(set.cfg.frames).clamp(1, 2);
            set.cfg.lead = lead.unwrap_or(set.cfg.lead).clamp(1, 12);
            set.cfg.buffer = buffer.unwrap_or(set.cfg.buffer).clamp(16, 127);
            set.delay_ms = delay_ms.unwrap_or(set.delay_ms);
            feel(song.as_deref(), start, secs, volume, &set, windowed)
        }
        BtCmd::Plan { song, start, secs } => plan(&song, start, secs),
    }
}

// ---- what `check` found, for `feel` ---------------------------------------

#[derive(Debug)]
struct Settings {
    cfg: BtConfig,
    /// From a sample's planned time to feeling it.
    delay_ms: f64,
}

impl Settings {
    fn file() -> PathBuf {
        crate::song_cmds::cache_dir().with_file_name("bluetooth-test.json")
    }

    fn load() -> Settings {
        let v: serde_json::Value = std::fs::read(Self::file())
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let d = BtConfig::default();
        Settings {
            cfg: BtConfig {
                frames: v["frames"].as_u64().map_or(d.frames, |x| x as usize),
                lead: v["lead"].as_u64().map_or(d.lead, |x| x as usize),
                buffer: v["buffer"].as_u64().map_or(d.buffer, |x| x as u8),
            },
            delay_ms: v["delay_ms"].as_f64().unwrap_or(30.0),
        }
    }

    fn save(&self) -> Result<()> {
        let v = serde_json::json!({
            "frames": self.cfg.frames, "lead": self.cfg.lead, "buffer": self.cfg.buffer, "delay_ms": self.delay_ms,
        });
        let f = Self::file();
        std::fs::create_dir_all(f.parent().context("cache folder")?)?;
        Ok(std::fs::write(f, v.to_string())?)
    }
}

fn name(c: &BtConfig) -> String {
    format!("{} ms packets, {} ahead, buffer {}", c.frames * 32 * 1000 / HAPTIC_RATE as usize, c.lead, c.buffer)
}

// ---- connection -----------------------------------------------------------

pub(crate) fn find(api: &HidApi) -> Result<ControllerInfo> {
    let list = enumerate(api);
    if let Some(c) = list.iter().find(|c| c.link == Link::Bluetooth) {
        return Ok(c.clone());
    }
    if list.is_empty() {
        println!("No controller found. To pair it:");
    } else {
        println!("The controller is on the cable. Unplug it, then pair it:");
    }
    println!("  1. Hold Create (left of the touchpad) and PS together until the light blinks fast.");
    println!("  2. On the Mac: System Settings, Bluetooth, then Connect next to DualSense Wireless Controller.");
    println!("  3. Run this command again.");
    bail!("no controller on Bluetooth")
}

pub(crate) fn setup() -> OutputState {
    OutputState {
        lightbar_setup_fade_out: true,
        lightbar: Some((0, 60, 200)),
        ..OutputState::audio_haptics()
    }
}

// ---- measuring ------------------------------------------------------------

/// One input report's motion, when it got here.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Reading {
    pub ns: u64,
    /// The controller's own clock, in thirds of a microsecond.
    sensor: u32,
    accel: [f32; 3],
}

pub(crate) struct Recorder {
    stop: Arc<AtomicBool>,
    thread: std::thread::JoinHandle<(Vec<Reading>, usize)>,
}

impl Recorder {
    /// Reads on a second handle, so that reading never holds up sending.
    pub fn start(api: &HidApi, info: &ControllerInfo) -> Result<Recorder> {
        let dev = BtHid::open(api, info)?;
        let stop = Arc::new(AtomicBool::new(false));
        let s = stop.clone();
        let thread = std::thread::spawn(move || {
            let (mut out, mut short, mut buf) = (Vec::with_capacity(100_000), 0, [0u8; 128]);
            while !s.load(Ordering::Relaxed) {
                match dev.read_raw(&mut buf, 50) {
                    Ok(0) => {}
                    Ok(n) => match bt::parse_input(&buf[..n]) {
                        Some(i) => out.push(Reading {
                            ns: now_ns(),
                            sensor: i.sensor_timestamp,
                            accel: i.accel.map(f32::from),
                        }),
                        None => short += 1,
                    },
                    Err(_) => break,
                }
            }
            (out, short)
        });
        Ok(Recorder { stop, thread })
    }

    pub fn finish(self) -> (Vec<Reading>, usize) {
        self.stop.store(true, Ordering::Relaxed);
        self.thread.join().unwrap_or_default()
    }
}

fn percentile(v: &mut [f64], p: f64) -> f64 {
    if v.is_empty() {
        return f64::NAN;
    }
    v.sort_by(f64::total_cmp);
    v[((v.len() - 1) as f64 * p).round() as usize]
}

/// How much the motion changed since the report before, at each report.
pub(crate) fn shake(r: &[Reading]) -> Vec<f64> {
    let d = |a: &Reading, b: &Reading| (0..3).map(|i| (a.accel[i] - b.accel[i]).abs() as f64).sum();
    std::iter::once(0.0).chain(r.windows(2).map(|w| d(&w[0], &w[1]))).collect()
}

/// For each pulse, the ms from its planned time to the first shake. None if
/// it wasn't felt.
fn delays(r: &[Reading], pulses: &[u64]) -> Vec<Option<f64>> {
    let s = shake(r);
    let range = |a: u64, b: u64| r.partition_point(|x| x.ns < a)..r.partition_point(|x| x.ns < b);
    pulses
        .iter()
        .map(|&t| {
            let mut quiet = s[range(t.saturating_sub(150 * MS), t)].to_vec();
            let limit = 3.0 * percentile(&mut quiet, 0.95).max(4.0);
            let w = range(t, t + 250 * MS);
            // Two of the next three as well, so a single knock doesn't count.
            let hit = w.clone().find(|&i| {
                s[i] > limit && s[i + 1..(i + 4).min(s.len())].iter().filter(|v| **v > limit).count() >= 2
            })?;
            Some((r[hit].ns - t) as f64 / MS as f64)
        })
        .collect()
}

/// Gaps in a steady tone: moments when the shaking fades to under a third of
/// its usual strength. Returns their number and total length in ms.
fn gaps(r: &[Reading], from: u64, to: u64) -> Option<(usize, f64)> {
    const STEP: u64 = 5 * MS;
    let s = shake(r);
    // Four reports' worth: 30 ms in Game Mode, where they come every 7.5 ms.
    let every = (r.last()?.ns - r.first()?.ns) / r.len() as u64;
    let win = (4 * every).max(20 * MS);
    let mut level = Vec::new();
    let mut t = from;
    while t + win <= to {
        let w = r.partition_point(|x| x.ns < t)..r.partition_point(|x| x.ns < t + win);
        // Too few reports to tell: the radio lost input, not necessarily this.
        if w.len() >= 3 {
            level.push(s[w.clone()].iter().sum::<f64>() / w.len() as f64);
        }
        t += STEP;
    }
    let usual = percentile(&mut level.clone(), 0.5);
    if level.len() < 20 || usual < 8.0 {
        return None;
    }
    let (mut n, mut weak, mut was) = (0, 0, false);
    for l in &level {
        let w = *l < usual / 3.0;
        n += (w && !was) as usize;
        weak += w as usize;
        was = w;
    }
    Some((n, (weak as u64 * STEP / MS) as f64))
}

/// How fast the controller's clock runs against the Mac's, in parts per
/// million. It decides how long a song can play before the two drift apart.
fn drift_ppm(r: &[Reading]) -> Option<f64> {
    let (a, b) = (r.first()?, r.last()?);
    let secs = (b.ns - a.ns) as f64 / 1e9;
    if secs < 20.0 {
        return None;
    }
    let mut ticks = 0u64;
    let pts: Vec<(f64, f64)> = std::iter::once((0.0, 0.0))
        .chain(r.windows(2).map(|w| {
            ticks += w[1].sensor.wrapping_sub(w[0].sensor) as u64;
            ((w[1].ns - a.ns) as f64 / 1e9, ticks as f64 / 3e6)
        }))
        .collect();
    let n = pts.len() as f64;
    let (mx, my) = (pts.iter().map(|p| p.0).sum::<f64>() / n, pts.iter().map(|p| p.1).sum::<f64>() / n);
    let sxy: f64 = pts.iter().map(|p| (p.0 - mx) * (p.1 - my)).sum();
    let sxx: f64 = pts.iter().map(|p| (p.0 - mx).powi(2)).sum();
    Some((sxy / sxx - 1.0) * 1e6)
}

// ---- signals --------------------------------------------------------------

/// A tone in one or both hands at 3 kHz, with soft ends.
fn tone(out: &mut [[i8; 2]], at: usize, secs: f64, hz: f64, gain: [f64; 2]) {
    let n = (secs * HAPTIC_RATE as f64) as usize;
    for i in 0..n {
        let edge = (i.min(n - 1 - i) as f64 / 6.0).min(1.0);
        let v = (i as f64 * hz / HAPTIC_RATE as f64 * std::f64::consts::TAU).cos() * edge * 127.0;
        if let Some(f) = out.get_mut(at + i) {
            *f = gain.map(|g| (v * g).round() as i8);
        }
    }
}

const PULSES: usize = 12;
const TONE_SECS: f64 = 7.0;

/// Twelve pulses, unevenly spaced, then a long tone.
fn measuring_signal() -> (Vec<[i8; 2]>, Vec<usize>, usize) {
    let rate = HAPTIC_RATE as usize;
    let mut s = vec![[0i8; 2]; 17 * rate];
    let mut at = rate / 2;
    let mut pulses = Vec::new();
    for i in 0..PULSES {
        tone(&mut s, at, 0.06, 150.0, [0.9; 2]);
        pulses.push(at);
        at += rate / 2 + i * 37 % 64;
    }
    // 100 Hz stays clear of the motion reports' own rhythm (133 a second).
    tone(&mut s, at, TONE_SECS, 100.0, [0.5; 2]);
    s.truncate((at + (TONE_SECS * rate as f64) as usize + 300).next_multiple_of(64));
    s.resize(s.len().next_multiple_of(64), [0; 2]);
    (s, pulses, at)
}

pub(crate) fn send(
    hid: &mut BtHid,
    samples: &[[i8; 2]],
    cfg: &BtConfig,
    start_ns: u64,
    lights: &[(i64, OutputState)],
) -> Result<SendLog> {
    let mut packets = std::mem::take(&mut hid.packets);
    let dev = &mut *hid;
    // Its own thread: real-time priority is for sending only.
    let (log, packets) = std::thread::scope(|s| {
        s.spawn(move || {
            let log = stream(samples, cfg, start_ns, &mut packets, lights, &AtomicBool::new(false), |r| {
                dev.write_raw(r)
            });
            (log, packets)
        })
        .join()
        .expect("sender")
    });
    hid.packets = packets;
    Ok(log?)
}

// ---- check ----------------------------------------------------------------

struct Outcome {
    cfg: BtConfig,
    delay: f64,
    spread: f64,
    felt: usize,
    gaps: Option<(usize, f64)>,
    log: SendLog,
}

fn check(windowed: bool) -> Result<()> {
    let api = HidApi::new().context("hidapi init")?;
    let info = find(&api)?;
    println!("Found {} on Bluetooth.", info.product.as_deref().unwrap_or("the controller"));
    let mut hid = BtHid::open(&api, &info)?;
    hid.full_reports().context("asking for motion sensor data")?;
    hid.send(&setup()).context("macOS refused the light and setup message")?;
    println!("The light should be blue now. Put the controller on a table and leave it alone.");
    if !windowed {
        println!("A black full-screen window opens. Leave it in front; it closes by itself.");
    }
    println!();
    std::thread::sleep(Duration::from_millis(2500));
    let _window = (!windowed)
        .then(|| GameMode::on(110, "Measuring. Leave the controller on the table for a minute and a half."))
        .transpose()?;

    // Ordinary rumble first: it proves that messages arrive and that the
    // sensors feel vibration, whatever happens with the new kind.
    let rec = Recorder::start(&api, &info)?;
    std::thread::sleep(Duration::from_millis(600));
    let mut times = Vec::new();
    for _ in 0..4 {
        let rumble = |l, r| OutputState {
            vibration: Some(VibrationMode::Rumble { left: l, right: r, v2: true }),
            ..Default::default()
        };
        times.push(now_ns());
        hid.send(&rumble(220, 220))?;
        std::thread::sleep(Duration::from_millis(150));
        hid.send(&rumble(0, 0))?;
        std::thread::sleep(Duration::from_millis(500));
    }
    hid.send(&OutputState::audio_haptics())?;
    let (r, short) = rec.finish();
    let rate = r.len() as f64 / ((r.last().map_or(0, |x| x.ns) - r.first().map_or(0, |x| x.ns)) as f64 / 1e9).max(0.1);
    let felt = delays(&r, &times).iter().flatten().count();
    println!("Motion reports: {rate:.0} per second ({short} short ones).");
    println!("Ordinary rumble: felt {felt} of 4.");
    if r.len() < 100 {
        bail!("the controller sends no motion data, so nothing can be measured");
    }
    if felt == 0 {
        println!("The sensors don't feel even that, so the numbers below may say nothing.");
    }

    println!("\nNow the real thing: the voice coil signal, with different settings.");
    let b = |frames, lead, buffer| BtConfig { frames, lead, buffer };
    let (samples, pulses, tone_at) = measuring_signal();
    let mut results: Vec<Outcome> = Vec::new();
    let mut everything = r;
    for cfg in [b(2, 2, 48), b(2, 3, 48), b(2, 4, 48), b(2, 2, 32), b(2, 3, 32)] {
        let rec = Recorder::start(&api, &info)?;
        std::thread::sleep(Duration::from_millis(300));
        let start = now_ns() + cfg.head_ns() + 20 * MS;
        let log = match send(&mut hid, &samples, &cfg, start, &[]) {
            Ok(l) => l,
            Err(e) => {
                rec.finish();
                println!("  {}: sending failed: {e}", name(&cfg));
                continue;
            }
        };
        std::thread::sleep(Duration::from_millis(400));
        let (r, _) = rec.finish();
        let at = |i: usize| start + i as u64 * 1_000_000_000 / HAPTIC_RATE as u64;
        let d = delays(&r, &pulses.iter().map(|&i| at(i)).collect::<Vec<_>>());
        let mut d: Vec<f64> = d.into_iter().flatten().collect();
        let delay = percentile(&mut d, 0.5);
        let spread = percentile(&mut d, 0.9) - percentile(&mut d, 0.1);
        // Skip the tone's ends, which fade.
        let end = at(tone_at) + (TONE_SECS * 1e9) as u64;
        let g = gaps(&r, at(tone_at) + 250 * MS, end - 100 * MS);
        if let Some(dir) = std::env::var_os("PALMSONG_BT_DUMP") {
            dump(Path::new(&dir), &cfg, &r, start, &pulses)?;
        }
        let o = Outcome { cfg, delay, spread, felt: d.len(), gaps: g, log };
        print_outcome(&o);
        results.push(o);
        everything.extend(r);
    }
    if results.is_empty() {
        bail!("macOS or the controller refused every vibration message");
    }
    if let Some(p) = drift_ppm(&everything) {
        println!("\nThe controller's clock runs {p:+.0} ppm against the Mac's: {:.1} ms apart after 4 minutes.", p.abs() * 0.24);
    }
    let Some(best) = best(&results) else {
        println!("\nThe messages went out, but the sensors felt nothing. Try `doctor bt feel` and hold it.");
        return Ok(());
    };
    let set = Settings { cfg: best.cfg, delay_ms: best.delay };
    set.save()?;
    println!("\nBest: {}. It's felt {:.0} ms after its planned time, so it's sent that much earlier.", name(&best.cfg), best.delay);
    println!("Saved for `doctor bt feel`.");
    Ok(())
}

/// The raw motion data of one run, with times in ms from the first sample.
fn dump(dir: &Path, c: &BtConfig, r: &[Reading], start: u64, pulses: &[usize]) -> Result<()> {
    use std::fmt::Write;
    let mut out = String::from("ms,x,y,z\n");
    for p in pulses {
        writeln!(out, "pulse,{},,", *p as f64 / 3.0)?;
    }
    for x in r {
        let ms = (x.ns as f64 - start as f64) / MS as f64;
        writeln!(out, "{ms:.2},{},{},{}", x.accel[0], x.accel[1], x.accel[2])?;
    }
    Ok(std::fs::write(dir.join(format!("bt-{}-{}-{}.csv", c.frames, c.lead, c.buffer)), out)?)
}

fn print_outcome(o: &Outcome) {
    let ms = |v: &[u64], p| percentile(&mut v.iter().map(|x| *x as f64 / MS as f64).collect::<Vec<_>>(), p);
    println!("  {}", name(&o.cfg));
    println!("    felt {} of {PULSES}, {:.0} ms after the planned time (spread {:.0} ms)", o.felt, o.delay, o.spread);
    match o.gaps {
        Some((0, _)) => println!("    no gaps in a {TONE_SECS:.0} s tone"),
        Some((n, t)) => println!("    {n} gaps in a {TONE_SECS:.0} s tone, {t:.0} ms in all"),
        None => println!("    gaps: can't tell, the sensors don't feel the tone clearly"),
    }
    println!(
        "    writing a message: {:.1} ms usually, {:.1} ms at worst; woke up {:.2} ms late at worst; {} dropped",
        ms(&o.log.write_ns, 0.5),
        ms(&o.log.write_ns, 1.0),
        ms(&o.log.woke_ns, 1.0),
        o.log.dropped
    );
}

/// Fewest gaps first, then felt reliably, then the least radio time, then the
/// shortest wait.
fn best(results: &[Outcome]) -> Option<&Outcome> {
    results.iter().filter(|o| o.felt * 2 > PULSES).min_by_key(|o| {
        let gaps = o.gaps.map_or(0, |g| g.0 + o.log.dropped);
        (gaps, PULSES - o.felt, 2 - o.cfg.frames, (o.spread / 4.0) as u64, o.cfg.lead)
    })
}

// ---- feel -----------------------------------------------------------------

fn feel(song: Option<&Path>, start: f64, secs: f64, volume: f32, set: &Settings, windowed: bool) -> Result<()> {
    // Everything slow comes before the countdown.
    let clip = song.map(|p| Clip::render(p, start, secs)).transpose()?;
    let api = HidApi::new().context("hidapi init")?;
    let info = find(&api)?;
    let mut hid = BtHid::open(&api, &info)?;
    hid.send(&setup())?;
    println!("{}, sent {:.0} ms early. Hold the controller.", name(&set.cfg), set.delay_ms);
    std::thread::sleep(Duration::from_secs(3));
    let _window = (!windowed)
        .then(|| {
            let text = "Three pulses in the LEFT hand, three in the RIGHT,\nthen a tone that rises for 4 seconds while the light turns green.\nThen the song.";
            GameMode::on(30 + secs as u32, text)
        })
        .transpose()?;

    let rate = HAPTIC_RATE as usize;
    let mut s = vec![[0i8; 2]; 9 * rate];
    for i in 0..3 {
        tone(&mut s, i * rate / 2, 0.15, 120.0, [0.9, 0.0]);
        tone(&mut s, 2 * rate + i * rate / 2, 0.15, 120.0, [0.0, 0.9]);
    }
    let mut phase = 0.0f64;
    for i in 0..4 * rate {
        let hz = 30.0 * (400.0f64 / 30.0).powf(i as f64 / (4 * rate) as f64);
        phase += hz / rate as f64 * std::f64::consts::TAU;
        s[9 * rate / 2 + i] = [(phase.sin() * 90.0).round() as i8; 2];
    }
    println!("Three pulses in the LEFT hand, three in the RIGHT, then a tone that rises for 4 seconds.");
    println!("The light turns green when the tone starts: that colour travels inside a vibration message.");
    let green = OutputState { lightbar: Some((0, 200, 60)), ..Default::default() };
    let block = (9 * rate / 2 / (set.cfg.frames * bt::FRAME)) as i64;
    send(&mut hid, &s, &set.cfg, now_ns() + set.cfg.head_ns() + 50 * MS, &[(block, green)])?;

    if let Some(c) = clip {
        std::thread::sleep(Duration::from_millis(1500));
        println!("\nNow the song, with the music on the Mac: {:.0} s.", secs);
        let t0 = now_ns() + 1500 * MS;
        let _music = c.play_music(t0, volume)?;
        let early = (set.delay_ms * MS as f64) as i64;
        let log = send(&mut hid, &c.haptics, &set.cfg, t0.saturating_add_signed(-early), &[])?;
        let until = t0 + (secs * 1e9) as u64;
        engine::clock::sleep_until_ns(until + 300 * MS);
        println!("{} messages sent, {} dropped.", log.packets, log.dropped);
        println!("\nFor the same piece over the cable, plug it in and run:");
        println!(
            "  cargo run --release -p doctor -- play {:?} --mode song --start {start} --secs {secs} --volume {volume}",
            song.unwrap_or(Path::new(""))
        );
    }
    Ok(())
}

struct Clip {
    haptics: Vec<[i8; 2]>,
    music: Vec<[f32; 2]>,
    device: cpal::Device,
    rate: u32,
}

/// Song mode's signal for a stretch of a song, at 48 kHz.
fn song_signal(path: &Path, start: f64, secs: f64) -> Result<Vec<[f32; 2]>> {
    let m = crate::song_cmds::song_map(path, "cpu", false)?;
    let params = FeelParams { mode: FeelMode::Song, ..Default::default() };
    let (l, r) = crate::song_render::render(path, &m, &params, start, secs)?;
    Ok(l.into_iter().zip(r).map(|(l, r)| [l, r]).collect())
}

impl Clip {
    fn render(path: &Path, start: f64, secs: f64) -> Result<Clip> {
        println!("Preparing the song...");
        let haptics = encode(&song_signal(path, start, secs)?);
        let host = cpal::default_host();
        let device = host.default_output_device().context("no audio output")?;
        let rate = device.default_output_config()?.sample_rate();
        let [l, r] = engine::song::decode_planar(path, rate)?;
        let from = ((start * rate as f64) as usize).min(l.len());
        let to = (from + (secs * rate as f64) as usize).min(l.len());
        let music = l[from..to].iter().zip(&r[from..to]).map(|(l, r)| [*l, *r]).collect();
        Ok(Clip { haptics, music, device, rate })
    }

    /// Play the music so that its first sample is heard at `t0`.
    fn play_music(&self, t0: u64, volume: f32) -> Result<cpal::Stream> {
        let music = self.music.clone();
        let rate = self.rate as f64;
        let mut next: Option<i64> = None;
        let cfg = cpal::StreamConfig {
            channels: 2,
            sample_rate: self.rate,
            buffer_size: cpal::BufferSize::Default,
        };
        let s = self.device.build_output_stream::<f32, _, _>(
            cfg,
            move |data: &mut [f32], info: &cpal::OutputCallbackInfo| {
                let heard = info.timestamp().playback.as_nanos() as i128;
                let mut i = next.unwrap_or(((heard - t0 as i128) as f64 / 1e9 * rate).round() as i64);
                for f in data.as_chunks_mut::<2>().0 {
                    let m = usize::try_from(i).ok().and_then(|i| music.get(i)).copied().unwrap_or_default();
                    f.copy_from_slice(&m.map(|v| v * volume));
                    i += 1;
                }
                next = Some(i);
            },
            |e| eprintln!("music: {e}"),
            None,
        )?;
        s.play()?;
        Ok(s)
    }
}

// ---- plan -----------------------------------------------------------------

fn plan(song: &Path, start: f64, secs: f64) -> Result<()> {
    let x = song_signal(song, start, secs)?;
    let y = encode(&x);
    println!("{:.0} s of Song mode, {} samples per hand at {HAPTIC_RATE} Hz", secs, y.len());
    let peak = y.iter().flatten().map(|v| v.unsigned_abs()).max().unwrap_or(0);
    let full = y.iter().flatten().filter(|v| v.unsigned_abs() == 127).count();
    println!("Loudest sample {peak} of 127, {full} at the limit");
    let power = |v: &mut dyn Iterator<Item = f32>, n: usize| v.map(|x| (x * x) as f64).sum::<f64>() / n.max(1) as f64;
    let before = power(&mut x.iter().flatten().copied(), x.len());
    let after = power(&mut y.iter().flatten().map(|v| *v as f32 / 127.0), y.len());
    println!("{:.1}% of the cable signal's power is kept", after / before.max(1e-12) * 100.0);
    for cfg in [BtConfig { frames: 1, lead: 3, buffer: 48 }, BtConfig::default()] {
        let d = schedule(&y, &cfg);
        let per_s = d.len() as f64 / secs;
        // Each packet takes three 0.625 ms slots, plus one for the answer.
        println!(
            "  {}: {:.0} messages per second, about {:.0}% of the radio's time",
            name(&cfg),
            per_s,
            per_s * 4.0 * 0.000_625 * 100.0
        );
    }
    let out = song.file_stem().map_or("song".into(), |s| s.to_string_lossy().into_owned());
    let out = std::env::temp_dir().join(format!("{out} - bluetooth.wav"));
    let ch = |c: usize| y.iter().map(|f| f[c] as f32 / 127.0).collect::<Vec<_>>();
    engine::wav::write_stereo(&out, HAPTIC_RATE, &ch(0), &ch(1))?;
    println!("Wrote {}", out.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the sensors would report: rest, plus the signal `late` ms later,
    /// with the packets in `lost` missing (64 samples each).
    fn felt(samples: &[[i8; 2]], start: u64, late: u64, lost: &[usize], ppm: f64) -> Vec<Reading> {
        let mut noise = 1u32;
        (0..samples.len() as u64 / 12 + 200)
            .map(|i| {
                let t = start - 400 * MS + i * 4 * MS;
                let at = (t as i64 - start as i64 - (late * MS) as i64) as f64 * 3e-6;
                let felt = at >= 0.0 && !lost.contains(&(at as usize / 64));
                let v = if felt { samples.get(at as usize).map_or(0.0, |s| s[0] as f32) } else { 0.0 };
                noise = noise.wrapping_mul(1_103_515_245).wrapping_add(12345);
                let n = (noise >> 16) as f32 / 65536.0 * 6.0;
                Reading {
                    ns: t,
                    sensor: (i as f64 * 12_000.0 * (1.0 + ppm * 1e-6)) as u64 as u32,
                    accel: [n, 8192.0 + 3.0 * v + n, -n],
                }
            })
            .collect()
    }

    #[test]
    fn finds_the_delay_and_the_gaps() {
        let (s, pulses, tone_at) = measuring_signal();
        let start = 5_000 * MS;
        let at = |i: usize| start + i as u64 * 1_000_000_000 / 3000;
        let times: Vec<u64> = pulses.iter().map(|&i| at(i)).collect();
        let (from, to) = (at(tone_at) + 250 * MS, at(tone_at) + 6_900 * MS);

        let r = felt(&s, start, 37, &[], 0.0);
        let mut d: Vec<f64> = delays(&r, &times).into_iter().flatten().collect();
        assert_eq!(d.len(), PULSES);
        let m = percentile(&mut d, 0.5);
        assert!((36.0..46.0).contains(&m), "{m}");
        assert_eq!(gaps(&r, from, to), Some((0, 0.0)));

        // Three packets lost in the middle of the tone, two of them together.
        let k = tone_at / 64 + 100;
        let (n, t) = gaps(&felt(&s, start, 37, &[k, k + 40, k + 41], 0.0), from, to).unwrap();
        assert_eq!(n, 2, "{t} ms");
        assert!((15.0..110.0).contains(&t), "{t}");

        // Nothing arrives: nothing is claimed.
        let still = felt(&vec![[0; 2]; s.len()], start, 0, &[], 0.0);
        assert_eq!(delays(&still, &times).iter().flatten().count(), 0);
        assert_eq!(gaps(&still, from, to), None);
    }

    #[test]
    fn finds_the_clock_difference() {
        let long = vec![[0i8; 2]; 3000 * 60];
        let p = drift_ppm(&felt(&long, 5_000 * MS, 0, &[], 45.0)).unwrap();
        assert!((p - 45.0).abs() < 2.0, "{p}");
        assert_eq!(drift_ppm(&[]), None);
    }

    #[test]
    fn prefers_no_gaps_then_less_radio() {
        let o = |frames, lead, gaps, felt| Outcome {
            cfg: BtConfig { frames, lead, buffer: 48 },
            delay: 40.0,
            spread: 5.0,
            felt,
            gaps: Some((gaps, 0.0)),
            log: SendLog::default(),
        };
        let r = [o(2, 1, 3, 12), o(1, 3, 0, 12), o(2, 3, 0, 12), o(2, 2, 0, 12), o(2, 2, 0, 2)];
        assert_eq!(best(&r).unwrap().cfg, r[3].cfg);
        assert!(best(&[o(2, 2, 0, 0)]).is_none());
    }
}
