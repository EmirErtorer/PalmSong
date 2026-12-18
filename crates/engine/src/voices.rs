//! Who sings which line, for duets: each line gets a voice, so the app can
//! colour the singers apart.
//!
//! Lyrics that name their singers ("F: ...", "Pierce: ...") say it outright.
//! Otherwise the lines are told apart by ear: the pitch they're sung at and
//! the colour of the voice (its voice print, see `song::timbre`), grouped
//! into two. Listening alone can't tell one singer's chorus (higher, with
//! harmonies) from a second singer, so the song's credits say how sure it
//! must be. With two people credited ("Tom Odell, AURORA", "feat. Siedah
//! Garrett") the two groups must stand clearly apart, each with a fair share
//! of lines. Many songs have a second singer nobody credits: without credits
//! the groups must be as different as a man and a woman (`Sure::ALONE`).
//! Singers set by hand (`Lyrics::singers_set`) come before all of this.
//! When in doubt no line gets a voice, which is better than a wrong one.

use crate::lyrics::{Line, Lyrics};
use crate::song::melody::{FRAME_RATE, Melody};
use crate::song::timbre::{self, COEFFS, VoicePrint};

/// Window length and step for telling singers apart, seconds.
const WINDOW: f64 = 2.0;
const HOP: f64 = 1.0;

/// Semitones that make one step apart.
const PITCH_STEP: f32 = 5.0;
/// Cepstral change per coefficient that makes one step apart.
const TIMBRE_STEP: f32 = 1.5;
/// Steps between the two groups' middles for them to be two singers.
const MIN_APART: f32 = 1.2;
/// How different the two groups must be.
struct Sure {
    silhouette: f32,
    apart: f32,
    /// Semitones between their mean pitches.
    gap: f32,
    /// The smaller group's share of the singing.
    share: f32,
}

impl Sure {
    /// Two people are credited.
    const CREDITED: Sure = Sure { silhouette: 0.3, apart: MIN_APART, gap: 0.0, share: 0.15 };
    /// One is, or nobody knows. Chosen on 76 songs and checked on 60
    /// others: one solo song in about a hundred passes (a chorus an octave up).
    const ALONE: Sure = Sure { silhouette: 0.55, apart: 4.0, gap: 9.0, share: 0.2 };
}

/// Most swaps between singers per window (one every ten seconds or so).
const MAX_SWAPS: f32 = 0.1;

/// How a decision came out, for checks and the doctor.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Verdict {
    /// Per span: its voice, if it has one.
    pub voices: Vec<Option<u8>>,
    /// The two groups found, kept or not (for checks).
    pub groups: Vec<Option<u8>>,
    /// How well the two groups stand apart (mean silhouette, -1..1).
    pub silhouette: f32,
    /// Mean pitch of each group (MIDI).
    pub pitch: [f32; 2],
    /// How far apart the groups' middles are, in steps (see `by_ear`).
    pub apart: f32,
    /// Swaps between the groups per span, after smoothing.
    pub swaps: f32,
    pub kept: bool,
    pub why: &'static str,
}

/// A line's sound: median sung pitch and mean voice print.
fn features(span: (f64, f64), melody: &Melody, print: Option<&VoicePrint>) -> Option<Vec<f32>> {
    let (a, b) = span;
    let fr = |t: f64| (t.max(0.0) * FRAME_RATE as f64) as usize;
    let mut pitches: Vec<f32> = melody.midi[fr(a).min(melody.midi.len())..fr(b).min(melody.midi.len())]
        .iter()
        .copied()
        .filter(|&m| m > 0.0)
        .collect();
    if pitches.len() < (0.5 * FRAME_RATE) as usize {
        return None;
    }
    pitches.sort_by(|x, y| x.total_cmp(y));
    let mut out = vec![pitches[pitches.len() / 2]];
    if let Some(p) = print {
        let tf = |t: f64| (t.max(0.0) * timbre::RATE as f64) as usize;
        let mut sum = [0f32; COEFFS];
        let mut n = 0;
        for i in tf(a)..tf(b) {
            // Only where the tracker hears singing too.
            let m = fr(i as f64 / timbre::RATE as f64 + 0.05);
            if melody.midi.get(m).is_some_and(|&x| x > 0.0) {
                if let Some(c) = p.at(i) {
                    for (s, v) in sum.iter_mut().zip(c) {
                        *s += v;
                    }
                    n += 1;
                }
            }
        }
        if n < 5 {
            return None;
        }
        out.extend(sum.map(|s| s / n as f32));
    }
    Some(out)
}

