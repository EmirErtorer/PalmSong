//! Charts for Play along. Every note is really played in the song (a drum hit, a sung note, a
//! note of the instruments, from the song map), never put on the beat just because there is one.
//! Fewer notes are better than ones that can't be heard.
//!
//! The player picks what to play (`Parts`):
//!
//! ```text
//!              L2      →                □                R2
//! Drums        kick    hats, beats 1/3  hats, beats 2/4  snare
//! Band         kick    tune goes down   tune goes up     snare
//! Instruments  low     ...              ...              high
//! Voice        low     ...              ...              high
//! ```
//!
//! A difficulty picks the most important notes. A hit counts more when the bars around it have it
//! too, so the groove stays the same from bar to bar.

use serde::{Deserialize, Serialize};

use crate::analysis::{Analysis, HAT, KICK, SNARE};
use crate::song::{ACTIVITY_RATE, BEAT, STEM_DRUMS, STEM_OTHER, STEM_VOCALS, SongMap};

pub const LANES: usize = 4;
pub const L2: u8 = 0;
pub const RIGHT: u8 = 1;
pub const SQUARE: u8 = 2;
pub const R2: u8 = 3;

/// Part of a saved best score's name: scores of other charts don't compare.
pub const CHART_VERSION: u32 = 3;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum Difficulty {
    Easy,
    Medium,
    Hard,
    Expert,
}

impl Difficulty {
    pub const ALL: [Difficulty; 4] = [Difficulty::Easy, Difficulty::Medium, Difficulty::Hard, Difficulty::Expert];
}

/// What somebody wants to play.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum Parts {
    #[default]
    Drums,
    /// Kick and snare, and the instruments between them.
    Band,
    Instruments,
    Voice,
}

impl Parts {
    pub const ALL: [Parts; 4] = [Parts::Drums, Parts::Band, Parts::Instruments, Parts::Voice];

    /// What's played in this song: the instruments where there are no drums to play.
    pub fn in_song(self, map: &SongMap) -> Parts {
        let hits = map.drums.iter().filter(|o| o.kinds & (KICK | SNARE) != 0).count();
        let drums = hits as f64 >= DRUMS_LEAST * map.duration;
        if matches!(self, Parts::Drums | Parts::Band) && !drums { Parts::Instruments } else { self }
    }
}

/// What a note is in the song.
#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Part {
    Kick,
    Snare,
    Hat,
    Voice,
    Instrument,
}

impl Part {
    fn drum(self) -> bool {
        matches!(self, Part::Kick | Part::Snare | Part::Hat)
    }
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq)]
pub struct Note {
    /// Track time (s) the note should be hit.
    pub time: f64,
    pub lane: u8,
    /// Hold length in seconds (0 = tap).
    pub hold: f64,
    pub part: Part,
}

#[derive(Clone, Debug, Serialize)]
pub struct Chart {
    pub notes: Vec<Note>,
    pub difficulty: Difficulty,
    /// What's really played, which isn't what was asked for in a song without drums.
    pub parts: Parts,
    pub tempo: f32,
    pub duration: f64,
}

/// Something that happens in the song and could become a note.
#[derive(Clone, Copy, Debug)]
pub struct Event {
    pub time: f64,
    pub part: Part,
    /// How important it is, about 0..1.3.
    pub score: f32,
    /// How long it sounds (the tune).
    pub length: f64,
    /// MIDI pitch, 0 if unknown.
    pub pitch: f32,
    /// The first note of a phrase.
    pub first: bool,
}

struct Rules {
    /// Shortest time between two notes that aren't together.
    gap: f64,
    /// ... on the same button.
    lane_gap: f64,
    /// ... between two notes of the tune.
    tune_gap: f64,
    /// Most notes in any 2 s.
    per_2s: usize,
    /// Events below this are left out.
    least: f32,
    /// Drum and tune together: never, at the start of a phrase, or always.
    together: Together,
    /// Most buttons at the same time.
    at_once: usize,
    /// Shortest sound that is held.
    hold: f64,
    /// Shortest time between a hat and any other note.
    hat_gap: f64,
    /// Hats below this are left out.
    hat_least: f32,
}

#[derive(PartialEq)]
enum Together {
    Never,
    PhraseStarts,
    Always,
}

