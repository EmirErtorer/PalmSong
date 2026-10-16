//! Where audio comes from. Playback only talks to [`AudioSource`], so a live
//! capture source (Core Audio process tap, with an optional delay for game
//! lookahead) can be added next to [`LocalFileSource`] without touching the
//! player.

use std::path::{Path, PathBuf};

use crate::decode::{DecodeError, FileDecoder};

#[derive(Clone, Debug)]
pub struct SourceInfo {
    pub sample_rate: u32,
    /// Seconds, if known.
    pub duration: Option<f64>,
    pub seekable: bool,
    /// Whether the full signal is known ahead (enables pre-analysis).
    pub known_in_advance: bool,
}

pub trait AudioSource: Send {
    fn info(&self) -> SourceInfo;

    /// Next block as two interleaved stereo buffers at `info().sample_rate`:
    /// the music mix and the haptic feed (which keeps LFE). `None` = end.
    fn read(
        &mut self,
        music: &mut Vec<f32>,
        haptic: &mut Vec<f32>,
    ) -> Result<Option<usize>, DecodeError>;

    /// Seek to `secs` (source time). Returns the time actually reached.
    fn seek(&mut self, secs: f64) -> Result<f64, DecodeError>;
}

/// A local file, optionally limited to a range (a cue-sheet track).
pub struct LocalFileSource {
    dec: FileDecoder,
    path: PathBuf,
    start: f64,
    end: Option<f64>,
    pos_frames: u64,
}

impl LocalFileSource {
    pub fn open(path: &Path) -> Result<LocalFileSource, DecodeError> {
        Self::open_range(path, 0.0, None)
    }

    pub fn open_range(
        path: &Path,
        start: f64,
        end: Option<f64>,
    ) -> Result<LocalFileSource, DecodeError> {
        let mut dec = FileDecoder::open(path)?;
        let mut pos_frames = 0;
        if start > 0.0 {
            pos_frames = dec.seek(start)?;
        }
        Ok(LocalFileSource {
            dec,
            path: path.to_path_buf(),
            start,
            end,
            pos_frames,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn decoder(&self) -> &FileDecoder {
        &self.dec
    }
}

impl AudioSource for LocalFileSource {
    fn info(&self) -> SourceInfo {
        let full = self.dec.info.duration_secs();
        SourceInfo {
            sample_rate: self.dec.info.sample_rate,
            duration: self.end.or(full),
            seekable: true,
            known_in_advance: true,
        }
    }

    fn read(
        &mut self,
        music: &mut Vec<f32>,
        haptic: &mut Vec<f32>,
    ) -> Result<Option<usize>, DecodeError> {
        let Some(mut n) = self.dec.next_stereo(music, haptic)? else {
            return Ok(None);
        };
        if let Some(end) = self.end {
            let end_frame = (end * self.dec.info.sample_rate as f64).round() as u64;
            if self.pos_frames >= end_frame {
                return Ok(None);
            }
            let left = (end_frame - self.pos_frames) as usize;
            if n > left {
                n = left;
                music.truncate(n * 2);
                haptic.truncate(n * 2);
            }
        }
        self.pos_frames += n as u64;
        Ok(Some(n))
    }

    fn seek(&mut self, secs: f64) -> Result<f64, DecodeError> {
        let target = secs.max(self.start);
        let target = match self.end {
            Some(e) => target.min(e),
            None => target,
        };
        self.pos_frames = self.dec.seek(target)?;
        Ok(self.pos_frames as f64 / self.dec.info.sample_rate as f64)
    }
}

/// A click track for latency calibration: a kick (felt) with a short click
/// on top (heard), accent on the first beat of each bar.
pub struct ClickSource {
    pos: u64,
    bpm: f64,
    len: u64,
}

impl ClickSource {
    pub const RATE: u32 = 48_000;

    pub fn new(bpm: f64, secs: f64) -> ClickSource {
        ClickSource {
            pos: 0,
            bpm: bpm.clamp(40.0, 240.0),
            len: (secs * Self::RATE as f64) as u64,
        }
    }

    /// Beat times (s) within the track, for judging taps.
    pub fn beat_period(&self) -> f64 {
        60.0 / self.bpm
    }

    fn sample(&self, frame: u64) -> f32 {
        let t_abs = frame as f64 / Self::RATE as f64;
        let period = 60.0 / self.bpm;
        let beat = (t_abs / period).floor();
        let t = t_abs - beat * period;
        if t > 0.2 {
            return 0.0;
        }
        let accent = if (beat as i64) % 4 == 0 { 1.0 } else { 0.75 };
        // Kick: pitch falls 110 -> 45 Hz, phase integrated analytically.
        let phase = std::f64::consts::TAU * (45.0 * t + 65.0 * 0.03 * (1.0 - (-t / 0.03).exp()));
        let kick = phase.sin() * (-t / 0.055).exp() * (1.0 - (-t / 0.001).exp());
        let click = if t < 0.004 {
            (std::f64::consts::TAU * 2000.0 * t).sin() * 0.45 * (1.0 - t / 0.004)
        } else {
            0.0
        };
        ((kick * 0.8 + click) * accent) as f32
    }
}

impl AudioSource for ClickSource {
    fn info(&self) -> SourceInfo {
        SourceInfo {
            sample_rate: Self::RATE,
            duration: Some(self.len as f64 / Self::RATE as f64),
            seekable: true,
            known_in_advance: true,
        }
    }

    fn read(
        &mut self,
        music: &mut Vec<f32>,
        haptic: &mut Vec<f32>,
    ) -> Result<Option<usize>, DecodeError> {
        if self.pos >= self.len {
            return Ok(None);
        }
        let n = 1024.min(self.len - self.pos) as usize;
        music.clear();
        for i in 0..n {
            let s = self.sample(self.pos + i as u64);
            music.extend_from_slice(&[s, s]);
        }
        haptic.clone_from(music);
        self.pos += n as u64;
        Ok(Some(n))
    }

    fn seek(&mut self, secs: f64) -> Result<f64, DecodeError> {
        self.pos = ((secs.max(0.0)) * Self::RATE as f64) as u64;
        Ok(self.pos as f64 / Self::RATE as f64)
    }
}
