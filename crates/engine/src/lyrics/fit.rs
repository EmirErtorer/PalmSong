//! Fitting words to the voice: to its notes, to what Whisper heard, and to taps.

use serde::Deserialize;

use super::files::is_section_label;
use super::{Line, Lyrics, Source, Timing, Word, line_syllables, syllables};
use crate::song::melody::Note;

/// Put written lines on the singing. Whisper hears the right words but often starts a line
/// seconds before the voice, so each line moves to the sung notes between its neighbours, its
/// words onto their syllables.
pub fn fit_to_voice(l: &mut Lyrics, notes: &[Note]) {
    const REACH: f64 = 0.5;
    let spans: Vec<(f64, f64)> = l.lines.iter().map(|x| (x.start, x.end)).collect();
    for (k, line) in l.lines.iter_mut().enumerate() {
        let lo = (spans[k].0 - REACH).max(if k > 0 { spans[k - 1].1 } else { f64::MIN });
        let hi = (spans[k].1 + REACH).min(spans.get(k + 1).map_or(f64::MAX, |n| n.0));
        let sung: Vec<Note> =
            notes.iter().filter(|n| n.level >= QUIET && n.start >= lo && n.start < hi).copied().collect();
        let (Some(first), Some(last)) = (sung.first(), sung.last()) else { continue };
        // Far off means these notes are someone else's line: leave it.
        if (first.start - line.start).abs() > 4.0 {
            continue;
        }
        let words = words_on_notes(&line.text, &sung);
        if words.is_empty() {
            continue;
        }
        line.start = first.start;
        line.end = last.end.max(first.start + 0.2);
        line.words = words;
    }
}

/// Lines that moved along with a tapped one: those after `from` and before `to`.
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Along {
    pub from: usize,
    pub to: usize,
    /// When `from` started before it was tapped.
    pub was: f64,
}

/// Lines whose starts were tapped along with the song.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Taps {
    pub lines: Vec<usize>,
    /// Lines that move as much as a tapped one did.
    pub along: Vec<Along>,
    /// The other lines have times of their own.
    pub timed: bool,
    /// Where the song ends (seconds).
    pub end: f64,
}

/// Put lines tapped by hand in place: each goes to the sung note it was meant for, its words onto
/// the notes after. Others keep their times where those fit in between, or are spread out where
/// not.
pub fn place_tapped(lines: &mut [Line], taps: &Taps, notes: &[Note]) {
    /// Lines never start closer together than this.
    const GAP: f64 = 0.1;
    let Taps { lines: tapped, along, timed, end } = taps;
    let (timed, end) = (*timed, *end);
    let mut known = vec![false; lines.len()];
    let mut last = f64::MIN;
    for k in 0..lines.len() {
        if tapped.contains(&k) {
            let t = sung_near(lines[k].start, notes).max(last + GAP);
            lines[k].start = t.max(0.0);
            (known[k], last) = (true, lines[k].start);
        }
    }
    for k in (0..lines.len()).filter(|k| !tapped.contains(k)) {
        // The nearest tapped line before it that took it along.
        if let Some(a) = along.iter().filter(|a| a.from < k && k < a.to).max_by_key(|a| a.from) {
            let by = lines[a.from].start - a.was;
            move_line(&mut lines[k], by);
        }
    }
    if timed {
        let mut before = f64::MIN;
        for k in 0..lines.len() {
            let after = (k + 1..lines.len()).find(|&j| tapped.contains(&j)).map_or(f64::MAX, |j| lines[j].start);
            let t = lines[k].start;
            known[k] |= t >= before + GAP && t <= after - GAP;
            if known[k] {
                before = t;
            }
        }
    }
    let mut k = 0;
    while k < lines.len() {
        if known[k] {
            k += 1;
            continue;
        }
        let run = (k..lines.len()).take_while(|&j| !known[j]).count();
        let from = if k > 0 { lines[k - 1].start } else { 0.0 };
        // After the last one, about a line every three seconds.
        let to = match lines.get(k + run) {
            Some(next) => next.start,
            None => end.min(from + 3.0 * (run + 1) as f64).max(from + GAP * (run + 1) as f64),
        };
        let step = (to - from) / if k > 0 { run + 1 } else { run.max(1) } as f64;
        for i in 0..run {
            lines[k + i].start = from + step * if k > 0 { i + 1 } else { i } as f64;
            // Its words are timed afresh with it.
            lines[k + i].words.clear();
        }
        k += run;
    }
    for k in 0..lines.len() {
        let next = lines.get(k + 1).map_or(end.max(lines[k].start + GAP), |n| n.start);
        let l = &mut lines[k];
        if tapped.contains(&k) || l.words.is_empty() {
            // Without notes the words wait: they're timed when the song is
            // prepared.
            l.words = if notes.is_empty() { Vec::new() } else { spread_words(&l.text, l.start, next, notes) };
            l.end = next;
        }
        l.end = l.words.last().map_or(l.end, |w| w.end).clamp(l.start, next);
    }
}

