//! Song words: from a `.lrc` file next to the song, or from its tags.
//!
//! Timed lyrics (LRC, with or without word stamps) are used as they are.
//! Plain lyrics are lined up with the singing: each line gets a run of the
//! sung notes from the song map, sized by its syllables, and lines prefer to
//! start after a breath. Words inside a line follow the notes the same way.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::song::melody::{Melody, Note};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Word {
    pub start: f64,
    pub end: f64,
    pub text: String,
}

/// `Line::voice` of a line the singers share.
pub const TOGETHER: u8 = 255;
/// Singers a song can have.
pub const MOST_SINGERS: usize = 4;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Line {
    pub start: f64,
    pub end: f64,
    pub text: String,
    pub words: Vec<Word>,
    /// Who sings it, in duets: an index into `Lyrics::voices` when the
    /// lyrics name the singers, else one of two voices told apart by ear.
    /// `TOGETHER`: all of them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice: Option<u8>,
}

/// How the times were found.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Timing {
    /// Every word has its own time in the file.
    Words,
    /// Lines have times in the file; words follow the singing.
    Lines,
    /// Plain lyrics, lined up with the singing here.
    Aligned,
    /// Plain lyrics and no song map yet: no times.
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Source {
    /// A `.lrc` file next to the song.
    File,
    /// The song's own tags.
    Tags,
    /// Written by PalmSong from the singing (Whisper).
    Written,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Lyrics {
    pub lines: Vec<Line>,
    pub timing: Timing,
    pub source: Source,
    /// The language they're sung in, when known (Whisper says).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lang: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub translation: Option<Translation>,
    /// The singers' names, when the lyrics give them (see `voices`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub voices: Vec<String>,
    /// Who sings what was set by hand: it's used as it is, even when that's
    /// one singer, and nothing is guessed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub singers_set: bool,
}

/// A machine translation as stored in the song cache: `from` is the
/// text_key of the lines it was made from; no lines means the song needs
/// none (it's in that language already).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StoredTranslation {
    pub from: String,
    pub lines: Vec<String>,
    /// The language the lyrics were taken to be in.
    #[serde(default)]
    pub source: Option<String>,
    /// The model that took them to English ("mul": the general one).
    #[serde(default)]
    pub via: Option<String>,
}

/// The lines in another language, one per line of the lyrics ("" where a
/// line has none).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Translation {
    pub lang: String,
    pub lines: Vec<String>,
    /// From an .lrc the person saved, not the model.
    pub edited: bool,
}

impl Lyrics {
    /// When each sung syllable starts, in order: for the melody hand.
    pub fn syllable_times(&self) -> Vec<f64> {
        if self.timing == Timing::None {
            return Vec::new();
        }
        let mut out = Vec::new();
        for w in self.lines.iter().flat_map(|l| &l.words) {
            let n = syllables(&w.text).max(1);
            let len = (w.end - w.start).max(0.0);
            out.extend((0..n).map(|k| w.start + len * k as f64 / n as f64));
        }
        out.sort_by(f64::total_cmp);
        out.dedup_by(|a, b| (*a - *b).abs() < 0.06);
        out
    }
}

// ------------------------------------------------------------------ finding

/// A `.lrc` next to the song: same name, any case of the extension.
pub fn lrc_path(song: &Path) -> Option<PathBuf> {
    let stem = song.file_stem()?;
    let dir = song.parent()?;
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|p| p.file_stem() == Some(stem) && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("lrc")))
}

/// The song's lyrics, timed against `melody` (the vocal line of its song
/// map) when the source has no times. `tag` is the lyrics tag, if any.
/// `offset` is where the track starts in the file (cue sheet tracks).
/// `written`: lyrics PalmSong wrote from the singing, used only when the
/// song has none of its own.
pub fn find(
    song: &Path,
    tag: Option<&str>,
    melody: Option<&Melody>,
    written: Option<Lyrics>,
    offset: f64,
) -> Option<Lyrics> {
    let own = match lrc_path(song).and_then(|p| read_text(&p)) {
        Some(t) => Some((t, Source::File)),
        None => tag.map(|t| (t.to_string(), Source::Tags)),
    };
    let mut l = match own {
        Some((text, source)) => {
            let heard = written.as_ref().filter(|w| !w.lines.is_empty());
            match (parse_lrc(&text).is_none(), heard) {
                (true, Some(h)) => match by_transcript(&text, source, h) {
                    Some(mut l) => {
                        if let Some(m) = melody {
                            fit_to_voice(&mut l, &m.notes);
                        }
                        l
                    }
                    None => from_text(&text, source, melody)?,
                },
                _ => from_text(&text, source, melody)?,
            }
        }
        None => {
            let mut w = written.filter(|w| !w.lines.is_empty())?;
            if let Some(m) = melody {
                fit_to_voice(&mut w, &m.notes);
            }
            w
        }
    };
    shift(&mut l, offset);
    Some(l)
}