fn rules(d: Difficulty) -> Rules {
    match d {
        Difficulty::Easy => Rules {
            gap: 0.44,
            lane_gap: 0.55,
            tune_gap: 0.8,
            per_2s: 3,
            least: 0.55,
            together: Together::Never,
            at_once: 1,
            hold: 0.9,
            hat_gap: 0.44,
            hat_least: 0.6,
        },
        Difficulty::Medium => Rules {
            gap: 0.27,
            lane_gap: 0.36,
            tune_gap: 0.45,
            per_2s: 5,
            least: 0.45,
            together: Together::PhraseStarts,
            at_once: 2,
            hold: 0.7,
            hat_gap: 0.2,
            hat_least: 0.5,
        },
        Difficulty::Hard => Rules {
            gap: 0.17,
            lane_gap: 0.23,
            tune_gap: 0.26,
            per_2s: 8,
            least: 0.3,
            together: Together::Always,
            at_once: 2,
            hold: 0.6,
            hat_gap: 0.15,
            hat_least: 0.35,
        },
        Difficulty::Expert => Rules {
            gap: 0.1,
            lane_gap: 0.16,
            tune_gap: 0.17,
            per_2s: 12,
            least: 0.0,
            together: Together::Always,
            at_once: 3,
            hold: 0.6,
            hat_gap: 0.1,
            hat_least: 0.25,
        },
    }
}

/// Two sounds this close are one moment.
const SAME: f64 = 0.045;
/// Fewer kicks and snares a second than this aren't a drum part to play.
const DRUMS_LEAST: f64 = 0.3;
/// How much louder (dB) the instruments get where one of their notes starts: between drums, that
/// has to be clear, and on their own a little less will do.
const STRONG: f32 = 6.0;
const STRONG_ALONE: f32 = 4.5;
/// A stem leaks into the others at up to this share of its level.
const LEAK: f32 = 0.2;
/// A section with fewer strong notes a second than this leaves the instruments out: a few notes
/// here and there can't be followed.
const LINE: f64 = 0.4;

/// Where in the beat grid a time is, in beats (between beats, too).
fn beat_pos(beats: &[f64], t: f64) -> Option<f64> {
    let i = beats.partition_point(|&b| b <= t);
    if i == 0 || i >= beats.len() {
        return None;
    }
    let (a, b) = (beats[i - 1], beats[i]);
    Some((i - 1) as f64 + (t - a) / (b - a).max(1e-6))
}

/// The quarter of the bar (0..4) nearest to a beat position and how far it
/// is from it, in beats.
fn in_bar(downbeat: usize, pos: f64) -> (usize, f64) {
    let near = pos.round();
    let q = (near as i64 - downbeat as i64).rem_euclid(4) as usize;
    (q, (pos - near).abs())
}

/// When a sung or played note is really struck: where its stem gets louder
/// the fastest around the start that the pitch tracker found.
fn attack(activity: &[u8], start: f64) -> f64 {
    let at = |i: isize| -> f32 {
        let v = activity.get(i.max(0) as usize).copied().unwrap_or(0);
        (v as f32 + 6.0).ln()
    };
    let c = (start * ACTIVITY_RATE as f64).round() as isize;
    let rise = |i: isize| at(i + 1) - at(i - 2);
    let best = (c - 2..=c + 7).max_by(|&a, &b| rise(a).total_cmp(&rise(b))).unwrap_or(c);
    // Nothing starts here (a glide): the tracker knows better.
    if rise(best) < 0.25 {
        return start + 0.015;
    }
    best as f64 / ACTIVITY_RATE as f64
}

/// Everything in the song that could become a note of these parts, in time order.
pub fn events(map: &SongMap, a: &Analysis, parts: Parts) -> Vec<Event> {
    match parts {
        Parts::Drums => drum_events(map, a),
        Parts::Band => {
            let mut out = instrument_events(map, a, STRONG);
            whole_sections(&mut out, a, map.duration);
            out.extend(drum_events(map, a).into_iter().filter(|e| e.part != Part::Hat));
            out.sort_by(|x, y| x.time.total_cmp(&y.time));
            out
        }
        Parts::Instruments => instrument_events(map, a, STRONG_ALONE),
        Parts::Voice => voice_events(map, a),
    }
}

/// The first downbeat, as an index into the beats.
fn first_downbeat(a: &Analysis) -> usize {
    a.downbeats.first().and_then(|d| a.beats.iter().position(|b| (b - d).abs() < 0.02)).unwrap_or(0)
}

/// Which of the four bars before and after have something at the same place as the one at `i`: the
/// first there that `same` accepts. `pos` are beat positions in time order.
fn around(pos: &[Option<f64>], i: usize, same: impl Fn(usize) -> bool) -> Vec<usize> {
    let Some(p) = pos[i] else { return Vec::new() };
    let mut found = Vec::new();
    for bar in [-4.0, -3.0, -2.0, -1.0, 1.0, 2.0, 3.0, 4.0] {
        let want = p + 4.0 * bar;
        let from = pos.partition_point(|q| q.is_none_or(|q| q < want - 0.12));
        found.extend((from..pos.len()).take_while(|&j| pos[j].is_some_and(|q| q < want + 0.12)).find(|&j| same(j)));
    }
    found
}