fn dist(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| (x - y).powi(2)).sum::<f32>().sqrt()
}

/// Two groups of points: the assignment and the mean silhouette.
fn two_means(pts: &[Vec<f32>]) -> (Vec<u8>, f32) {
    let n = pts.len();
    let dim = pts[0].len();
    let mean: Vec<f32> = (0..dim).map(|d| pts.iter().map(|p| p[d]).sum::<f32>() / n as f32).collect();
    // Start from the point farthest from the middle and the one farthest from it.
    let far = |from: &[f32]| (0..n).max_by(|&i, &j| dist(&pts[i], from).total_cmp(&dist(&pts[j], from))).unwrap();
    let a = far(&mean);
    let b = far(&pts[a]);
    let mut c = [pts[a].clone(), pts[b].clone()];
    let mut g = vec![0u8; n];
    for _ in 0..30 {
        let mut moved = false;
        for (i, p) in pts.iter().enumerate() {
            let k = (dist(p, &c[1]) < dist(p, &c[0])) as u8;
            moved |= g[i] != k;
            g[i] = k;
        }
        for (k, ck) in c.iter_mut().enumerate() {
            let members: Vec<&Vec<f32>> =
                pts.iter().zip(&g).filter(|(_, x)| **x as usize == k).map(|(p, _)| p).collect();
            if !members.is_empty() {
                *ck = (0..dim).map(|d| members.iter().map(|p| p[d]).sum::<f32>() / members.len() as f32).collect();
            }
        }
        if !moved {
            break;
        }
    }
    let sil = (0..n)
        .map(|i| {
            let avg = |k: u8| {
                let (s, m) = (0..n)
                    .filter(|&j| j != i && g[j] == k)
                    .fold((0.0, 0), |(s, m), j| (s + dist(&pts[i], &pts[j]), m + 1));
                if m == 0 { 0.0 } else { s / m as f32 }
            };
            let (own, other) = (avg(g[i]), avg(1 - g[i]));
            if own.max(other) == 0.0 { 0.0 } else { (other - own) / own.max(other) }
        })
        .sum::<f32>()
        / n as f32;
    (g, sil)
}

/// The people a song credits: its artists ("A, B", "A; B"; "Tyler, The
/// Creator" and "Captain & Tennille" are one) and anyone featured in the
/// title or artist ("feat.", "ft.", "featuring", "with").
pub fn credited(title: Option<&str>, artist: Option<&str>) -> usize {
    let mut names: Vec<String> = Vec::new();
    let mut add = |n: &str| {
        let n = n.trim().trim_matches(|c: char| matches!(c, '(' | ')' | '[' | ']')).trim().to_lowercase();
        if !n.is_empty() && !names.contains(&n) {
            names.push(n);
        }
    };
    let people = |text: &str| {
        let lower = text.to_lowercase();
        // Cut at the featuring words, keeping what follows as people too.
        let mut parts = vec![lower.as_str()];
        for word in [" feat. ", " feat ", " ft. ", " featuring ", "(feat. ", "(ft. ", "(with ", "[feat. "] {
            parts = parts.iter().flat_map(|p| p.split(word)).collect();
        }
        parts
            .into_iter()
            .flat_map(|p| p.split(';'))
            .flat_map(|p| {
                // ", " splits unless "the" follows.
                let mut out = Vec::new();
                let mut rest = p;
                while let Some(i) = rest.find(", ") {
                    if rest[i + 2..].starts_with("the ") {
                        let j = rest[i + 2..].find(", ").map(|j| i + 2 + j);
                        match j {
                            Some(j) => {
                                out.push(&rest[..j]);
                                rest = &rest[j + 2..];
                            }
                            None => break,
                        }
                    } else {
                        out.push(&rest[..i]);
                        rest = &rest[i + 2..];
                    }
                }
                out.push(rest);
                out
            })
            .map(|s| s.split(" - ").next().unwrap_or(s).to_string())
            .collect::<Vec<String>>()
    };
    for n in people(artist.unwrap_or("")) {
        add(&n);
    }
    // In a title only what follows a featuring word names people.
    if let Some(t) = title {
        let t = t.to_lowercase();
        for word in ["feat. ", "ft. ", "featuring ", "(with "] {
            if let Some(i) = t.find(word) {
                for n in people(&t[i + word.len()..]) {
                    add(n.split(')').next().unwrap_or(&n));
                }
            }
        }
    }
    names.len()
}

