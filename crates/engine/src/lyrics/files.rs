//! Reading and writing lyrics: .lrc files, tags and plain text.

use std::path::{Path, PathBuf};

use super::fit::{align, by_transcript, fit_to_voice, spread_words, words_on_notes};
use super::{Line, Lyrics, MOST_SINGERS, Source, TOGETHER, Timing, Word, syllables};
use crate::song::melody::{Melody, Note};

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

/// The song's lyrics, timed against `melody` when the source has no times. `tag`: the lyrics tag.
/// `offset`: where the track starts in the file (cue sheets). `written`: lyrics PalmSong wrote,
/// used when the song has none of its own.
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

/// Whether the song's own lyrics are plain text without times, so they're timed from the singing.
pub fn own_untimed(song: &Path, tag: Option<&str>) -> bool {
    match lrc_path(song).and_then(|p| read_text(&p)) {
        Some(t) => parse_lrc(&t).is_none(),
        None => tag.is_some_and(|t| !t.trim().is_empty() && parse_lrc(t).is_none()),
    }
}

/// Whether the song has lyrics of its own (an .lrc or a lyrics tag).
pub fn has_own(song: &Path, tag: Option<&str>) -> bool {
    tag.is_some_and(|t| !t.trim().is_empty()) || lrc_path(song).is_some()
}

/// Edited lines as an .lrc: line times, plus word times where a line's words are the timed ones.
/// `offset` is added back (cue tracks). `voices`: the singers' names, in front of their lines or,
/// when set by hand (`singers_set`), in tags of their own.
pub fn to_lrc(lines: &[Line], voices: &[String], singers_set: bool, offset: f64) -> String {
    let stamp = |t: f64| {
        // Rounded first: 119.997 s is 02:00.00, not 01:60.00, which can't be read back.
        let hundredths = ((t + offset).max(0.0) * 100.0).round() as u64;
        format!("{:02}:{:02}.{:02}", hundredths / 6000, hundredths / 100 % 60, hundredths % 100)
    };
    let mut s = String::new();
    if singers_set {
        // "[singers:Donna|Sam]", "[sung:00:12.30=1 00:15.00=2 00:18.20=all]": players skip tags
        // they don't know. With the times, marks find their lines again when another app edits
        // the file.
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
pub(super) struct Singers {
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
    /// Marks the lines and gives the names back: in order when the lines are the marked ones,
    /// else by time, with the mark at or last before the line's start.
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
        return Some(Lyrics::new(lines, Timing::Aligned, source));
    }
    let lines =
        plain.into_iter().map(|text| Line { start: 0.0, end: 0.0, words: Vec::new(), text, voice: None }).collect();
    Some(Lyrics::new(lines, Timing::None, source))
}

/// "[Chorus]", "(Verse 2)": headings in plain lyrics, not sung.
pub(super) fn is_section_label(l: &str) -> bool {
    let wrapped = (l.starts_with('[') && l.ends_with(']')) || (l.starts_with('(') && l.ends_with(')'));
    wrapped && l.len() < 32
}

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

#[cfg(test)]
mod tests {
    use super::super::tests::untimed;
    use super::*;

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

    #[test]
    fn a_line_just_before_the_minute_is_kept() {
        let mut l = untimed(&["one", "two", "three"]);
        for (k, t) in [59.994, 119.997, 3599.999].into_iter().enumerate() {
            l[k].start = t;
        }
        let back = from_text(&to_lrc(&l, &[], false, 0.0), Source::File, None).unwrap();
        assert_eq!(back.lines.iter().map(|x| x.start).collect::<Vec<_>>(), [59.99, 120.0, 3600.0]);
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
