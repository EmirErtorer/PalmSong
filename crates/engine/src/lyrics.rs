//! Song words: from a `.lrc` file next to the song, or from its tags.
//!
//! Timed lyrics (LRC, with or without word stamps) are used as they are.
//! Plain lyrics are lined up with the singing: each line gets a run of the
//! sung notes from the song map, sized by its syllables, and lines prefer to
//! start after a breath. Words inside a line follow the notes the same way.

mod files;
mod fit;

use serde::{Deserialize, Serialize};

pub use files::{
    find, from_text, has_own, lrc_path, match_translation, own_untimed, shift, text_key, to_lrc, translation_lrc,
};
pub use fit::{by_transcript, fit_to_voice, place_tapped};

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
    pub fn new(lines: Vec<Line>, timing: Timing, source: Source) -> Lyrics {
        Lyrics { lines, timing, source, lang: None, translation: None, voices: Vec::new(), singers_set: false }
    }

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

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn untimed(texts: &[&str]) -> Vec<Line> {
        texts
            .iter()
            .map(|t| Line { start: 0.0, end: 0.0, text: t.to_string(), words: Vec::new(), voice: None })
            .collect()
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
}
