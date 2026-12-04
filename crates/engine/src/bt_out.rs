//! The app's output over Bluetooth: a thread that sends everything the
//! controller gets, so that a slow radio never holds up reading its buttons.
//!
//! It works in one of two ways, because the link has two speeds (see
//! docs/PROTOCOL.md):
//!
//! - **Fast** (Game Mode): it renders the haptic signal itself, ahead of time,
//!   and sends it in blocks. Lights and triggers go in between.
//! - **Normal**: the voice coil signal doesn't fit through. Only states are
//!   sent: rumble levels, lights and triggers together in one message.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::JoinHandle;

use dualsense::OutputState;
use dualsense::bt::{BtHid, FRAME, Packets, Quantizer};
use parking_lot::Mutex;

use crate::bt::{BtConfig, Decimator};
use crate::clock::{self, now_ns};
use crate::device::{TestHandle, TestRoute};
use crate::player::{HAPTIC_RATE, HapticCoreHandle, PlayState, Shared};

/// What the controller adds between a block's planned time and the hand, as
/// measured with the motion sensors (`doctor bt check`).
const DELAY_NS: u64 = 18_000_000;
/// States per second at most. In the normal link everything together gets
/// about 60 messages; next to the voice coil signal about 36 are left.
const STATE_GAP_NS: u64 = 33_000_000;
const STATE_GAP_FAST_NS: u64 = 100_000_000;
/// How often to look for something to do while nothing is sent.
const TICK_NS: u64 = 8_000_000;
/// Silence that's still sent after the music stops. Starting again costs the
/// first moments of a sound, so it's long enough for skipping around.
const IDLE_NS: u64 = 20_000_000_000;

/// Tells from the number of input reports per second whether the link is the
/// fast one: about 130 against 62.
#[derive(Default)]
pub struct LinkSpeed {
    fast: bool,
    /// Measurements in a row that say otherwise.
    against: u8,
}

impl LinkSpeed {
    pub fn fast(&self) -> bool {
        self.fast
    }

    pub fn update(&mut self, reports_per_sec: f32) -> bool {
        let says = if self.fast { reports_per_sec > 88.0 } else { reports_per_sec > 104.0 };
        self.against = if says == self.fast { 0 } else { self.against + 1 };
        if self.against >= 2 {
            self.fast = says;
            self.against = 0;
        }
        self.fast
    }
}

/// When blocks leave. Every block has a planned time; it leaves `lead` blocks
/// before it, and one that's too late for that is given up, so a stall never
/// shifts what comes after it.
struct Pacer {
    cfg: BtConfig,
    /// Planned time of the next block.
    next_ns: u64,
}

impl Pacer {
    fn start(cfg: BtConfig, now: u64) -> Pacer {
        // The first `lead` blocks then leave at once and fill the buffer.
        Pacer {
            cfg,
            next_ns: now + cfg.block_ns() as u64 / 2,
        }
    }

    fn due(&self) -> u64 {
        self.next_ns - self.cfg.lead_ns() as u64
    }

    /// Give up what can't be in time any more. Returns how many blocks.
    fn skip_stale(&mut self, now: u64) -> u64 {
        let block = self.cfg.block_ns() as u64;
        let n = now.saturating_sub(self.next_ns).div_ceil(block);
        self.next_ns += n * block;
        n
    }

    /// The planned time of the block to send now.
    fn take(&mut self) -> u64 {
        let t = self.next_ns;
        self.next_ns += self.cfg.block_ns() as u64;
        t
    }
}

struct Ctl {
    stop: AtomicBool,
    fast: AtomicBool,
    failed: AtomicBool,
    /// Changes that haven't been sent yet.
    state: Mutex<Option<OutputState>>,
    dropped: AtomicU64,
}

pub struct BtOutput {
    ctl: Arc<Ctl>,
    thread: Option<JoinHandle<()>>,
}

impl BtOutput {
    pub(crate) fn start(hid: BtHid, shared: Arc<Shared>, core: HapticCoreHandle, test: TestHandle) -> BtOutput {
        let packets = hid.packets.clone();
        BtOutput::with(packets, shared, core, test, move |r| match hid.write_raw(r) {
            Ok(()) => true,
            Err(e) => {
                log::info!("Bluetooth write failed: {e}");
                false
            }
        })
    }

