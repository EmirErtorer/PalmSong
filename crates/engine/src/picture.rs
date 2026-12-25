//! What the UI needs to draw a song: its notes, drum hits, beats and the
//! shape of its bass, in track time. Built from the song map when the song
//! is prepared, otherwise from the beat analysis alone (no notes then).

use serde::Serialize;

use crate::analysis::Analysis;
use crate::song::{BASS_RATE, Melody, SongMap};

/// Envelope rate sent to the UI.
pub const PICTURE_RATE: f32 = 50.0;

#[derive(Clone, Debug, Default, Serialize)]
pub struct Picture {
    pub duration: f64,
    /// Sung notes: start, end, MIDI pitch, 0..1 level.
    pub voice: Vec<[f32; 4]>,
    /// The lead line of the other instruments, same layout.
    pub instrument: Vec<[f32; 4]>,
    /// The singer's usual range (MIDI), for scaling the picture.
    pub voice_range: [f32; 2],
    pub instrument_range: [f32; 2],
    /// Drum hits: time, KICK | SNARE | HAT flags and 0..1 strength.
    pub drums: Vec<(f32, u8, f32)>,
    pub beats: Vec<f32>,
    pub downbeats: Vec<f32>,
    /// 0..255 at `PICTURE_RATE`: how much bass is playing.
    pub bass: Vec<u8>,
    /// Sections: start, end, 0..1 energy.
    pub sections: Vec<[f32; 3]>,
    /// Whether notes are known (the song was prepared).
    pub has_notes: bool,
    /// What happens that the words don't say (see `captions`).
    pub captions: Vec<crate::captions::Caption>,
}

fn notes(m: &Melody, offset: f64) -> Vec<[f32; 4]> {
    m.notes.iter().map(|n| [(n.start - offset) as f32, (n.end - offset) as f32, n.midi, n.level]).collect()
}

/// Peak of each `step`-frame window, as 0..255.
fn envelope(src: impl Iterator<Item = f32>, step: usize) -> Vec<u8> {
    let v: Vec<f32> = src.collect();
    v.chunks(step.max(1)).map(|c| (c.iter().cloned().fold(0.0, f32::max).clamp(0.0, 1.0) * 255.0) as u8).collect()
}

/// How loud the bass itself is, against the loudest it gets.
fn bass_levels(bass: &[i16], offset: f64) -> Vec<u8> {
    let step = (BASS_RATE as f32 / PICTURE_RATE).round() as usize;
    let skip = (offset * BASS_RATE as f64).max(0.0) as usize;
    let bass = bass.get(skip..).unwrap_or(&[]);
    // Two steps at a time, so that a low note's own waves don't show.
    let levels: Vec<f32> = (0..bass.len().div_ceil(step))
        .map(|i| &bass[(i * step).saturating_sub(step / 2)..(i * step + step * 3 / 2).min(bass.len())])
        .map(|c| (c.iter().map(|&x| (x as f32).powi(2)).sum::<f32>() / c.len() as f32).sqrt())
        .collect();
    let loudest = crate::stats::percentile(&levels, 0.995).max(1.0);
    levels.iter().map(|v| ((v / loudest).min(1.0) * 255.0) as u8).collect()
}

pub fn build(map: Option<&SongMap>, analysis: Option<&Analysis>, offset: f64) -> Option<Picture> {
    if map.is_none() && analysis.is_none() {
        return None;
    }
    let t = |x: f64| (x - offset) as f32;
    let mut p = Picture::default();
    if let Some(a) = analysis {
        p.duration = a.duration - offset;
        p.beats = a.beats.iter().map(|&b| t(b)).collect();
        p.downbeats = a.downbeats.iter().map(|&b| t(b)).collect();
        p.sections = a.sections.iter().map(|s| [t(s.start), t(s.end), s.energy]).collect();
        p.drums = a.onsets.iter().filter(|o| o.kinds != 0).map(|o| (t(o.time), o.kinds, o.strength)).collect();
        // Skip leading frames so the envelope starts at track time 0.
        let rate = a.env_rate.max(1.0);
        let skip = (offset * rate as f64).max(0.0) as usize;
        p.bass = envelope(a.bass.iter().skip(skip).cloned(), (rate / PICTURE_RATE).round() as usize);
    }
    if let Some(m) = map {
        p.duration = m.duration - offset;
        p.has_notes = true;
        p.voice = notes(&m.melody, offset);
        p.instrument = notes(&m.instrument, offset);
        p.voice_range = [m.melody.low, m.melody.high];
        p.instrument_range = [m.instrument.low, m.instrument.high];
        // The drum stem's own hits beat the full mix's guesses.
        p.drums = m.drums.iter().map(|o| (t(o.time), o.kinds, o.strength)).collect();
        p.bass = bass_levels(&m.bass, offset);
    }
    p.captions = crate::captions::build(map, analysis, offset);
    Some(p)
}
