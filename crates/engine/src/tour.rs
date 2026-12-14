//! The touch tour: each kind of instrument on its own, to learn how it feels.
//!
//! A few notes or hits per instrument go through the same haptics as a song
//! in Song mode, so they feel like the real thing. There's no sound.

use serde::{Deserialize, Serialize};

use crate::analysis::{HAT, KICK, Onset, SNARE};
use crate::feel::{FeelEngine, FeelMode, FeelParams, SongParams};
use crate::song::{BASS_RATE, BEAT, Melody, Note, SONG_VERSION, SongMap};

const RATE: f64 = 48_000.0;
const BLOCK: usize = 480;
/// On its own each one may be a bit stronger than in a song.
const GAIN: f32 = 1.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Instrument {
    Kick,
    Snare,
    Hat,
    Bass,
    Voice,
    Melody,
}

impl Instrument {
    pub const ALL: [Instrument; 6] = [
        Instrument::Kick,
        Instrument::Snare,
        Instrument::Hat,
        Instrument::Bass,
        Instrument::Voice,
        Instrument::Melody,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Instrument::Kick => "kick",
            Instrument::Snare => "snare",
            Instrument::Hat => "hat",
            Instrument::Bass => "bass",
            Instrument::Voice => "voice",
            Instrument::Melody => "melody",
        }
    }

    fn song(self) -> SongMap {
        match self {
            Instrument::Kick => empty(2.4).hits(KICK, &[0.1, 0.6, 1.1, 1.6]),
            Instrument::Snare => empty(2.4).hits(SNARE, &[0.1, 0.7, 1.3, 1.5]),
            Instrument::Hat => {
                empty(2.2).hits(HAT, &[0.1, 0.35, 0.6, 0.85, 1.1, 1.35, 1.6])
            }
            // Low, higher, and back.
            Instrument::Bass => empty(2.8).bass(&[(0.1, 0.7, 41.0), (0.8, 1.4, 55.0), (1.5, 2.5, 41.0)]),
            // Long notes that go up and come down again.
            Instrument::Voice => empty(3.4).voice(&[
                (0.1, 0.8, 57.0),
                (0.8, 1.5, 62.0),
                (1.5, 2.3, 69.0),
                (2.3, 3.1, 60.0),
            ]),
            // Short ones, like on a guitar or piano.
            Instrument::Melody => empty(2.6).instrument(&[
                (0.1, 0.35, 57.0),
                (0.4, 0.65, 61.0),
                (0.7, 0.95, 64.0),
                (1.0, 1.25, 69.0),
                (1.3, 1.55, 64.0),
                (1.6, 2.2, 57.0),
            ]),
        }
    }
}

/// How it feels, for the two sides of the controller (48 kHz).
pub fn render(what: Instrument, user: &FeelParams) -> Vec<[f32; 2]> {
    let p = FeelParams {
        mode: FeelMode::Song,
        song: SongParams {
            rich: true,
            melody_hand: user.song.melody_hand,
            ..SongParams::default()
        },
        ..*user
    };
    let song = what.song();
    let mut e = FeelEngine::new();
    e.open();
    let blocks = (song.duration * RATE) as usize / BLOCK;
    let silence = [[0.0f32; 2]; BLOCK];
    let mut out = vec![[0.0f32; 2]; blocks * BLOCK];
    for (k, o) in out.chunks_mut(BLOCK).enumerate() {
        e.process(&silence, o, (k * BLOCK) as f64 / RATE, &p, None, Some(&song));
    }
    out.iter_mut().flatten().for_each(|x| *x = (*x * GAIN).clamp(-1.0, 1.0));
    out
}

/// The strength over time, 100 values per second, to draw it.
pub fn envelope(samples: &[[f32; 2]]) -> [Vec<f32>; 2] {
    [0, 1].map(|side| {
        samples
            .chunks(BLOCK)
            .map(|b| b.iter().fold(0.0f32, |m, s| m.max(s[side].abs())))
            .collect()
    })
}

