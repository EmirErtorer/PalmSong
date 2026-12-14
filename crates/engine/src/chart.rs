//! Charts for Play along: which notes to press, made from what's really
//! played in the song.
//!
//! Every note comes from the song map (the separated stems): a drum hit, a
//! sung note or a note of the lead instrument. Nothing is put on the beat
//! just because a beat is there.
//!
//! The four buttons always mean the same:
//!
//! ```text
//! L2  kick    →  the tune goes down    □  the tune goes up    R2  snare
//! ```
//!
//! Where no drums play (an acoustic song, a long break), the tune uses all
//! four buttons like a small piano, low to high from left to right.
//!
//! A difficulty picks the most important notes. A drum hit counts more when
//! the same hit is there in the bars around it, so the groove stays the same
//! from bar to bar instead of following small differences in loudness.

use serde::{Deserialize, Serialize};

use crate::analysis::{Analysis, HAT, KICK, SNARE};
use crate::song::{ACTIVITY_RATE, BEAT, STEM_OTHER, STEM_VOCALS, SongMap};

pub const LANES: usize = 4;
pub const L2: u8 = 0;
pub const RIGHT: u8 = 1;
pub const SQUARE: u8 = 2;
pub const R2: u8 = 3;

/// Part of a saved best score's name: scores of other charts don't compare.
pub const CHART_VERSION: u32 = 2;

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
    hats: bool,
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
            hats: false,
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
            hats: false,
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
            hats: false,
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
            hats: true,
        },
    }
}

/// Two sounds this close are one moment.
const SAME: f64 = 0.045;
/// Without a drum hit for this long, the tune gets all four buttons.
const NO_DRUMS: f64 = 5.0;
/// At least this much of a chart is the tune, if the song has one.
const TUNE_SHARE: f32 = 0.3;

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
    let best = (c - 2..=c + 7)
        .max_by(|&a, &b| rise(a).total_cmp(&rise(b)))
        .unwrap_or(c);
    // Nothing starts here (a glide): the tracker knows better.
    if rise(best) < 0.25 {
        return start + 0.015;
    }
    best as f64 / ACTIVITY_RATE as f64
}

/// Everything in the song that could become a note, in time order.
pub fn events(map: &SongMap, a: &Analysis) -> Vec<Event> {
    let mut out = drum_events(map, a);
    out.extend(voice_events(map, a));
    out.extend(instrument_events(map, a));
    out.sort_by(|x, y| x.time.total_cmp(&y.time));
    out
}

