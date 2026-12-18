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
//!
//! Sound from other apps (see `listen`) takes one of two ways:
//!
//! - **Direct:** the apps stay audible as they are. The capture publishes the
//!   clock, the music output is silent, and the haptic core follows as closely
//!   behind as the data allows.
//! - **Held:** the apps are muted and [`HeldSource`] plays their sound again a
//!   moment later, like a file. That leaves time for the Bluetooth delay.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use arc_swap::{ArcSwap, ArcSwapOption};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use crossbeam_channel::{Receiver, Sender, select};
use rtrb::{Consumer, Producer, RingBuffer};

use crate::analysis::{Analysis, Onset};
use crate::song::SongMap;
use crate::clock::{AtomicF32, AtomicF64, MusicClock, now_ns};
use crate::dsp::{Fade, soft_clip};
use crate::feel::{FeelEngine, FeelMeters, FeelParams, FxKind};
use crate::listen::{Feed, HeldSource};
use crate::live::Ear;
use crate::resample::StreamResampler;
use crate::source::AudioSource;
use crate::stretch::Stretch;

pub const HAPTIC_RATE: u32 = 48_000;
const MUSIC_RING_SECS: f32 = 0.5;
const HAPTIC_RING_SECS: f32 = 3.0;
const FIFO_FRAMES: usize = 8192;
/// Frames kept behind the read head (20 ms), so that it can step back a little.
const KEEP: u64 = 960;
const BLOCK: usize = 512;
/// Meters of a signal rendered further ahead than this wait until it's felt.
const METERS_AHEAD_NS: u64 = 50_000_000;
const LATER: usize = 32;
/// Live: this long without new sound means that nothing is playing.
const LIVE_IDLE_NS: u64 = 60_000_000;
/// Live: buffers come every 2.7 ms. Later than this, the sound has stopped,
/// and it's no sign that this output needs the data earlier.
const LIVE_LATE_NS: u64 = 9_000_000;
/// Live: spare data to keep at the read head, how much more than that is worth
/// catching up on, and how long to watch before doing so (frames).
const LIVE_SPARE: f64 = 48.0;
const LIVE_TOO_MUCH: f64 = 288.0;
const LIVE_WATCH: u64 = HAPTIC_RATE as u64 * 4;
/// Live: hits kept for the feel engine.
const LIVE_HITS: usize = 192;

/// Where the sound comes from.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Live {
    /// The player's own songs.
    No = 0,
    /// Other apps, which are heard directly.
    Direct = 1,
    /// Other apps, muted and played again by the player.
    Held = 2,
}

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