/// Move a line and its words by `by` seconds, not past the start of the song.
fn move_line(l: &mut Line, by: f64) {
    let words = l.words.iter_mut().flat_map(|w| [&mut w.start, &mut w.end]);
    for t in [&mut l.start, &mut l.end].into_iter().chain(words) {
        *t = (*t + by).max(0.0);
    }
}

/// The start of the sung note a tap at `t` was meant for: the nearest one,
/// better still one after a breath. The tap itself when nothing is sung.
fn sung_near(t: f64, notes: &[Note]) -> f64 {
    const REACH: f64 = 0.35;
    let heard: Vec<&Note> = notes.iter().filter(|n| n.level >= QUIET).collect();
    let first = heard.partition_point(|n| n.start < t - REACH);
    let off = |k: usize| {
        let breath = k == 0 || heard[k].start - heard[k - 1].end > 0.15;
        (heard[k].start - t).abs() - if breath { 0.2 } else { 0.0 }
    };
    (first..heard.len())
        .take_while(|&k| heard[k].start <= t + REACH)
        .min_by(|&a, &b| off(a).total_cmp(&off(b)))
        .map_or(t, |k| heard[k].start)
}

/// A word reduced to what's compared: lower case letters and digits.
fn norm(w: &str) -> String {
    w.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// How alike two words are, 0..1 (1 - edit distance / longer length).
fn alike(a: &str, b: &str) -> f32 {
    if a == b {
        return 1.0;
    }
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut prev = row[0];
        row[0] = i;
        for j in 1..=b.len() {
            let keep = row[j];
            row[j] = (row[j] + 1).min(row[j - 1] + 1).min(prev + usize::from(a[i - 1] != b[j - 1]));
            prev = keep;
        }
    }
    1.0 - row[b.len()] as f32 / a.len().max(b.len()) as f32
}

