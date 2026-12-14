//! Playing along with any sound on the Mac.
//!
//! A thread keeps a [`Tap`] on what the user picked (everything, or one app)
//! and starts a new one when that has to change: another output device, an
//! app that was opened or closed, a browser tab with its own process. The
//! captured sound goes to the player through a [`Feed`].

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, TrySendError, bounded, unbounded};
use parking_lot::Mutex;
use rtrb::{Consumer, Producer, RingBuffer};
use serde::{Deserialize, Serialize};

use crate::clock::now_ns;
use crate::decode::DecodeError;
use crate::player::{Player, Shared};
use crate::source::{AudioSource, SourceInfo};
use crate::tap::{self, Output, Tap, Target};

/// How long held sound waits before it's played again. Over Bluetooth the
/// controller needs it about 130 ms early.
pub const HOLD_SECS: f64 = 0.16;
/// Captured sound on its way to the feeder.
const RING_SECS: f64 = 0.5;
/// A jump in the capture's times that's a pause, not jitter.
const GAP_NS: u64 = 5_000_000;
/// How often to look for changes.
const LOOK: Duration = Duration::from_millis(400);
/// Nothing heard for this long though an app plays: maybe not allowed.
const DEAF: Duration = Duration::from_secs(4);

/// What to listen to, and how.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ListenSettings {
    /// Only this app (its path on disk); `None` is everything.
    pub app: Option<PathBuf>,
    /// Mute the apps and play their sound a moment later, so that slow
    /// haptics (Bluetooth) match it.
    pub hold: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ListenState {
    #[default]
    Off,
    Starting,
    /// There is sound.
    Hearing,
    /// Nothing is playing.
    Quiet,
    /// Something plays, but only silence arrives: macOS hasn't given
    /// permission, or the app is paused.
    Deaf,
    /// The chosen app isn't using any sound.
    NoApp,
    Failed,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct ListenStatus {
    pub state: ListenState,
    /// The chosen app's name; `None` is everything.
    pub app: Option<String>,
    pub hold: bool,
    /// Why it failed.
    pub message: Option<String>,
    /// How much later than it's heard the sound is felt.
    pub late_ms: f32,
}

// ------------------------------------------------- from the tap to the player

/// The player's end of the captured sound.
pub struct Feed {
    cons: Consumer<f32>,
    pub rate: u32,
    /// Rings when there is more. Closed when the capture has ended.
    pub wake: Receiver<()>,
    open: Arc<AtomicBool>,
}

impl Feed {
    /// Let sound in, counted from zero. Not right after `close`: a buffer may
    /// still be on its way.
    pub fn open(&self) {
        self.open.store(true, Ordering::Release);
    }

    pub fn close(&self) {
        self.open.store(false, Ordering::Release);
    }

    /// Move everything that has arrived to the end of `out`.
    pub fn take(&mut self, out: &mut Vec<f32>) {
        let n = self.cons.slots() & !1;
        if let Ok(c) = self.cons.read_chunk(n) {
            let (a, b) = c.as_slices();
            out.extend_from_slice(a);
            out.extend_from_slice(b);
            c.commit_all();
        }
    }
}

/// The capture's end: runs on Core Audio's real-time thread.
struct Catcher {
    prod: Producer<f32>,
    wake: Sender<()>,
    open: Arc<AtomicBool>,
    shared: Arc<Shared>,
    /// When sound that isn't silence last came (host ns).
    sound_ns: Arc<AtomicU64>,
    rate: f64,
    hold: bool,
    /// Frames passed on since the feed was opened; `None` before that.
    frames: Option<u64>,
    /// When the next buffer is heard if there's no pause.
    next_ns: u64,
}

impl Catcher {
    fn catch(&mut self, sound: &[f32], heard_ns: u64) {
        if sound.iter().any(|x| x.abs() > 1e-5) {
            self.sound_ns.store(now_ns(), Ordering::Relaxed);
        }
        if !self.open.load(Ordering::Acquire) {
            self.frames = None;
            return;
        }
        // Held sound plays from a supply, which a pause uses up. Direct sound
        // is felt a moment later: without silence in between, the last bit
        // from before the pause would come with the new sound.
        let gap = match self.frames {
            None if self.hold => HOLD_SECS,
            Some(_) if heard_ns > self.next_ns + GAP_NS => (heard_ns - self.next_ns) as f64 * 1e-9,
            _ => 0.0,
        };
        let silence = ((gap.min(HOLD_SECS) * self.rate) as usize).min(self.prod.slots() / 2);
        for _ in 0..silence * 2 {
            let _ = self.prod.push(0.0);
        }
        let frames = self.frames.unwrap_or(0) + silence as u64;
        let (done, _) = self
            .prod
            .push_partial_slice(&sound[..sound.len().min(self.prod.slots() & !1)]);
        let n = done.len() as u64 / 2;
        self.frames = Some(frames + n);
        self.next_ns = heard_ns + (sound.len() as f64 / 2.0 / self.rate * 1e9) as u64;
        if !self.hold {
            self.shared
                .clock
                .publish(frames as f64 / self.rate, heard_ns, true);
            self.shared.captured_ns.store(now_ns(), Ordering::Release);
        }
        if let Err(TrySendError::Disconnected(_)) = self.wake.try_send(()) {
            self.open.store(false, Ordering::Release);
        }
    }
}

/// Muted sound on its way back to the speakers.
pub struct HeldSource {
    feed: Feed,
}

impl HeldSource {
    pub fn new(feed: Feed) -> HeldSource {
        HeldSource { feed }
    }
}

impl AudioSource for HeldSource {
    fn info(&self) -> SourceInfo {
        SourceInfo {
            sample_rate: self.feed.rate,
            duration: None,
            seekable: false,
            known_in_advance: false,
        }
    }

    fn read(
        &mut self,
        music: &mut Vec<f32>,
        haptic: &mut Vec<f32>,
    ) -> Result<Option<usize>, DecodeError> {
        if self
            .feed
            .wake
            .recv_timeout(Duration::from_millis(20))
            .is_err()
        {
            // Nothing plays, or the capture ended: don't spin.
            std::thread::sleep(Duration::from_millis(1));
        }
        music.clear();
        self.feed.take(music);
        haptic.clear();
        haptic.extend_from_slice(music);
        Ok(Some(music.len() / 2))
    }

    fn seek(&mut self, _secs: f64) -> Result<f64, DecodeError> {
        Ok(0.0)
    }
}

// ------------------------------------------------------------- the listener

enum Cmd {
    Listen(ListenSettings),
    Stop(Sender<()>),
}

/// Starts, follows and ends the listening.
pub struct Listener {
    tx: Sender<Cmd>,
    status: Arc<Mutex<ListenStatus>>,
}

/// The tap that runs, and what it was started for.
struct Running {
    tap: Tap,
    target: Target,
}

impl Listener {
    pub(crate) fn start(player: Arc<Player>) -> Listener {
        let (tx, rx) = unbounded();
        let status = Arc::new(Mutex::new(ListenStatus::default()));
        let st = status.clone();
        std::thread::Builder::new()
            .name("listen".into())
            .spawn(move || run(player, rx, st))
            .expect("spawn listener");
        Listener { tx, status }
    }

    pub fn listen(&self, s: ListenSettings) {
        {
            let mut st = self.status.lock();
            if st.state == ListenState::Off {
                st.state = ListenState::Starting;
            }
        }
        let _ = self.tx.send(Cmd::Listen(s));
    }

    /// Stop, and come back when it's over. Does nothing when it's off.
    pub fn stop(&self) {
        if !self.on() {
            return;
        }
        let (tx, rx) = bounded(1);
        if self.tx.send(Cmd::Stop(tx)).is_ok() {
            let _ = rx.recv_timeout(Duration::from_secs(3));
        }
    }

    pub fn on(&self) -> bool {
        self.status.lock().state != ListenState::Off
    }

    pub fn status(&self) -> ListenStatus {
        self.status.lock().clone()
    }
}

fn run(player: Arc<Player>, rx: Receiver<Cmd>, status: Arc<Mutex<ListenStatus>>) {
    let mut want: Option<ListenSettings> = None;
    let mut running: Option<Running> = None;
    let sound_ns = Arc::new(AtomicU64::new(0));
    let mut heard_ever = false;
    let mut since = Instant::now();
    let mut retry_at = Instant::now();
    loop {
        let cmd = if want.is_some() {
            rx.recv_timeout(LOOK)
        } else {
            rx.recv()
                .map_err(|_| crossbeam_channel::RecvTimeoutError::Disconnected)
        };
        match cmd {
            Ok(Cmd::Listen(s)) => {
                if want.as_ref() != Some(&s) {
                    running = None;
                    retry_at = Instant::now();
                }
                want = Some(s);
            }
            Ok(Cmd::Stop(done)) => {
                running = None;
                if want.take().is_some() {
                    player.stop_listening();
                }
                *status.lock() = ListenStatus::default();
                let _ = done.send(());
                continue;
            }
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
            Err(crossbeam_channel::RecvTimeoutError::Disconnected) => return,
        }
        let Some(s) = &want else { continue };
        let apps = tap::sound_apps();
        let chosen = s.app.as_ref().map(|p| apps.iter().find(|a| a.path == *p));
        let target = match &chosen {
            None => Some(Target::Everything),
            Some(a) => a.map(|a| Target::Only(a.objects.clone())),
        };
        let mut next = ListenStatus {
            app: s.app.as_ref().map(|p| {
                p.file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            }),
            hold: s.hold,
            ..ListenStatus::default()
        };
        let Some(target) = target else {
            running = None;
            next.state = ListenState::NoApp;
            *status.lock() = next;
            continue;
        };
        let was_deaf = status.lock().state == ListenState::Deaf;
        let stale = running
            .as_ref()
            .is_none_or(|r| r.target != target || Output::current().as_ref() != Some(&r.tap.output))
            // A tap from before the permission was given stays silent.
            || (was_deaf && since.elapsed() > 2 * DEAF);
        if stale && Instant::now() >= retry_at {
            // Never two at once: both would be felt, or mute each other.
            running = None;
            match begin(&player, &target, s.hold, &sound_ns) {
                Ok(tap) => {
                    running = Some(Running { tap, target });
                    since = Instant::now();
                }
                Err(e) => {
                    log::warn!("listening failed: {e}");
                    next.message = Some(e.to_string());
                    retry_at = Instant::now() + Duration::from_secs(3);
                }
            }
        }
        let last = sound_ns.load(Ordering::Relaxed);
        let hearing = last != 0 && now_ns().saturating_sub(last) < 1_500_000_000;
        heard_ever |= hearing;
        let playing = match &chosen {
            Some(a) => a.is_some_and(|a| a.playing),
            None => apps.iter().any(|a| a.playing),
        };
        next.late_ms = if s.hold {
            0.0
        } else {
            player.shared.live_late_ms.get()
        };
        next.state = match running {
            None => ListenState::Failed,
            Some(_) if hearing => ListenState::Hearing,
            Some(_) if playing && !heard_ever && (was_deaf || since.elapsed() > DEAF) => {
                ListenState::Deaf
            }
            Some(_) => ListenState::Quiet,
        };
        let mut st = status.lock();
        if next.state == ListenState::Failed && next.message.is_none() {
            next.message = st.message.take();
        }
        *st = next;
    }
}

/// Both ends of a new feed. Nothing is passed on until the player opens it.
fn connect(
    shared: Arc<Shared>,
    rate: f64,
    hold: bool,
    sound_ns: Arc<AtomicU64>,
) -> (Feed, Catcher) {
    let open = Arc::new(AtomicBool::new(false));
    let (prod, cons) = RingBuffer::new((rate * RING_SECS) as usize * 2);
    let (wake_tx, wake) = bounded(1);
    let feed = Feed {
        cons,
        rate: rate.round() as u32,
        wake,
        open: open.clone(),
    };
    let catcher = Catcher {
        prod,
        wake: wake_tx,
        open,
        shared,
        sound_ns,
        rate,
        hold,
        frames: None,
        next_ns: 0,
    };
    (feed, catcher)
}

/// A capture that a test plays by hand.
#[cfg(test)]
pub(crate) fn test_capture(
    shared: Arc<Shared>,
    hold: bool,
) -> (Feed, impl FnMut(&[f32], u64) + Send) {
    let (feed, mut c) = connect(shared, 48_000.0, hold, Arc::default());
    (feed, move |s: &[f32], at| c.catch(s, at))
}

fn begin(
    player: &Player,
    target: &Target,
    hold: bool,
    sound_ns: &Arc<AtomicU64>,
) -> anyhow::Result<Tap> {
    let output =
        Output::current().ok_or_else(|| anyhow::anyhow!("this Mac has no sound output"))?;
    let (feed, mut c) = connect(player.shared.clone(), output.rate(), hold, sound_ns.clone());
    let tap = Tap::start(target, hold, Box::new(move |s, at| c.catch(s, at)))?;
    anyhow::ensure!(tap.rate == feed.rate, "the sound output changed just now");
    player.listen(feed, hold);
    Ok(tap)
}
