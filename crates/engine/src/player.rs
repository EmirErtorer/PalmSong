//! Real-time playback.
//!
//! ```text
//!  feeder thread ──music ring (device rate)──▶ music callback ──▶ Mac output
//!       │                                        │ publishes MusicClock
//!       └────haptic ring (48 kHz)──▶ HapticCore ◀┘ follows the clock
//!                                     │  (controller callback, or a virtual
//!                                     ▼   sink thread when no controller)
//!                                 FeelEngine ──▶ channels 3/4 of the controller
//! ```
//!
//! The music output is the master clock. The haptic side reads its ring with
//! a fractional, slightly rate-adjusted read head so the actuators stay on
//! the music (plus a user offset) despite the two devices' clock drift.
//! Callbacks never lock or allocate: rings are lock-free SPSC buffers,
//! parameters arrive through atomics and `ArcSwap`.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use arc_swap::{ArcSwap, ArcSwapOption};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use crossbeam_channel::{Receiver, Sender, select};
use rtrb::{Consumer, Producer, RingBuffer};

use crate::analysis::Analysis;
use crate::song::SongMap;
use crate::clock::{AtomicF32, AtomicF64, MusicClock, now_ns};
use crate::dsp::{Fade, soft_clip};
use crate::feel::{FeelEngine, FeelMeters, FeelParams, FxKind};
use crate::resample::StreamResampler;
use crate::source::AudioSource;

pub const HAPTIC_RATE: u32 = 48_000;
const MUSIC_RING_SECS: f32 = 0.5;
const HAPTIC_RING_SECS: f32 = 3.0;
const FIFO_FRAMES: usize = 8192;
const BLOCK: usize = 512;
/// Meters of a signal rendered further ahead than this wait until it's felt.
const METERS_AHEAD_NS: u64 = 50_000_000;
const LATER: usize = 32;

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PlayState {
    Stopped = 0,
    Playing = 1,
    Paused = 2,
}

impl PlayState {
    fn from_u8(v: u8) -> PlayState {
        match v {
            1 => PlayState::Playing,
            2 => PlayState::Paused,
            _ => PlayState::Stopped,
        }
    }
}

#[derive(Default)]
pub struct Meters {
    pub out_l: AtomicF32,
    pub out_r: AtomicF32,
    pub sub: AtomicF32,
    pub bass: AtomicF32,
    pub kick: AtomicF32,
    pub limiter_db: AtomicF32,
    pub auto_gain_db: AtomicF32,
    pub music_l: AtomicF32,
    pub music_r: AtomicF32,
    /// Song mode layer levels.
    pub voice: AtomicF32,
    pub instrument: AtomicF32,
    pub drums: AtomicF32,
    /// Controller orientation quaternion (w, x, y, z), sensor axes.
    pub orient_w: AtomicF32,
    pub orient_x: AtomicF32,
    pub orient_y: AtomicF32,
    pub orient_z: AtomicF32,
    /// What's held on the controller: `Buttons::mask` with the D-pad hat
    /// in bits 16..20, the sticks (left x, y, right x, y; -1..1, up and
    /// right positive) and the triggers (0..1).
    pub buttons: AtomicU32,
    pub sticks: [AtomicF32; 4],
    pub triggers: [AtomicF32; 2],
    /// Fingers on the touchpad (x0, y0, x1, y1 in 0..1 from the far left
    /// corner), -1 for a finger that's not down.
    pub touch: [AtomicF32; 4],
}

#[derive(Default)]
pub struct Stats {
    pub music_callbacks: AtomicU64,
    pub music_underruns: AtomicU64,
    pub haptic_callbacks: AtomicU64,
    pub haptic_underruns: AtomicU64,
    /// Haptic read head minus target, milliseconds (positive = behind).
    pub sync_error_ms: AtomicF32,
    pub drift_ppm: AtomicF32,
    pub resyncs: AtomicU64,
}

pub struct Shared {
    state: AtomicU8,
    generation: AtomicU32,
    music_ack: AtomicU32,
    haptic_ack: AtomicU32,
    base_secs: AtomicF64,
    pub clock: MusicClock,
    eof: AtomicBool,
    ended: AtomicBool,
    music_silent: AtomicBool,
    haptic_silent: AtomicBool,
    pub volume: AtomicF32,
    /// Positive = haptics later than the music.
    pub offset_ms: AtomicF32,
    pub params: ArcSwap<FeelParams>,
    pub analysis: ArcSwapOption<Analysis>,
    /// The song map (stems, melody) once it's built, for Song mode.
    pub song: ArcSwapOption<SongMap>,
    pub meters: Meters,
    pub stats: Stats,
    pub music_rate: AtomicU32,
    /// A real controller stream is consuming haptics (the virtual sink idles).
    pub controller_active: AtomicBool,
    pub duration: AtomicF64,
    /// Game feedback effects for the haptic core.
    pub fx: parking_lot::Mutex<Option<Producer<Fx>>>,
    /// Game mode multiplier on the music haptics (1 = normal).
    pub game_bed: AtomicF32,
    /// Host time until which music haptics are dropped (a missed note).
    pub duck_until_ns: AtomicU64,
    /// Silence the actuators entirely (calibrating to sound only).
    pub haptic_mute: AtomicBool,
}

