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

mod feeder;
mod haptic;
mod output;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering};

use arc_swap::{ArcSwap, ArcSwapOption};
use cpal::traits::DeviceTrait;
use crossbeam_channel::Sender;
use feeder::{Feeder, FeederCmd};
use haptic::virtual_sink;
use output::{MusicOutput, music_device};
use rtrb::{Producer, RingBuffer};

use crate::analysis::{Analysis, Onset};
use crate::clock::{AtomicF32, AtomicF64, MusicClock, now_ns};
use crate::feel::{FeelParams, FxKind};
use crate::tick::Ticks;
use crate::listen::Feed;
use crate::song::SongMap;
use crate::source::AudioSource;

pub use feeder::{LEVEL_TARGET, level_for};
pub use haptic::{HapticCore, HapticCoreHandle};
#[cfg(test)]
pub(crate) use haptic::{test_core, test_playing};
pub use output::is_controller_name;
pub(crate) use output::passing;

pub const HAPTIC_RATE: u32 = 48_000;

const MUSIC_RING_SECS: f32 = 0.5;

const HAPTIC_RING_SECS: f32 = 3.0;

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
    /// Ticks under a finger on the touchpad.
    pub ticks: Ticks,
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
            meters: Meters { buttons: AtomicU32::new(NONE_HELD), ..Default::default() },
            stats: Stats::default(),
            music_rate: AtomicU32::new(48_000),
            controller_active: AtomicBool::new(false),
            duration: AtomicF64::new(0.0),
            fx: parking_lot::Mutex::new(None),
            ticks: Ticks::default(),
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
        self.clock.time_at(now_ns()).unwrap_or_else(|| self.base_secs.get())
    }

    pub fn ended(&self) -> bool {
        self.ended.load(Ordering::Acquire)
    }
}

pub struct Player {
    pub shared: Arc<Shared>,
    pub haptic: HapticCoreHandle,
    tx: Sender<FeederCmd>,
    music_device: Arc<parking_lot::Mutex<Option<String>>>,
    stop: Arc<AtomicBool>,
}

impl Player {
    /// Start the feeder, the music output and the virtual haptic sink.
    pub fn new() -> anyhow::Result<Player> {
        let shared = Arc::new(Shared::new());
        let host = cpal::default_host();
        let rate =
            music_device(&host).and_then(|d| d.default_output_config().ok()).map(|c| c.sample_rate()).unwrap_or(48_000);
        shared.music_rate.store(rate, Ordering::Relaxed);
        let (mp, mc) = RingBuffer::<f32>::new((rate as f32 * MUSIC_RING_SECS) as usize * 2);
        let (hp, hc) = RingBuffer::<f32>::new((HAPTIC_RATE as f32 * HAPTIC_RING_SECS) as usize * 2);
        let output = MusicOutput::new(shared.clone(), mc, rate);
        let music_device = output.device();
        let stream = output.open();
        let (hits, heard) = RingBuffer::<Onset>::new(64);
        let haptic = Arc::new(parking_lot::Mutex::new(HapticCore::new(hc, heard, shared.clone())));
        let stop = Arc::new(AtomicBool::new(false));
        {
            let (c, s, st) = (haptic.clone(), shared.clone(), stop.clone());
            std::thread::Builder::new().name("haptic-virtual".into()).spawn(move || virtual_sink(c, s, st))?;
        }
        let (tx, rx) = crossbeam_channel::unbounded();
        let feeder = Feeder::new(shared.clone(), mp, hp, hits, rate);
        std::thread::Builder::new().name("feeder".into()).spawn(move || feeder.run(rx))?;
        {
            let (s, st, tx) = (shared.clone(), stop.clone(), tx.clone());
            // What was on its way to the old output is lost: both rings start over from here.
            let again = move || {
                let _ = tx.send(FeederCmd::Seek(s.position()));
            };
            std::thread::Builder::new().name("music-output".into()).spawn(move || output.keep(stream, &st, again))?;
        }
        Ok(Player { shared, haptic, tx, music_device, stop })
    }

    pub fn music_device_name(&self) -> Option<String> {
        self.music_device.lock().clone()
    }

    pub fn load(&self, source: Box<dyn AudioSource>, start: f64, play: bool) {
        self.shared.analysis.store(None);
        self.shared.song.store(None);
        let _ = self.tx.send(FeederCmd::Load { source, start, play });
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
        self.stop.store(true, Ordering::Relaxed);
    }
}