/// Plain lyrics timed by what was heard: the words are matched in order to a transcript of the
/// singing, mishearings and all, and take its times. Counting notes drifts when the singer never
/// pauses; words can't. None when too few match.
pub fn by_transcript(text: &str, source: Source, heard: &Lyrics) -> Option<Lyrics> {
    let plain: Vec<String> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !is_section_label(l) && line_syllables(l) > 0)
        .map(str::to_string)
        .collect();
    // Ours: (line, text, normalised); theirs: (normalised, start, end).
    let ours: Vec<(usize, &str, String)> = plain
        .iter()
        .enumerate()
        .flat_map(|(k, l)| l.split_whitespace().map(move |w| (k, w, norm(w))))
        .filter(|(_, _, n)| !n.is_empty())
        .collect();
    let theirs: Vec<(String, f64, f64)> = heard
        .lines
        .iter()
        .flat_map(|l| l.words.iter().map(|w| (norm(&w.text), w.start, w.end)))
        .filter(|(n, _, _)| !n.is_empty())
        .collect();
    let (n, m) = (ours.len(), theirs.len());
    if n == 0 || m == 0 {
        return None;
    }
    // Global alignment: a match scores by likeness, a skip on either side costs a little (a
    // chorus written once, words the transcript drops or adds).
    const GAP: f32 = -0.4;
    let score = |i: usize, j: usize| {
        let a = alike(&ours[i].2, &theirs[j].0);
        if a >= 0.5 { 2.0 * a - 0.6 } else { -1.0 }
    };
    let mut dp = vec![0f32; (n + 1) * (m + 1)];
    let at = |i: usize, j: usize| i * (m + 1) + j;
    for i in 1..=n {
        dp[at(i, 0)] = GAP * i as f32;
    }
    for j in 1..=m {
        dp[at(0, j)] = GAP * j as f32;
    }
    for i in 1..=n {
        for j in 1..=m {
            let d = dp[at(i - 1, j - 1)] + score(i - 1, j - 1);
            let u = dp[at(i - 1, j)] + GAP;
            let l = dp[at(i, j - 1)] + GAP;
            dp[at(i, j)] = d.max(u).max(l);
        }
    }
    let mut time: Vec<Option<(f64, f64)>> = vec![None; n];
    let (mut i, mut j) = (n, m);
    while i > 0 && j > 0 {
        let here = dp[at(i, j)];
        if (here - (dp[at(i - 1, j - 1)] + score(i - 1, j - 1))).abs() < 1e-4 {
            if alike(&ours[i - 1].2, &theirs[j - 1].0) >= 0.5 {
                time[i - 1] = Some((theirs[j - 1].1, theirs[j - 1].2));
            }
            i -= 1;
            j -= 1;
        } else if (here - (dp[at(i - 1, j)] + GAP)).abs() < 1e-4 {
            i -= 1;
        } else {
            j -= 1;
        }
    }
    let matched = time.iter().filter(|t| t.is_some()).count();
    if (matched as f32) < 0.35 * n as f32 {
        return None;
    }
    // Words not heard get times between the heard ones around them, by
    // syllables; at either end, at a steady pace away from the nearest.
    const PER_SYL: f64 = 0.3;
    let syl: Vec<f64> = ours.iter().map(|(_, w, _)| syllables(w).max(1) as f64).collect();
    let mut k = 0;
    while k < n {
        if time[k].is_some() {
            k += 1;
            continue;
        }
        let a = k;
        while k < n && time[k].is_none() {
            k += 1;
        }
        let run: f64 = syl[a..k].iter().sum();
        let (from, to) = match (a.checked_sub(1).and_then(|p| time[p]), time.get(k).copied().flatten()) {
            (Some(p), Some(q)) => (p.1, q.0.max(p.1)),
            (Some(p), None) => (p.1, p.1 + run * PER_SYL),
            (None, Some(q)) => ((q.0 - run * PER_SYL).max(0.0), q.0),
            (None, None) => return None,
        };
        let mut t = from;
        for x in a..k {
            let len = (to - from) * syl[x] / run;
            time[x] = Some((t, t + len));
            t += len;
        }
    }
    let mut lines: Vec<Line> = plain
        .iter()
        .map(|text| Line { start: 0.0, end: 0.0, text: text.clone(), words: Vec::new(), voice: None })
        .collect();
    for (x, (line, w, _)) in ours.iter().enumerate() {
        let (s, e) = time[x]?;
        lines[*line].words.push(Word { start: s, end: e, text: w.to_string() });
    }
    lines.retain(|l| !l.words.is_empty());
    for l in &mut lines {
        l.start = l.words[0].start;
        l.end = l.words[l.words.len() - 1].end;
    }
    Some(Lyrics::new(lines, Timing::Aligned, source))
}

/// Silence that ends a sung phrase.
const PHRASE_GAP: f64 = 0.25;

/// Quieter notes (relative to the loud singing) are left out: breaths,
/// bleed from other instruments.
const QUIET: f32 = 0.12;

/// A run of sung notes without a pause, as [start, end) note indices.
#[derive(Clone, Copy, Debug)]
struct Phrase {
    a: usize,
    b: usize,
    start: f64,
    end: f64,
    /// New syllables in it: notes the voice attacked.
    attacks: f64,
}