#[derive(Clone, Copy, Debug)]
pub struct Fx {
    pub kind: FxKind,
    pub amp: f32,
    pub pan: f32,
}

impl Shared {
    fn new() -> Shared {
        Shared {
            state: AtomicU8::new(PlayState::Stopped as u8),
            generation: AtomicU32::new(0),
            music_ack: AtomicU32::new(0),
            haptic_ack: AtomicU32::new(0),
            base_secs: AtomicF64::new(0.0),
            clock: MusicClock::default(),
            eof: AtomicBool::new(false),
            ended: AtomicBool::new(false),
            music_silent: AtomicBool::new(true),
            haptic_silent: AtomicBool::new(true),
            volume: AtomicF32::new(1.0),
            offset_ms: AtomicF32::new(0.0),
            params: ArcSwap::from_pointee(FeelParams::default()),
            analysis: ArcSwapOption::empty(),
            song: ArcSwapOption::empty(),
            meters: Meters::default(),
            stats: Stats::default(),
            music_rate: AtomicU32::new(48_000),
            controller_active: AtomicBool::new(false),
            duration: AtomicF64::new(0.0),
            fx: parking_lot::Mutex::new(None),
            game_bed: AtomicF32::new(1.0),
            duck_until_ns: AtomicU64::new(0),
            haptic_mute: AtomicBool::new(false),
        }
    }

    /// Queue a feedback effect (non-real-time callers only).
    pub fn fire_fx(&self, fx: Fx) {
        if let Some(p) = self.fx.lock().as_mut() {
            let _ = p.push(fx);
        }
    }

    pub fn state(&self) -> PlayState {
        PlayState::from_u8(self.state.load(Ordering::Acquire))
    }

    fn set_state(&self, s: PlayState) {
        self.state.store(s as u8, Ordering::Release);
    }

    /// Track time audible right now.
    pub fn position(&self) -> f64 {
        self.clock
            .time_at(now_ns())
            .unwrap_or_else(|| self.base_secs.get())
    }

    pub fn ended(&self) -> bool {
        self.ended.load(Ordering::Acquire)
    }
}

// ---------------------------------------------------------------- music out

struct MusicCallback {
    cons: Consumer<f32>,
    shared: Arc<Shared>,
    my_gen: u32,
    frames: u64,
    fade: Fade,
    channels: usize,
    rate: f64,
}

fn drain(cons: &mut Consumer<f32>) {
    let n = cons.slots();
    if n > 0
        && let Ok(chunk) = cons.read_chunk(n)
    {
        chunk.commit_all();
    }
}

impl MusicCallback {
    fn render(&mut self, data: &mut [f32], playback_ns: u64) {
        let sh = &*self.shared;
        sh.stats.music_callbacks.fetch_add(1, Ordering::Relaxed);
        let g = sh.generation.load(Ordering::Acquire);
        if g != self.my_gen {
            drain(&mut self.cons);
            self.my_gen = g;
            self.frames = 0;
            self.fade = Fade::new(self.rate as f32, 0.025);
            data.fill(0.0);
            sh.clock.publish(sh.base_secs.get(), playback_ns, false);
            sh.music_silent.store(true, Ordering::Release);
            sh.music_ack.store(g, Ordering::Release);
            return;
        }
        let playing = sh.state() == PlayState::Playing;
        if playing {
            self.fade.fade_in();
        } else {
            self.fade.fade_out();
        }
        let consume = playing || !self.fade.is_silent();
        let start = self.frames;
        let vol = sh.volume.get();
        let eof = sh.eof.load(Ordering::Acquire);
        let mut underrun = false;
        let (mut pl, mut pr) = (0.0f32, 0.0f32);
        for frame in data.chunks_mut(self.channels) {
            frame.fill(0.0);
            if !consume {
                continue;
            }
            let (l, r) = if self.cons.slots() >= 2 {
                let l = self.cons.pop().unwrap_or(0.0);
                let r = self.cons.pop().unwrap_or(0.0);
                self.frames += 1;
                (l, r)
            } else {
                underrun |= playing && !eof;
                (0.0, 0.0)
            };
            let g = self.fade.tick() * vol;
            // Transparent below 0.89; decoded MP3 overs above 1.0 are
            // rounded off instead of hard-clipping in the DAC.
            let ol = soft_clip(l * g, 0.89, 1.0);
            let or = soft_clip(r * g, 0.89, 1.0);
            frame[0] = ol;
            if self.channels > 1 {
                frame[1] = or;
            }
            pl = pl.max(ol.abs());
            pr = pr.max(or.abs());
        }
        if underrun {
            sh.stats.music_underruns.fetch_add(1, Ordering::Relaxed);
        }
        let base = sh.base_secs.get();
        let running = self.frames > start;
        sh.clock
            .publish(base + start as f64 / self.rate, playback_ns, running);
        sh.meters.music_l.set(pl);
        sh.meters.music_r.set(pr);
        sh.music_silent
            .store(self.fade.is_silent(), Ordering::Release);
        if eof && self.cons.slots() == 0 && playing && self.frames > 0 {
            sh.ended.store(true, Ordering::Release);
        }
    }
}