fn drum_events(map: &SongMap, a: &Analysis) -> Vec<Event> {
    let downbeat = first_downbeat(a);
    let pos: Vec<Option<f64>> = map.drums.iter().map(|o| beat_pos(&a.beats, o.time)).collect();
    let mut out = Vec::new();
    for (i, o) in map.drums.iter().enumerate() {
        for (kind, part) in [(KICK, Part::Kick), (SNARE, Part::Snare), (HAT, Part::Hat)] {
            if o.kinds & kind == 0 || (part == Part::Hat && o.kinds & (KICK | SNARE) != 0) {
                continue;
            }
            let same = around(&pos, i, |j| map.drums[j].kinds & kind != 0);
            let support = same.len() as f32 / 8.0;
            let sum = o.strength + same.iter().map(|&j| map.drums[j].strength).sum::<f32>();
            let strength = sum / (same.len() + 1) as f32;
            let score = if part == Part::Hat {
                // The one before beats 1 and 3 leads into them, so it's the first to be played.
                let place = pos[i].map_or(0.0, |p| match (p - downbeat as f64).rem_euclid(2.0) {
                    x if (x - 1.5).abs() < 0.12 => 0.15,
                    x if (x - 0.5).abs() < 0.12 => 0.1,
                    _ => 0.0,
                });
                0.1 + 0.3 * support + 0.4 * strength + place
            } else {
                let place = match pos[i].map(|p| in_bar(downbeat, p)) {
                    Some((q, off)) if off < 0.12 => match (part, q) {
                        (Part::Kick, 0) => 0.4,
                        (Part::Kick, 2) => 0.32,
                        (Part::Snare, 1) => 0.38,
                        (Part::Snare, 3) => 0.34,
                        _ => 0.2,
                    },
                    Some((_, off)) if off > 0.38 => 0.1,
                    _ => 0.0,
                };
                0.2 + 0.3 * support + place + 0.15 * strength + if o.kinds & BEAT != 0 { 0.1 } else { 0.0 }
            };
            out.push(Event { time: o.time, part, score, length: 0.0, pitch: 0.0, first: false });
        }
    }
    out
}

fn voice_events(map: &SongMap, a: &Analysis) -> Vec<Event> {
    let notes = &map.melody.notes;
    let mut out: Vec<Event> = Vec::new();
    for (i, n) in notes.iter().enumerate() {
        // Glides inside a syllable aren't sung anew.
        if !n.attack || n.level < 0.25 {
            continue;
        }
        // It sounds on through the notes tied to it.
        let mut end = n.end;
        for m in &notes[i + 1..] {
            if m.attack || m.start - end > 0.06 {
                break;
            }
            end = m.end;
        }
        if end - n.start < 0.09 {
            continue;
        }
        let rest = i.checked_sub(1).map_or(9.0, |j| n.start - notes[j].end);
        let time = attack(&map.activity[STEM_VOCALS], n.start);
        let length = end - time;
        let mut score = 0.35 + 0.25 * n.level;
        let first = rest > 0.5;
        if first {
            score += 0.45;
        }
        if length > 0.45 {
            score += 0.25;
        }
        if on_beat(a, time) {
            score += 0.12;
        }
        out.push(Event { time, part: Part::Voice, score, length, pitch: n.midi, first });
    }
    out
}

fn on_beat(a: &Analysis, t: f64) -> bool {
    beat_pos(&a.beats, t).is_some_and(|p| (p - p.round()).abs() < 0.12)
}

