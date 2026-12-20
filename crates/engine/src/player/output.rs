//! The music output: the master clock.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use cpal::ErrorKind;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use parking_lot::Mutex;
use rtrb::Consumer;

use super::feeder::film_silent;
use super::{Live, PlayState, Shared};
use crate::dsp::{Fade, soft_clip};

pub(super) struct MusicCallback {
    cons: Consumer<f32>,
    shared: Arc<Shared>,
    my_gen: u32,
    frames: u64,
    fade: Fade,
    channels: usize,
    rate: f64,
}

pub(super) fn drain(cons: &mut Consumer<f32>) {
    let n = cons.slots();
    if n > 0
        && let Ok(chunk) = cons.read_chunk(n)
    {
        chunk.commit_all();
    }
}

impl MusicCallback {
    pub(super) fn new(cons: Consumer<f32>, shared: Arc<Shared>, rate: u32) -> MusicCallback {
        let fade = Fade::new(rate as f32, 0.025);
        MusicCallback { cons, shared, my_gen: u32::MAX, frames: 0, fade, channels: 2, rate: rate as f64 }
    }

    pub(super) fn render(&mut self, data: &mut [f32], playback_ns: u64) {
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
        sh.clock.publish(base + start as f64 / self.rate * sh.clock.speed.get(), playback_ns, running);
        sh.meters.music_l.set(pl);
        sh.meters.music_r.set(pr);
        sh.music_silent.store(self.fade.is_silent(), Ordering::Release);
        if eof && self.cons.slots() == 0 && playing && self.frames > 0 {
            sh.ended.store(true, Ordering::Release);
        }
    }
}

/// Pick the music output: the system default, unless that is the
/// controller itself (then the first other output).
pub(super) fn music_device(host: &cpal::Host) -> Option<cpal::Device> {
    let is_ctrl = |d: &cpal::Device| d.description().map(|x| is_controller_name(x.name())).unwrap_or(false);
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

/// Checks of one second without a sound block before the output counts as dead.
const QUIET_CHECKS: u32 = 3;

/// Whether a stream goes on after this error: a hiccup, or news about it.
pub(crate) fn passing(e: &cpal::Error) -> bool {
    matches!(e.kind(), ErrorKind::Xrun | ErrorKind::DeviceChanged | ErrorKind::RealtimeDenied)
}

/// The music output. It's asked for sound all the time, also when nothing plays, so one that goes
/// quiet has died (its device is gone, or the sound server started again) and is opened anew.
pub(super) struct MusicOutput {
    callback: Arc<Mutex<MusicCallback>>,
    shared: Arc<Shared>,
    rate: u32,
    device: Arc<Mutex<Option<String>>>,
}

impl MusicOutput {
    pub(super) fn new(shared: Arc<Shared>, cons: Consumer<f32>, rate: u32) -> MusicOutput {
        let callback = Arc::new(Mutex::new(MusicCallback::new(cons, shared.clone(), rate)));
        MusicOutput { callback, shared, rate, device: Arc::default() }
    }

    /// The name of the device it plays on, kept up to date.
    pub(super) fn device(&self) -> Arc<Mutex<Option<String>>> {
        self.device.clone()
    }

    pub(super) fn open(&self) -> Option<cpal::Stream> {
        match self.start() {
            Ok((stream, name)) => {
                *self.device.lock() = Some(name);
                Some(stream)
            }
            Err(e) => {
                log::error!("music output failed: {e}");
                *self.device.lock() = None;
                None
            }
        }
    }

    fn start(&self) -> anyhow::Result<(cpal::Stream, String)> {
        let dev = music_device(&cpal::default_host()).ok_or_else(|| anyhow::anyhow!("no audio output device"))?;
        let name = dev.description().map(|d| d.name().to_string()).unwrap_or_default();
        let cfg = cpal::StreamConfig { channels: 2, sample_rate: self.rate, buffer_size: cpal::BufferSize::Default };
        let cb = self.callback.clone();
        let stream = dev.build_output_stream::<f32, _, _>(
            cfg,
            move |data: &mut [f32], info: &cpal::OutputCallbackInfo| match cb.try_lock() {
                Some(mut cb) => cb.render(data, crate::clock::heard_at_ns(info)),
                // The stream before this one is on its way out.
                None => data.fill(0.0),
            },
            |e| if passing(&e) { log::info!("music stream: {e}") } else { log::error!("music stream error: {e}") },
            None,
        )?;
        stream.play()?;
        Ok((stream, name))
    }

    /// Watches the output until `stop`. `reopened` runs after a new one has started.
    pub(super) fn keep(&self, mut stream: Option<cpal::Stream>, stop: &AtomicBool, reopened: impl Fn()) {
        let blocks = || self.shared.stats.music_callbacks.load(Ordering::Relaxed);
        let (mut before, mut quiet) = (blocks(), 0);
        while !stop.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_secs(1));
            let now = blocks();
            quiet = if now == before { quiet + 1 } else { 0 };
            before = now;
            if quiet < QUIET_CHECKS {
                continue;
            }
            quiet = 0;
            log::warn!("the music output went quiet: opening it again");
            drop(stream.take());
            stream = self.open();
            if stream.is_some() {
                reopened();
            }
        }
    }
}