/// Pick the music output: the system default, unless that is the
/// controller itself (then the first other output).
fn music_device(host: &cpal::Host) -> Option<cpal::Device> {
    let is_ctrl = |d: &cpal::Device| {
        d.description()
            .map(|x| is_controller_name(x.name()))
            .unwrap_or(false)
    };
    let def = host.default_output_device()?;
    if !is_ctrl(&def) {
        return Some(def);
    }
    host.output_devices().ok()?.find(|d| !is_ctrl(d))
}

pub fn is_controller_name(name: &str) -> bool {
    let n = name.to_lowercase();
    n.contains("dualsense") || n.contains("wireless controller")
}

pub struct MusicOutput {
    _stream: cpal::Stream,
    pub rate: u32,
    pub device_name: String,
}

fn start_music(shared: Arc<Shared>, cons: Consumer<f32>, rate: u32) -> anyhow::Result<MusicOutput> {
    let host = cpal::default_host();
    let dev = music_device(&host).ok_or_else(|| anyhow::anyhow!("no audio output device"))?;
    let device_name = dev
        .description()
        .map(|d| d.name().to_string())
        .unwrap_or_default();
    let cfg = cpal::StreamConfig {
        channels: 2,
        sample_rate: rate,
        buffer_size: cpal::BufferSize::Default,
    };
    let mut cb = MusicCallback {
        cons,
        shared,
        my_gen: u32::MAX,
        frames: 0,
        fade: Fade::new(rate as f32, 0.025),
        channels: 2,
        rate: rate as f64,
    };
    let stream = dev.build_output_stream::<f32, _, _>(
        cfg,
        move |data: &mut [f32], info: &cpal::OutputCallbackInfo| {
            cb.render(data, info.timestamp().playback.as_nanos() as u64);
        },
        |e| log::error!("music stream error: {e}"),
        None,
    )?;
    stream.play()?;
    Ok(MusicOutput {
        _stream: stream,
        rate,
        device_name,
    })
}

// --------------------------------------------------------------- haptic core

/// Consumes the haptic ring in step with the music clock and renders the
/// actuator signal. Lives behind a mutex shared by the controller callback
/// and the virtual sink; both only ever `try_lock` it.
pub struct HapticCore {
    cons: Consumer<f32>,
    shared: Arc<Shared>,
    my_gen: u32,
    fifo: Box<[[f32; 2]]>,
    fifo_head: usize,
    fifo_len: usize,
    /// Frame index (since base) of fifo[head].
    fifo_start: u64,
    /// Read head, frames since base.
    h_pos: f64,
    integ: f64,
    /// False until the read head has been snapped to the music clock.
    locked: bool,
    /// Ahead of the music by too much: silent until it has caught up.
    holding: bool,
    /// Levels that belong to a later moment, with that moment (host ns).
    /// Bluetooth is rendered about 0.1 s ahead.
    later: std::collections::VecDeque<(u64, FeelMeters)>,
    pub feel: FeelEngine,
    in_block: Box<[[f32; 2]]>,
    out_block: Box<[[f32; 2]]>,
    analysis_ptr: usize,
    fx: Consumer<Fx>,
}

impl HapticCore {
    fn new(cons: Consumer<f32>, shared: Arc<Shared>) -> HapticCore {
        let (fx_p, fx) = RingBuffer::<Fx>::new(64);
        *shared.fx.lock() = Some(fx_p);
        HapticCore {
            fx,
            cons,
            shared,
            my_gen: u32::MAX,
            fifo: vec![[0.0; 2]; FIFO_FRAMES].into_boxed_slice(),
            fifo_head: 0,
            fifo_len: 0,
            fifo_start: 0,
            h_pos: 0.0,
            integ: 0.0,
            locked: false,
            holding: false,
            later: std::collections::VecDeque::with_capacity(LATER),
            feel: FeelEngine::new(),
            in_block: vec![[0.0; 2]; BLOCK].into_boxed_slice(),
            out_block: vec![[0.0; 2]; BLOCK].into_boxed_slice(),
            analysis_ptr: 0,
        }
    }

    fn fifo_get(&self, i: usize) -> [f32; 2] {
        self.fifo[(self.fifo_head + i) % FIFO_FRAMES]
    }

    /// Make frames `idx` and `idx + 1` available in the FIFO if possible.
    fn ensure(&mut self, idx: u64) -> bool {
        // Drop frames before idx.
        while self.fifo_len > 0 && self.fifo_start < idx {
            self.fifo_head = (self.fifo_head + 1) % FIFO_FRAMES;
            self.fifo_len -= 1;
            self.fifo_start += 1;
        }
        if self.fifo_len == 0 && self.fifo_start < idx {
            // Skip ahead in the ring itself.
            let skip = (idx - self.fifo_start) as usize;
            let have = self.cons.slots() / 2;
            let n = skip.min(have);
            if n > 0
                && let Ok(c) = self.cons.read_chunk(n * 2)
            {
                c.commit_all();
            }
            self.fifo_start += n as u64;
            if self.fifo_start < idx {
                return false;
            }
        }
        let need = (idx + 2).saturating_sub(self.fifo_start) as usize;
        if self.fifo_len < need {
            let room = FIFO_FRAMES - self.fifo_len;
            let want = (room.min(1024)).min(self.cons.slots() / 2);
            if want > 0
                && let Ok(chunk) = self.cons.read_chunk(want * 2)
            {
                let (a, b) = chunk.as_slices();
                let mut it = a.iter().chain(b.iter());
                for _ in 0..want {
                    let l = *it.next().unwrap_or(&0.0);
                    let r = *it.next().unwrap_or(&0.0);
                    let at = (self.fifo_head + self.fifo_len) % FIFO_FRAMES;
                    self.fifo[at] = [l, r];
                    self.fifo_len += 1;
                }
                chunk.commit_all();
            }
        }
        self.fifo_len >= need
    }