fn empty(secs: f64) -> SongMap {
    SongMap {
        version: SONG_VERSION,
        duration: secs,
        melody: Melody::default(),
        instrument: Melody::default(),
        bass: Vec::new(),
        bass_scale: 0.3,
        bass_loudness: 0.1,
        drums: Vec::new(),
        activity: Default::default(),
        stem_loudness: [0.0; 4],
        build_secs: 0.0,
        syllables: Vec::new(),
    }
}

fn line(secs: f64, notes: &[(f64, f64, f32)]) -> Melody {
    let frames = (secs * 100.0) as usize;
    let mut m = Melody {
        midi: vec![0.0; frames],
        level: vec![0.0; frames],
        notes: Vec::new(),
        low: f32::MAX,
        high: 0.0,
    };
    for &(start, end, midi) in notes {
        for f in (start * 100.0) as usize..((end * 100.0) as usize).min(frames) {
            m.midi[f] = midi;
            m.level[f] = 1.0;
        }
        m.notes.push(Note { start, end, midi, level: 1.0, attack: true });
        m.low = m.low.min(midi);
        m.high = m.high.max(midi);
    }
    m
}

impl SongMap {
    fn hits(mut self, kind: u8, times: &[f64]) -> SongMap {
        self.drums = times
            .iter()
            .map(|&time| Onset {
                time,
                strength: 1.0,
                kinds: kind | BEAT,
                low: 1.0,
                mid: 1.0,
                high: 1.0,
                pan: 0.0,
            })
            .collect();
        self
    }

    fn bass(mut self, notes: &[(f64, f64, f32)]) -> SongMap {
        self.bass = vec![0; (self.duration * BASS_RATE as f64) as usize];
        for &(start, end, hz) in notes {
            let len = ((end - start) * BASS_RATE as f64) as usize;
            let from = (start * BASS_RATE as f64) as usize;
            for i in 0..len {
                let t = i as f32 / BASS_RATE as f32;
                // Plucked: a quick start that fades, and a clean end.
                let gain = (t / 0.01).min(1.0)
                    * (-t * 1.2).exp()
                    * ((len - i) as f32 / BASS_RATE as f32 / 0.03).min(1.0);
                let s = (std::f32::consts::TAU * hz * t).sin() * gain;
                self.bass[from + i] = (s * 32_000.0) as i16;
            }
        }
        self
    }

    fn voice(mut self, notes: &[(f64, f64, f32)]) -> SongMap {
        self.melody = line(self.duration, notes);
        self
    }

    fn instrument(mut self, notes: &[(f64, f64, f32)]) -> SongMap {
        self.instrument = line(self.duration, notes);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feel::Hand;

    fn peaks(what: Instrument, p: &FeelParams) -> [f32; 2] {
        envelope(&render(what, p)).map(|e| e.into_iter().fold(0.0, f32::max))
    }

    #[test]
    fn everything_can_be_felt_and_ends_quietly() {
        let p = FeelParams::default();
        for i in Instrument::ALL {
            let out = render(i, &p);
            let [l, r] = peaks(i, &p);
            println!("{:7} left {l:.2} right {r:.2}", i.name());
            assert!(l.max(r) > 0.15, "{i:?}: {l} {r}");
            assert!(l.max(r) <= 1.0);
            let end = &out[out.len() - 480..];
            assert!(end.iter().flatten().all(|x| x.abs() < 0.02), "{i:?} is cut off");
        }
    }

    #[test]
    fn follows_the_strength_and_the_hand() {
        let mut p = FeelParams::default();
        let [l, r] = peaks(Instrument::Voice, &p);
        assert!(r > l * 2.0);
        p.song.melody_hand = Hand::Left;
        let [l2, r2] = peaks(Instrument::Voice, &p);
        assert!(l2 > r2 * 2.0);
        p.master = 0.0;
        assert_eq!(peaks(Instrument::Kick, &p), [0.0, 0.0]);
    }
}