/// The notes of guitars, keys, strings that start clearly: where their own stem gets much louder at
/// once and stays so, and what leaks in from the drums and the voice doesn't explain it.
fn instrument_events(map: &SongMap, a: &Analysis, strong: f32) -> Vec<Event> {
    let act = &map.activity[STEM_OTHER];
    let level = |i: usize| act.get(i).copied().unwrap_or(0) as f32;
    let db = |v: f32| 20.0 * (v + 3.0).log10();
    let mean = |from: usize, to: usize| (from..to).map(level).sum::<f32>() / (to - from) as f32;
    let loudest = |from: usize, to: usize| (from..to).map(level).fold(0.0f32, f32::max);
    // How loud a stem is against the instruments' own scale.
    let share = |stem: usize| map.stem_loudness[stem] / map.stem_loudness[STEM_OTHER].max(1e-6);
    let (drums, voice) = (share(STEM_DRUMS), share(STEM_VOCALS));
    let heard = |stem: usize, i: usize| {
        let v = &map.activity[stem];
        v.get(i.saturating_sub(1)..(i + 5).min(v.len())).map_or(0.0, |w| w.iter().fold(0.0f32, |m, &x| m.max(x as f32)))
    };

    // The steepest step within 60 ms either side, in dB over two frames.
    let step: Vec<f32> = (0..act.len()).map(|i| db(level(i + 1)) - db(level(i.saturating_sub(1)))).collect();
    let mut found: Vec<(f64, f32, f32)> = Vec::new(); // time, rise, level
    for i in 6..act.len().saturating_sub(16) {
        if step[i] < 0.4 * strong
            || step[i - 6..i].iter().any(|&s| s >= step[i])
            || step[i + 1..i + 7].iter().any(|&s| s > step[i])
        {
            continue;
        }
        let (before, after) = (mean(i - 6, i - 1), loudest(i, i + 6));
        let rise = db(after) - db(before);
        // It's louder than all that came just before, and rings on: a click that leaked doesn't.
        let stays = db(mean(i + 7, i + 14)) - db(before);
        if rise < strong || after < 38.0 || db(after) - db(loudest(i - 6, i - 1)) < 3.0 || stays < 0.4 * rise {
            continue;
        }
        if after - before < LEAK * (drums * heard(STEM_DRUMS, i)).max(voice * heard(STEM_VOCALS, i)) {
            continue;
        }
        // The step is between this frame and the next, and it's heard about there.
        found.push(((i + 1) as f64 / ACTIVITY_RATE as f64, rise, after / 255.0));
    }

    let pos: Vec<Option<f64>> = found.iter().map(|f| beat_pos(&a.beats, f.0)).collect();
    let mut out: Vec<Event> = Vec::new();
    for (i, &(time, rise, loud)) in found.iter().enumerate() {
        // The lead line that sounds here, for its pitch and length.
        let notes = &map.instrument.notes;
        let k = notes.partition_point(|n| n.end < time + 0.06);
        let lead = notes.get(k).filter(|n| n.start < time + 0.1);
        let first = i.checked_sub(1).is_none_or(|j| time - found[j].0 > 1.0);
        let mut score = 0.25 + 0.25 * ((rise - STRONG) / 12.0).min(1.0) + 0.15 * loud;
        score += 0.25 * around(&pos, i, |_| true).len() as f32 / 8.0;
        if on_beat(a, time) {
            score += 0.15;
        }
        if first {
            score += 0.1;
        }
        out.push(Event {
            time,
            part: Part::Instrument,
            score,
            length: lead.map_or(0.0, |n| (n.end - time).max(0.0)),
            pitch: lead.map_or(0.0, |n| n.midi),
            first,
        });
    }
    out
}

/// Between the drums, the instruments play a whole section or none of it.
fn whole_sections(notes: &mut Vec<Event>, a: &Analysis, duration: f64) {
    let mut ends: Vec<f64> = a.sections.iter().map(|s| s.end).collect();
    ends.push(duration.max(ends.last().copied().unwrap_or(0.0)) + 1.0);
    let mut from = 0.0;
    for to in ends {
        let inside = |e: &Event| (from..to).contains(&e.time);
        if (notes.iter().filter(|e| inside(e)).count() as f64) < LINE * (to.min(duration) - from) {
            notes.retain(|e| !inside(e));
        }
        from = to;
    }
}

pub fn generate(map: &SongMap, a: &Analysis, d: Difficulty, parts: Parts) -> Chart {
    let r = rules(d);
    let parts = parts.in_song(map);
    let chosen = choose(&events(map, a, parts), &r);
    let mut notes = lanes(&chosen, map, a, parts, &r);
    holds(&mut notes, &chosen, d, &r);
    Chart { notes, difficulty: d, parts, tempo: a.tempo, duration: map.duration }
}