    /// Render `frames` frames. `out` is interleaved with `channels` channels;
    /// haptics go to `ch_l`/`ch_r`, all other channels are zeroed.
    pub fn render(
        &mut self,
        out: &mut [f32],
        channels: usize,
        ch_l: usize,
        ch_r: usize,
        playback_ns: u64,
    ) {
        let sh = self.shared.clone();
        sh.stats.haptic_callbacks.fetch_add(1, Ordering::Relaxed);
        out.fill(0.0);
        let frames = out.len() / channels.max(1);
        let g = sh.generation.load(Ordering::Acquire);
        if g != self.my_gen {
            drain(&mut self.cons);
            self.my_gen = g;
            self.fifo_len = 0;
            self.fifo_head = 0;
            self.fifo_start = 0;
            self.h_pos = 0.0;
            self.integ = 0.0;
            self.locked = false;
            self.holding = false;
            self.later.clear();
            self.feel.reset();
            self.feel.fade = Fade::new(HAPTIC_RATE as f32, 0.025);
            sh.haptic_silent.store(true, Ordering::Release);
            sh.haptic_ack.store(g, Ordering::Release);
            return;
        }
        let analysis = sh.analysis.load();
        let ptr = analysis.as_ref().map_or(0, |a| Arc::as_ptr(a) as usize);
        if ptr != self.analysis_ptr {
            self.analysis_ptr = ptr;
            self.feel.set_analysis_gain(analysis.as_deref());
        }
        let params = sh.params.load();
        while let Ok(fx) = self.fx.pop() {
            self.feel.trigger_fx(fx.kind, fx.amp, fx.pan);
        }
        let ducked = playback_ns < sh.duck_until_ns.load(Ordering::Relaxed);
        self.feel
            .set_game_bed(if ducked { 0.06 } else { sh.game_bed.get() });
        let playing = sh.state() == PlayState::Playing;
        if playing {
            self.feel.fade.fade_in();
        } else {
            self.feel.fade.fade_out();
        }
        if !playing && self.feel.fade.is_silent() {
            sh.haptic_silent.store(true, Ordering::Release);
            self.locked = false;
            self.holding = false;
            self.decay_meters();
            return;
        }
        let base = sh.base_secs.get();
        let offset = sh.offset_ms.get() as f64 / 1000.0;
        let rate = HAPTIC_RATE as f64;
        let mut ratio = 1.0;
        if let Some(t) = sh.clock.time_at(playback_ns) {
            let desired = (t - base - offset) * rate;
            // Not before the music runs: starting early would take seconds to
            // work off at the small corrections below.
            let running = sh.clock.read().is_some_and(|(_, _, r)| r);
            if playing && !self.locked && (!running || desired < 0.0) {
                self.decay_meters();
                return;
            }
            let err = desired - self.h_pos;
            sh.stats.sync_error_ms.set((err / rate * 1000.0) as f32);
            if !self.locked || self.holding || err.abs() > 0.08 * rate {
                if self.locked && !self.holding {
                    sh.stats.resyncs.fetch_add(1, Ordering::Relaxed);
                }
                self.integ = 0.0;
                if err >= 0.0 || desired < 0.0 || !self.locked {
                    self.h_pos = desired.max(0.0);
                    self.locked = true;
                    self.holding = false;
                } else {
                    // Haptics ahead of the music: hold until it catches up.
                    self.holding = true;
                    self.decay_meters();
                    return;
                }
            } else {
                // PI loop: ~0.5 s time constant, integral absorbs the
                // steady clock drift between the two devices.
                self.integ = (self.integ + err * 4e-8).clamp(-0.003, 0.003);
                ratio = 1.0 + (err / (0.5 * rate) + self.integ).clamp(-0.005, 0.005);
            }
            sh.stats.drift_ppm.set(((ratio - 1.0) * 1e6) as f32);
        }
        let eof = sh.eof.load(Ordering::Acquire);
        let a = analysis.as_deref();
        let song = sh.song.load();
        let song = song.as_deref();
        let mut done = 0;
        let mut underrun = false;
        while done < frames {
            let n = (frames - done).min(BLOCK);
            let t0 = base + self.h_pos / rate;
            for k in 0..n {
                let pos = self.h_pos;
                let i = pos.floor() as u64;
                let frac = (pos - i as f64) as f32;
                self.in_block[k] = if self.ensure(i) {
                    let off = (i - self.fifo_start) as usize;
                    let x0 = self.fifo_get(off);
                    let x1 = self.fifo_get(off + 1);
                    [
                        x0[0] + (x1[0] - x0[0]) * frac,
                        x0[1] + (x1[1] - x0[1]) * frac,
                    ]
                } else {
                    underrun |= playing && !eof;
                    [0.0, 0.0]
                };
                self.h_pos += ratio;
            }
            self.feel.process(
                &self.in_block[..n],
                &mut self.out_block[..n],
                t0,
                &params,
                a,
                song,
            );
            if sh.haptic_mute.load(Ordering::Relaxed) {
                self.out_block[..n].fill([0.0, 0.0]);
            }
            for k in 0..n {
                let f = (done + k) * channels;
                if ch_l < channels {
                    out[f + ch_l] = self.out_block[k][0];
                }
                if ch_r < channels {
                    out[f + ch_r] = self.out_block[k][1];
                }
            }
            done += n;
        }
        if underrun {
            sh.stats.haptic_underruns.fetch_add(1, Ordering::Relaxed);
        }
        self.show_meters(self.feel.meters(), playback_ns, now_ns());
        sh.haptic_silent
            .store(self.feel.fade.is_silent(), Ordering::Release);
    }