    fn with(
        packets: Packets,
        shared: Arc<Shared>,
        core: HapticCoreHandle,
        test: TestHandle,
        write: impl FnMut(&[u8]) -> bool + Send + 'static,
    ) -> BtOutput {
        let ctl = Arc::new(Ctl {
            stop: AtomicBool::new(false),
            fast: AtomicBool::new(false),
            failed: AtomicBool::new(false),
            state: Mutex::new(None),
            dropped: AtomicU64::new(0),
        });
        let sender = Sender {
            ctl: ctl.clone(),
            shared,
            core,
            test,
            packets,
            write,
            last_state: 0,
        };
        let thread = std::thread::Builder::new()
            .name("bt-output".into())
            .spawn(move || sender.run())
            .expect("spawn Bluetooth thread");
        BtOutput { ctl, thread: Some(thread) }
    }

    /// Queue a state. What's still waiting is merged with it.
    pub fn send(&self, s: &OutputState) {
        self.ctl.state.lock().get_or_insert_default().merge(s);
    }

    /// Send the voice coil signal (only fits with the fast link) or just
    /// states.
    pub fn set_fast(&self, on: bool) {
        self.ctl.fast.store(on, Ordering::Release);
    }

    pub fn failed(&self) -> bool {
        self.ctl.failed.load(Ordering::Acquire)
    }

    /// Blocks given up so far because the link stalled.
    pub fn dropped(&self) -> u64 {
        self.ctl.dropped.load(Ordering::Relaxed)
    }
}