/// Move lyrics so a track starting `offset` into its file starts at 0.
pub fn shift(l: &mut Lyrics, offset: f64) {
    if offset > 0.0 {
        for line in &mut l.lines {
            line.start -= offset;
            line.end -= offset;
            for w in &mut line.words {
                w.start -= offset;
                w.end -= offset;
            }
        }
        let keep: Vec<bool> = l.lines.iter().map(|x| x.end > 0.0).collect();
        if let Some(t) = &mut l.translation {
            let mut k = keep.iter();
            t.lines.retain(|_| *k.next().unwrap_or(&true));
        }
        let mut k = keep.iter();
        l.lines.retain(|_| *k.next().unwrap_or(&true));
    }
}

/// An edited translation next to the song: `Song.tr.lrc` for Turkish.
pub fn translation_lrc(song: &Path, lang: &str) -> Option<PathBuf> {
    let stem = song.file_stem()?.to_str()?;
    Some(song.with_file_name(format!("{stem}.{lang}.lrc")))
}

/// Fingerprint of the lines a translation was made from.
pub fn text_key(lines: &[Line]) -> String {
    let joined: Vec<&str> = lines.iter().map(|l| l.text.as_str()).collect();
    blake3::hash(joined.join("\n").as_bytes()).to_hex()[..16].to_string()
}

/// Put an edited translation's lines (read from its .lrc) against the
/// lyrics' lines: by time when both have times, else in order.
pub fn match_translation(lines: &[Line], edited: &str) -> Vec<String> {
    let timed_lines = lines.iter().any(|l| l.end > 0.0);
    match parse_lrc(edited) {
        Some(t) if timed_lines => lines
            .iter()
            .map(|l| {
                t.iter()
                    .filter(|x| (x.start - l.start).abs() < 0.75)
                    .min_by(|a, b| (a.start - l.start).abs().total_cmp(&(b.start - l.start).abs()))
                    .map(|x| x.text.trim().to_string())
                    .unwrap_or_default()
            })
            .collect(),
        Some(t) => (0..lines.len()).map(|k| t.get(k).map(|x| x.text.trim().to_string()).unwrap_or_default()).collect(),
        None => {
            let plain: Vec<&str> = edited.lines().map(str::trim).filter(|x| !x.is_empty()).collect();
            (0..lines.len()).map(|k| plain.get(k).map(|x| x.to_string()).unwrap_or_default()).collect()
        }
    }
}

/// Put written lines on the singing. Whisper hears the right words but its
/// times are smeared: a line often starts seconds before the voice. Each
/// line moves to the sung notes between its neighbours, and its words onto
/// those notes' syllables, the way plain lyrics are lined up.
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