    /// Publish the levels when they're felt, not when they're rendered.
    fn show_meters(&mut self, m: FeelMeters, at_ns: u64, now: u64) {
        let mut m = Some(m);
        if at_ns > now + METERS_AHEAD_NS {
            if self.later.len() == LATER {
                self.later.pop_front();
            }
            self.later.extend(m.take().map(|m| (at_ns, m)));
            while self.later.front().is_some_and(|(at, _)| *at <= now) {
                m = self.later.pop_front().map(|(_, m)| m);
            }
        } else {
            self.later.clear();
        }
        let Some(m) = m else { return };
        let mt = &self.shared.meters;
        mt.out_l.set(m.out_l);
        mt.out_r.set(m.out_r);
        mt.sub.set(m.sub);
        mt.bass.set(m.bass);
        mt.kick.set(m.kick);
        mt.voice.set(m.voice);
        mt.instrument.set(m.instrument);
        mt.drums.set(m.drums);
        mt.limiter_db.set(m.limiter_db);
        mt.auto_gain_db.set(m.auto_gain_db);
    }

    fn decay_meters(&mut self) {
        self.later.clear();
        let m = &self.shared.meters;
        for a in [&m.out_l, &m.out_r, &m.sub, &m.bass, &m.kick, &m.voice, &m.instrument, &m.drums] {
            a.set(a.get() * 0.85);
        }
    }
}

pub type HapticCoreHandle = Arc<parking_lot::Mutex<HapticCore>>;

/// Runs the haptic core in real time when no controller stream is active,
/// so meters, the visualiser and the HID rumble fallback keep working.
fn virtual_sink(core: HapticCoreHandle, shared: Arc<Shared>, stop: Arc<AtomicBool>) {
    let mut buf = vec![0.0f32; 4096 * 2];
    let mut last = Instant::now();
    let mut carry = 0.0f64;
    while !stop.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(5));
        let now = Instant::now();
        let dt = now.duration_since(last).as_secs_f64();
        last = now;
        if shared.controller_active.load(Ordering::Acquire) {
            continue;
        }
        carry += dt * HAPTIC_RATE as f64;
        let frames = (carry as usize).min(4096);
        carry -= frames as f64;
        if frames == 0 {
            continue;
        }
        if let Some(mut c) = core.try_lock() {
            c.render(&mut buf[..frames * 2], 2, 0, 1, now_ns() + 5_000_000);
        }
    }
}

// ------------------------------------------------------------------- feeder

enum FeederCmd {
    Load {
        source: Box<dyn AudioSource>,
        start: f64,
        play: bool,
    },
    Seek(f64),
    Play,
    Pause,
    Stop,
}

struct Feeder {
    shared: Arc<Shared>,
    music: Producer<f32>,
    haptic: Producer<f32>,
    music_rate: u32,
    source: Option<Box<dyn AudioSource>>,
    rs_music: Option<StreamResampler>,
    rs_haptic: Option<StreamResampler>,
    pend_music: Vec<f32>,
    pend_haptic: Vec<f32>,
    pm_off: usize,
    ph_off: usize,
    src_music: Vec<f32>,
    src_haptic: Vec<f32>,
}