/// The voice of each span (start, end in seconds on the melody's timeline),
/// for a song crediting `singers` people.
pub fn by_ear(spans: &[(f64, f64)], melody: &Melody, print: Option<&VoicePrint>, singers: usize) -> Verdict {
    let feats: Vec<Option<Vec<f32>>> = spans.iter().map(|&s| features(s, melody, print)).collect();
    let known: Vec<usize> = (0..spans.len()).filter(|&i| feats[i].is_some()).collect();
    let mut v = Verdict { voices: vec![None; spans.len()], ..Verdict::default() };
    if known.len() < 8 {
        v.why = "too few sung lines";
        return v;
    }
    // Fixed scales, so that a small difference stays small: five semitones
    // is one step, and so is a clear change in the colour of the voice
    // (the whole print, twelve numbers, weighing like one).
    let raw: Vec<&Vec<f32>> = known.iter().map(|&i| feats[i].as_ref().unwrap()).collect();
    let pts: Vec<Vec<f32>> = raw
        .iter()
        .map(|p| {
            p.iter()
                .enumerate()
                .map(|(d, &x)| if d == 0 { x / PITCH_STEP } else { x / (TIMBRE_STEP * (COEFFS as f32).sqrt()) })
                .collect()
        })
        .collect();
    let (g, sil) = two_means(&pts);
    v.silhouette = sil;
    let centre = |k: u8| {
        let m: Vec<&Vec<f32>> = pts.iter().zip(&g).filter(|(_, x)| **x == k).map(|(p, _)| p).collect();
        (0..pts[0].len()).map(|d| m.iter().map(|p| p[d]).sum::<f32>() / m.len().max(1) as f32).collect::<Vec<f32>>()
    };
    v.apart = dist(&centre(0), &centre(1));
    let pitch = |k: u8| {
        let p: Vec<f32> =
            known.iter().zip(&g).filter(|(_, x)| **x == k).map(|(&i, _)| feats[i].as_ref().unwrap()[0]).collect();
        p.iter().sum::<f32>() / p.len().max(1) as f32
    };
    v.pitch = [pitch(0), pitch(1)];
    let size = [g.iter().filter(|&&x| x == 0).count(), g.iter().filter(|&&x| x == 1).count()];
    let turns = g.windows(2).filter(|w| w[0] != w[1]).count();
    let sure = if singers < 2 { Sure::ALONE } else { Sure::CREDITED };
    let need = (known.len() as f32 * sure.share).ceil() as usize;
    let gap = (v.pitch[0] - v.pitch[1]).abs();
    // Without a voice print only pitch tells, so it must tell a lot.
    let enough = if print.is_some() {
        sil >= sure.silhouette && v.apart >= sure.apart && gap >= sure.gap
    } else {
        singers >= 2 && sil >= 0.5 && gap >= 6.0
    };
    v.why = if size[0].min(size[1]) < need.max(3) {
        "one group too small"
    } else if turns < 1 {
        "the groups don't take turns"
    } else if !enough {
        "the groups aren't clearly apart"
    } else {
        "two voices"
    };
    v.kept = v.why == "two voices";
    // The first to sing is voice 0.
    let first = g[0];
    v.groups = vec![None; spans.len()];
    for (&i, &k) in known.iter().zip(&g) {
        v.groups[i] = Some((k != first) as u8);
    }
    if first == 1 {
        v.pitch.swap(0, 1);
    }
    v.groups = smooth(spans, &v.groups);
    // Singers hold the floor for a while; groups that keep swapping are
    // the ear guessing.
    let known_groups: Vec<u8> = v.groups.iter().flatten().copied().collect();
    v.swaps = known_groups.windows(2).filter(|w| w[0] != w[1]).count() as f32 / known_groups.len().max(1) as f32;
    if v.kept && v.swaps > MAX_SWAPS {
        v.kept = false;
        v.why = "the groups keep swapping";
    }
    if v.kept {
        v.voices = v.groups.clone();
    }
    v
}

