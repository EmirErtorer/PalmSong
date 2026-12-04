//! Play along: judging presses, and learning when somebody presses.
//!
//! Two things make it forgiving. The windows are wide, and wider the easier
//! the difficulty. And the timing is learned while playing: everyone presses
//! a little early or late, and wireless headphones add to it. `Timing` finds
//! the usual difference and takes it out.

use std::collections::VecDeque;

use serde::Serialize;

use crate::chart::{Difficulty, LANES, Note};

/// How far off a press may be, in seconds.
#[derive(Clone, Copy, Debug)]
pub struct Windows {
    pub perfect: f64,
    pub great: f64,
    pub good: f64,
}

pub fn windows(d: Difficulty) -> Windows {
    let (perfect, great, good) = match d {
        Difficulty::Easy => (0.075, 0.135, 0.200),
        Difficulty::Medium => (0.065, 0.120, 0.175),
        Difficulty::Hard => (0.055, 0.100, 0.150),
        Difficulty::Expert => (0.045, 0.085, 0.130),
    };
    Windows { perfect, great, good }
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Judgment {
    Perfect,
    Great,
    Good,
    Miss,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum NoteState {
    Pending,
    Hit(Judgment),
    Holding,
    Done,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Hit {
    pub index: usize,
    pub lane: u8,
    pub judgment: Judgment,
    /// Press time minus note time (ms); positive = late.
    pub error_ms: f32,
}

#[derive(Clone, Debug, Serialize, Default)]
pub struct Score {
    pub score: u64,
    pub combo: u32,
    pub max_combo: u32,
    pub perfect: u32,
    pub great: u32,
    pub good: u32,
    pub miss: u32,
    pub hold_ticks: u32,
    pub multiplier: u32,
    /// 0..1: Perfect 1, Great 0.8, Good 0.5.
    pub accuracy: f32,
}

pub struct Judge {
    pub notes: Vec<Note>,
    state: Vec<NoteState>,
    first_open: usize,
    windows: Windows,
    pub score: Score,
    /// Hold note being held per lane, and the last tick time.
    holding: [Option<(usize, f64)>; LANES],
    /// Hold ticks already credited per note.
    hold_credit: Vec<u32>,
}

impl Judge {
    pub fn new(notes: Vec<Note>, windows: Windows) -> Judge {
        let n = notes.len();
        Judge {
            notes,
            state: vec![NoteState::Pending; n],
            first_open: 0,
            windows,
            score: Score {
                multiplier: 1,
                ..Default::default()
            },
            holding: [None; LANES],
            hold_credit: vec![0; n],
        }
    }

    fn update_derived(&mut self) {
        let s = &mut self.score;
        s.multiplier = 1 + (s.combo / 10).min(3);
        let judged = s.perfect + s.great + s.good + s.miss;
        s.accuracy = if judged == 0 {
            1.0
        } else {
            (s.perfect as f32 + 0.8 * s.great as f32 + 0.5 * s.good as f32) / judged as f32
        };
    }

    fn register(&mut self, j: Judgment) {
        let s = &mut self.score;
        match j {
            Judgment::Perfect => {
                s.perfect += 1;
                s.combo += 1;
            }
            Judgment::Great => {
                s.great += 1;
                s.combo += 1;
            }
            Judgment::Good => {
                s.good += 1;
                s.combo += 1;
            }
            Judgment::Miss => {
                s.miss += 1;
                s.combo = 0;
            }
        }
        s.max_combo = s.max_combo.max(s.combo);
        let mult = 1 + (s.combo / 10).min(3) as u64;
        s.score += match j {
            Judgment::Perfect => 100 * mult,
            Judgment::Great => 80 * mult,
            Judgment::Good => 50 * mult,
            Judgment::Miss => 0,
        };
        self.update_derived();
    }

    /// A button went down on `lane` at track time `t`.
    pub fn press(&mut self, lane: u8, t: f64) -> Option<Hit> {
        let mut best: Option<(usize, f64)> = None;
        for i in self.first_open..self.notes.len() {
            let n = self.notes[i];
            if n.time > t + self.windows.good {
                break;
            }
            if n.lane != lane || self.state[i] != NoteState::Pending {
                continue;
            }
            let err = t - n.time;
            if err.abs() <= self.windows.good && best.is_none_or(|(_, e)| err.abs() < e.abs()) {
                best = Some((i, err));
            }
        }
        let (i, err) = best?;
        let j = if err.abs() <= self.windows.perfect {
            Judgment::Perfect
        } else if err.abs() <= self.windows.great {
            Judgment::Great
        } else {
            Judgment::Good
        };
        self.register(j);
        if self.notes[i].hold > 0.0 {
            self.state[i] = NoteState::Holding;
            self.holding[lane as usize] = Some((i, self.notes[i].time));
        } else {
            self.state[i] = NoteState::Hit(j);
        }
        Some(Hit {
            index: i,
            lane,
            judgment: j,
            error_ms: (err * 1000.0) as f32,
        })
    }

    /// A button went up. Ends a hold early if one was active.
    pub fn release(&mut self, lane: u8, t: f64) -> Option<usize> {
        let (i, _) = self.holding[lane as usize].take()?;
        self.tick_hold(i, t);
        self.state[i] = NoteState::Done;
        Some(i)
    }

    fn tick_hold(&mut self, i: usize, t: f64) {
        let n = self.notes[i];
        let end = n.time + n.hold;
        let held = (t.min(end) - n.time).max(0.0);
        let ticks = (held / 0.25) as u32;
        let new_ticks = ticks.saturating_sub(self.hold_credit[i]);
        self.hold_credit[i] = ticks.max(self.hold_credit[i]);
        self.score.hold_ticks += new_ticks;
        self.score.score += 25 * new_ticks as u64;
    }

    /// Move time forward: returns notes that just became misses and holds
    /// that completed.
    pub fn advance(&mut self, t: f64) -> (Vec<Hit>, Vec<usize>) {
        let mut misses = Vec::new();
        let mut finished = Vec::new();
        for lane in 0..LANES {
            if let Some((i, _)) = self.holding[lane] {
                self.tick_hold(i, t);
                let n = self.notes[i];
                if t >= n.time + n.hold {
                    self.holding[lane] = None;
                    self.state[i] = NoteState::Done;
                    finished.push(i);
                }
            }
        }
        let mut i = self.first_open;
        while i < self.notes.len() {
            let n = self.notes[i];
            if n.time + self.windows.good >= t {
                break;
            }
            if self.state[i] == NoteState::Pending {
                self.state[i] = NoteState::Hit(Judgment::Miss);
                self.register(Judgment::Miss);
                misses.push(Hit {
                    index: i,
                    lane: n.lane,
                    judgment: Judgment::Miss,
                    error_ms: f32::NAN,
                });
            }
            i += 1;
        }
        while self.first_open < self.notes.len()
            && self.state[self.first_open] != NoteState::Pending
            && self.notes[self.first_open].time + self.windows.good < t
        {
            self.first_open += 1;
        }
        (misses, finished)
    }

    /// Whether a hold is active on `lane` (for trigger tension).
    pub fn holding(&self, lane: u8) -> bool {
        self.holding[lane as usize].is_some()
    }

    /// Press time minus the time of the nearest note on this button that's
    /// at most 0.35 s away, hit or not.
    pub fn nearest(&self, lane: u8, t: f64) -> Option<f64> {
        const REACH: f64 = 0.35;
        let from = self.notes.partition_point(|n| n.time < t - REACH);
        self.notes[from..]
            .iter()
            .take_while(|n| n.time <= t + REACH)
            .filter(|n| n.lane == lane)
            .map(|n| t - n.time)
            .min_by(|a, b| a.abs().total_cmp(&b.abs()))
    }

    pub fn finished(&self) -> bool {
        self.first_open >= self.notes.len() && self.holding.iter().all(Option::is_none)
    }
}

pub fn grade(accuracy: f32) -> &'static str {
    match accuracy {
        a if a >= 0.95 => "S",
        a if a >= 0.87 => "A",
        a if a >= 0.75 => "B",
        a if a >= 0.6 => "C",
        _ => "D",
    }
}

/// Learns how late somebody presses, all in all: the sound output, the
/// controller's connection and the person together.
pub struct Timing {
    /// Presses count this much (s) earlier.
    offset: f64,
    recent: VecDeque<f64>,
}

impl Timing {
    /// More than this isn't timing any more.
    const MOST: f64 = 0.3;

    pub fn new(offset: f64) -> Timing {
        let offset = if offset.abs() <= Self::MOST { offset } else { 0.0 };
        Timing { offset, recent: VecDeque::new() }
    }

    pub fn offset(&self) -> f64 {
        self.offset
    }

    /// A press was this far (s) from its note, with the offset already taken
    /// out.
    pub fn learn(&mut self, err: f64) {
        self.recent.push_back(err + self.offset);
        if self.recent.len() > 16 {
            self.recent.pop_front();
        }
        if self.recent.len() < 6 {
            return;
        }
        let mut v: Vec<f64> = self.recent.iter().copied().collect();
        v.sort_by(f64::total_cmp);
        let q = |p: f64| v[((v.len() - 1) as f64 * p).round() as usize];
        // Presses all over the place say nothing about when they're meant.
        if q(0.75) - q(0.25) > 0.12 {
            return;
        }
        let to = (q(0.5) - self.offset) * 0.3;
        self.offset = (self.offset + to.clamp(-0.02, 0.02)).clamp(-Self::MOST, Self::MOST);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chart::Part;

    const W: Windows = Windows { perfect: 0.035, great: 0.06, good: 0.08 };

    fn note(time: f64, lane: u8, hold: f64) -> Note {
        Note { time, lane, hold, part: Part::Kick }
    }

    #[test]
    fn windows_and_combo() {
        let mut j = Judge::new(vec![note(1.0, 2, 0.0), note(2.0, 2, 0.0), note(3.0, 3, 0.0), note(4.0, 0, 0.0)], W);
        assert_eq!(j.press(2, 1.02).unwrap().judgment, Judgment::Perfect);
        assert_eq!(j.press(2, 2.07).unwrap().judgment, Judgment::Good);
        assert!(j.press(3, 3.2).is_none(), "outside the window");
        let (misses, _) = j.advance(3.2);
        assert_eq!(misses.len(), 1);
        assert_eq!((j.score.combo, j.score.max_combo), (0, 2));
        assert!(j.press(1, 4.0).is_none(), "wrong button");
        let (misses, _) = j.advance(10.0);
        assert_eq!(misses.len(), 1);
        assert!(j.finished());
        assert_eq!((j.score.perfect, j.score.great, j.score.good, j.score.miss), (1, 0, 1, 2));
        assert!((j.score.accuracy - 1.5 / 4.0).abs() < 1e-6);
    }

    #[test]
    fn a_press_takes_the_nearest_note() {
        let mut j = Judge::new(vec![note(1.0, 2, 0.0), note(1.1, 2, 0.0)], W);
        assert_eq!(j.press(2, 1.09).unwrap().index, 1);
    }

    #[test]
    fn wrong_presses_cost_nothing() {
        let mut j = Judge::new(vec![note(1.0, 2, 0.0)], W);
        j.press(2, 1.0);
        for k in 0..20 {
            assert!(j.press(k % 4, 1.5 + k as f64 * 0.01).is_none());
        }
        assert_eq!((j.score.combo, j.score.accuracy), (1, 1.0));
    }

    #[test]
    fn holds_score_while_held() {
        let mut j = Judge::new(vec![note(1.0, 0, 1.0)], W);
        j.press(0, 1.0).unwrap();
        assert!(j.holding(0));
        let (_, done) = j.advance(1.6);
        assert!(done.is_empty());
        j.release(0, 1.6);
        assert!(!j.holding(0));
        assert_eq!(j.score.hold_ticks, 2);
    }

    /// Somebody who is always late, with a hand that isn't exact: how many of
    /// 60 notes they hit.
    fn plays(late: f64, d: Difficulty) -> (usize, f64, f32) {
        let notes: Vec<Note> = (0..60).map(|i| note(2.0 + i as f64 * 0.6, (i % 4) as u8, 0.0)).collect();
        let mut j = Judge::new(notes.clone(), windows(d));
        let mut timing = Timing::new(0.0);
        let mut hits = 0;
        for (i, n) in notes.iter().enumerate() {
            let wobble = ((i * 7 % 11) as f64 - 5.0) * 0.008;
            let t = n.time + late + wobble - timing.offset();
            j.advance(t - 0.01);
            if let Some(e) = j.nearest(n.lane, t) {
                timing.learn(e);
            }
            hits += j.press(n.lane, t).is_some() as usize;
        }
        j.advance(f64::MAX);
        (hits, timing.offset(), j.score.accuracy)
    }

    #[test]
    fn learns_how_late_somebody_is() {
        for late in [-0.1, 0.0, 0.06, 0.15, 0.25] {
            let (hits, offset, accuracy) = plays(late, Difficulty::Easy);
            assert!((offset - late).abs() < 0.025, "{late}: {offset}");
            assert!(hits >= 50, "{late}: {hits}");
            assert!(accuracy > 0.8, "{late}: {accuracy}");
        }
    }

    #[test]
    fn random_presses_teach_nothing() {
        let mut t = Timing::new(0.02);
        for i in 0..200 {
            t.learn(((i * 73 % 101) as f64 / 101.0 - 0.5) * 0.6);
        }
        assert!((t.offset() - 0.02).abs() < 0.02, "{}", t.offset());
        assert_eq!(Timing::new(-0.5).offset(), 0.0);
    }
}