/// Put the lines whose starts were tapped by hand in place: each goes to the
/// sung note it was meant for and its words onto the notes that follow.
/// Lines that weren't tapped keep their times where those fit between the
/// tapped ones, and are spread out between their neighbours where not
/// (`timed` false: they never had any). `end` is where the song ends.
pub fn place_tapped(lines: &mut [Line], tapped: &[usize], timed: bool, end: f64, notes: &[Note]) {
    /// Lines never start closer together than this.
    const GAP: f64 = 0.1;
    let mut known = vec![false; lines.len()];
    let mut last = f64::MIN;
    for k in 0..lines.len() {
        if tapped.contains(&k) {
            let t = sung_near(lines[k].start, notes).max(last + GAP);
            lines[k].start = t.max(0.0);
            (known[k], last) = (true, lines[k].start);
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

/// Whether the song has lyrics of its own (an .lrc or a lyrics tag).
/// Whether the song's own lyrics are plain text with no times, so they are
/// timed from the singing (and better from a transcript of it).
pub fn own_untimed(song: &Path, tag: Option<&str>) -> bool {
    match lrc_path(song).and_then(|p| read_text(&p)) {
        Some(t) => parse_lrc(&t).is_none(),
        None => tag.is_some_and(|t| !t.trim().is_empty() && parse_lrc(t).is_none()),
    }
}

pub fn has_own(song: &Path, tag: Option<&str>) -> bool {
    tag.is_some_and(|t| !t.trim().is_empty()) || lrc_path(song).is_some()
}

/// Edited lines as an .lrc: line times, plus word times where the words of
/// a line are the ones that were timed. `offset` is added back (cue tracks).
/// `voices`: the singers' names, written in front of their lines again, or,
/// when who sings was set by hand (`singers_set`), in tags of their own.
pub fn to_lrc(lines: &[Line], voices: &[String], singers_set: bool, offset: f64) -> String {
    let stamp = |t: f64| {
        let t = (t + offset).max(0.0);
        format!("{:02}:{:05.2}", (t / 60.0) as u32, t % 60.0)
    };
    let mut s = String::new();
    if singers_set {
        // "[singers:Donna|Sam]", "[sung:00:12.30=1 00:15.00=2 00:18.20=all]".
        // Players skip tags they don't know. Each line's time is there so
        // the marks still find their lines when another app edits the file.
        let names: Vec<String> = voices
            .iter()
            .take(MOST_SINGERS)
            .map(|n| n.replace(['[', ']', '|', '\n', '\r'], " ").trim().to_string())
            .collect();
        let marks: Vec<String> = lines
            .iter()
            .map(|l| {
                let who = match l.voice {
                    None => "-".to_string(),
                    Some(TOGETHER) => "all".to_string(),
                    Some(v) => (v as usize + 1).to_string(),
                };
                format!("{}={who}", stamp(l.start))
            })
            .collect();
        s.push_str(&format!("[singers:{}]\n[sung:{}]\n", names.join("|"), marks.join(" ")));
    }
    let voices = if singers_set { &[] } else { voices };
    for l in lines {
        let words: Vec<&str> = l.text.split_whitespace().collect();
        let timed = !l.words.is_empty() && words.len() == l.words.len();
        s.push('[');
        s.push_str(&stamp(l.start));
        s.push(']');
        if let Some(name) = l.voice.and_then(|v| voices.get(v as usize)) {
            s.push_str(&format!("{name}: "));
        }
        if timed {
            for (k, (w, t)) in words.iter().zip(&l.words).enumerate() {
                if k > 0 {
                    s.push(' ');
                }
                s.push_str(&format!("<{}>{w}", stamp(t.start)));
            }
        } else {
            s.push_str(l.text.trim());
        }
        s.push('\n');
    }
    s
}

/// Who sings which line, as set by hand and kept in the .lrc's tags.
struct Singers {
    names: Vec<String>,
    /// Line start and who sings it, in the order of the lines.
    marks: Vec<(f64, Option<u8>)>,
}

/// The singers set by hand in an .lrc (see `to_lrc`).
fn singers_in(text: &str) -> Option<Singers> {
    let tag = |name: &str| text.lines().find_map(|l| l.trim().strip_prefix(name)?.strip_suffix(']'));
    let marks = tag("[sung:")?
        .split_whitespace()
        .filter_map(|m| {
            let (t, who) = m.split_once('=')?;
            let who = match who {
                "all" => Some(TOGETHER),
                n => n.parse::<u8>().ok().filter(|n| (1..=MOST_SINGERS as u8).contains(n)).map(|n| n - 1),
            };
            Some((stamp(t)?, who))
        })
        .collect();
    let mut names: Vec<String> =
        tag("[singers:").unwrap_or("").split('|').take(MOST_SINGERS).map(|n| n.trim().to_string()).collect();
    if names.iter().all(String::is_empty) {
        names.clear();
    }
    Some(Singers { names, marks })
}

impl Singers {
    /// Marks the lines and gives the names back. In order when the lines
    /// are the ones that were marked; by time when another app added or
    /// took away some: the mark at the line's start, else the last before it.
    fn give_to(self, lines: &mut [Line]) -> Vec<String> {
        let same = lines.len() == self.marks.len();
        for (k, l) in lines.iter_mut().enumerate() {
            l.voice = if same {
                self.marks[k].1
            } else {
                let off = |m: &&(f64, Option<u8>)| (m.0 - l.start).abs();
                let near = self.marks.iter().min_by(|a, b| off(a).total_cmp(&off(b))).filter(|m| off(m) < 0.75);
                near.or_else(|| self.marks.iter().rev().find(|m| m.0 <= l.start)).and_then(|m| m.1)
            };
        }
        self.names
    }
}

/// Text files in UTF-8, or Latin-1 for old ones.
fn read_text(p: &Path) -> Option<String> {
    let b = std::fs::read(p).ok()?;
    let b = b.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&b);
    Some(match std::str::from_utf8(b) {
        Ok(s) => s.to_string(),
        Err(_) => b.iter().map(|&c| c as char).collect(),
    })
}

pub fn from_text(text: &str, source: Source, melody: Option<&Melody>) -> Option<Lyrics> {
    let notes: Vec<Note> = melody.map(|m| m.notes.clone()).unwrap_or_default();
    if let Some(timed) = parse_lrc(text) {
        let words_timed = timed.iter().any(|l| !l.words.is_empty());
        let mut lines = Vec::new();
        for (i, l) in timed.iter().enumerate() {
            let next = timed.get(i + 1).map_or(l.start + 6.0, |n| n.start);
            let words = if words_timed && !l.words.is_empty() {
                let mut w: Vec<Word> = l
                    .words
                    .iter()
                    .enumerate()
                    .map(|(k, (t, s))| Word {
                        start: *t,
                        end: l.words.get(k + 1).map_or(next, |n| n.0),
                        text: s.clone(),
                    })
                    .collect();
                w.retain(|w| !w.text.trim().is_empty());
                w
            } else {
                spread_words(&l.text, l.start, next, &notes)
            };
            let end = words.last().map_or(next, |w| w.end.min(next));
            lines.push(Line { start: l.start, end, text: l.text.clone(), words, voice: None });
        }
        lines.retain(|l| !l.text.trim().is_empty());
        if lines.is_empty() {
            return None;
        }
        let timing = if words_timed { Timing::Words } else { Timing::Lines };
        let set = singers_in(text);
        let singers_set = set.is_some();
        let voices = set.map(|s| s.give_to(&mut lines)).unwrap_or_default();
        return Some(Lyrics { lines, timing, source, lang: None, translation: None, voices, singers_set });
    }
    let plain: Vec<String> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !is_section_label(l) && l.split_whitespace().map(syllables).sum::<usize>() > 0)
        .map(str::to_string)
        .collect();
    if plain.is_empty() {
        return None;
    }
    if let Some(spans) = align(&plain, &notes) {
        let lines = plain
            .iter()
            .zip(spans)
            .map(|(text, (a, b))| {
                let line_notes = &notes[a..b];
                Line {
                    start: line_notes[0].start,
                    end: line_notes[line_notes.len() - 1].end,
                    text: text.clone(),
                    words: words_on_notes(text, line_notes),
                    voice: None,
                }
            })
            .collect();
        return Some(Lyrics {
            lines,
            timing: Timing::Aligned,
            source,
            lang: None,
            translation: None,
            voices: Vec::new(),
            singers_set: false,
        });
    }
    Some(Lyrics {
        lines: plain
            .into_iter()
            .map(|text| Line { start: 0.0, end: 0.0, words: Vec::new(), text, voice: None })
            .collect(),
        timing: Timing::None,
        lang: None,
        translation: None,
        source,
        voices: Vec::new(),
        singers_set: false,
    })
}

/// "[Chorus]", "(Verse 2)": headings in plain lyrics, not sung.
fn is_section_label(l: &str) -> bool {
    let wrapped = (l.starts_with('[') && l.ends_with(']')) || (l.starts_with('(') && l.ends_with(')'));
    wrapped && l.len() < 32
}

// ---------------------------------------------------------------------- LRC

struct TimedLine {
    start: f64,
    text: String,
    words: Vec<(f64, String)>,
}

/// `[mm:ss.xx]`, `[mm:ss:xx]` or `[mm:ss]`.
fn stamp(s: &str) -> Option<f64> {
    let (m, rest) = s.split_once(':')?;
    let m: f64 = m.trim().parse().ok()?;
    let rest = rest.replacen(':', ".", 1);
    let sec: f64 = rest.trim().parse().ok()?;
    (m >= 0.0 && (0.0..60.0).contains(&sec)).then_some(m * 60.0 + sec)
}

/// Timed lines, sorted, or None if the text has no time stamps.
fn parse_lrc(text: &str) -> Option<Vec<TimedLine>> {
    let mut offset = 0.0;
    let mut out = Vec::new();
    for raw in text.lines() {
        let mut rest = raw.trim();
        let mut times = Vec::new();
        while let Some(inner) = rest.strip_prefix('[') {
            let Some(close) = inner.find(']') else { break };
            let tag = &inner[..close];
            if let Some(t) = stamp(tag) {
                times.push(t);
            } else if let Some(v) = tag.strip_prefix("offset:") {
                // Positive shows the words sooner.
                offset = v.trim().parse::<f64>().unwrap_or(0.0) / 1000.0;
            }
            rest = inner[close + 1..].trim_start();
        }
        if times.is_empty() {
            continue;
        }
        let (plain, words) = word_stamps(rest);
        for t in times {
            out.push(TimedLine { start: t, text: plain.clone(), words: words.clone() });
        }
    }
    if out.is_empty() {
        return None;
    }
    for l in &mut out {
        l.start = (l.start - offset).max(0.0);
        for w in &mut l.words {
            w.0 = (w.0 - offset).max(0.0);
        }
    }
    out.sort_by(|a, b| a.start.total_cmp(&b.start));
    Some(out)
}

/// Enhanced LRC: `<00:12.30>Hello <00:12.80>world`. Returns the plain text
/// and the timed words (empty if there are no word stamps).
fn word_stamps(s: &str) -> (String, Vec<(f64, String)>) {
    if !s.contains('<') {
        return (s.trim().to_string(), Vec::new());
    }
    let mut words = Vec::new();
    let mut plain = String::new();
    let mut rest = s;
    let mut at: Option<f64> = None;
    loop {
        let (text, next) = match rest.find('<') {
            Some(i) => (&rest[..i], Some(i)),
            None => (rest, None),
        };
        plain.push_str(text);
        if let Some(t) = at
            && !text.trim().is_empty()
        {
            words.push((t, text.trim().to_string()));
        }
        let Some(i) = next else { break };
        let after = &rest[i + 1..];
        let Some(close) = after.find('>') else {
            plain.push_str(after);
            break;
        };
        at = stamp(&after[..close]);
        rest = &after[close + 1..];
    }
    let plain = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    (plain, words)
}

// ---------------------------------------------------------------- syllables

const VOWELS: &str = "aeiouyáéíóúàèìòùäëïöüâêîôûåæøœıãõąęěůý";

/// Roughly how many syllables a word has: groups of vowels for alphabets
/// with vowels (English, Turkish, most European languages), one per
/// character otherwise (Chinese, Japanese).
pub fn syllables(word: &str) -> usize {
    let lower = word.to_lowercase();
    let letters: Vec<char> = lower.chars().filter(|c| c.is_alphabetic()).collect();
    if letters.is_empty() {
        return 0;
    }
    if !letters.iter().any(|c| c.is_ascii_alphabetic() || VOWELS.contains(*c)) {
        return letters.len();
    }
    let mut n = 0;
    let mut in_vowel = false;
    for &c in &letters {
        let v = VOWELS.contains(c);
        if v && !in_vowel {
            n += 1;
        }
        in_vowel = v;
    }
    // A silent e at the end of an English word ("love", "time").
    if n > 1 && lower.ends_with('e') && !lower.ends_with("le") && !lower.ends_with("ee") {
        n -= 1;
    }
    n.max(1)
}

fn line_syllables(text: &str) -> usize {
    text.split_whitespace().map(syllables).sum::<usize>().max(1)
}

// ---------------------------------------------------------------- alignment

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

/// Plain lyrics timed by what was heard: the song's own words are matched
/// in order to a transcript of the singing (which may mishear some) and
/// take its word times. Counting notes can't tell where lines start when
/// the singer never pauses, and one wrong guess shifts every line after
/// it; words can't drift like that. None when too few words match (a
/// transcript in another language, or of something else).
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
    // Global alignment: a match scores by likeness, a skip on either side
    // costs a little (lyrics repeat a chorus the text writes once, the
    // transcript drops or adds words).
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
    Some(Lyrics {
        lines,
        timing: Timing::Aligned,
        source,
        lang: None,
        translation: None,
        voices: Vec::new(),
        singers_set: false,
    })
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

/// Which notes each line is sung on, as [start, end) indices into `notes`,
/// or None if there's too little singing to tell. Lines take whole phrases;
/// phrases the text doesn't have (a repeated chorus, humming) are skipped.
fn align(lines: &[String], notes: &[Note]) -> Option<Vec<(usize, usize)>> {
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
fn words_on_notes(text: &str, all: &[Note]) -> Vec<Word> {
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
fn spread_words(text: &str, start: f64, next: f64, notes: &[Note]) -> Vec<Word> {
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
    use super::*;

    fn untimed(texts: &[&str]) -> Vec<Line> {
        texts
            .iter()
            .map(|t| Line { start: 0.0, end: 0.0, text: t.to_string(), words: Vec::new(), voice: None })
            .collect()
    }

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
        place_tapped(&mut l, &[1], true, 30.0, &notes);
        assert_eq!((&l[0], &l[3], &l[4]), (&before[0], &before[3], &before[4]));
        assert_eq!(l[1].start, 6.5);
        assert_eq!(l[1].words[0].start, 6.5);
        assert!(l[2].start > 6.5 && l[2].start < 8.0, "{}", l[2].start);
    }

    #[test]
    fn lines_without_times_are_spread_between_the_taps() {
        let mut l = untimed(&["a", "b", "c", "d", "e", "f"]);
        l[1].start = 12.0;
        l[3].start = 20.0;
        place_tapped(&mut l, &[1, 3], false, 60.0, &[]);
        let t: Vec<f64> = l.iter().map(|x| x.start).collect();
        assert_eq!(t, [0.0, 12.0, 16.0, 20.0, 23.0, 26.0]);
        // Taps out of order, and none at all, still give rising times.
        for taps in [vec![], vec![0, 1, 2, 3, 4, 5]] {
            let mut l = untimed(&["a", "b", "c", "d", "e", "f"]);
            l[2].start = 5.0;
            place_tapped(&mut l, &taps, false, 10.0, &[]);
            assert!(l.windows(2).all(|w| w[1].start > w[0].start), "{taps:?}");
        }
    }

    #[test]
    fn tapped_words_and_singers_survive_the_file() {
        let notes: Vec<Note> = (0..40).map(|i| note(i as f64 * 0.5, i as f64 * 0.5 + 0.4)).collect();
        let mut l = untimed(&["hello my love", "oh how I know", "come back", "to me"]);
        for (k, t) in [2.0, 5.0, 9.0, 12.0].into_iter().enumerate() {
            (l[k].start, l[k].voice) = (t, Some((k % 2) as u8));
        }
        place_tapped(&mut l, &[0, 1, 2, 3], false, 20.0, &notes);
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

    /// Singers set by hand come back from the file as they were, whatever
    /// PalmSong would have guessed, and outlive edits to the file.
    #[test]
    fn singers_set_by_hand_always_win() {
        let mut l = untimed(&["one", "two", "three", "four", "five"]);
        for (k, v) in [None, Some(0), Some(1), Some(TOGETHER), Some(1)].into_iter().enumerate() {
            (l[k].start, l[k].voice) = (k as f64 * 4.0 + 1.0, v);
        }
        let who = |x: &Lyrics| x.lines.iter().map(|l| l.voice).collect::<Vec<_>>();
        let read = |text: &str| {
            let mut x = from_text(text, Source::File, None).unwrap();
            crate::voices::label(&mut x, None, None, 2);
            x
        };
        let names = ["Barış [Manço]|".to_string(), String::new()];
        let text = to_lrc(&l, &names, true, 0.0);
        let back = read(&text);
        assert!(back.singers_set);
        assert_eq!(who(&back), l.iter().map(|x| x.voice).collect::<Vec<_>>());
        assert_eq!(back.voices, ["Barış  Manço", ""]);
        assert_eq!(back.lines[1].text, "two");
        // Saved again (words edited, timing tapped): the same.
        let again = read(&to_lrc(&back.lines, &back.voices, back.singers_set, 0.0));
        assert_eq!((who(&again), &again.voices), (who(&back), &back.voices));
        // One singer said by hand isn't the same as nobody having said.
        let mut solo = l.clone();
        solo.iter_mut().for_each(|x| x.voice = None);
        let back = read(&to_lrc(&solo, &[], true, 0.0));
        assert!(back.singers_set && back.voices.is_empty() && who(&back).iter().all(Option::is_none));
        assert!(!read(&to_lrc(&solo, &[], false, 0.0)).singers_set);
        // Words that look like a singer's name stay words.
        let mut named = l.clone();
        named.iter_mut().for_each(|x| x.text = format!("Sam: {}", x.text));
        assert_eq!(read(&to_lrc(&named, &[], true, 0.0)).lines[2].text, "Sam: three");
        // Another app took out the second line and added one at the end.
        let cut: String = text.lines().filter(|x| !x.ends_with("two")).map(|x| format!("{x}\n")).collect::<String>()
            + "[00:18.50]six\n[00:30.00]seven\n";
        assert_eq!(who(&read(&cut)), [None, Some(1), Some(TOGETHER), Some(1), Some(1), Some(1)]);
        // Damaged tags don't lose the words.
        assert_eq!(read("[sung:x=1 00:01.00=9 =]\n[00:01.00]hi\n").lines[0].voice, None);
    }

    fn note(start: f64, end: f64) -> Note {
        Note { start, end, midi: 60.0, level: 1.0, attack: true }
    }

    #[test]
    fn reads_lrc_lines_and_offset() {
        let l = from_text(
            "[ar:Someone]\n[offset:+500]\n[00:10.50]First line\n[00:05.00][00:20.00]Again\n\n[00:30]",
            Source::File,
            None,
        )
        .unwrap();
        assert_eq!(l.timing, Timing::Lines);
        let starts: Vec<f64> = l.lines.iter().map(|x| x.start).collect();
        assert_eq!(starts, vec![4.5, 10.0, 19.5]);
        assert_eq!(l.lines[1].text, "First line");
        // The empty line at 30 s ends the one before it.
        assert!(l.lines[2].end <= 29.5 + 1e-9);
    }

    #[test]
    fn reads_word_stamps() {
        let l = from_text("[00:01.00]<00:01.00>Hel <00:01.40>lo <00:02.00>world", Source::File, None).unwrap();
        assert_eq!(l.timing, Timing::Words);
        let w: Vec<(&str, f64)> = l.lines[0].words.iter().map(|w| (w.text.as_str(), w.start)).collect();
        assert_eq!(w, vec![("Hel", 1.0), ("lo", 1.4), ("world", 2.0)]);
        assert_eq!(l.lines[0].text, "Hel lo world");
    }

    #[test]
    fn counts_syllables() {
        for (w, n) in [
            ("love", 1),
            ("music", 2),
            ("haptics", 2),
            ("beautiful", 3),
            ("şımarık", 3),
            ("kuzu", 2),
            ("I", 1),
            ("rhythm", 1),
            ("...", 0),
        ] {
            assert_eq!(syllables(w), n, "{w}");
        }
        assert_eq!(syllables("音楽"), 2);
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

    #[test]
    fn edited_translation_matches_lines_by_time() {
        let line = |start: f64, text: &str| Line {
            start,
            end: start + 2.0,
            text: text.into(),
            words: Vec::new(),
            voice: None,
        };
        let lines = [line(1.0, "hello"), line(4.0, "world"), line(9.0, "again")];
        let lrc = "[00:01.10]merhaba\n[00:04.00]dünya\n";
        assert_eq!(match_translation(&lines, lrc), ["merhaba", "dünya", ""]);
        assert_eq!(translation_lrc(Path::new("/m/Song.flac"), "tr").unwrap(), Path::new("/m/Song.tr.lrc"));
    }

    #[test]
    fn edited_lines_save_as_lrc_and_read_back() {
        let w = |s: f64, t: &str| Word { start: s, end: s + 0.4, text: t.into() };
        let lines = vec![
            Line {
                start: 12.5,
                end: 14.0,
                text: "hold the line".into(),
                words: vec![w(12.5, "hold"), w(13.0, "the"), w(13.5, "line")],
                voice: None,
            },
            // Edited to more words: only the line time is kept.
            Line {
                start: 65.25,
                end: 67.0,
                text: "and now it reads well".into(),
                words: vec![w(65.25, "now"), w(66.0, "reads")],
                voice: None,
            },
        ];
        let lrc = to_lrc(&lines, &[], false, 0.0);
        assert_eq!(lrc, "[00:12.50]<00:12.50>hold <00:13.00>the <00:13.50>line\n[01:05.25]and now it reads well\n");
        let back = from_text(&lrc, Source::File, None).unwrap();
        assert_eq!(back.lines.len(), 2);
        assert_eq!(back.lines[0].text, "hold the line");
        assert!((back.lines[0].words[1].start - 13.0).abs() < 1e-6);
        assert!((back.lines[1].start - 65.25).abs() < 1e-6);
        assert_eq!(back.lines[1].text, "and now it reads well");
    }
}
