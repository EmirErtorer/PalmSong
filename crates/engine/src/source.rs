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