fn phrases(notes: &[Note]) -> Vec<Phrase> {
    let mut out: Vec<Phrase> = Vec::new();
    for (i, n) in notes.iter().enumerate() {
        let new_syllable = if n.attack { 1.0 } else { 0.0 };
        match out.last_mut() {
            Some(p) if n.start - p.end <= PHRASE_GAP => {
                p.b = i + 1;
                p.end = p.end.max(n.end);
                p.attacks += new_syllable;
            }
            _ => out.push(Phrase { a: i, b: i + 1, start: n.start, end: n.end, attacks: new_syllable.max(1.0) }),
        }
    }
    out
}

/// Split phrases at their widest gap between notes, widest first, until
/// there are `want` of them or none can be split.
fn split_phrases(mut ph: Vec<Phrase>, notes: &[Note], want: usize) -> Vec<Phrase> {
    let make = |a: usize, b: usize| Phrase {
        a,
        b,
        start: notes[a].start,
        end: notes[a..b].iter().map(|n| n.end).fold(f64::MIN, f64::max),
        attacks: (notes[a..b].iter().filter(|n| n.attack).count() as f64).max(1.0),
    };
    while ph.len() < want {
        // The widest gap inside any phrase: (phrase, note it starts at, gap).
        let mut best: Option<(usize, usize, f64)> = None;
        for (k, p) in ph.iter().enumerate() {
            for i in p.a + 1..p.b {
                let gap = notes[i].start - notes[i - 1].end;
                if best.is_none_or(|(_, _, g)| gap > g) {
                    best = Some((k, i, gap));
                }
            }
        }
        let Some((k, i, _)) = best else { break };
        let p = ph[k];
        ph.splice(k..=k, [make(p.a, i), make(i, p.b)]);
    }
    ph
}

/// Which notes each line is sung on, as [start, end) into `notes`, or None with too little
/// singing to tell. Lines take whole phrases; phrases the text doesn't have (a repeated chorus,
/// humming) are skipped.
pub(super) fn align(lines: &[String], notes: &[Note]) -> Option<Vec<(usize, usize)>> {
    let loud: Vec<usize> = (0..notes.len()).filter(|&i| notes[i].level >= QUIET).collect();
    let kept: Vec<Note> = loud.iter().map(|&i| notes[i]).collect();
    let l = lines.len();
    // Fast singing with barely a breath has fewer pauses than lines: cut
    // the runs at their widest gaps until there are some to spare.
    let ph = split_phrases(phrases(&kept), &kept, l + l / 4);
    if ph.len() < l || kept.len() < 4 {
        return None;
    }
    let syl: Vec<f64> = lines.iter().map(|t| line_syllables(t) as f64).collect();
    // How many attacked notes a syllable takes isn't known: ornamented
    // singing has more. Try a few and keep the best fit.
    let mut best: Option<(f64, Vec<(usize, usize)>)> = None;
    for rate in [0.8, 1.0, 1.3, 1.7, 2.2, 3.0, 4.0] {
        if let Some((cost, spans)) = align_phrases(&syl, &ph, rate)
            && best.as_ref().is_none_or(|(c, _)| cost < *c)
        {
            best = Some((cost, spans));
        }
    }
    let (_, spans) = best?;
    // Back to indices into all the notes.
    Some(spans.into_iter().map(|(p, q)| (loud[ph[p].a], loud[ph[q - 1].b - 1] + 1)).collect())
}