impl Feeder {
    fn wait(&self, what: impl Fn(&Shared) -> bool, timeout_ms: u64) -> bool {
        let t0 = Instant::now();
        while !what(&self.shared) {
            if t0.elapsed() > Duration::from_millis(timeout_ms) {
                return false;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        true
    }

    /// Fade out, empty both rings, and start over at `start` of `source`.
    fn restart(&mut self, start: f64, play: bool) {
        let sh = self.shared.clone();
        if sh.state() == PlayState::Playing {
            sh.set_state(PlayState::Paused);
            let ok = self.wait(
                |s| {
                    s.music_silent.load(Ordering::Acquire)
                        && s.haptic_silent.load(Ordering::Acquire)
                },
                120,
            );
            if !ok {
                log::debug!("fade-out wait timed out");
            }
        }
        let mut actual = start;
        if let Some(src) = self.source.as_mut() {
            match src.seek(start) {
                Ok(t) => actual = t,
                Err(e) => log::warn!("seek failed: {e}"),
            }
            let info = src.info();
            self.rs_music = Some(StreamResampler::new(info.sample_rate, self.music_rate, 2));
            self.rs_haptic = Some(StreamResampler::new(info.sample_rate, HAPTIC_RATE, 2));
            sh.duration.set(info.duration.unwrap_or(0.0));
        }
        self.pend_music.clear();
        self.pend_haptic.clear();
        self.pm_off = 0;
        self.ph_off = 0;
        sh.base_secs.set(actual);
        sh.eof.store(false, Ordering::Release);
        sh.ended.store(false, Ordering::Release);
        let g = sh.generation.fetch_add(1, Ordering::AcqRel) + 1;
        let acked = self.wait(
            |s| {
                s.music_ack.load(Ordering::Acquire) == g
                    && s.haptic_ack.load(Ordering::Acquire) == g
            },
            400,
        );
        if !acked {
            log::warn!("output callbacks did not acknowledge the flush");
        }
        // Pre-fill ~150 ms so playback starts without an underrun.
        let t0 = Instant::now();
        while self.music.slots() > self.music.buffer().capacity() * 7 / 10
            && t0.elapsed() < Duration::from_millis(200)
        {
            if !self.fill_once() {
                break;
            }
        }
        if self.source.is_some() {
            sh.set_state(if play {
                PlayState::Playing
            } else {
                PlayState::Paused
            });
        }
    }

    /// Push pending data; read one more source block if all was pushed.
    /// Returns false when there is nothing more to do right now.
    fn fill_once(&mut self) -> bool {
        // Flush what is pending first.
        if self.pm_off < self.pend_music.len() || self.ph_off < self.pend_haptic.len() {
            let mut progressed = false;
            if self.pm_off < self.pend_music.len() {
                let (done, _) = self
                    .music
                    .push_partial_slice(&self.pend_music[self.pm_off..]);
                self.pm_off += done.len();
                progressed |= !done.is_empty();
            }
            if self.ph_off < self.pend_haptic.len() {
                let (done, _) = self
                    .haptic
                    .push_partial_slice(&self.pend_haptic[self.ph_off..]);
                self.ph_off += done.len();
                progressed |= !done.is_empty();
            }
            return progressed;
        }
        let sh = self.shared.clone();
        if sh.eof.load(Ordering::Acquire) {
            return false;
        }
        let Some(src) = self.source.as_mut() else {
            return false;
        };
        self.pend_music.clear();
        self.pend_haptic.clear();
        self.pm_off = 0;
        self.ph_off = 0;
        let (rm, rh) = match (self.rs_music.as_mut(), self.rs_haptic.as_mut()) {
            (Some(a), Some(b)) => (a, b),
            _ => return false,
        };
        match src.read(&mut self.src_music, &mut self.src_haptic) {
            Ok(Some(_)) => {
                rm.process(&self.src_music, &mut self.pend_music);
                rh.process(&self.src_haptic, &mut self.pend_haptic);
                true
            }
            Ok(None) | Err(_) => {
                rm.finish(&mut self.pend_music);
                rh.finish(&mut self.pend_haptic);
                sh.eof.store(true, Ordering::Release);
                true
            }
        }
    }

    fn run(mut self, rx: Receiver<FeederCmd>) {
        loop {
            let busy = self.source.is_some()
                && (self.pm_off < self.pend_music.len()
                    || self.ph_off < self.pend_haptic.len()
                    || !self.shared.eof.load(Ordering::Acquire));
            let cmd = if busy {
                match rx.try_recv() {
                    Ok(c) => Some(c),
                    Err(crossbeam_channel::TryRecvError::Empty) => None,
                    Err(_) => return,
                }
            } else {
                select! {
                    recv(rx) -> m => match m { Ok(c) => Some(c), Err(_) => return },
                    default(Duration::from_millis(20)) => None,
                }
            };
            if let Some(cmd) = cmd {
                match cmd {
                    FeederCmd::Load {
                        source,
                        start,
                        play,
                    } => {
                        self.source = Some(source);
                        self.restart(start, play);
                    }
                    FeederCmd::Seek(t) => {
                        let play = self.shared.state() == PlayState::Playing;
                        self.restart(t, play);
                    }
                    FeederCmd::Play => {
                        if self.source.is_some() {
                            if self.shared.ended() {
                                self.restart(0.0, true);
                            } else {
                                self.shared.set_state(PlayState::Playing);
                            }
                        }
                    }
                    FeederCmd::Pause => {
                        if self.shared.state() == PlayState::Playing {
                            self.shared.set_state(PlayState::Paused);
                        }
                    }
                    FeederCmd::Stop => {
                        self.restart(0.0, false);
                        self.source = None;
                        self.shared.set_state(PlayState::Stopped);
                    }
                }
                continue;
            }
            if busy && !self.fill_once() {
                std::thread::sleep(Duration::from_millis(3));
            }
        }
    }
}

// ------------------------------------------------------------------ player

pub struct Player {
    pub shared: Arc<Shared>,
    pub haptic: HapticCoreHandle,
    tx: Sender<FeederCmd>,
    music: Option<MusicOutput>,
    stop_virtual: Arc<AtomicBool>,
}

impl Player {
    /// Start the feeder, the music output and the virtual haptic sink.
    pub fn new() -> anyhow::Result<Player> {
        let shared = Arc::new(Shared::new());
        let host = cpal::default_host();
        let rate = music_device(&host)
            .and_then(|d| d.default_output_config().ok())
            .map(|c| c.sample_rate())
            .unwrap_or(48_000);
        shared.music_rate.store(rate, Ordering::Relaxed);
        let (mp, mc) = RingBuffer::<f32>::new((rate as f32 * MUSIC_RING_SECS) as usize * 2);
        let (hp, hc) = RingBuffer::<f32>::new((HAPTIC_RATE as f32 * HAPTIC_RING_SECS) as usize * 2);
        let music = match start_music(shared.clone(), mc, rate) {
            Ok(m) => Some(m),
            Err(e) => {
                log::error!("music output failed: {e}");
                None
            }
        };
        let haptic = Arc::new(parking_lot::Mutex::new(HapticCore::new(hc, shared.clone())));
        let stop_virtual = Arc::new(AtomicBool::new(false));
        {
            let (c, s, st) = (haptic.clone(), shared.clone(), stop_virtual.clone());
            std::thread::Builder::new()
                .name("haptic-virtual".into())
                .spawn(move || virtual_sink(c, s, st))?;
        }
        let (tx, rx) = crossbeam_channel::unbounded();
        let feeder = Feeder {
            shared: shared.clone(),
            music: mp,
            haptic: hp,
            music_rate: rate,
            source: None,
            rs_music: None,
            rs_haptic: None,
            pend_music: Vec::with_capacity(32_768),
            pend_haptic: Vec::with_capacity(32_768),
            pm_off: 0,
            ph_off: 0,
            src_music: Vec::with_capacity(32_768),
            src_haptic: Vec::with_capacity(32_768),
        };
        std::thread::Builder::new()
            .name("feeder".into())
            .spawn(move || feeder.run(rx))?;
        Ok(Player {
            shared,
            haptic,
            tx,
            music,
            stop_virtual,
        })
    }

    pub fn music_device_name(&self) -> Option<&str> {
        self.music.as_ref().map(|m| m.device_name.as_str())
    }

    pub fn load(&self, source: Box<dyn AudioSource>, start: f64, play: bool) {
        self.shared.analysis.store(None);
        self.shared.song.store(None);
        let _ = self.tx.send(FeederCmd::Load {
            source,
            start,
            play,
        });
    }

    pub fn set_analysis(&self, a: Option<Arc<Analysis>>) {
        self.shared.analysis.store(a);
    }

    pub fn set_song(&self, s: Option<Arc<SongMap>>) {
        self.shared.song.store(s);
    }

    pub fn play(&self) {
        let _ = self.tx.send(FeederCmd::Play);
    }

    pub fn pause(&self) {
        let _ = self.tx.send(FeederCmd::Pause);
    }

    pub fn seek(&self, secs: f64) {
        let _ = self.tx.send(FeederCmd::Seek(secs));
    }

    pub fn stop(&self) {
        let _ = self.tx.send(FeederCmd::Stop);
    }

    pub fn set_params(&self, p: FeelParams) {
        self.shared.params.store(Arc::new(p));
    }

    pub fn params(&self) -> FeelParams {
        **self.shared.params.load()
    }

    pub fn state(&self) -> PlayState {
        self.shared.state()
    }

    pub fn position(&self) -> f64 {
        self.shared.position()
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.stop_virtual.store(true, Ordering::Relaxed);
    }
}

/// A haptic core without any devices or song.
#[cfg(test)]
pub(crate) fn test_core() -> (Arc<Shared>, HapticCoreHandle) {
    let shared = Arc::new(Shared::new());
    let (_, hc) = RingBuffer::<f32>::new(1024);
    let core = HapticCore::new(hc, shared.clone());
    (shared, Arc::new(parking_lot::Mutex::new(core)))
}

/// A song as if it had started to play at host time `start_ns`.
#[cfg(test)]
pub(crate) fn test_playing(song: &[f32], start_ns: u64) -> (Arc<Shared>, HapticCoreHandle) {
    let shared = Arc::new(Shared::new());
    let (mut hp, hc) = RingBuffer::<f32>::new(song.len() * 2);
    song.iter().flat_map(|s| [*s, *s]).for_each(|s| hp.push(s).unwrap());
    let mut core = HapticCore::new(hc, shared.clone());
    core.my_gen = shared.generation.load(Ordering::Relaxed);
    shared.eof.store(true, Ordering::Relaxed);
    shared.clock.publish(0.0, start_ns, true);
    shared.set_state(PlayState::Playing);
    (shared, Arc::new(parking_lot::Mutex::new(core)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_wait_until_they_are_felt() {
        let (shared, core) = test_core();
        let mut c = core.lock();
        let m = |v| FeelMeters { out_l: v, ..Default::default() };
        let ms = |t: u64| t * 1_000_000;
        // Bluetooth: rendered 100 ms ahead, every 21 ms.
        for i in 1..=4 {
            c.show_meters(m(i as f32), ms(100 + 21 * i), ms(21 * i));
        }
        assert_eq!(shared.meters.out_l.get(), 0.0);
        c.show_meters(m(5.0), ms(205), ms(125));
        assert_eq!(shared.meters.out_l.get(), 1.0);
        c.show_meters(m(6.0), ms(226), ms(170));
        assert_eq!(shared.meters.out_l.get(), 3.0);
        // The cable: at once, and nothing old comes back.
        c.show_meters(m(9.0), ms(190), ms(180));
        assert_eq!(shared.meters.out_l.get(), 9.0);
        assert!(c.later.is_empty());
    }

    /// A synthetic source: one pulse per second at 44.1 kHz.
    struct Pulses {
        pos: u64,
        len: u64,
    }

    impl AudioSource for Pulses {
        fn info(&self) -> crate::source::SourceInfo {
            crate::source::SourceInfo {
                sample_rate: 44_100,
                duration: Some(self.len as f64 / 44_100.0),
                seekable: true,
                known_in_advance: true,
            }
        }
        fn read(
            &mut self,
            music: &mut Vec<f32>,
            haptic: &mut Vec<f32>,
        ) -> Result<Option<usize>, crate::decode::DecodeError> {
            if self.pos >= self.len {
                return Ok(None);
            }
            let n = 1024.min(self.len - self.pos) as usize;
            music.clear();
            for i in 0..n {
                let t = self.pos + i as u64;
                let s = if t % 44_100 < 2205 {
                    (std::f32::consts::TAU * 60.0 * t as f32 / 44_100.0).sin() * 0.8
                } else {
                    0.0
                };
                music.extend_from_slice(&[s, s]);
            }
            haptic.clone_from(music);
            self.pos += n as u64;
            Ok(Some(n))
        }
        fn seek(&mut self, secs: f64) -> Result<f64, crate::decode::DecodeError> {
            self.pos = (secs * 44_100.0) as u64;
            Ok(self.pos as f64 / 44_100.0)
        }
    }

    /// Drives a music callback and the haptic core by hand (no devices):
    /// the haptic read head must lock onto the music clock even though the
    /// "controller" runs 300 ppm fast.
    #[test]
    fn haptics_follow_the_music_clock() {
        let shared = Arc::new(Shared::new());
        let rate = 48_000u32;
        shared.music_rate.store(rate, Ordering::Relaxed);
        let (mp, mc) = RingBuffer::<f32>::new(48_000);
        let (hp, hc) = RingBuffer::<f32>::new(48_000 * 6);
        let mut music_cb = MusicCallback {
            cons: mc,
            shared: shared.clone(),
            my_gen: u32::MAX,
            frames: 0,
            fade: Fade::new(rate as f32, 0.025),
            channels: 2,
            rate: rate as f64,
        };
        let mut core = HapticCore::new(hc, shared.clone());
        let (tx, rx) = crossbeam_channel::unbounded();
        let feeder = Feeder {
            shared: shared.clone(),
            music: mp,
            haptic: hp,
            music_rate: rate,
            source: None,
            rs_music: None,
            rs_haptic: None,
            pend_music: Vec::new(),
            pend_haptic: Vec::new(),
            pm_off: 0,
            ph_off: 0,
            src_music: Vec::new(),
            src_haptic: Vec::new(),
        };
        let handle = std::thread::spawn(move || feeder.run(rx));
        tx.send(FeederCmd::Load {
            source: Box::new(Pulses {
                pos: 0,
                len: 44_100 * 6,
            }),
            start: 0.0,
            play: true,
        })
        .unwrap();
        // Simulate both devices: music at exactly 48 kHz, controller 300 ppm
        // fast, 10 ms callbacks, timestamps on a shared fake host clock.
        let mut music_buf = vec![0.0f32; 480 * 2];
        let mut hap_buf = vec![0.0f32; 480 * 4];
        let mut t_ns = 1_000_000_000u64;
        let mut hap_t = t_ns as f64;
        let mut errors = Vec::new();
        for step in 0..400 {
            music_cb.render(&mut music_buf, t_ns + 10_000_000);
            while hap_t < (t_ns + 10_000_000) as f64 {
                core.render(&mut hap_buf, 4, 2, 3, hap_t as u64 + 8_000_000);
                hap_t += 10_000_000.0 / 1.0003;
            }
            if step > 150 && shared.state() == PlayState::Playing {
                errors.push(shared.stats.sync_error_ms.get().abs());
            }
            t_ns += 10_000_000;
            std::thread::sleep(Duration::from_micros(300));
        }
        drop(tx);
        handle.join().unwrap();
        assert!(!errors.is_empty());
        let worst = errors.iter().cloned().fold(0.0f32, f32::max);
        assert!(worst < 1.0, "sync error up to {worst} ms");
        assert_eq!(shared.stats.music_underruns.load(Ordering::Relaxed), 0);
    }
}
