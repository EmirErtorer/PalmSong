//! The music output: the master clock.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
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

pub struct MusicOutput {
    _stream: cpal::Stream,
    pub rate: u32,
    pub device_name: String,
}

pub(super) fn start_music(shared: Arc<Shared>, cons: Consumer<f32>, rate: u32) -> anyhow::Result<MusicOutput> {
    let host = cpal::default_host();
    let dev = music_device(&host).ok_or_else(|| anyhow::anyhow!("no audio output device"))?;
    let device_name = dev.description().map(|d| d.name().to_string()).unwrap_or_default();
    let cfg = cpal::StreamConfig { channels: 2, sample_rate: rate, buffer_size: cpal::BufferSize::Default };
    let mut cb = MusicCallback::new(cons, shared, rate);
    let stream = dev.build_output_stream::<f32, _, _>(
        cfg,
        move |data: &mut [f32], info: &cpal::OutputCallbackInfo| {
            cb.render(data, crate::clock::heard_at_ns(info));
        },
        |e| log::error!("music stream error: {e}"),
        None,
    )?;
    stream.play()?;
    Ok(MusicOutput { _stream: stream, rate, device_name })
}