/// Lines onto runs of phrases for one guess of attacks per syllable.
/// Returns the cost and each line's [first, last + 1) phrase.
fn align_phrases(syl: &[f64], ph: &[Phrase], rate: f64) -> Option<(f64, Vec<(usize, usize)>)> {
    const MAX_RUN: usize = 6;
    let (l, n) = (syl.len(), ph.len());
    let mut cost = vec![vec![f64::INFINITY; n + 1]; l + 1];
    let mut from = vec![vec![(0usize, false); n + 1]; l + 1];
    cost[0][0] = 0.0;
    for k in 0..=l {
        for p in 0..n {
            let base = cost[k][p];
            if !base.is_finite() {
                continue;
            }
            // Skip this phrase: it isn't in the text.
            let skip = base + 0.9 + 0.15 * ph[p].attacks.min(8.0);
            if skip < cost[k][p + 1] {
                cost[k][p + 1] = skip;
                from[k][p + 1] = (p, false);
            }
            if k == l {
                continue;
            }
            let want = rate * syl[k];
            let mut attacks = 0.0;
            for q in p + 1..=(p + MAX_RUN).min(n) {
                attacks += ph[q - 1].attacks;
                let size = (attacks / want).ln();
                // A syllable lasts roughly 0.15 to 1 s.
                let per = (ph[q - 1].end - ph[p].start) / syl[k];
                let pace = (per / 0.4).ln();
                let c = base + size * size + 0.4 * pace * pace + 0.3 * (q - p - 1) as f64;
                if c < cost[k + 1][q] {
                    cost[k + 1][q] = c;
                    from[k + 1][q] = (p, true);
                }
            }
        }
    }
    if !cost[l][n].is_finite() {
        return None;
    }
    let total = cost[l][n] / l as f64;
    let mut spans = vec![(0, 0); l];
    let (mut k, mut q) = (l, n);
    while q > 0 {
        let (p, line) = from[k][q];
        if line {
            k -= 1;
            spans[k] = (p, q);
        }
        q = p;
    }
    (k == 0).then_some((total, spans))
}

/// The words of a line on its notes, by syllables. Only notes the voice
/// attacked start a syllable, when there are enough of them.
pub(super) fn words_on_notes(text: &str, all: &[Note]) -> Vec<Word> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let attacked: Vec<Note> = all.iter().filter(|n| n.attack && n.level >= QUIET).copied().collect();
    let notes: &[Note] = if attacked.len() >= words.len() { &attacked } else { all };
    if notes.is_empty() || words.is_empty() {
        return Vec::new();
    }
    let syl: Vec<usize> = words.iter().map(|w| syllables(w).max(1)).collect();
    let total: usize = syl.iter().sum::<usize>().max(1);
    let mut out = Vec::new();
    let mut before = 0;
    for (k, w) in words.iter().enumerate() {
        let a = (before * notes.len()) / total;
        before += syl[k];
        let b = ((before * notes.len()) / total).max(a + 1).min(notes.len());
        let a = a.min(notes.len() - 1);
        out.push(Word { start: notes[a].start, end: notes[b - 1].end, text: w.to_string() });
    }
    out
}