/// The events that become notes, in time order.
fn choose(all: &[Event], r: &Rules) -> Vec<Event> {
    let hat = |e: &Event| e.part == Part::Hat;
    let mut order: Vec<&Event> =
        all.iter().filter(|e| e.score >= if hat(e) { r.hat_least } else { r.least }).collect();
    // Hats go where kick and snare leave room.
    order.sort_by(|x, y| hat(x).cmp(&hat(y)).then(y.score.total_cmp(&x.score)).then(x.time.total_cmp(&y.time)));

    // The most important first, as long as there's room around them.
    let mut chosen: Vec<Event> = Vec::new();
    for e in order {
        let from = chosen.partition_point(|c| c.time < e.time - 0.99);
        let mut room = true;
        let mut count = 0;
        let mut at_once = 1;
        for c in &chosen[from..] {
            if c.time > e.time + 0.99 {
                break;
            }
            count += 1;
            let dt = (c.time - e.time).abs();
            let (tune, other_tune) = (!e.part.drum(), !c.part.drum());
            if dt < SAME {
                at_once += 1;
                let pair = match r.together {
                    Together::Never => false,
                    Together::PhraseStarts => e.first || c.first,
                    Together::Always => true,
                };
                // Two drums, or a drum and the tune; never two tunes.
                let drums = !tune && !other_tune && e.part != c.part && r.together == Together::Always;
                room &= (pair && tune != other_tune) || drums;
            } else {
                room &= dt >= if hat(e) || hat(c) { r.hat_gap } else { r.gap };
                room &= e.part != c.part || dt >= r.lane_gap;
                room &= !(tune && other_tune) || dt >= r.tune_gap;
            }
        }
        if room && count < r.per_2s && at_once <= r.at_once {
            let at = chosen.partition_point(|c| c.time < e.time);
            chosen.insert(at, *e);
        }
    }
    // What's together is drawn and judged as one moment: the drum's.
    for i in 1..chosen.len() {
        let (p, n) = (chosen[i - 1], chosen[i]);
        if n.time - p.time < SAME {
            let t = if n.part.drum() && !p.part.drum() { n.time } else { p.time };
            chosen[i - 1].time = t;
            chosen[i].time = t;
        }
    }
    chosen
}

/// Give every event its button.
fn lanes(chosen: &[Event], map: &SongMap, a: &Analysis, parts: Parts, r: &Rules) -> Vec<Note> {
    // A tune on its own has all four buttons, low to high.
    let (low, high) = if parts == Parts::Band { (RIGHT, SQUARE) } else { (L2, R2) };
    let downbeat = first_downbeat(a);
    let mut last: Option<(f64, f32, u8)> = None; // time, pitch, lane
    let mut last_on = [f64::MIN; LANES];
    let mut notes = Vec::with_capacity(chosen.len());
    for e in chosen {
        let lane = match e.part {
            Part::Kick => L2,
            Part::Snare => R2,
            // Beside the kick on beats 1 and 3, beside the snare on 2 and 4: the hands take turns,
            // the same way in every bar.
            Part::Hat => match beat_pos(&a.beats, e.time) {
                Some(p) if ((p + 0.12).floor() as i64 - downbeat as i64).rem_euclid(2) == 1 => SQUARE,
                _ => RIGHT,
            },
            Part::Voice | Part::Instrument => {
                let lane = match last {
                    Some((t, pitch, lane)) if e.time - t < 4.0 => {
                        let known = e.pitch > 0.0 && pitch > 0.0;
                        let step = if known { e.pitch - pitch } else { 0.0 };
                        let size = if step.abs() > 5.0 { 2 } else { 1 };
                        if !known && e.part != Part::Voice {
                            // Unknown pitch: walk, so one finger doesn't do it all.
                            if lane == high { low } else { lane + 1 }
                        } else if step > 0.7 {
                            (lane + size).min(high)
                        } else if step < -0.7 {
                            lane.saturating_sub(size).max(low)
                        } else {
                            lane
                        }
                    }
                    // A new phrase starts where its pitch is in the song.
                    _ => {
                        let m = if e.part == Part::Voice { &map.melody } else { &map.instrument };
                        let q = (e.pitch - m.low) / (m.high - m.low).max(1.0);
                        low + (q.clamp(0.0, 0.99) * (high - low + 1) as f32) as u8
                    }
                };
                // The same finger twice too fast: let its neighbour help.
                let lane = if e.time - last_on[lane as usize] < r.lane_gap {
                    if lane == high { lane - 1 } else { lane + 1 }
                } else {
                    lane
                };
                last = Some((e.time, if e.pitch > 0.0 { e.pitch } else { last.map_or(0.0, |l| l.1) }, lane));
                lane
            }
        };
        if e.time - last_on[lane as usize] < 0.6 * r.lane_gap {
            continue;
        }
        last_on[lane as usize] = e.time;
        notes.push(Note { time: e.time, lane, hold: 0.0, part: e.part });
    }
    notes
}

