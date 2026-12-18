//! The feeder: decodes the songs and keeps both rings full.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, select};
use rtrb::Producer;

use super::{HAPTIC_RATE, Live, PlayState, Shared};
use crate::analysis::{Analysis, Onset};
use crate::listen::{Feed, HeldSource};
use crate::live::Ear;
use crate::resample::StreamResampler;
use crate::source::AudioSource;
use crate::stretch::Stretch;

pub(super) const FIFO_FRAMES: usize = 8192;

pub(super) enum FeederCmd {
    Load { source: Box<dyn AudioSource>, start: f64, play: bool },
    Seek(f64),
    Speed(f64),
    Play,
    Pause,
    Stop,
    Listen { feed: Feed, held: bool },
    StopListening,
}

pub(super) struct Feeder {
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
    pub(super) fn new(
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
            let ok =
                self.wait(|s| s.music_silent.load(Ordering::Acquire) && s.haptic_silent.load(Ordering::Acquire), 120);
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
        let acked =
            self.wait(|s| s.music_ack.load(Ordering::Acquire) == g && s.haptic_ack.load(Ordering::Acquire) == g, 400);
        if !acked {
            log::warn!("output callbacks did not acknowledge the flush");
        }
        // Pre-fill ~150 ms so playback starts without an underrun.
        let t0 = Instant::now();
        while self.music.slots() > self.music.buffer().capacity() * 7 / 10 && t0.elapsed() < Duration::from_millis(200)
        {
            if !self.fill_once() {
                break;
            }
        }
        if self.source.is_some() {
            sh.set_state(if play { PlayState::Playing } else { PlayState::Paused });
        }
    }

    /// Push pending data; read one more source block if all was pushed.
    /// Returns false when there is nothing more to do right now.
    fn fill_once(&mut self) -> bool {
        // Flush what is pending first.
        if self.pm_off < self.pend_music.len() || self.ph_off < self.pend_haptic.len() {
            let mut progressed = false;
            if self.pm_off < self.pend_music.len() {
                let (done, _) = self.music.push_partial_slice(&self.pend_music[self.pm_off..]);
                self.pm_off += done.len();
                progressed |= !done.is_empty();
            }
            if self.ph_off < self.pend_haptic.len() {
                let (done, _) = self.haptic.push_partial_slice(&self.pend_haptic[self.ph_off..]);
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
        let (done, _) = self.haptic.push_partial_slice(&self.pend_haptic[..self.pend_haptic.len().min(room & !1)]);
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

    pub(super) fn run(mut self, rx: Receiver<FeederCmd>) {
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
                    FeederCmd::Load { source, start, play } => {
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

/// Debug builds started with PALMSONG_FILM play to nobody: everything moves
/// as usual but the speakers stay quiet, for recording the README clips.
pub(super) fn film_silent() -> bool {
    #[cfg(debug_assertions)]
    {
        static ON: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| std::env::var_os("PALMSONG_FILM").is_some());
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