/// Names written in front of lines ("F: ...", "Pierce: ..."): taken off
/// the text and kept as the line's voice. At most four singers, each named
/// twice or more, on at least a fifth of the lines.
fn by_name(lines: &mut [Line]) -> Option<Vec<String>> {
    let name_of = |text: &str| -> Option<(String, usize)> {
        let (head, rest) = text.split_once(':')?;
        let head = head.trim().trim_start_matches(['(', '[']).trim_end_matches([')', ']']).trim();
        let ok = !head.is_empty()
            && head.chars().count() <= 24
            && head.split_whitespace().count() <= 3
            && head.chars().any(|c| c.is_alphabetic())
            && !head.chars().any(|c| c.is_ascii_digit())
            && !rest.trim().is_empty();
        ok.then(|| (head.to_string(), text.len() - rest.len()))
    };
    let named: Vec<Option<(String, usize)>> = lines.iter().map(|l| name_of(&l.text)).collect();
    let mut names: Vec<(String, usize)> = Vec::new();
    for (n, _) in named.iter().flatten() {
        match names.iter_mut().find(|(x, _)| x.eq_ignore_ascii_case(n)) {
            Some(e) => e.1 += 1,
            None => names.push((n.clone(), 1)),
        }
    }
    let count = named.iter().flatten().count();
    if names.is_empty() || names.len() > 4 || names.iter().any(|(_, c)| *c < 2) || count * 5 < lines.len() {
        return None;
    }
    let mut current = None;
    for (line, n) in lines.iter_mut().zip(named) {
        if let Some((name, cut)) = n {
            current = names.iter().position(|(x, _)| x.eq_ignore_ascii_case(&name)).map(|i| i as u8);
            line.text = line.text[cut..].trim().to_string();
            // The name was its own words, now gone.
            line.words.retain(|w| !w.text.trim_end_matches(':').eq_ignore_ascii_case(&name) && w.text.trim() != ":");
        }
        // A line without a name is sung by whoever sang the last one.
        line.voice = current;
    }
    Some(names.into_iter().map(|(n, _)| n).collect())
}

/// Gives the lines of `l` their voices: by name when the lyrics say, by ear
/// otherwise (`melody` and `print` on the lyrics' timeline).
/// `singers`: how many people the song credits (see `credited`).
pub fn label(l: &mut Lyrics, melody: Option<&Melody>, print: Option<&VoicePrint>, singers: usize) {
    // Set by hand: never guessed over.
    if l.singers_set {
        return;
    }
    if let Some(names) = by_name(&mut l.lines) {
        l.voices = names;
        return;
    }
    let Some(m) = melody else { return };
    // Short windows of singing are told apart, not the lines themselves (a
    // line can be two words): each line takes the voice most of its time
    // falls in.
    let spans = windows(m);
    let v = by_ear(&spans, m, print, singers);
    if !v.kept {
        return;
    }
    for line in &mut l.lines {
        let mut weight = [0.0f64; 2];
        for (&(a, b), voice) in spans.iter().zip(&v.voices) {
            let o = (b.min(line.end) - a.max(line.start)).max(0.0);
            if let Some(k) = voice {
                weight[(*k).min(1) as usize] += o;
            }
        }
        line.voice = (weight[0] + weight[1] > 0.0).then(|| (weight[1] > weight[0]) as u8);
    }
    l.voices = Vec::new();
}