/// Words for a line with a start time from the file: on the notes sung
/// before the next line if there are enough, else evenly by syllables.
pub(super) fn spread_words(text: &str, start: f64, next: f64, notes: &[Note]) -> Vec<Word> {
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.is_empty() {
        return Vec::new();
    }
    let total = line_syllables(text);
    let sung: Vec<Note> = notes.iter().filter(|n| n.start >= start - 0.15 && n.start < next - 0.05).copied().collect();
    if sung.len() * 2 >= total {
        return words_on_notes(text, &sung);
    }
    // About a third of a second per syllable, never past the next line.
    let end = next.min(start + total as f64 * 0.35).max(start + 0.2);
    let per = (end - start) / total as f64;
    let mut at = start;
    words
        .iter()
        .map(|w| {
            let s = syllables(w).max(1) as f64;
            let word = Word { start: at, end: at + s * per, text: w.to_string() };
            at += s * per;
            word
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::files::{from_text, to_lrc};
    use super::super::tests::untimed;
    use super::*;
    use crate::song::melody::Melody;

    #[test]
    fn a_tap_finds_the_note_it_was_meant_for() {
        // Sung at 10.0 after a breath, then on at 10.3.
        let notes = [note(8.0, 9.0), note(10.0, 10.3), note(10.3, 10.6), note(10.6, 11.0)];
        for t in [9.9, 10.0, 10.12, 10.25] {
            assert_eq!(sung_near(t, &notes), 10.0, "{t}");
        }
        assert_eq!(sung_near(20.0, &notes), 20.0);
        assert_eq!(sung_near(3.0, &[]), 3.0);
    }

    fn taps(lines: &[usize], timed: bool, end: f64) -> Taps {
        Taps { lines: lines.to_vec(), along: Vec::new(), timed, end }
    }

    #[test]
    fn untapped_lines_keep_their_times_where_they_fit() {
        let notes: Vec<Note> = (0..60).map(|i| note(i as f64 * 0.5, i as f64 * 0.5 + 0.4)).collect();
        let mut l = untimed(&["one two", "three four", "five six", "seven eight", "nine ten"]);
        for (k, t) in [2.0, 4.0, 6.0, 8.0, 10.0].into_iter().enumerate() {
            l[k].start = t;
            l[k].words = spread_words(&l[k].text.clone(), t, t + 2.0, &notes);
            l[k].end = l[k].words[1].end;
        }
        let before = l.clone();
        // The second line turns out to start at 6.5, past the third.
        l[1].start = 6.5;
        place_tapped(&mut l, &taps(&[1], true, 30.0), &notes);
        assert_eq!((&l[0], &l[3], &l[4]), (&before[0], &before[3], &before[4]));
        assert_eq!(l[1].start, 6.5);
        assert_eq!(l[1].words[0].start, 6.5);
        assert!(l[2].start > 6.5 && l[2].start < 8.0, "{}", l[2].start);
    }

    #[test]
    fn lines_move_along_with_a_tapped_one() {
        let notes: Vec<Note> = (0..40).map(|i| note(i as f64, i as f64 + 0.8)).collect();
        let mut l = untimed(&["one two", "three four", "five six", "seven eight", "nine ten"]);
        for (k, t) in [2.0, 4.0, 6.0, 8.0, 10.0].into_iter().enumerate() {
            l[k].start = t;
            l[k].words = spread_words(&l[k].text.clone(), t, t + 2.0, &notes);
            l[k].end = l[k].words[1].end;
        }
        let before = l.clone();
        // From the second line on they're 3 s early; the last was right, and
        // says so with a tap. The taps are a little late: the notes decide.
        (l[1].start, l[4].start) = (7.1, 15.0);
        let along = vec![Along { from: 1, to: 4, was: 4.0 }];
        place_tapped(&mut l, &Taps { along, ..taps(&[1, 4], true, 40.0) }, &notes);
        let t: Vec<f64> = l.iter().map(|x| x.start).collect();
        assert_eq!(t, [2.0, 7.0, 9.0, 11.0, 15.0]);
        assert_eq!(l[0], before[0]);
        for k in [2, 3] {
            assert_eq!(l[k].words[1].start, before[k].words[1].start + 3.0);
        }
        // Earlier than the song begins stops at its start.
        move_line(&mut l[0], -5.0);
        assert_eq!((l[0].start, l[0].words[0].start), (0.0, 0.0));
    }

    #[test]
    fn lines_without_times_are_spread_between_the_taps() {
        let mut l = untimed(&["a", "b", "c", "d", "e", "f"]);
        l[1].start = 12.0;
        l[3].start = 20.0;
        place_tapped(&mut l, &taps(&[1, 3], false, 60.0), &[]);
        let t: Vec<f64> = l.iter().map(|x| x.start).collect();
        assert_eq!(t, [0.0, 12.0, 16.0, 20.0, 23.0, 26.0]);
        // Taps out of order, and none at all, still give rising times.
        for tapped in [vec![], vec![0, 1, 2, 3, 4, 5]] {
            let mut l = untimed(&["a", "b", "c", "d", "e", "f"]);
            l[2].start = 5.0;
            place_tapped(&mut l, &taps(&tapped, false, 10.0), &[]);
            assert!(l.windows(2).all(|w| w[1].start > w[0].start), "{tapped:?}");
        }
    }

    #[test]
    fn tapped_words_and_singers_survive_the_file() {
        let notes: Vec<Note> = (0..40).map(|i| note(i as f64 * 0.5, i as f64 * 0.5 + 0.4)).collect();
        let mut l = untimed(&["hello my love", "oh how I know", "come back", "to me"]);
        for (k, t) in [2.0, 5.0, 9.0, 12.0].into_iter().enumerate() {
            (l[k].start, l[k].voice) = (t, Some((k % 2) as u8));
        }
        place_tapped(&mut l, &taps(&[0, 1, 2, 3], false, 20.0), &notes);
        let names = ["Billie Joe".to_string(), "Mike".to_string()];
        let mut back = from_text(&to_lrc(&l, &names, false, 0.0), Source::File, None).unwrap();
        crate::voices::label(&mut back, None, None, 2);
        assert_eq!(back.voices, names);
        assert_eq!(back.timing, Timing::Words);
        for (a, b) in l.iter().zip(&back.lines) {
            assert_eq!((&a.text, a.voice, a.words.len()), (&b.text, b.voice, b.words.len()));
            assert!((a.start - b.start).abs() < 0.006);
        }
    }

    fn note(start: f64, end: f64) -> Note {
        Note { start, end, midi: 60.0, level: 1.0, attack: true }
    }

    #[test]
    fn plain_lines_follow_the_breaths() {
        // Three phrases of 4, 6 and 4 notes, with long pauses between.
        let mut notes = Vec::new();
        let mut t = 1.0;
        for len in [4, 6, 4] {
            for _ in 0..len {
                notes.push(note(t, t + 0.25));
                t += 0.3;
            }
            t += 2.0;
        }
        let l = from_text(
            "[Verse]\n2.\nI feel the song\nunder my two hands tonight\nlet it move",
            Source::Tags,
            Some(&melody(notes.clone())),
        )
        .unwrap();
        assert_eq!(l.timing, Timing::Aligned);
        let starts: Vec<f64> = l.lines.iter().map(|x| x.start).collect();
        assert_eq!(starts, vec![notes[0].start, notes[4].start, notes[10].start]);
        assert_eq!(l.lines[0].words.len(), 4);
        assert!(l.syllable_times().len() >= 12);
    }

    #[test]
    fn plain_lyrics_without_singing_have_no_times() {
        let l = from_text("one\ntwo", Source::Tags, None).unwrap();
        assert_eq!(l.timing, Timing::None);
        assert!(l.syllable_times().is_empty());
    }

    fn melody(notes: Vec<Note>) -> Melody {
        Melody { midi: Vec::new(), level: Vec::new(), notes, low: 55.0, high: 70.0 }
    }

    #[test]
    fn plain_lyrics_take_the_times_of_the_words_heard() {
        let heard = Lyrics {
            lines: vec![Line {
                start: 2.0,
                end: 9.0,
                text: String::new(),
                words: [
                    ("Lucy", 2.0),
                    ("dreams", 2.5),
                    ("like", 3.0),
                    ("highway", 3.5),
                    ("too", 6.0),
                    ("many", 6.4),
                    ("walks", 7.0),
                ]
                .iter()
                .map(|(t, s)| Word { start: *s, end: s + 0.4, text: t.to_string() })
                .collect(),
                voice: None,
            }],
            timing: Timing::Words,
            source: Source::Written,
            lang: None,
            translation: None,
            voices: Vec::new(),
            singers_set: false,
        };
        let l = by_transcript("Brucie dreams, life's a highway\nToo many roads", Source::Tags, &heard).unwrap();
        assert_eq!(l.lines.len(), 2);
        // The intro sound before 2 s isn't taken for the first line, and the
        // second line starts where its words were heard, not a line early.
        assert!((l.lines[0].start - 2.0).abs() < 0.6, "{}", l.lines[0].start);
        assert_eq!(l.lines[1].start, 6.0);
    }

    #[test]
    fn written_lines_move_onto_the_singing() {
        let note = |start: f64, end: f64| Note { start, end, midi: 60.0, level: 0.5, attack: true };
        // Whisper says the line starts at 10 s; the voice comes in at 12.
        let mut l = Lyrics {
            lines: vec![Line {
                start: 10.0,
                end: 16.0,
                text: "hello there world".into(),
                words: Vec::new(),
                voice: None,
            }],
            timing: Timing::Words,
            source: Source::Written,
            lang: None,
            translation: None,
            voices: Vec::new(),
            singers_set: false,
        };
        fit_to_voice(&mut l, &[note(12.0, 12.5), note(12.6, 13.0), note(13.2, 14.0), note(14.1, 15.5)]);
        let line = &l.lines[0];
        assert_eq!(line.start, 12.0);
        assert_eq!(line.end, 15.5);
        assert_eq!(line.words.len(), 3);
        assert!(line.words[0].start >= 12.0 && line.words[2].start > line.words[1].start);
    }
}