fn drum_events(map: &SongMap, a: &Analysis) -> Vec<Event> {
    let downbeat = a
        .downbeats
        .first()
        .and_then(|d| a.beats.iter().position(|b| (b - d).abs() < 0.02))
        .unwrap_or(0);
    let pos: Vec<Option<f64>> = map.drums.iter().map(|o| beat_pos(&a.beats, o.time)).collect();
    // How many of the four bars before and after have the same hit, and how
    // strong it is there on average.
    let around = |i: usize, kind: u8| -> (f32, f32) {
        let own = map.drums[i].strength;
        let Some(p) = pos[i] else { return (0.0, own) };
        let (mut found, mut sum) = (0, own);
        for bar in [-4.0, -3.0, -2.0, -1.0, 1.0, 2.0, 3.0, 4.0] {
            let want = p + 4.0 * bar;
            // Hits are in time order, so their positions are, too.
            let from = pos.partition_point(|q| q.is_none_or(|q| q < want - 0.12));
            let same = (from..pos.len())
                .take_while(|&j| pos[j].is_some_and(|q| q < want + 0.12))
                .find(|&j| map.drums[j].kinds & kind != 0);
            if let Some(j) = same {
                found += 1;
                sum += map.drums[j].strength;
            }
        }
        (found as f32 / 8.0, sum / (found + 1) as f32)
    };
    let mut out = Vec::new();
    for (i, o) in map.drums.iter().enumerate() {
        for (kind, part) in [(KICK, Part::Kick), (SNARE, Part::Snare), (HAT, Part::Hat)] {
            if o.kinds & kind == 0 || (part == Part::Hat && o.kinds & (KICK | SNARE) != 0) {
                continue;
            }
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
            let (support, strength) = around(i, kind);
            let mut score = 0.2 + 0.3 * support + place + 0.15 * strength;
            if o.kinds & BEAT != 0 {
                score += 0.1;
            }
            if part == Part::Hat {
                score = 0.1 + 0.15 * strength;
            }
            out.push(Event {
                time: o.time,
                part,
                score,
                length: 0.0,
                pitch: 0.0,
                first: false,
            });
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
        out.push(Event {
            time,
            part: Part::Voice,
            score,
            length,
            pitch: n.midi,
            first,
        });
    }
    out
}

fn on_beat(a: &Analysis, t: f64) -> bool {
    beat_pos(&a.beats, t).is_some_and(|p| (p - p.round()).abs() < 0.12)
}

/// The notes of guitars, keys, strings: an onset in the song at a moment
/// where the instruments' stem gets louder and no drum explains it.
fn instrument_events(map: &SongMap, a: &Analysis) -> Vec<Event> {
    let act = &map.activity[STEM_OTHER];
    let level = |t: f64| map.activity_at(STEM_OTHER, t);
    // How loud the instruments are next to the voice, over the whole song.
    let share = map.stem_loudness[STEM_OTHER] / map.stem_loudness.iter().fold(1e-6f32, |m, &v| m.max(v));
    let mut out: Vec<Event> = Vec::new();
    for o in &a.onsets {
        let i = map.drum_index(o.time - SAME);
        if map.drums.get(i).is_some_and(|d| d.time < o.time + SAME) {
            continue;
        }
        let c = (o.time * ACTIVITY_RATE as f64).round() as usize;
        let db = |i: usize| (act.get(i).copied().unwrap_or(0) as f32 + 6.0).ln();
        // Louder within 50 ms than just before.
        let before = db(c.saturating_sub(3)).min(db(c.saturating_sub(2)));
        let after = (c..c + 5).map(db).fold(0.0f32, f32::max);
        let rise = after - before;
        if rise < 0.22 || level(o.time + 0.03) < 0.15 {
            continue;
        }
        if out.last().is_some_and(|l| o.time - l.time < 0.08) {
            continue;
        }
        let sung = map.melody.level.get(c + 3).copied().unwrap_or(0.0);
        // The lead line that sounds here, for its pitch and length.
        let notes = &map.instrument.notes;
        let k = notes.partition_point(|n| n.end < o.time + 0.06);
        let lead = notes.get(k).filter(|n| n.start < o.time + 0.1);
        let mut score = 0.2 + 0.3 * (rise / 1.2).min(1.0) + 0.2 * level(o.time + 0.03) * share + 0.1 * o.strength;
        if on_beat(a, o.time) {
            score += 0.15;
        }
        // Follow the voice while it sings.
        score -= 0.45 * sung;
        let first = out.last().is_none_or(|l| o.time - l.time > 1.0);
        out.push(Event {
            time: o.time,
            part: Part::Instrument,
            score,
            length: lead.map_or(0.0, |n| (n.end - o.time).max(0.0)),
            pitch: lead.map_or(0.0, |n| n.midi),
            first,
        });
    }
    out
}

pub fn generate(map: &SongMap, a: &Analysis, d: Difficulty) -> Chart {
    let r = rules(d);
    let all = events(map, a);
    // A steady beat would leave two of the four buttons without work. Where
    // that happens, the tune counts more, until it has its share.
    let mut chosen = Vec::new();
    for more in [0.0, 0.1, 0.2, 0.3, 0.4, 0.5] {
        chosen = choose(&all, &r, more);
        let tune = chosen.iter().filter(|e| !e.part.drum()).count();
        if tune as f32 >= TUNE_SHARE * chosen.len() as f32 {
            break;
        }
    }
    let mut notes = lanes(&chosen, map, &r);
    holds(&mut notes, &chosen, d, &r);
    Chart {
        notes,
        difficulty: d,
        tempo: a.tempo,
        duration: map.duration,
    }
}

/// The events that become notes, in time order.
fn choose(all: &[Event], r: &Rules, more_tune: f32) -> Vec<Event> {
    let score = |e: &Event| e.score + if e.part.drum() { 0.0 } else { more_tune };
    let mut order: Vec<&Event> = all
        .iter()
        .filter(|e| e.score >= r.least && (r.hats || e.part != Part::Hat))
        .collect();
    order.sort_by(|x, y| score(y).total_cmp(&score(x)).then(x.time.total_cmp(&y.time)));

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
                room &= dt >= r.gap;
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
fn lanes(chosen: &[Event], map: &SongMap, r: &Rules) -> Vec<Note> {
    let drums_near = |t: f64| {
        let i = map.drum_index(t);
        let after = map.drums.get(i).is_some_and(|o| o.time - t < NO_DRUMS);
        let before = i.checked_sub(1).is_some_and(|j| t - map.drums[j].time < NO_DRUMS);
        // In the middle of a short break the buttons don't change.
        after && before || (before && i == map.drums.len() && map.duration - t < NO_DRUMS) || {
            let next = map.drums.get(i).map_or(f64::MAX, |o| o.time);
            let prev = i.checked_sub(1).map_or(f64::MIN, |j| map.drums[j].time);
            next - prev < 2.0 * NO_DRUMS
        }
    };
    let mut last: Option<(f64, f32, u8, bool)> = None; // time, pitch, lane, four
    let mut last_on = [f64::MIN; LANES];
    let mut notes = Vec::with_capacity(chosen.len());
    for e in chosen {
        let lane = match e.part {
            Part::Kick => L2,
            Part::Snare => R2,
            _ => {
                let four = !drums_near(e.time);
                let (low, high) = if four { (L2, R2) } else { (RIGHT, SQUARE) };
                let lane = match last {
                    Some((t, pitch, lane, f)) if f == four && e.time - t < 4.0 => {
                        let step = if e.pitch > 0.0 && pitch > 0.0 { e.pitch - pitch } else { 0.0 };
                        let known = e.pitch > 0.0 && pitch > 0.0;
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
                last = Some((e.time, if e.pitch > 0.0 { e.pitch } else { last.map_or(0.0, |l| l.1) }, lane, four));
                lane
            }
        };
        if e.time - last_on[lane as usize] < 0.6 * r.lane_gap {
            continue;
        }
        last_on[lane as usize] = e.time;
        notes.push(Note {
            time: e.time,
            lane,
            hold: 0.0,
            part: e.part,
        });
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
        let next = notes[i + 1..]
            .iter()
            .find(|m| m.time > n.time && in_the_way(m))
            .map_or(f64::MAX, |m| m.time);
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
        Onset {
            time,
            strength: 0.8,
            kinds,
            low: 0.0,
            mid: 0.0,
            high: 0.0,
            pan: 0.0,
        }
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
        };
        if drums {
            m.drums = (0..120)
                .map(|i| hit(i as f64 * beat, BEAT | if i % 2 == 0 { KICK } else { SNARE }))
                .collect();
        }
        if sung {
            (m.melody.low, m.melody.high) = (57.0, 69.0);
            for bar in (1..28).step_by(2) {
                for (k, midi) in [60.0, 64.0, 67.0, 62.0].into_iter().enumerate() {
                    let start = bar as f64 * 4.0 * beat + k as f64 * beat + beat / 2.0;
                    let end = start + if k == 3 { 1.2 } else { 0.4 };
                    m.melody.notes.push(crate::song::Note {
                        start,
                        end,
                        midi,
                        level: 0.8,
                        attack: true,
                    });
                    let (f, l) = ((start * 100.0) as usize + 2, (end * 100.0) as usize);
                    m.activity[STEM_VOCALS][f..l].fill(200);
                }
            }
        }
        (m, a)
    }

    #[test]
    fn every_note_is_in_the_song() {
        let (m, a) = song(true, true);
        for d in Difficulty::ALL {
            let c = generate(&m, &a, d);
            assert!(c.notes.len() > 40, "{d:?}: {}", c.notes.len());
            for n in &c.notes {
                let real = match n.part {
                    Part::Kick => m.drums.iter().any(|o| o.is(KICK) && (o.time - n.time).abs() < 1e-9),
                    Part::Snare => m.drums.iter().any(|o| o.is(SNARE) && (o.time - n.time).abs() < 1e-9),
                    _ => m.melody.notes.iter().any(|v| (v.start - n.time).abs() < 0.05),
                };
                assert!(real, "{d:?}: {n:?}");
            }
        }
    }

    #[test]
    fn silence_has_no_notes() {
        let (m, a) = song(false, false);
        assert!(generate(&m, &a, Difficulty::Expert).notes.is_empty());
    }

    #[test]
    fn kicks_and_snares_have_their_own_trigger() {
        let (m, a) = song(true, true);
        let c = generate(&m, &a, Difficulty::Hard);
        for n in &c.notes {
            match n.part {
                Part::Kick => assert_eq!(n.lane, L2),
                Part::Snare => assert_eq!(n.lane, R2),
                _ => assert!(n.lane == RIGHT || n.lane == SQUARE),
            }
        }
    }

    #[test]
    fn the_thumbs_follow_the_tune() {
        let (m, a) = song(true, true);
        let c = generate(&m, &a, Difficulty::Hard);
        let tune: Vec<u8> = c.notes.iter().filter(|n| n.part == Part::Voice).map(|n| n.lane).collect();
        // Low, up, up, down.
        for phrase in tune.chunks_exact(4) {
            assert_eq!(phrase, [RIGHT, SQUARE, SQUARE, RIGHT]);
        }
    }

    #[test]
    fn without_drums_the_tune_gets_all_four() {
        let (m, a) = song(false, true);
        let c = generate(&m, &a, Difficulty::Hard);
        let used: std::collections::BTreeSet<u8> = c.notes.iter().map(|n| n.lane).collect();
        assert!(used.len() >= 3, "{used:?}");
        assert!(c.notes.iter().all(|n| n.part == Part::Voice));
    }

    #[test]
    fn harder_has_more_and_the_gaps_hold() {
        let (m, a) = song(true, true);
        let mut last = 0;
        for d in Difficulty::ALL {
            let (c, r) = (generate(&m, &a, d), rules(d));
            assert!(c.notes.len() >= last, "{d:?}");
            last = c.notes.len();
            for w in c.notes.windows(2) {
                let dt = w[1].time - w[0].time;
                let together = dt == 0.0 && r.together != Together::Never;
                assert!(together || dt >= r.gap - 2.0 * SAME, "{d:?}: {dt}");
            }
        }
    }

    #[test]
    fn the_groove_is_the_same_in_every_bar() {
        let (mut m, a) = song(true, false);
        // Loudness that differs from hit to hit.
        for (i, o) in m.drums.iter_mut().enumerate() {
            o.strength = 0.5 + 0.5 * ((i * 37 % 11) as f32 / 11.0);
        }
        let c = generate(&m, &a, Difficulty::Easy);
        let bar = |k: usize| -> Vec<(i64, u8)> {
            let t0 = k as f64 * 2.0;
            c.notes
                .iter()
                .filter(|n| (t0 - 0.01..t0 + 1.99).contains(&n.time))
                .map(|n| (((n.time - t0) * 100.0).round() as i64, n.lane))
                .collect()
        };
        let same = (5..25).filter(|&k| bar(k) == bar(k - 1)).count();
        assert!(same >= 17, "only {same} of 20 bars are like the one before");
    }

    #[test]
    fn long_notes_are_held_until_the_next_one() {
        let (m, a) = song(true, true);
        for d in Difficulty::ALL {
            let c = generate(&m, &a, d);
            for (i, n) in c.notes.iter().enumerate().filter(|(_, n)| n.hold > 0.0) {
                assert_eq!(n.part, Part::Voice);
                let next = c.notes[i + 1..].iter().find(|m| m.lane == n.lane && m.time > n.time);
                assert!(next.is_none_or(|m| m.time > n.time + n.hold + 0.2));
            }
        }
        assert!(generate(&m, &a, Difficulty::Hard).notes.iter().any(|n| n.hold > 0.0));
    }
}