impl Drop for BtOutput {
    fn drop(&mut self) {
        self.ctl.stop.store(true, Ordering::Release);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

struct Sender<W> {
    ctl: Arc<Ctl>,
    shared: Arc<Shared>,
    core: HapticCoreHandle,
    test: TestHandle,
    packets: Packets,
    write: W,
    /// When the last state went out.
    last_state: u64,
}

/// The state of one stretch of streaming.
struct Stream {
    pacer: Pacer,
    low: Decimator,
    quant: Quantizer,
    /// Planned time of the last block that wasn't silent.
    last_sound: u64,
}

impl<W: FnMut(&[u8]) -> bool> Sender<W> {
    fn run(mut self) {
        let cfg = BtConfig::default();
        clock::make_thread_realtime(cfg.block_ns() as u64);
        let alarm = clock::Alarm::new();
        let mut stream: Option<Stream> = None;
        let step = (HAPTIC_RATE / dualsense::bt::HAPTIC_RATE) as usize;
        let mut pcm = vec![[0.0f32; 2]; cfg.frames * FRAME * step];
        let mut low = Vec::new();
        let mut out = Vec::new();
        while !self.ctl.stop.load(Ordering::Acquire) && !self.ctl.failed.load(Ordering::Acquire) {
            let fast = self.ctl.fast.load(Ordering::Acquire);
            if !fast || !(stream.is_some() || self.wanted()) {
                self.end(&mut stream);
                self.send_state(if fast { STATE_GAP_FAST_NS } else { STATE_GAP_NS });
                alarm.wait_until(now_ns() + TICK_NS);
                continue;
            }
            // The state that hands the coils over goes first.
            let s = match &mut stream {
                Some(s) => s,
                None => {
                    self.send_state(0);
                    self.shared.controller_active.store(true, Ordering::Release);
                    let now = now_ns();
                    stream.insert(Stream {
                        pacer: Pacer::start(cfg, now),
                        low: Decimator::new(),
                        quant: Quantizer::default(),
                        last_sound: now,
                    })
                }
            };
            alarm.wait_until(s.pacer.due());
            let gone = s.pacer.skip_stale(now_ns());
            if gone > 0 {
                self.ctl.dropped.fetch_add(gone, Ordering::Relaxed);
            }
            let at = s.pacer.take();
            let filter_ns = Decimator::DELAY as u64 * 1_000_000_000 / u64::from(HAPTIC_RATE);
            self.render(&mut pcm, at + DELAY_NS + filter_ns);
            low.clear();
            out.clear();
            s.low.push(&pcm, &mut low);
            for b in low.chunks(FRAME) {
                s.quant.block(b, &mut out);
            }
            if out.iter().any(|s| *s != [0, 0]) || self.wanted() {
                s.last_sound = at;
            }
            let idle = at > s.last_sound + IDLE_NS;
            let r = self.packets.haptics(&out, cfg.buffer);
            self.put(&r);
            self.send_state(STATE_GAP_FAST_NS);
            if idle {
                self.end(&mut stream);
            }
        }
        self.end(&mut stream);
    }

    /// Something is or will be playing.
    fn wanted(&self) -> bool {
        self.shared.state() == PlayState::Playing
            || self.test.lock().as_ref().is_some_and(|t| t.route == TestRoute::Audio)
    }

    /// Back to the app's own silent output for the meters.
    fn end(&mut self, stream: &mut Option<Stream>) {
        if stream.take().is_some() {
            self.shared.controller_active.store(false, Ordering::Release);
        }
    }

    fn render(&mut self, pcm: &mut [[f32; 2]], at_ns: u64) {
        let mut test = self.test.lock();
        if let Some(t) = test.as_mut()
            && t.route == TestRoute::Audio
        {
            for f in pcm.iter_mut() {
                *f = t.samples.get(t.pos).copied().unwrap_or_default();
                t.pos += 1;
            }
            if t.pos >= t.samples.len() {
                *test = None;
            }
            return;
        }
        drop(test);
        self.core.lock().render(pcm.as_flattened_mut(), 2, 0, 1, at_ns);
    }

    /// Send what has changed, unless the last state was less than `gap` ago.
    fn send_state(&mut self, gap: u64) {
        let now = now_ns();
        if now < self.last_state + gap {
            return;
        }
        let Some(s) = self.ctl.state.lock().take() else {
            return;
        };
        self.last_state = now;
        let r = self.packets.state(&s);
        self.put(&r);
    }

    fn put(&mut self, r: &[u8]) {
        if !(self.write)(r) {
            self.ctl.failed.store(true, Ordering::Release);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::TestPlayback;
    use crate::player::test_core;
    use std::time::Duration;

    #[test]
    fn link_speed_needs_two_measurements() {
        let mut l = LinkSpeed::default();
        assert!(!l.update(62.0));
        assert!(!l.update(128.0));
        assert!(!l.update(62.0));
        assert!(!l.update(128.0));
        assert!(l.update(130.0));
        // One stutter isn't the end of it.
        assert!(l.update(70.0));
        assert!(l.update(128.0));
        assert!(l.update(70.0));
        assert!(!l.update(62.0));
        // In between it stays as it is.
        assert!(!l.update(97.0) && !l.update(97.0) && !l.update(97.0));
    }

    #[test]
    fn blocks_fill_the_buffer_and_stale_ones_go() {
        let cfg = BtConfig::default();
        let b = cfg.block_ns() as u64;
        let t0 = 1_000_000_000;
        let mut p = Pacer::start(cfg, t0);
        // Four at once, then one per block.
        let mut at_once = 0;
        while p.due() <= t0 {
            assert_eq!(p.skip_stale(t0), 0);
            p.take();
            at_once += 1;
        }
        assert_eq!(at_once, cfg.lead);
        assert!(p.due() - t0 < b);
        // A stall of ten blocks: what's left is ahead of time again, and
        // still on the same grid.
        let planned = p.next_ns;
        let now = p.due() + 10 * b;
        let gone = p.skip_stale(now);
        assert_eq!(gone, 10 - cfg.lead as u64);
        assert_eq!((p.next_ns - planned) % b, 0);
        assert!(p.next_ns >= now);
    }

    type Log = Arc<Mutex<Vec<(u64, Vec<u8>)>>>;

    fn output(test: &TestHandle) -> (BtOutput, Arc<Shared>, Log) {
        let (shared, core) = test_core();
        let log = Log::default();
        let l2 = log.clone();
        let out = BtOutput::with(
            Packets::default(),
            shared.clone(),
            core,
            test.clone(),
            move |r| {
                l2.lock().push((now_ns(), r.to_vec()));
                true
            },
        );
        (out, shared, log)
    }

    #[test]
    fn normal_link_sends_only_states_and_few_of_them() {
        let test = TestHandle::default();
        let (out, _shared, log) = output(&test);
        let t0 = std::time::Instant::now();
        let mut i = 0u8;
        while t0.elapsed() < Duration::from_millis(400) {
            i = i.wrapping_add(1);
            out.send(&OutputState { lightbar: Some((i, 0, 0)), ..Default::default() });
            std::thread::sleep(Duration::from_millis(4));
        }
        std::thread::sleep(Duration::from_millis(60));
        drop(out);
        let log = log.lock();
        assert!(log.iter().all(|(_, r)| r[0] == 0x31 && r.len() == 78));
        assert!((6..=14).contains(&log.len()), "{}", log.len());
        // Nothing is lost: the last colour arrives.
        assert_eq!(log.last().unwrap().1[3 + 44], i);
    }

    #[test]
    fn fast_link_streams_a_test_signal_and_stops_with_the_link() {
        let test = TestHandle::default();
        let (out, shared, log) = output(&test);
        out.set_fast(true);
        std::thread::sleep(Duration::from_millis(60));
        assert!(log.lock().is_empty(), "nothing to play, nothing sent");
        out.send(&OutputState::audio_haptics());
        *test.lock() = Some(TestPlayback {
            samples: Arc::new(vec![[0.5, 0.0]; 24_000]),
            pos: 0,
            route: TestRoute::Audio,
        });
        std::thread::sleep(Duration::from_millis(700));
        assert!(test.lock().is_none());
        assert!(shared.controller_active.load(Ordering::Acquire));
        out.set_fast(false);
        std::thread::sleep(Duration::from_millis(80));
        assert!(!shared.controller_active.load(Ordering::Acquire));
        let n = log.lock().len();
        std::thread::sleep(Duration::from_millis(80));
        assert_eq!(log.lock().len(), n);
        drop(out);
        let log = log.lock();
        assert_eq!(log[0].1[0], 0x31, "the coils are handed over first");
        let blocks: Vec<_> = log.iter().filter(|(_, r)| r[0] == 0x32).collect();
        let loud = blocks.iter().filter(|(_, r)| r[10 + 60] as i8 > 50).count();
        // Half a second in blocks of 21.3 ms, on the left only.
        assert!((22..=24).contains(&loud), "{loud}");
        assert!(blocks.iter().all(|(_, r)| (r[11 + 60] as i8).abs() <= 1));
        // Counters go up without a hole.
        for w in log.windows(2) {
            assert_eq!(w[1].1[1], w[0].1[1].wrapping_add(0x10));
        }
        for w in blocks.windows(2) {
            assert_eq!(w[1].1[7], w[0].1[7].wrapping_add(2));
        }
    }

    /// When each kick begins, in song ms: the first loud sample after at
    /// least 0.1 s of quiet.
    fn onsets(signal: impl Iterator<Item = (f64, f32)>) -> Vec<f64> {
        let (mut quiet_since, mut out) = (f64::MIN, Vec::new());
        for (ms, v) in signal {
            if v.abs() > 0.1 {
                if ms - quiet_since > 100.0 {
                    out.push(ms);
                }
                quiet_since = ms;
            }
        }
        out
    }

    #[test]
    fn a_kick_comes_at_the_same_moment_as_over_the_cable() {
        // Every 0.4 s, 70 Hz for 60 ms.
        let song: Vec<f32> = (0..HAPTIC_RATE as usize * 3)
            .map(|i| {
                let t = i as f32 / HAPTIC_RATE as f32;
                let on = t > 0.2 && (t - 0.2) % 0.4 < 0.06;
                if on { 0.8 * (t * 70.0 * std::f32::consts::TAU).sin() } else { 0.0 }
            })
            .collect();
        // The cable: blocks of 10 ms with the time they're played at.
        let t0 = 1_000_000_000;
        let (_, core) = crate::player::test_playing(&song, t0);
        let mut buf = vec![0.0f32; 480 * 2];
        let mut usb = Vec::new();
        for i in 0..250 {
            core.lock().render(&mut buf, 2, 0, 1, t0 + i * 10_000_000);
            usb.extend(buf.chunks(2).enumerate().map(|(k, f)| ((i * 10) as f64 + k as f64 / 48.0, f[0])));
        }
        let usb = onsets(usb.into_iter());

        let start = now_ns() + 50_000_000;
        let (shared, core) = crate::player::test_playing(&song, start);
        let log = Log::default();
        let l2 = log.clone();
        let out = BtOutput::with(Packets::default(), shared, core, TestHandle::default(), move |r| {
            l2.lock().push((now_ns(), r.to_vec()));
            true
        });
        out.set_fast(true);
        std::thread::sleep(Duration::from_millis(2600));
        drop(out);
        let cfg = BtConfig::default();
        let log = log.lock();
        let bt = onsets(log.iter().skip(cfg.lead + 1).flat_map(|(sent, r)| {
            let felt = sent + cfg.lead_ns() as u64 + DELAY_NS;
            let ms = (felt as f64 - start as f64) * 1e-6;
            (0..cfg.frames * FRAME).map(move |i| (ms + i as f64 / 3.0, r[10 + i * 2] as i8 as f32 / 127.0))
        }));
        let mut errors: Vec<f64> = bt
            .iter()
            .filter_map(|b| usb.iter().map(|u| b - u).min_by(|a, b| a.abs().total_cmp(&b.abs())))
            .collect();
        errors.sort_by(f64::total_cmp);
        assert!(errors.len() >= 5, "{bt:?} {usb:?}");
        // The middle one, so that a busy Mac doesn't fail the test.
        let typical = errors[errors.len() / 2];
        assert!(typical.abs() < 1.5, "{errors:.2?}");
    }

    #[test]
    fn a_dead_link_is_reported() {
        let (shared, core) = test_core();
        let out = BtOutput::with(
            Packets::default(),
            shared,
            core,
            TestHandle::default(),
            |_| false,
        );
        assert!(!out.failed());
        out.send(&OutputState::audio_haptics());
        std::thread::sleep(Duration::from_millis(60));
        assert!(out.failed());
    }
}