/// Long notes of the tune are held, as far as the other notes leave the
/// fingers alone.
fn holds(notes: &mut [Note], chosen: &[Event], d: Difficulty, r: &Rules) {
    let left = |lane: u8| lane <= RIGHT;
    for i in 0..notes.len() {
        let n = notes[i];
        let Some(e) = chosen.iter().find(|e| e.time == n.time && e.part == n.part) else {
            continue;
        };
        if n.part.drum() || e.length < r.hold {
            continue;
        }
        let in_the_way = |m: &Note| match d {
            Difficulty::Easy => true,
            Difficulty::Medium => left(m.lane) == left(n.lane),
            _ => m.lane == n.lane,
        };
        let next = notes[i + 1..].iter().find(|m| m.time > n.time && in_the_way(m)).map_or(f64::MAX, |m| m.time);
        // Let go a little before the next one, and before it fades out.
        let hold = (e.length - 0.1).min(next - n.time - 0.22).min(4.0);
        if hold >= r.hold - 0.2 {
            notes[i].hold = hold;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::Onset;
    use crate::song::{Melody, SONG_VERSION};

    const BPM: f64 = 120.0;

    fn hit(time: f64, kinds: u8) -> Onset {
        Onset { time, strength: 0.8, kinds, low: 0.0, mid: 0.0, high: 0.0, pan: 0.0 }
    }

    /// A minute with kick on 1 and 3, snare on 2 and 4, and (if sung) a
    /// phrase of four notes every other bar.
    fn song(drums: bool, sung: bool) -> (SongMap, Analysis) {
        let beat = 60.0 / BPM;
        let mut a = Analysis::empty(0);
        a.duration = 60.0;
        a.tempo = BPM as f32;
        a.beats = (0..120).map(|i| i as f64 * beat).collect();
        a.downbeats = a.beats.iter().step_by(4).copied().collect();
        let frames = (60.0 * ACTIVITY_RATE) as usize;
        let mut m = SongMap {
            version: SONG_VERSION,
            duration: 60.0,
            melody: Melody::default(),
            instrument: Melody::default(),
            bass: vec![],
            bass_scale: 1.0,
            bass_loudness: 0.1,
            drums: vec![],
            activity: [vec![0; frames], vec![0; frames], vec![0; frames], vec![0; frames]],
            stem_loudness: [0.2, 0.0, 0.0, 0.2],
            build_secs: 0.0,
            syllables: Vec::new(),
            loudness: Vec::new(),
        };
        if drums {
            m.drums = (0..120).map(|i| hit(i as f64 * beat, BEAT | if i % 2 == 0 { KICK } else { SNARE })).collect();
        }
        if sung {
            (m.melody.low, m.melody.high) = (57.0, 69.0);
            for bar in (1..28).step_by(2) {
                for (k, midi) in [60.0, 64.0, 67.0, 62.0].into_iter().enumerate() {
                    let start = bar as f64 * 4.0 * beat + k as f64 * beat + beat / 2.0;
                    let end = start + if k == 3 { 1.2 } else { 0.4 };
                    m.melody.notes.push(crate::song::Note { start, end, midi, level: 0.8, attack: true });
                    let (f, l) = ((start * 100.0) as usize + 2, (end * 100.0) as usize);
                    m.activity[STEM_VOCALS][f..l].fill(200);
                }
            }
        }
        (m, a)
    }

    /// The instruments play the phrase of `song` between the sung ones: struck at once, then fading
    /// slowly.
    fn play_instruments(m: &mut SongMap) {
        (m.instrument.low, m.instrument.high) = (57.0, 69.0);
        m.stem_loudness[STEM_OTHER] = 0.2;
        for bar in (0..28).step_by(2) {
            for (k, midi) in [60.0, 64.0, 67.0, 62.0].into_iter().enumerate() {
                let start = bar as f64 * 2.0 + k as f64 * 0.5 + 0.25;
                let end = start + if k == 3 { 1.2 } else { 0.4 };
                m.instrument.notes.push(crate::song::Note { start, end, midi, level: 0.8, attack: true });
                let (f, l) = ((start * 100.0) as usize, (end * 100.0) as usize);
                for i in f..l {
                    m.activity[STEM_OTHER][i] = 200 - (i - f) as u8;
                }
            }
        }
    }

    fn add_hats(m: &mut SongMap) {
        m.drums.extend((0..119).map(|i| Onset { strength: 0.5, ..hit(i as f64 * 0.5 + 0.25, HAT) }));
        m.drums.sort_by(|x, y| x.time.total_cmp(&y.time));
    }

    fn fits(parts: Parts, p: Part) -> bool {
        match parts {
            Parts::Drums => p.drum(),
            Parts::Band => matches!(p, Part::Kick | Part::Snare | Part::Instrument),
            Parts::Instruments => p == Part::Instrument,
            Parts::Voice => p == Part::Voice,
        }
    }

    #[test]
    fn every_note_is_in_the_song() {
        let (mut m, a) = song(true, true);
        play_instruments(&mut m);
        add_hats(&mut m);
        for (p, d) in Parts::ALL.into_iter().flat_map(|p| Difficulty::ALL.map(|d| (p, d))) {
            let c = generate(&m, &a, d, p);
            assert_eq!(c.parts, p);
            assert!(c.notes.len() > 20, "{p:?} {d:?}: {}", c.notes.len());
            for n in &c.notes {
                let hit = |kind| m.drums.iter().any(|o| o.is(kind) && (o.time - n.time).abs() < 1e-9);
                let started = |t: &Melody| t.notes.iter().any(|v| (v.start - n.time).abs() < 0.05);
                let real = match n.part {
                    Part::Kick => hit(KICK),
                    Part::Snare => hit(SNARE),
                    Part::Hat => hit(HAT),
                    Part::Voice => started(&m.melody),
                    Part::Instrument => started(&m.instrument),
                };
                assert!(real && fits(p, n.part), "{p:?} {d:?}: {n:?}");
            }
        }
    }

    #[test]
    fn silence_has_no_notes() {
        let (m, a) = song(false, false);
        for p in Parts::ALL {
            assert!(generate(&m, &a, Difficulty::Expert, p).notes.is_empty());
        }
    }

    #[test]
    fn hats_take_turns_beside_kick_and_snare() {
        let (mut m, a) = song(true, true);
        play_instruments(&mut m);
        // Without hats, the thumbs have nothing to do.
        let c = generate(&m, &a, Difficulty::Expert, Parts::Drums);
        assert!(c.notes.iter().all(|n| n.lane == L2 || n.lane == R2));
        add_hats(&mut m);
        let c = generate(&m, &a, Difficulty::Hard, Parts::Drums);
        assert!(c.notes.iter().filter(|n| n.part == Part::Hat).count() > 80);
        for w in c.notes.windows(2).filter(|w| w[1].part == Part::Hat && w[1].time - w[0].time < 0.3) {
            let want = if w[0].part == Part::Kick { RIGHT } else { SQUARE };
            assert_eq!(w[1].lane, want, "{w:?}");
        }
    }

    #[test]
    fn hats_never_take_the_place_of_a_kick_or_snare() {
        let (mut m, a) = song(true, false);
        let drums = |m: &SongMap, d| -> Vec<Note> {
            let c = generate(m, &a, d, Parts::Drums);
            c.notes.into_iter().filter(|n| n.part != Part::Hat).collect()
        };
        let before = Difficulty::ALL.map(|d| drums(&m, d));
        add_hats(&mut m);
        assert_eq!(Difficulty::ALL.map(|d| drums(&m, d)), before);
    }

    #[test]
    fn the_thumbs_follow_the_instruments() {
        let (mut m, a) = song(true, true);
        play_instruments(&mut m);
        let c = generate(&m, &a, Difficulty::Hard, Parts::Band);
        for n in &c.notes {
            match n.part {
                Part::Kick => assert_eq!(n.lane, L2),
                Part::Snare => assert_eq!(n.lane, R2),
                _ => assert!(n.lane == RIGHT || n.lane == SQUARE),
            }
        }
        let tune: Vec<u8> = c.notes.iter().filter(|n| n.part == Part::Instrument).map(|n| n.lane).collect();
        assert_eq!(tune.len(), 14 * 4);
        // Low, up, up, down.
        for phrase in tune.as_chunks::<4>().0 {
            assert_eq!(*phrase, [RIGHT, SQUARE, SQUARE, RIGHT]);
        }
    }

    #[test]
    fn without_drums_the_instruments_get_all_four() {
        let (mut m, a) = song(false, true);
        play_instruments(&mut m);
        for p in [Parts::Drums, Parts::Band, Parts::Instruments] {
            let c = generate(&m, &a, Difficulty::Hard, p);
            assert_eq!(c.parts, Parts::Instruments);
            let used: std::collections::BTreeSet<u8> = c.notes.iter().map(|n| n.lane).collect();
            assert!(used.len() >= 3, "{used:?}");
            assert!(c.notes.iter().all(|n| n.part == Part::Instrument));
        }
        let c = generate(&m, &a, Difficulty::Hard, Parts::Voice);
        assert!(!c.notes.is_empty() && c.notes.iter().all(|n| n.part == Part::Voice));
    }

    #[test]
    fn only_clear_starts_are_instrument_notes() {
        let count = |change: &dyn Fn(&mut SongMap)| {
            let (mut m, a) = song(true, false);
            change(&mut m);
            events(&m, &a, Parts::Instruments).len()
        };
        assert_eq!(count(&|m| play_instruments(m)), 14 * 4);
        // Strings that swell for a second.
        let swell = |m: &mut SongMap| {
            for (i, v) in m.activity[STEM_OTHER].iter_mut().enumerate() {
                *v = 20 + (i % 200).min(100) as u8 * 2;
            }
        };
        assert_eq!(count(&swell), 0);
        // A held chord that gets a little louder.
        let accents = |m: &mut SongMap| {
            for (i, v) in m.activity[STEM_OTHER].iter_mut().enumerate() {
                *v = if i % 100 < 50 { 150 } else { 110 };
            }
        };
        assert_eq!(count(&accents), 0);
        // Loud drums that leak in, ringing on.
        let leak = |m: &mut SongMap| {
            m.stem_loudness = [0.4, 0.0, 0.1, 0.0];
            for k in 0..119 {
                m.activity[STEM_DRUMS][k * 50..k * 50 + 20].fill(250);
                m.activity[STEM_OTHER][k * 50..k * 50 + 20].fill(60);
            }
        };
        assert_eq!(count(&leak), 0);
    }

    #[test]
    fn a_few_stray_notes_stay_out_of_the_band() {
        let (mut m, a) = song(true, false);
        for t in [900, 2500, 4000] {
            m.activity[STEM_OTHER][t..t + 60].fill(200);
        }
        let notes = |p| generate(&m, &a, Difficulty::Expert, p).notes;
        assert_eq!(notes(Parts::Instruments).len(), 3);
        assert!(notes(Parts::Band).iter().all(|n| n.part != Part::Instrument));
    }

    #[test]
    fn harder_has_more_and_the_gaps_hold() {
        let (mut m, a) = song(true, true);
        play_instruments(&mut m);
        add_hats(&mut m);
        for p in Parts::ALL {
            let mut last = 0;
            for d in Difficulty::ALL {
                let (c, r) = (generate(&m, &a, d, p), rules(d));
                assert!(c.notes.len() >= last, "{p:?} {d:?}");
                last = c.notes.len();
                for w in c.notes.windows(2) {
                    let dt = w[1].time - w[0].time;
                    let together = dt == 0.0 && r.together != Together::Never;
                    assert!(together || dt >= r.gap.min(r.hat_gap) - 2.0 * SAME, "{p:?} {d:?}: {dt}");
                }
            }
        }
    }

    #[test]
    fn the_groove_is_the_same_in_every_bar() {
        let (mut m, a) = song(true, false);
        add_hats(&mut m);
        // Loudness that differs from hit to hit.
        for (i, o) in m.drums.iter_mut().enumerate() {
            o.strength *= 0.6 + 0.6 * ((i * 37 % 11) as f32 / 11.0);
        }
        for d in [Difficulty::Easy, Difficulty::Hard] {
            let c = generate(&m, &a, d, Parts::Drums);
            let bar = |k: usize| -> Vec<(i64, u8)> {
                let t0 = k as f64 * 2.0;
                c.notes
                    .iter()
                    .filter(|n| (t0 - 0.01..t0 + 1.99).contains(&n.time))
                    .map(|n| (((n.time - t0) * 100.0).round() as i64, n.lane))
                    .collect()
            };
            let same = (5..25).filter(|&k| bar(k) == bar(k - 1)).count();
            assert!(same >= 17, "{d:?}: only {same} of 20 bars are like the one before");
        }
    }

    #[test]
    fn long_notes_are_held_until_the_next_one() {
        let (mut m, a) = song(true, true);
        play_instruments(&mut m);
        for (p, d) in Parts::ALL.into_iter().flat_map(|p| Difficulty::ALL.map(|d| (p, d))) {
            let c = generate(&m, &a, d, p);
            for (i, n) in c.notes.iter().enumerate().filter(|(_, n)| n.hold > 0.0) {
                assert!(!n.part.drum());
                let next = c.notes[i + 1..].iter().find(|m| m.lane == n.lane && m.time > n.time);
                assert!(next.is_none_or(|m| m.time > n.time + n.hold + 0.2));
            }
        }
        assert!(generate(&m, &a, Difficulty::Hard, Parts::Voice).notes.iter().any(|n| n.hold > 0.0));
        assert!(generate(&m, &a, Difficulty::Hard, Parts::Band).notes.iter().any(|n| n.hold > 0.0));
    }
}