/// Short stretches of singing to tell apart: windows of `WINDOW` s every
/// `HOP` s, kept where the voice sings at least half the time.
pub fn windows(m: &Melody) -> Vec<(f64, f64)> {
    let secs = m.midi.len() as f64 / FRAME_RATE as f64;
    let fr = |t: f64| ((t * FRAME_RATE as f64) as usize).min(m.midi.len());
    (0..)
        .map(|i| i as f64 * HOP)
        .take_while(|&t| t + WINDOW <= secs)
        .filter(|&t| {
            let f = &m.midi[fr(t)..fr(t + WINDOW)];
            f.iter().filter(|&&x| x > 0.0).count() * 2 >= f.len()
        })
        .map(|t| (t, t + WINDOW))
        .collect()
}

/// Each window's group, as the majority of it and its neighbours on either
/// side that are close in time: one singer sings for a while, so a lone
/// window of the other inside a run is noise.
fn smooth(spans: &[(f64, f64)], groups: &[Option<u8>]) -> Vec<Option<u8>> {
    (0..spans.len())
        .map(|i| {
            let g = groups[i]?;
            let near = (i.saturating_sub(2)..(i + 3).min(spans.len()))
                .filter(|&j| (spans[j].0 - spans[i].0).abs() <= 2.5 * HOP);
            let (mut a, mut b) = (0, 0);
            for j in near {
                match groups[j] {
                    Some(0) => a += 1,
                    Some(_) => b += 1,
                    None => {}
                }
            }
            Some(if a == b { g } else { (b > a) as u8 })
        })
        .collect()
}

