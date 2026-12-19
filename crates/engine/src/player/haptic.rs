//! The haptic side: follows the music's clock and feels what's heard.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use rtrb::{Consumer, RingBuffer};

use super::feeder::FIFO_FRAMES;
use super::output::drain;
use super::{Fx, HAPTIC_RATE, Live, PlayState, Shared};
use crate::analysis::{Analysis, Onset};
use crate::clock::now_ns;
use crate::dsp::Fade;
use crate::feel::{FeelEngine, FeelMeters};
use crate::tick::Ticker;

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

/// Consumes the haptic ring in step with the music clock and renders the actuator signal. The
/// controller callback and the virtual sink share it behind a mutex they only ever `try_lock`.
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
    ticker: Ticker,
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
    pub(super) fn new(cons: Consumer<f32>, hits: Consumer<Onset>, shared: Arc<Shared>) -> HapticCore {
        let (fx_p, fx) = RingBuffer::<Fx>::new(64);
        *shared.fx.lock() = Some(fx_p);
        HapticCore {
            fx,
            ticker: Ticker::new(),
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

    /// Live and direct: where the read head should be, from where the sound heard at this
    /// buffer's time is. It can't be past the data, so it stays only as far behind as this output
    /// turned out to need. Returns true if that changed.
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
        self.shared.live_late_ms.set((self.behind / HAPTIC_RATE as f64 * 1000.0) as f32);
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
    pub fn render(&mut self, out: &mut [f32], channels: usize, ch_l: usize, ch_r: usize, playback_ns: u64) {
        self.render_music(out, channels, ch_l, ch_r, playback_ns);
        // Without a controller they would be lost before its stream has started.
        if self.shared.controller_active.load(Ordering::Acquire) {
            self.ticker.mix(&self.shared.ticks, out, channels, [ch_l, ch_r]);
        }
    }

    fn render_music(&mut self, out: &mut [f32], channels: usize, ch_l: usize, ch_r: usize, playback_ns: u64) {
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
        self.feel.set_game_bed(sh.game_bed.get());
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
            if live == Live::Direct && playing && self.stay_behind(&mut desired, frames, since < LIVE_LATE_NS) {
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
                    [x0[0] + (x1[0] - x0[0]) * frac, x0[1] + (x1[1] - x0[1]) * frac]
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
        sh.haptic_silent.store(self.feel.fade.is_silent(), Ordering::Release);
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
pub(super) fn virtual_sink(core: HapticCoreHandle, shared: Arc<Shared>, stop: Arc<AtomicBool>) {
    let mut buf = vec![0.0f32; 4096 * 2];
    let mut last = Instant::now();
    let mut carry = 0.0f64;
    while !stop.load(Ordering::Relaxed) {
        // Nothing to feel: only look now and then whether that changed.
        let still =
            shared.state() != PlayState::Playing && shared.meters.out_l.get().max(shared.meters.out_r.get()) < 1e-4;
        std::thread::sleep(Duration::from_millis(if still { 20 } else { 5 }));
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
    use super::super::feeder::{Feeder, FeederCmd};
    use super::super::output::MusicCallback;
    use super::*;
    use crate::source::AudioSource;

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

    /// Drives a music callback and the haptic core by hand: the read head must lock onto the
    /// music clock though the "controller" runs 300 ppm fast.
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
        let mut music_cb = MusicCallback::new(mc, shared.clone(), rate);
        let (hits, heard) = RingBuffer::new(16);
        let mut core = HapticCore::new(hc, heard, shared.clone());
        let (tx, rx) = crossbeam_channel::unbounded();
        let feeder = Feeder::new(shared.clone(), mp, hp, hits, rate);
        let handle = std::thread::spawn(move || feeder.run(rx));
        tx.send(FeederCmd::Load { source: Box::new(Pulses { pos: 0, len: 44_100 * 6 }), start: 0.0, play: true })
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

    /// Live sound without devices, in real time: a capture of 128 frames at a time, 12 ms before
    /// they're heard, and an output that takes 512 frames `lead` ms ahead. A short burst every
    /// 250 ms. Returns how late each felt burst came (ms).
    fn live_lateness(lead: u64, held: bool, pause: std::ops::Range<u64>) -> (Vec<f64>, Arc<Shared>) {
        use crate::listen::test_capture;
        const MS: u64 = 1_000_000;
        let shared = Arc::new(Shared::new());
        let (mp, mc) = RingBuffer::<f32>::new(48_000);
        let (hp, hc) = RingBuffer::<f32>::new(48_000 * 6);
        let (hits, heard) = RingBuffer::new(64);
        let mut core = HapticCore::new(hc, heard, shared.clone());
        let mut music_cb = MusicCallback::new(mc, shared.clone(), 48_000);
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
                        let x =
                            if on { (std::f32::consts::TAU * 100.0 * n as f32 / 48_000.0).sin() * 0.5 } else { 0.0 };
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
        let heard: Vec<u64> =
            if held { begins(false) } else { (0..14).map(|i| start + i * 250 * MS + 12 * MS).collect() };
        let late = begins(true)
            .iter()
            .filter(|t| **t > start + 1000 * MS)
            .filter_map(|t| {
                heard.iter().map(|h| (*t as f64 - *h as f64) / 1e6).min_by(|a, b| a.abs().total_cmp(&b.abs()))
            })
            .collect();
        (late, shared)
    }

    fn assert_steady(late: &[f64], least: usize, most_ms: f64) {
        assert!(late.len() >= least, "{late:?}");
        let (lo, hi) = late.iter().fold((f64::MAX, f64::MIN), |(a, b), x| (a.min(*x), b.max(*x)));
        // The actuators' filters take a few milliseconds to react.
        assert!(lo > -1.0 && hi < most_ms, "{late:?}");
    }

    #[test]
    fn live_sound_is_felt_soon_after_its_heard() {
        // A cable: the data is needed (22 + 11 - 12 = 21 ms) after that.
        let (late, shared) = live_lateness(22, false, 0..0);
        assert_steady(&late, 8, 40.0);
        assert!((18.0..35.0).contains(&shared.live_late_ms.get()), "{}", shared.live_late_ms.get());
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
            tx.push(Onset { time: i as f64, strength: 1.0, kinds: 1, low: 1.0, mid: 0.0, high: 0.0, pan: 0.0 })
                .unwrap();
            c.hear_hits();
        }
        assert!(c.heard.onsets.len() <= LIVE_HITS && c.heard.onsets.capacity() == LIVE_HITS);
        assert_eq!(c.heard.onsets.last().unwrap().time, 499.0);
    }
}