/// No button, and the D-pad in its middle (see `Meters::buttons`).
pub const NONE_HELD: u32 = 8 << 16;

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
    /// Loudness levelling: on, and the gain for the song playing.
    pub level_on: AtomicBool,
    pub level: AtomicF32,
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
    live: AtomicU8,
    /// Host time when captured sound last arrived.
    pub(crate) captured_ns: AtomicU64,
    /// Bass loudness of the live sound, for the auto-gain.
    live_bass: AtomicF32,
    /// Live and direct: how much later than it's heard the sound is felt.
    pub live_late_ms: AtomicF32,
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
            level_on: AtomicBool::new(false),
            level: AtomicF32::new(1.0),
            offset_ms: AtomicF32::new(0.0),
            params: ArcSwap::from_pointee(FeelParams::default()),
            analysis: ArcSwapOption::empty(),
            song: ArcSwapOption::empty(),
            meters: Meters {
                buttons: AtomicU32::new(NONE_HELD),
                ..Default::default()
            },
            stats: Stats::default(),
            music_rate: AtomicU32::new(48_000),
            controller_active: AtomicBool::new(false),
            duration: AtomicF64::new(0.0),
            fx: parking_lot::Mutex::new(None),
            game_bed: AtomicF32::new(1.0),
            live: AtomicU8::new(Live::No as u8),
            captured_ns: AtomicU64::new(0),
            live_bass: AtomicF32::new(0.0),
            live_late_ms: AtomicF32::new(0.0),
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

    pub fn live(&self) -> Live {
        match self.live.load(Ordering::Acquire) {
            1 => Live::Direct,
            2 => Live::Held,
            _ => Live::No,
        }
    }

    fn set_live(&self, l: Live) {
        self.live.store(l as u8, Ordering::Release);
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
            // Live, the capture publishes the clock.
            if sh.live() != Live::Direct {
                sh.clock.publish(sh.base_secs.get(), playback_ns, false);
            }
            sh.music_silent.store(true, Ordering::Release);
            sh.music_ack.store(g, Ordering::Release);
            return;
        }
        if sh.live() == Live::Direct {
            data.fill(0.0);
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
        let vol = sh.volume.get() * if sh.level_on.load(Ordering::Relaxed) { sh.level.get() } else { 1.0 };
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
                // Held sound has pauses.
                underrun |= playing && !eof && sh.live() == Live::No;
                (0.0, 0.0)
            };
            let g = self.fade.tick() * vol;
            // Transparent below 0.89; decoded MP3 overs above 1.0 are
            // rounded off instead of hard-clipping in the DAC.
            let ol = soft_clip(l * g, 0.89, 1.0);
            let or = soft_clip(r * g, 0.89, 1.0);
            pl = pl.max(ol.abs());
            pr = pr.max(or.abs());
            if film_silent() {
                continue;
            }
            frame[0] = ol;
            if self.channels > 1 {
                frame[1] = or;
            }
        }
        if underrun {
            sh.stats.music_underruns.fetch_add(1, Ordering::Relaxed);
        }
        let base = sh.base_secs.get();
        let running = self.frames > start;
        sh.clock
            .publish(base + start as f64 / self.rate * sh.clock.speed.get(), playback_ns, running);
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
            cb.render(data, crate::clock::heard_at_ns(info));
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
    /// Live: the hits found lately, in the form of a song's analysis.
    hits: Consumer<Onset>,
    heard: Analysis,
    /// Live and direct: how far behind the sound the read head stays
    /// (frames), and the least spare data since the last look.
    behind: f64,
    least_spare: f64,
    watched: u64,
}

impl HapticCore {
    fn new(cons: Consumer<f32>, hits: Consumer<Onset>, shared: Arc<Shared>) -> HapticCore {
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
            hits,
            heard: Analysis::empty(LIVE_HITS),
            behind: 0.0,
            least_spare: f64::MAX,
            watched: 0,
        }
    }

    /// Take in the hits found in live sound.
    fn hear_hits(&mut self) {
        while let Ok(o) = self.hits.pop() {
            if self.heard.onsets.len() == LIVE_HITS {
                let old = LIVE_HITS * 2 / 3;
                self.heard.onsets.drain(..old);
                self.feel.forget_onsets(old);
            }
            self.heard.onsets.push(o);
        }
    }

    /// Live and direct: where the read head should be, given where the sound
    /// heard at this buffer's time is. It can't be past the data, so it stays
    /// as far behind as this output turned out to need, and no further.
    /// Returns true if that changed.
    fn stay_behind(&mut self, desired: &mut f64, frames: usize, arriving: bool) -> bool {
        let have = (self.fifo_start + self.fifo_len as u64) as f64 + (self.cons.slots() / 2) as f64;
        let spare = have - (*desired - self.behind + frames as f64 + 2.0);
        let mut moved = false;
        if spare < 0.0 {
            if arriving {
                self.behind += LIVE_SPARE - spare;
                (self.least_spare, self.watched, moved) = (f64::MAX, 0, true);
            }
        } else {
            self.least_spare = self.least_spare.min(spare);
            self.watched += frames as u64;
            if self.watched >= LIVE_WATCH {
                if self.least_spare > LIVE_TOO_MUCH {
                    self.behind = (self.behind - self.least_spare + LIVE_SPARE).max(0.0);
                    moved = true;
                }
                (self.least_spare, self.watched) = (f64::MAX, 0);
            }
        }
        *desired -= self.behind;
        self.shared
            .live_late_ms
            .set((self.behind / HAPTIC_RATE as f64 * 1000.0) as f32);
        moved
    }

    fn fifo_get(&self, i: usize) -> [f32; 2] {
        self.fifo[(self.fifo_head + i) % FIFO_FRAMES]
    }

    /// Make frames `idx` and `idx + 1` available in the FIFO if possible.
    fn ensure(&mut self, idx: u64) -> bool {
        while self.fifo_len > 0 && self.fifo_start + KEEP < idx {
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
            while self.hits.pop().is_ok() {}
            self.heard.onsets.clear();
            (self.behind, self.least_spare, self.watched) = (0.0, f64::MAX, 0);
            self.feel.reset();
            self.feel.fade = Fade::new(HAPTIC_RATE as f32, 0.025);
            sh.haptic_silent.store(true, Ordering::Release);
            sh.haptic_ack.store(g, Ordering::Release);
            return;
        }
        let live = sh.live();
        let analysis = sh.analysis.load();
        if live != Live::No {
            self.analysis_ptr = usize::MAX;
            self.hear_hits();
            self.feel.set_loudness(sh.live_bass.get());
        } else {
            let ptr = analysis.as_ref().map_or(0, |a| Arc::as_ptr(a) as usize);
            if ptr != self.analysis_ptr {
                self.analysis_ptr = ptr;
                self.feel.set_analysis_gain(analysis.as_deref());
            }
        }
        let params = sh.params.load();
        while let Ok(fx) = self.fx.pop() {
            self.feel.trigger_fx(fx.kind, fx.amp, fx.pan);
        }
        self.feel
            .set_game_bed(sh.game_bed.get());
        // Core Audio sends nothing while no app plays.
        let since = now_ns().saturating_sub(sh.captured_ns.load(Ordering::Acquire));
        let quiet = live == Live::Direct && since > LIVE_IDLE_NS;
        let playing = sh.state() == PlayState::Playing && !quiet;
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
        // Frames for a second of the song (more when it plays slower).
        let rate = HAPTIC_RATE as f64 / sh.clock.speed.get();
        let mut ratio = 1.0;
        if let Some(t) = sh.clock.time_at(playback_ns) {
            let mut desired = (t - base - offset) * rate;
            if live == Live::Direct
                && playing
                && self.stay_behind(&mut desired, frames, since < LIVE_LATE_NS)
            {
                self.locked = false;
            }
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
                    self.h_pos = desired.max(self.fifo_start as f64);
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
        let song = sh.song.load();
        let song = song.as_deref().filter(|_| live == Live::No);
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
                match live {
                    Live::No => analysis.as_deref(),
                    _ => Some(&self.heard),
                },
                song,
            );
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
    Speed(f64),
    Play,
    Pause,
    Stop,
    Listen {
        feed: Feed,
        held: bool,
    },
    StopListening,
}