/// Sung phrases of a melody: runs of singing with gaps under 0.6 s, at
/// least 1.5 s long.
pub fn phrases(m: &Melody) -> Vec<(f64, f64)> {
    let mut out: Vec<(f64, f64)> = Vec::new();
    let mut start = None;
    let mut last = 0.0;
    for (i, &p) in m.midi.iter().enumerate() {
        let t = i as f64 / FRAME_RATE as f64;
        if p > 0.0 {
            if start.is_some() && t - last > 0.6 {
                let s = start.take().unwrap();
                if last - s >= 1.5 {
                    out.push((s, last));
                }
            }
            if start.is_none() {
                start = Some(t);
            }
            last = t;
        }
    }
    if let Some(s) = start {
        if last - s >= 1.5 {
            out.push((s, last));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lyrics::{Source, Timing, Word};

    fn line(text: &str, start: f64) -> Line {
        Line {
            start,
            end: start + 3.0,
            text: text.into(),
            words: text.split(' ').map(|w| Word { start, end: start + 0.3, text: w.into() }).collect(),
            voice: None,
        }
    }

    fn lyrics(lines: Vec<Line>) -> Lyrics {
        Lyrics {
            lines,
            timing: Timing::Lines,
            source: Source::File,
            lang: None,
            translation: None,
            voices: vec![],
            singers_set: false,
        }
    }

    /// A melody singing `pitch(t)` for 3 s of every 4, and a voice print
    /// whose colour follows `colour(t)`.
    fn sung(secs: f64, pitch: impl Fn(f64) -> f32, colour: impl Fn(f64) -> f32) -> (Melody, VoicePrint) {
        let n = (secs * FRAME_RATE as f64) as usize;
        let midi: Vec<f32> =
            (0..n).map(|i| i as f64 / FRAME_RATE as f64).map(|t| if t % 4.0 < 3.0 { pitch(t) } else { 0.0 }).collect();
        let m = Melody { level: vec![0.8; n], midi, notes: vec![], low: 50.0, high: 70.0 };
        let frames = (0..(secs * 10.0) as usize)
            .map(|i| {
                let t = i as f64 / 10.0;
                let c = colour(t);
                let mut f = [0i8; COEFFS];
                for (k, x) in f.iter_mut().enumerate() {
                    // A little wobble so lines aren't identical.
                    *x =
                        ((c * (k as f32 + 1.0) + ((i * 7 + k * 3) % 5) as f32 - 2.0).clamp(-120.0, 120.0) as i8).max(1);
                }
                f
            })
            .collect();
        (m, VoicePrint { frames })
    }

    fn spans(secs: f64) -> Vec<(f64, f64)> {
        (0..(secs / 4.0) as usize).map(|i| (i as f64 * 4.0, i as f64 * 4.0 + 3.0)).collect()
    }

    #[test]
    fn two_singers_taking_turns() {
        // Verses of eight seconds each: him low and dark, her high and bright.
        let her = |t: f64| ((t / 16.0) as usize) % 2 == 1;
        let (m, p) = sung(128.0, |t| if her(t) { 67.0 } else { 55.0 }, |t| if her(t) { 9.0 } else { 3.0 });
        let w = windows(&m);
        let v = by_ear(&w, &m, Some(&p), 2);
        assert!(v.kept, "{v:?}");
        assert!(v.swaps <= MAX_SWAPS);
        let at = |t: f64| w.iter().position(|s| s.0 >= t).unwrap();
        assert_eq!(v.voices[at(4.0)], Some(0));
        assert_eq!(v.voices[at(20.0)], Some(1));
        assert!(v.pitch[1] > v.pitch[0]);
    }

    #[test]
    fn one_singer_stays_one() {
        // Same voice throughout, a little higher in the chorus.
        let (m, p) = sung(128.0, |t| if ((t / 16.0) as usize) % 2 == 1 { 60.0 } else { 57.0 }, |_| 5.0);
        let v = by_ear(&spans(128.0), &m, Some(&p), 2);
        assert!(!v.kept, "{v:?}");
        assert!(v.voices.iter().all(|x| x.is_none()));
        // Without a print, only a very wide pitch gap would do.
        let v = by_ear(&spans(128.0), &m, None, 2);
        assert!(!v.kept, "{v:?}");
    }

    #[test]
    fn without_credits_only_very_different_voices_count() {
        let her = |t: f64| ((t / 16.0) as usize) % 2 == 1;
        let hear = |high: f32, bright: f32, singers: usize, with_print: bool| {
            let (m, p) = sung(128.0, |t| if her(t) { high } else { 55.0 }, |t| if her(t) { bright } else { 3.0 });
            by_ear(&windows(&m), &m, with_print.then_some(&p), singers).kept
        };
        // A man and a woman an octave apart.
        assert!(hear(67.0, 9.0, 1, true));
        // Closer voices need the credits.
        assert!(hear(61.0, 6.0, 2, true));
        assert!(!hear(61.0, 6.0, 1, true));
        // Pitch alone is never enough.
        assert!(!hear(67.0, 9.0, 1, false));
    }

    #[test]
    fn lines_take_their_phrase_voice() {
        let her = |t: f64| ((t / 16.0) as usize) % 2 == 1;
        let (m, p) = sung(128.0, |t| if her(t) { 67.0 } else { 55.0 }, |t| if her(t) { 9.0 } else { 3.0 });
        // Two short lines per sung phrase, and one in a gap.
        let mut lines: Vec<Line> =
            (0..32).flat_map(|i| [line("a b", i as f64 * 4.0), line("c d", i as f64 * 4.0 + 1.5)]).collect();
        for x in lines.iter_mut() {
            x.end = x.start + 1.4;
        }
        // After the singing ends.
        lines.push(Line { start: 200.0, end: 203.0, ..line("late", 0.0) });
        let mut l = lyrics(lines);
        label(&mut l, Some(&m), Some(&p), 2);
        assert_eq!(l.lines[0].voice, Some(0));
        assert_eq!(l.lines[9].voice, Some(1));
        assert_eq!(l.lines[64].voice, None);
        // Nothing to hear the voices by: nobody gets a colour.
        let mut l2 = lyrics(vec![line("a", 0.0), line("b", 20.0)]);
        label(&mut l2, Some(&m), None, 1);
        assert!(l2.lines.iter().all(|x| x.voice.is_none()));
    }

    #[test]
    fn set_by_hand_beats_what_is_heard() {
        let her = |t: f64| ((t / 16.0) as usize) % 2 == 1;
        let (m, p) = sung(128.0, |t| if her(t) { 67.0 } else { 55.0 }, |t| if her(t) { 9.0 } else { 3.0 });
        let lines: Vec<Line> =
            (0..32).map(|i| Line { end: i as f64 * 4.0 + 3.0, ..line("a b", i as f64 * 4.0) }).collect();
        let who = |x: &Lyrics| x.lines.iter().map(|l| l.voice).collect::<Vec<_>>();
        let mut heard = lyrics(lines.clone());
        label(&mut heard, Some(&m), Some(&p), 2);
        assert!(who(&heard).contains(&Some(1)), "two voices are heard here");
        // The other way round, and one singer: both stay as they were set.
        for set in [who(&heard).iter().map(|v| v.map(|v| 1 - v)).collect::<Vec<_>>(), vec![None; 32]] {
            let mut l = lyrics(lines.clone());
            l.singers_set = true;
            l.lines.iter_mut().zip(&set).for_each(|(x, v)| x.voice = *v);
            label(&mut l, Some(&m), Some(&p), 2);
            assert_eq!(who(&l), set);
        }
    }

    #[test]
    fn credits() {
        assert_eq!(credited(Some("Rock with You"), Some("Michael Jackson")), 1);
        assert_eq!(credited(Some("Butterflies (feat. AURORA)"), Some("Tom Odell, AURORA")), 2);
        assert_eq!(credited(Some("In a Week (feat. Karen Cowley)"), Some("Hozier; Karen Cowley")), 2);
        assert_eq!(credited(Some("SHE DID IT AGAIN (feat. Zara Larsson)"), Some("Tyla")), 2);
        assert_eq!(credited(Some("Like Him (feat. Lola Young)"), Some("Tyler, The Creator")), 2);
        assert_eq!(credited(Some("Home"), Some("Edward Sharpe & The Magnetic Zeros")), 1);
        assert_eq!(credited(Some("Go Down Deh (feat. Sean Paul & Shaggy)"), Some("Spice")), 2);
        assert_eq!(
            credited(Some("The Girl Is Mine (with Paul McCartney)"), Some("Michael Jackson, Paul McCartney")),
            2
        );
        assert_eq!(credited(Some("Hey, That's No Way to Say Goodbye"), Some("Leonard Cohen")), 1);
        assert_eq!(credited(None, None), 0);
    }

    #[test]
    fn named_singers() {
        let mut l = lyrics(vec![
            line("F: I was cheated by you", 0.0),
            line("and I think you know when", 3.0),
            line("M: So I made up my mind", 6.0),
            line("it must come to an end", 9.0),
            line("F: Look at me now", 12.0),
            line("M: Will I ever learn", 15.0),
        ]);
        label(&mut l, None, None, 1);
        assert_eq!(l.voices, vec!["F", "M"]);
        assert_eq!(l.lines[0].text, "I was cheated by you");
        assert_eq!(l.lines[0].words[0].text, "I");
        let v: Vec<Option<u8>> = l.lines.iter().map(|x| x.voice).collect();
        assert_eq!(v, vec![Some(0), Some(0), Some(1), Some(1), Some(0), Some(1)]);
    }

    #[test]
    fn a_colon_in_the_words_is_not_a_name() {
        let mut l = lyrics(vec![
            line("Listen: the night is young", 0.0),
            line("we go on and on", 3.0),
            line("at 3:15 in the morning", 6.0),
            line("and nothing: nothing more", 9.0),
            line("more lines without names", 12.0),
        ]);
        label(&mut l, None, None, 2);
        assert!(l.voices.is_empty());
        assert!(l.lines.iter().all(|x| x.voice.is_none()));
        assert_eq!(l.lines[0].text, "Listen: the night is young");
    }

    #[test]
    fn nothing_breaks_on_odd_input() {
        let m = Melody { level: vec![], midi: vec![], notes: vec![], low: 0.0, high: 0.0 };
        assert!(!by_ear(&[], &m, None, 2).kept);
        assert!(!by_ear(&[(0.0, 5.0), (10.0, 2.0), (-3.0, f64::NAN)], &m, None, 2).kept);
        let (m, p) = sung(20.0, |_| 60.0, |_| 4.0);
        assert!(!by_ear(&spans(20.0), &m, Some(&p), 2).kept);
        assert!(phrases(&m).len() >= 4);
    }
}
