//! Game mode: charts generated from the analysis, and the judge.
//!
//! Lanes: 0 = L2, 1 = Square, 2 = Cross, 3 = Circle, 4 = Triangle, 5 = R2.
//! Kicks go to the triggers, other onsets to the face buttons.
//!
//! Playability rules: a minimum gap between notes and on the same lane, a
//! density cap per difficulty, no chords below Hard, face-button jumps kept
//! small on fast passages, rests in low-energy breakdowns, and notes snapped
//! to the beat grid so the chart follows the phrasing.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::analysis::{Analysis, HAT, KICK, SNARE};

pub const LANES: usize = 6;
pub const L2: u8 = 0;
pub const R2: u8 = 5;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum Difficulty {
    Easy,
    Medium,
    Hard,
    Expert,
}

impl Difficulty {
    pub const ALL: [Difficulty; 4] = [
        Difficulty::Easy,
        Difficulty::Medium,
        Difficulty::Hard,
        Difficulty::Expert,
    ];
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq)]
pub struct Note {
    /// Track time (s) the note should be hit.
    pub time: f64,
    pub lane: u8,
    /// Hold length in seconds (0 = tap).
    pub hold: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Chart {
    pub notes: Vec<Note>,
    pub difficulty: Difficulty,
    pub tempo: f32,
    pub duration: f64,
}

struct Rules {
    min_gap: f64,
    lane_gap: f64,
    /// Max notes in any 2 s window.
    max_per_2s: usize,
    chords: bool,
    holds: bool,
    hats: bool,
    /// Grid subdivision of a beat.
    subdiv: f64,
    /// Skip notes below this energy (breakdown rests).
    rest_energy: f32,
}

fn rules(d: Difficulty) -> Rules {
    match d {
        Difficulty::Easy => Rules {
            min_gap: 0.42,
            lane_gap: 0.6,
            max_per_2s: 3,
            chords: false,
            holds: false,
            hats: false,
            subdiv: 1.0,
            rest_energy: 0.3,
        },
        Difficulty::Medium => Rules {
            min_gap: 0.26,
            lane_gap: 0.4,
            max_per_2s: 5,
            chords: false,
            holds: true,
            hats: false,
            subdiv: 2.0,
            rest_energy: 0.22,
        },
        Difficulty::Hard => Rules {
            min_gap: 0.17,
            lane_gap: 0.26,
            max_per_2s: 7,
            chords: true,
            holds: true,
            hats: true,
            subdiv: 4.0,
            rest_energy: 0.12,
        },
        Difficulty::Expert => Rules {
            min_gap: 0.11,
            lane_gap: 0.17,
            max_per_2s: 10,
            chords: true,
            holds: true,
            hats: true,
            subdiv: 4.0,
            rest_energy: 0.0,
        },
    }
}

#[derive(Clone, Copy)]
struct Cand {
    time: f64,
    score: f32,
    kinds: u8,
    pan: f32,
    high: f32,
    mid: f32,
}

/// Snap `t` to the beat grid (`subdiv` points per beat) when close enough.
fn snap(t: f64, beats: &[f64], subdiv: f64) -> f64 {
    if beats.len() < 2 {
        return t;
    }
    let i = beats.partition_point(|&b| b <= t).clamp(1, beats.len() - 1);
    let (b0, b1) = (beats[i - 1], beats[i]);
    let step = (b1 - b0) / subdiv;
    if step <= 0.0 {
        return t;
    }
    let k = ((t - b0) / step).round();
    let g = b0 + k * step;
    if (g - t).abs() < 0.045 { g } else { t }
}

fn near_beat(t: f64, beats: &[f64], tol: f64) -> bool {
    let i = beats.partition_point(|&b| b < t);
    let d1 = beats.get(i).map(|b| (b - t).abs()).unwrap_or(f64::MAX);
    let d0 = i
        .checked_sub(1)
        .and_then(|j| beats.get(j))
        .map(|b| (b - t).abs())
        .unwrap_or(f64::MAX);
    d0.min(d1) < tol
}

pub fn generate(a: &Analysis, d: Difficulty) -> Chart {
    let r = rules(d);
    let mut cands: Vec<Cand> = a
        .onsets
        .iter()
        .filter(|o| o.kinds != 0 || matches!(d, Difficulty::Hard | Difficulty::Expert))
        .filter(|o| r.hats || o.kinds & (KICK | SNARE) != 0 || (o.kinds == 0 && o.strength > 0.6))
        .map(|o| {
            let mut score = o.strength;
            if o.kinds & KICK != 0 {
                score += 0.35;
            }
            if o.kinds & SNARE != 0 {
                score += 0.25;
            }
            if o.kinds & HAT != 0 && o.kinds & (KICK | SNARE) == 0 {
                score -= 0.15;
            }
            if near_beat(o.time, &a.beats, 0.04) {
                score += 0.5;
            }
            if near_beat(o.time, &a.downbeats, 0.04) {
                score += 0.35;
            }
            score *= 0.4 + 0.6 * a.energy_at(o.time).max(0.2);
            Cand {
                time: snap(o.time, &a.beats, r.subdiv),
                score,
                kinds: o.kinds,
                pan: o.pan,
                high: o.high,
                mid: o.mid,
            }
        })
        .filter(|c| a.energy.is_empty() || a.energy_at(c.time) >= r.rest_energy)
        .collect();
    cands.sort_by(|x, y| y.score.total_cmp(&x.score));

    // Greedy selection, strongest first, under the gap and density rules.
    let key = |t: f64| (t * 1000.0).round() as i64;
    let mut chosen: BTreeMap<i64, Cand> = BTreeMap::new();
    for c in cands {
        let k = key(c.time);
        let gap = (r.min_gap * 1000.0) as i64;
        let mut ok = true;
        for (&tk, other) in chosen.range(k - gap..=k + gap) {
            let chord = r.chords
                && (tk - k).abs() <= 8
                && ((c.kinds & KICK != 0) ^ (other.kinds & KICK != 0));
            if !chord {
                ok = false;
                break;
            }
        }
        if !ok {
            continue;
        }
        let in_window = chosen.range(k - 1000..=k + 1000).count();
        if in_window >= r.max_per_2s {
            continue;
        }
        chosen.insert(k, c);
    }

    // Lane assignment in time order.
    let mut notes: Vec<Note> = Vec::with_capacity(chosen.len());
    let mut last_on_lane = [f64::MIN; LANES];
    let mut last_trigger = R2;
    let mut last_face: u8 = 2;
    let mut last_face_t = f64::MIN;
    let mut snare_flip = false;
    let mut hat_flip = false;
    for c in chosen.values() {
        let t = c.time;
        let mut lanes: Vec<u8> = Vec::new();
        if c.kinds & KICK != 0 {
            // Panned kicks follow their side; centred ones alternate.
            let mut lane = if c.pan < -0.35 || (c.pan <= 0.35 && last_trigger == R2) {
                L2
            } else {
                R2
            };
            if t - last_on_lane[lane as usize] < r.lane_gap {
                lane = if lane == L2 { R2 } else { L2 };
            }
            if t - last_on_lane[lane as usize] >= r.lane_gap * 0.7 {
                last_trigger = lane;
                lanes.push(lane);
            }
        }
        let wants_face = c.kinds & !KICK != 0 || c.kinds == 0;
        if wants_face && (lanes.is_empty() || r.chords) {
            let mut lane = if c.kinds & SNARE != 0 {
                snare_flip = !snare_flip;
                if snare_flip { 2 } else { 3 }
            } else if c.kinds & HAT != 0 {
                hat_flip = !hat_flip;
                if hat_flip { 4 } else { 1 }
            } else if c.high > c.mid {
                4
            } else {
                2
            };
            // Fast passages: no jumps across the whole button cluster.
            if t - last_face_t < 0.22 {
                let d = lane as i32 - last_face as i32;
                if d.abs() > 1 {
                    lane = (last_face as i32 + d.signum()) as u8;
                }
            }
            if t - last_on_lane[lane as usize] < r.lane_gap {
                // Same button too soon: use a neighbour instead.
                let alt = if lane < 4 { lane + 1 } else { lane - 1 };
                if t - last_on_lane[alt as usize] >= r.lane_gap {
                    lane = alt;
                } else {
                    lane = u8::MAX;
                }
            }
            if lane != u8::MAX {
                last_face = lane;
                last_face_t = t;
                lanes.push(lane);
            }
        }
        if !r.chords {
            lanes.truncate(1);
        }
        for lane in lanes {
            last_on_lane[lane as usize] = t;
            notes.push(Note {
                time: t,
                lane,
                hold: 0.0,
            });
        }
    }

    // Holds: a trigger note followed by sustained bass becomes a hold while
    // both triggers stay free (face buttons may continue: the other hand).
    if r.holds && !a.bass.is_empty() {
        let mut last_hold_end = f64::MIN;
        let n = notes.len();
        for i in 0..n {
            let note = notes[i];
            if note.lane != L2 && note.lane != R2 || note.time < last_hold_end + 2.5 {
                continue;
            }
            let next_trigger = notes[i + 1..]
                .iter()
                .find(|x| x.lane == L2 || x.lane == R2)
                .map(|x| x.time)
                .unwrap_or(a.duration);
            let room = (next_trigger - note.time - 0.15).min(2.0);
            if room < 0.45 {
                continue;
            }
            let mut sustained = 0.0;
            let mut t = note.time + 0.05;
            while t < note.time + room && a.bass_at(t) > 0.45 {
                sustained = t - note.time;
                t += 0.05;
            }
            if sustained >= 0.45 {
                notes[i].hold = sustained.min(room);
                last_hold_end = note.time + notes[i].hold;
            }
        }
    }

    // Drops: the trigger note on the drop becomes a one-bar hold, and the
    // trigger notes it covers are removed, so every drop gets a sustain.
    if r.holds && a.tempo > 0.0 {
        let bar = (240.0 / a.tempo as f64).min(2.0);
        for &drop in &a.drops {
            let Some(i) = notes
                .iter()
                .position(|n| (n.lane == L2 || n.lane == R2) && (n.time - drop).abs() < 0.12)
            else {
                continue;
            };
            let t0 = notes[i].time;
            notes[i].hold = notes[i].hold.max(bar - 0.15);
            let end = t0 + notes[i].hold + 0.15;
            let mut k = 0;
            notes.retain(|n| {
                let keep =
                    k == i || !(n.lane == L2 || n.lane == R2) || n.time <= t0 || n.time >= end;
                k += 1;
                keep
            });
        }
    }

    Chart {
        notes,
        difficulty: d,
        tempo: a.tempo,
        duration: a.duration,
    }
}

// ----------------------------------------------------------------- judge

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Judgment {
    Perfect,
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
    pub good: u32,
    pub miss: u32,
    pub hold_ticks: u32,
    pub multiplier: u32,
    /// 0..1, Perfect = 1, Good = 0.5.
    pub accuracy: f32,
}

pub struct Judge {
    pub notes: Vec<Note>,
    state: Vec<NoteState>,
    first_open: usize,
    perfect: f64,
    good: f64,
    pub score: Score,
    /// Hold note being held per lane, and the last tick time.
    holding: [Option<(usize, f64)>; LANES],
    /// Hold ticks already credited per note.
    hold_credit: Vec<u32>,
}

impl Judge {
    pub fn new(notes: Vec<Note>, perfect_ms: f32, good_ms: f32) -> Judge {
        let n = notes.len();
        Judge {
            notes,
            state: vec![NoteState::Pending; n],
            first_open: 0,
            perfect: perfect_ms as f64 / 1000.0,
            good: good_ms.max(perfect_ms) as f64 / 1000.0,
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
        let judged = s.perfect + s.good + s.miss;
        s.accuracy = if judged == 0 {
            1.0
        } else {
            (s.perfect as f32 + 0.5 * s.good as f32) / judged as f32
        };
    }

    fn register(&mut self, j: Judgment) {
        let s = &mut self.score;
        match j {
            Judgment::Perfect => {
                s.perfect += 1;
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
            if n.time > t + self.good {
                break;
            }
            if n.lane != lane || self.state[i] != NoteState::Pending {
                continue;
            }
            let err = t - n.time;
            if err.abs() <= self.good && best.is_none_or(|(_, e)| err.abs() < e.abs()) {
                best = Some((i, err));
            }
        }
        let (i, err) = best?;
        let j = if err.abs() <= self.perfect {
            Judgment::Perfect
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
            if n.time + self.good >= t {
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
            && self.notes[self.first_open].time + self.good < t
        {
            self.first_open += 1;
        }
        (misses, finished)
    }

    /// Whether a hold is active on `lane` (for trigger tension).
    pub fn holding(&self, lane: u8) -> bool {
        self.holding[lane as usize].is_some()
    }

    /// Next pending note time on `lane` after `t`.
    pub fn next_on_lane(&self, lane: u8, t: f64) -> Option<f64> {
        self.notes[self.first_open..]
            .iter()
            .zip(&self.state[self.first_open..])
            .find(|(n, s)| n.lane == lane && **s == NoteState::Pending && n.time >= t - self.good)
            .map(|(n, _)| n.time)
    }

    pub fn finished(&self) -> bool {
        self.first_open >= self.notes.len() && self.holding.iter().all(Option::is_none)
    }
}

pub fn grade(accuracy: f32) -> &'static str {
    match accuracy {
        a if a >= 0.97 => "S",
        a if a >= 0.9 => "A",
        a if a >= 0.8 => "B",
        a if a >= 0.65 => "C",
        _ => "D",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::{Analyzer, Onset};

    fn analysis(bpm: f64, secs: f64) -> Analysis {
        let mut a = Analyzer::new().finish();
        let beat = 60.0 / bpm;
        a.duration = secs;
        a.tempo = bpm as f32;
        a.beats = (0..(secs / beat) as usize)
            .map(|i| 0.5 + i as f64 * beat)
            .collect();
        a.downbeats = a.beats.iter().step_by(4).copied().collect();
        a.env_rate = 46.875;
        a.energy = vec![0.8; (secs * 46.875) as usize + 2];
        a.bass = vec![0.3; (secs * 46.875) as usize + 2];
        // Kick every beat, snare on 2 and 4, hats on eighths, plus noise onsets.
        let beats = a.beats.clone();
        for (i, &b) in beats.iter().enumerate() {
            let push = |a: &mut Analysis, t: f64, kinds: u8, s: f32| {
                a.onsets.push(Onset {
                    time: t,
                    strength: s,
                    kinds,
                    low: 0.8,
                    mid: 0.5,
                    high: 0.4,
                    pan: 0.0,
                })
            };
            push(&mut a, b, KICK, 0.9);
            if i % 2 == 1 {
                push(&mut a, b + 0.002, SNARE, 0.8);
            }
            push(&mut a, b + beat / 2.0, HAT, 0.4);
            push(&mut a, b + beat / 4.0, 0, 0.3);
        }
        a.onsets.sort_by(|x, y| x.time.total_cmp(&y.time));
        a
    }

    #[test]
    fn density_rises_with_difficulty_and_gaps_hold() {
        let a = analysis(128.0, 60.0);
        let mut last = 0;
        for d in Difficulty::ALL {
            let c = generate(&a, d);
            let r = rules(d);
            assert!(
                c.notes.len() > last,
                "{d:?} has {} notes, not more than {last}",
                c.notes.len()
            );
            last = c.notes.len();
            for w in c.notes.windows(2) {
                let dt = w[1].time - w[0].time;
                let chord = dt.abs() < 0.01 && r.chords;
                assert!(chord || dt >= r.min_gap - 0.046, "{d:?}: gap {dt}");
            }
            for n in &c.notes {
                assert!((n.lane as usize) < LANES);
            }
            // Same lane never repeats faster than the lane gap.
            for lane in 0..LANES as u8 {
                let ts: Vec<f64> = c
                    .notes
                    .iter()
                    .filter(|n| n.lane == lane)
                    .map(|n| n.time)
                    .collect();
                for w in ts.windows(2) {
                    assert!(
                        w[1] - w[0] >= r.lane_gap * 0.7 - 0.05,
                        "{d:?} lane {lane}: {}",
                        w[1] - w[0]
                    );
                }
            }
        }
    }

    #[test]
    fn easy_has_no_chords_and_follows_the_beat() {
        let a = analysis(100.0, 40.0);
        let c = generate(&a, Difficulty::Easy);
        for w in c.notes.windows(2) {
            assert!(w[1].time - w[0].time > 0.3);
        }
        let on_beat = c
            .notes
            .iter()
            .filter(|n| near_beat(n.time, &a.beats, 0.01))
            .count();
        assert!(on_beat as f32 / c.notes.len() as f32 > 0.9);
    }

    #[test]
    fn breakdowns_get_rests() {
        let mut a = analysis(120.0, 40.0);
        // Quiet from 15 s to 25 s.
        for (i, e) in a.energy.iter_mut().enumerate() {
            let t = i as f32 / 46.875;
            if (15.0..25.0).contains(&t) {
                *e = 0.1;
            }
        }
        let c = generate(&a, Difficulty::Medium);
        assert!(c.notes.iter().all(|n| !(15.2..24.8).contains(&n.time)));
    }

    #[test]
    fn sustained_bass_makes_trigger_holds() {
        let mut a = analysis(90.0, 30.0);
        a.bass.iter_mut().for_each(|b| *b = 0.9);
        // Sparse onsets so there is room to hold.
        a.onsets.retain(|o| o.is(KICK));
        a.onsets = a.onsets.iter().step_by(4).copied().collect();
        let c = generate(&a, Difficulty::Hard);
        let holds: Vec<&Note> = c.notes.iter().filter(|n| n.hold > 0.0).collect();
        assert!(!holds.is_empty());
        assert!(holds.iter().all(|n| n.lane == L2 || n.lane == R2));
    }

    fn notes(times: &[(f64, u8)]) -> Vec<Note> {
        times
            .iter()
            .map(|&(time, lane)| Note {
                time,
                lane,
                hold: 0.0,
            })
            .collect()
    }

    #[test]
    fn judge_windows_and_combo() {
        let mut j = Judge::new(notes(&[(1.0, 2), (2.0, 2), (3.0, 3), (4.0, 0)]), 35.0, 80.0);
        assert_eq!(j.press(2, 1.02).unwrap().judgment, Judgment::Perfect);
        assert_eq!(j.press(2, 2.06).unwrap().judgment, Judgment::Good);
        assert!(j.press(3, 3.2).is_none(), "outside the window");
        let (misses, _) = j.advance(3.2);
        assert_eq!(misses.len(), 1);
        assert_eq!(j.score.combo, 0);
        assert_eq!(j.score.max_combo, 2);
        assert!(j.press(1, 4.0).is_none(), "wrong lane");
        let (misses, _) = j.advance(10.0);
        assert_eq!(misses.len(), 1);
        assert!(j.finished());
        assert_eq!((j.score.perfect, j.score.good, j.score.miss), (1, 1, 2));
        assert!((j.score.accuracy - 1.5 / 4.0).abs() < 1e-6);
    }

    #[test]
    fn early_press_takes_the_nearest_note() {
        let mut j = Judge::new(notes(&[(1.0, 2), (1.1, 2)]), 35.0, 80.0);
        let h = j.press(2, 1.09).unwrap();
        assert_eq!(h.index, 1);
    }

    #[test]
    fn holds_score_while_held() {
        let mut j = Judge::new(
            vec![Note {
                time: 1.0,
                lane: 0,
                hold: 1.0,
            }],
            35.0,
            80.0,
        );
        j.press(0, 1.0).unwrap();
        assert!(j.holding(0));
        let (_, done) = j.advance(1.6);
        assert!(done.is_empty());
        j.release(0, 1.6);
        assert!(!j.holding(0));
        assert_eq!(j.score.hold_ticks, 2);
    }
}