struct Feeder {
    shared: Arc<Shared>,
    music: Producer<f32>,
    haptic: Producer<f32>,
    music_rate: u32,
    source: Option<Box<dyn AudioSource>>,
    /// Live: the captured sound (when it's direct), the hit finder, and the
    /// song that was on before with its position.
    feed: Option<Feed>,
    ear: Option<Box<Ear>>,
    hits: Producer<Onset>,
    parked: Option<(Option<Box<dyn AudioSource>>, f64)>,
    /// How fast the song plays (1 = as it is); the next song starts at 1.
    speed: f64,
    stretch: Option<Stretch>,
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
    fn new(
        shared: Arc<Shared>,
        music: Producer<f32>,
        haptic: Producer<f32>,
        hits: Producer<Onset>,
        music_rate: u32,
    ) -> Feeder {
        Feeder {
            shared,
            music,
            haptic,
            music_rate,
            source: None,
            feed: None,
            ear: None,
            hits,
            parked: None,
            speed: 1.0,
            stretch: None,
            rs_music: None,
            rs_haptic: None,
            pend_music: Vec::with_capacity(32_768),
            pend_haptic: Vec::with_capacity(32_768),
            pm_off: 0,
            ph_off: 0,
            src_music: Vec::with_capacity(32_768),
            src_haptic: Vec::with_capacity(32_768),
        }
    }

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
        sh.clock.speed.set(self.speed);
        let mut actual = start;
        if let Some(src) = self.source.as_mut() {
            match src.seek(start) {
                Ok(t) => actual = t,
                Err(e) => log::warn!("seek failed: {e}"),
            }
            let info = src.info();
            self.stretch = (self.speed < 1.0).then(|| Stretch::new(info.sample_rate, self.speed));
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
                if let Some(s) = &mut self.stretch {
                    s.process(&mut self.src_music, &mut self.src_haptic);
                }
                rm.process(&self.src_music, &mut self.pend_music);
                rh.process(&self.src_haptic, &mut self.pend_haptic);
                if let Some(ear) = &mut self.ear {
                    ear.push(&self.pend_haptic, |o| {
                        let _ = self.hits.push(o);
                    });
                    sh.live_bass.set(ear.bass_loudness());
                }
                true
            }
            Ok(None) | Err(_) => {
                if let Some(s) = &mut self.stretch {
                    self.src_music.clear();
                    self.src_haptic.clear();
                    s.finish(&mut self.src_music, &mut self.src_haptic);
                    rm.process(&self.src_music, &mut self.pend_music);
                    rh.process(&self.src_haptic, &mut self.pend_haptic);
                }
                rm.finish(&mut self.pend_music);
                rh.finish(&mut self.pend_haptic);
                sh.eof.store(true, Ordering::Release);
                true
            }
        }
    }

    /// Switch to the sound of other apps. The song that was on waits.
    fn listen(&mut self, feed: Feed, held: bool) {
        let sh = self.shared.clone();
        if self.parked.is_none() {
            self.parked = Some((self.source.take(), sh.position()));
        }
        self.feed = None;
        self.source = None;
        self.ear = Some(Box::new(Ear::new()));
        self.speed = 1.0;
        // Fade out what was on.
        self.restart(0.0, false);
        sh.live_bass.set(0.0);
        sh.live_late_ms.set(0.0);
        sh.captured_ns.store(0, Ordering::Release);
        if held {
            sh.set_live(Live::Held);
            feed.open();
            self.source = Some(Box::new(HeldSource::new(feed)));
            self.restart(0.0, true);
            return;
        }
        crate::clock::make_thread_realtime(3_000_000);
        sh.set_live(Live::Direct);
        self.rs_haptic = Some(StreamResampler::new(feed.rate, HAPTIC_RATE, 2));
        // Once more, so that the music output has seen that the clock isn't
        // its own any more.
        self.restart(0.0, false);
        sh.clock.reset();
        feed.open();
        self.feed = Some(feed);
        sh.set_state(PlayState::Playing);
    }

    /// Back to the song from before, paused where it was.
    fn stop_listening(&mut self) {
        let Some((source, at)) = self.parked.take() else {
            return;
        };
        let sh = self.shared.clone();
        if sh.live() == Live::Direct {
            sh.set_state(PlayState::Paused);
            self.wait(|s| s.haptic_silent.load(Ordering::Acquire), 120);
            crate::clock::make_thread_normal();
        }
        self.feed = None;
        self.ear = None;
        self.source = source;
        sh.set_live(Live::No);
        self.restart(at, false);
        if self.source.is_none() {
            sh.set_state(PlayState::Stopped);
        }
    }

    /// Live and direct: pass on what was captured since the last time.
    fn pump(&mut self) {
        let Some(feed) = self.feed.as_mut() else {
            return;
        };
        self.src_haptic.clear();
        feed.take(&mut self.src_haptic);
        let (Some(rh), Some(ear)) = (self.rs_haptic.as_mut(), self.ear.as_mut()) else {
            return;
        };
        self.pend_haptic.clear();
        rh.process(&self.src_haptic, &mut self.pend_haptic);
        let (mut l, mut r) = (0.0f32, 0.0f32);
        for f in self.src_haptic.as_chunks::<2>().0 {
            (l, r) = (l.max(f[0].abs()), r.max(f[1].abs()));
        }
        self.shared.meters.music_l.set(l.min(1.0));
        self.shared.meters.music_r.set(r.min(1.0));
        let room = self.haptic.slots();
        let (done, _) = self
            .haptic
            .push_partial_slice(&self.pend_haptic[..self.pend_haptic.len().min(room & !1)]);
        let lost = done.len() < self.pend_haptic.len();
        ear.push(&self.pend_haptic, |o| {
            let _ = self.hits.push(o);
        });
        self.shared.live_bass.set(ear.bass_loudness());
        self.pend_haptic.clear();
        if lost {
            // Nobody took any sound for seconds. Start afresh: with a piece
            // missing, everything after it would be felt too early.
            log::warn!("live sound overflowed");
            if let Some(feed) = self.feed.take() {
                feed.close();
                self.listen(feed, false);
            }
        }
    }

    fn run(mut self, rx: Receiver<FeederCmd>) {
        loop {
            if let Some(feed) = &self.feed {
                let wake = feed.wake.clone();
                select! {
                    recv(wake) -> m => {
                        if m.is_err() {
                            // The capture has ended; a command follows.
                            std::thread::sleep(Duration::from_millis(2));
                        }
                        self.pump();
                        continue;
                    }
                    recv(rx) -> m => match m {
                        Ok(FeederCmd::Listen { feed, held }) => self.listen(feed, held),
                        Ok(FeederCmd::StopListening) => self.stop_listening(),
                        // Everything else is about songs.
                        Ok(_) => {}
                        Err(_) => return,
                    },
                }
                continue;
            }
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
                    FeederCmd::Listen { feed, held } => self.listen(feed, held),
                    FeederCmd::StopListening => self.stop_listening(),
                    // Everything else is about songs: the end of a game must
                    // not pause what's being listened to.
                    _ if self.parked.is_some() => {}
                    FeederCmd::Load {
                        source,
                        start,
                        play,
                    } => {
                        self.source = Some(source);
                        self.speed = 1.0;
                        self.restart(start, play);
                    }
                    FeederCmd::Seek(t) => {
                        let play = self.shared.state() == PlayState::Playing;
                        self.restart(t, play);
                    }
                    FeederCmd::Speed(s) => {
                        if self.source.is_some() && s != self.speed {
                            self.speed = s;
                            let play = self.shared.state() == PlayState::Playing;
                            self.restart(self.shared.position(), play);
                        }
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
        let (hits, heard) = RingBuffer::<Onset>::new(64);
        let haptic = Arc::new(parking_lot::Mutex::new(HapticCore::new(
            hc,
            heard,
            shared.clone(),
        )));
        let stop_virtual = Arc::new(AtomicBool::new(false));
        {
            let (c, s, st) = (haptic.clone(), shared.clone(), stop_virtual.clone());
            std::thread::Builder::new()
                .name("haptic-virtual".into())
                .spawn(move || virtual_sink(c, s, st))?;
        }
        let (tx, rx) = crossbeam_channel::unbounded();
        let feeder = Feeder::new(shared.clone(), mp, hp, hits, rate);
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
        self.shared.level.set(level_for(a.as_deref()));
        self.shared.analysis.store(a);
    }

    pub fn set_levelling(&self, on: bool) {
        self.shared.level_on.store(on, Ordering::Relaxed);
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

    /// How fast this song plays, at the same pitch: 0.5 to 1.
    pub fn set_speed(&self, speed: f64) {
        let _ = self.tx.send(FeederCmd::Speed(if speed.is_finite() { speed.clamp(0.5, 1.0) } else { 1.0 }));
    }

    pub fn stop(&self) {
        let _ = self.tx.send(FeederCmd::Stop);
    }

    /// Play along with captured sound (see `listen`). `held`: the apps are
    /// muted, and the player plays their sound a moment later.
    pub(crate) fn listen(&self, feed: Feed, held: bool) {
        let _ = self.tx.send(FeederCmd::Listen { feed, held });
    }

    /// Back to songs. The capture must have ended.
    pub(crate) fn stop_listening(&self) {
        let _ = self.tx.send(FeederCmd::StopListening);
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
    let core = HapticCore::new(hc, RingBuffer::new(1).1, shared.clone());
    (shared, Arc::new(parking_lot::Mutex::new(core)))
}

/// A song as if it had started to play at host time `start_ns`.
#[cfg(test)]
pub(crate) fn test_playing(song: &[f32], start_ns: u64) -> (Arc<Shared>, HapticCoreHandle) {
    let shared = Arc::new(Shared::new());
    let (mut hp, hc) = RingBuffer::<f32>::new(song.len() * 2);
    song.iter().flat_map(|s| [*s, *s]).for_each(|s| hp.push(s).unwrap());
    let mut core = HapticCore::new(hc, RingBuffer::new(1).1, shared.clone());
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

    /// After a pause the clock can be a little behind the read head.
    #[test]
    fn the_read_head_can_step_back() {
        let song: Vec<f32> = (0..48_000).map(|i| (i as f32 * 0.01).sin() * 0.1).collect();
        let (shared, core) = test_playing(&song, 0);
        let mut c = core.lock();
        let mut out = [0.0f32; 1024];
        let ns = |frame: u64| frame * 1_000_000_000 / 48_000;
        for b in 1..20u64 {
            c.render(&mut out, 2, 0, 1, ns(b * 512));
        }
        for back in [3, 200, 5_000] {
            let head = c.h_pos;
            c.locked = false;
            shared.clock.publish((head - back as f64) / 48_000.0, ns(20 * 512), true);
            c.render(&mut out, 2, 0, 1, ns(20 * 512));
            // Where the clock is, as far as the data is still there.
            let at = (head - back.min(KEEP) as f64) + 512.0;
            assert!((c.h_pos - at).abs() < 8.0, "{back}: {} not {at}", c.h_pos);
        }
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
        follows_the_clock(1.0);
    }

    /// Played slower, the song's time runs slower for both, and they agree.
    #[test]
    fn haptics_follow_a_slower_song() {
        let shared = follows_the_clock(0.75);
        let at = shared.clock.read().unwrap().0;
        assert!((2.0..3.2).contains(&at), "{at} s after 4 s at three quarters");
    }

    fn follows_the_clock(speed: f64) -> Arc<Shared> {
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
        let (hits, heard) = RingBuffer::new(16);
        let mut core = HapticCore::new(hc, heard, shared.clone());
        let (tx, rx) = crossbeam_channel::unbounded();
        let feeder = Feeder::new(shared.clone(), mp, hp, hits, rate);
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
        tx.send(FeederCmd::Speed(speed)).unwrap();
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
        shared
    }

    /// Live sound without any devices, in real time: a capture that delivers
    /// 128 frames at a time 12 ms before they're heard, and an output that
    /// takes 512 frames `lead` ms ahead. The sound is a short burst every
    /// 250 ms. Returns, per burst that was felt, how much later than it was
    /// heard it came (ms).
    fn live_lateness(
        lead: u64,
        held: bool,
        pause: std::ops::Range<u64>,
    ) -> (Vec<f64>, Arc<Shared>) {
        use crate::listen::test_capture;
        const MS: u64 = 1_000_000;
        let shared = Arc::new(Shared::new());
        let (mp, mc) = RingBuffer::<f32>::new(48_000);
        let (hp, hc) = RingBuffer::<f32>::new(48_000 * 6);
        let (hits, heard) = RingBuffer::new(64);
        let mut core = HapticCore::new(hc, heard, shared.clone());
        let mut music_cb = MusicCallback {
            cons: mc,
            shared: shared.clone(),
            my_gen: u32::MAX,
            frames: 0,
            fade: Fade::new(48_000.0, 0.025),
            channels: 2,
            rate: 48_000.0,
        };
        let (tx, rx) = crossbeam_channel::unbounded();
        let feeder = Feeder::new(shared.clone(), mp, hp, hits, 48_000);
        let handle = std::thread::spawn(move || feeder.run(rx));
        let (feed, mut catch) = test_capture(shared.clone(), held);
        tx.send(FeederCmd::Listen { feed, held }).unwrap();

        let start = now_ns() + 20 * MS;
        let end = start + 3500 * MS;
        let capture = std::thread::spawn(move || {
            crate::clock::make_thread_realtime(2_666_667);
            let alarm = crate::clock::Alarm::new();
            for k in 0u64.. {
                let at = start + k * 128 * 1_000_000_000 / 48_000;
                if at > end {
                    return;
                }
                if pause.contains(&((at - start) / MS)) {
                    continue;
                }
                alarm.wait_until(at);
                let block: Vec<f32> = (0..128)
                    .flat_map(|i| {
                        let n = k * 128 + i;
                        let on = n % 12_000 < 960;
                        let x = if on {
                            (std::f32::consts::TAU * 100.0 * n as f32 / 48_000.0).sin() * 0.5
                        } else {
                            0.0
                        };
                        [x, x]
                    })
                    .collect();
                catch(&block, at + 12 * MS);
            }
        });
        // The outputs, with every sample's time noted.
        crate::clock::make_thread_realtime(10_000_000);
        let alarm = crate::clock::Alarm::new();
        let mut loud: Vec<(bool, u64)> = Vec::new();
        for k in 0u64.. {
            let at = start + k * 512 * 1_000_000_000 / 48_000;
            if at > end {
                break;
            }
            alarm.wait_until(at);
            let mut m = [0.0f32; 1024];
            music_cb.render(&mut m, at + 20 * MS);
            let mut h = [0.0f32; 1024];
            core.render(&mut h, 2, 0, 1, at + lead * MS);
            for (haptic, buf, ahead) in [(false, &m, 20), (true, &h, lead)] {
                for (i, f) in buf.chunks(2).enumerate() {
                    if f[0].abs() > 0.03 {
                        loud.push((haptic, at + ahead * MS + i as u64 * 1_000_000_000 / 48_000));
                    }
                }
            }
        }
        capture.join().unwrap();
        drop(tx);
        handle.join().unwrap();
        let begins = |haptic: bool| -> Vec<u64> {
            let mut v: Vec<u64> = Vec::new();
            let mut last = 0;
            for (_, t) in loud.iter().filter(|l| l.0 == haptic) {
                if *t > last + 100 * MS {
                    v.push(*t);
                }
                last = *t;
            }
            v
        };
        // Direct: heard is when the app's own sound plays. Held: our output.
        let heard: Vec<u64> = if held {
            begins(false)
        } else {
            (0..14).map(|i| start + i * 250 * MS + 12 * MS).collect()
        };
        let late = begins(true)
            .iter()
            .filter(|t| **t > start + 1000 * MS)
            .filter_map(|t| {
                heard
                    .iter()
                    .map(|h| (*t as f64 - *h as f64) / 1e6)
                    .min_by(|a, b| a.abs().total_cmp(&b.abs()))
            })
            .collect();
        (late, shared)
    }

    fn assert_steady(late: &[f64], least: usize, most_ms: f64) {
        assert!(late.len() >= least, "{late:?}");
        let (lo, hi) = late
            .iter()
            .fold((f64::MAX, f64::MIN), |(a, b), x| (a.min(*x), b.max(*x)));
        // The actuators' filters take a few milliseconds to react.
        assert!(lo > -1.0 && hi < most_ms, "{late:?}");
    }

    #[test]
    fn live_sound_is_felt_soon_after_its_heard() {
        // A cable: the data is needed (22 + 11 - 12 = 21 ms) after that.
        let (late, shared) = live_lateness(22, false, 0..0);
        assert_steady(&late, 8, 40.0);
        assert!(
            (18.0..35.0).contains(&shared.live_late_ms.get()),
            "{}",
            shared.live_late_ms.get()
        );
    }

    #[test]
    fn live_sound_comes_back_after_a_pause() {
        let (late, _) = live_lateness(22, false, 1500..2100);
        assert_steady(&late, 5, 40.0);
    }

    #[test]
    fn held_sound_matches_a_slow_output() {
        // Bluetooth: 110 ms ahead. The apps' sound is held back, so both
        // arrive together, also after a pause.
        let (late, _) = live_lateness(110, true, 1500..2100);
        assert_steady(&late, 5, 12.0);
    }

    #[test]
    fn a_live_hit_is_kept_until_it_was_felt() {
        let (shared, core) = test_core();
        let (mut tx, rx) = RingBuffer::new(64);
        let mut c = core.lock();
        c.hits = rx;
        shared.set_live(Live::Direct);
        for i in 0..500 {
            tx.push(Onset {
                time: i as f64,
                strength: 1.0,
                kinds: 1,
                low: 1.0,
                mid: 0.0,
                high: 0.0,
                pan: 0.0,
            })
            .unwrap();
            c.hear_hits();
        }
        assert!(c.heard.onsets.len() <= LIVE_HITS && c.heard.onsets.capacity() == LIVE_HITS);
        assert_eq!(c.heard.onsets.last().unwrap().time, 499.0);
    }
}

/// Debug builds started with PALMSONG_FILM play to nobody: everything moves
/// as usual but the speakers stay quiet, for recording the README clips.
fn film_silent() -> bool {
    #[cfg(debug_assertions)]
    {
        static ON: std::sync::LazyLock<bool> =
            std::sync::LazyLock::new(|| std::env::var_os("PALMSONG_FILM").is_some());
        *ON
    }
    #[cfg(not(debug_assertions))]
    false
}

/// Loudness levelling: the 90th percentile RMS a song is brought down to
/// (about -17 dBFS). Only ever turns down, so nothing clips.
pub const LEVEL_TARGET: f32 = 0.14;

/// The gain for a song from its analysis (1 when unknown).
pub fn level_for(a: Option<&Analysis>) -> f32 {
    match a {
        Some(a) if a.loudness > 1e-4 => (LEVEL_TARGET / a.loudness).clamp(0.25, 1.0),
        _ => 1.0,
    }
}
