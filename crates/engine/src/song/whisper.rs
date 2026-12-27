//! Lyrics for songs that have none, written by Whisper (whisper.cpp, MIT code and weights) from
//! the voice stem. Only stretches with singing: in silence Whisper tends to make words up.

use std::ffi::c_void;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

use super::melody::Note;
use super::models::ModelSpec;
use crate::lyrics::{Line, Word};

/// Whisper listens at 16 kHz mono.
pub const RATE: u32 = 16_000;

/// Both files from the whisper.cpp model repository at one fixed revision.
const fn spec(
    file: &'static str,
    url: &'static str,
    size: u64,
    sha256: &'static str,
    description: &'static str,
) -> ModelSpec {
    ModelSpec { file, url, size, sha256, description }
}

pub const TURBO: ModelSpec = spec(
    "ggml-large-v3-turbo-q5_0.bin",
    "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-large-v3-turbo-q5_0.bin",
    574_041_195,
    "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2",
    "Lyrics model (Whisper Large v3 Turbo): writes the words of songs that have no lyrics",
);

pub const SMALL: ModelSpec = spec(
    "ggml-small-q5_1.bin",
    "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-small-q5_1.bin",
    190_085_487,
    "ae85e4a935d7a567bd102fe55afc16bb595bdb618e11b2fc7591bc08120411bb",
    "Lyrics model (Whisper Small): writes the words of songs that have no lyrics",
);

/// Which Whisper model writes lyrics.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LyricsModel {
    /// Better words, bigger download.
    #[default]
    Turbo,
    /// Lighter and faster.
    Small,
}

impl LyricsModel {
    pub fn spec(self) -> &'static ModelSpec {
        match self {
            LyricsModel::Turbo => &TURBO,
            LyricsModel::Small => &SMALL,
        }
    }
    pub fn installed(self, dir: &Path) -> bool {
        super::models::installed(dir, self.spec()).is_some()
    }
    pub fn ensure(self, dir: &Path, progress: impl FnMut(super::models::Far)) -> anyhow::Result<()> {
        super::models::ensure(dir, self.spec(), progress).map(|_| ())
    }
}

/// Stretches with singing, as (start, end) seconds, at most `MAX_CHUNK`
/// long, split at the longest pause inside when they'd run over.
const MAX_CHUNK: f64 = 28.0;
const JOIN_GAP: f64 = 1.5;
const PAD: f64 = 0.3;

pub fn sung_spans(notes: &[Note], duration: f64) -> Vec<(f64, f64)> {
    // Phrases: notes closer than JOIN_GAP belong together.
    let mut phrases: Vec<(f64, f64)> = Vec::new();
    for n in notes.iter().filter(|n| n.level >= 0.08) {
        match phrases.last_mut() {
            Some(p) if n.start - p.1 < JOIN_GAP => p.1 = p.1.max(n.end),
            _ => phrases.push((n.start, n.end)),
        }
    }
    // Pack phrases into chunks Whisper can take in one go.
    let mut out: Vec<(f64, f64)> = Vec::new();
    for (a, b) in phrases {
        let (a, b) = ((a - PAD).max(0.0), (b + PAD).min(duration));
        match out.last_mut() {
            Some(c) if b - c.0 <= MAX_CHUNK && a - c.1 < 3.0 => c.1 = b,
            _ => out.push((a, b)),
        }
    }
    // A phrase longer than a chunk is cut into even parts.
    out.into_iter()
        .flat_map(|(a, b)| {
            let parts = ((b - a) / MAX_CHUNK).ceil().max(1.0) as usize;
            let step = (b - a) / parts as f64;
            (0..parts).map(move |k| (a + k as f64 * step, a + (k + 1) as f64 * step))
        })
        .collect()
}

/// Lines Whisper makes up from music and noise: whole lines that are only
/// one of the short ones, or lines with one of the long ones in them.
fn made_up(text: &str) -> bool {
    let t = text.to_lowercase();
    let t = t.trim_matches(|c: char| !c.is_alphanumeric());
    const WHOLE: [&str; 6] = ["thank you", "you", "music", "bye", "shh", "hmm"];
    const ANYWHERE: [&str; 9] = [
        "thanks for watching",
        "thank you for watching",
        "subtitles by",
        "please subscribe",
        "amara.org",
        "altyazı",
        "transcription by",
        "transcribed by",
        "castingwords",
    ];
    t.is_empty() || WHOLE.contains(&t) || ANYWHERE.iter().any(|s| t.contains(s))
}

/// The stretches to tell the language from: the longest in the beginning, middle and end of the
/// singing, as a song can start with humming or spoken words. The longest of them comes first.
fn telling(spans: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let longer = |x: &(f64, f64), y: &(f64, f64)| (x.1 - x.0).total_cmp(&(y.1 - y.0));
    let mut found: Vec<(f64, f64)> = spans
        .chunks(spans.len().div_ceil(3).max(1))
        .filter_map(|part| part.iter().max_by(|x, y| longer(x, y)).copied())
        .collect();
    found.sort_by(|x, y| longer(y, x));
    found
}

/// This sure of a language in one long stretch, the others needn't be asked: each takes as long as
/// writing down 30 seconds, which is much without a graphics chip.
const SURE: f32 = 0.95;
/// Seconds of singing that count as long.
const LONG: f64 = 10.0;

/// Does this processor have the instructions whisper.cpp is built with (.cargo/config.toml)?
/// Without them the app would crash.
pub fn supported() -> bool {
    #[cfg(target_arch = "x86_64")]
    return is_x86_feature_detected!("avx2")
        && is_x86_feature_detected!("fma")
        && is_x86_feature_detected!("f16c")
        && is_x86_feature_detected!("bmi2");
    #[cfg(target_arch = "aarch64")]
    return std::arch::is_aarch64_feature_detected!("dotprod") && std::arch::is_aarch64_feature_detected!("fp16");
    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    true
}

pub struct Writer {
    ctx: WhisperContext,
    /// How many threads of the processor it works with.
    pub(super) threads: usize,
}

/// Lyrics being written. Stopped halfway, they go on from there: without a graphics chip a song
/// can take longer to write down than to play.
#[derive(Serialize, Deserialize)]
pub struct Draft {
    /// The voice at 16 kHz mono.
    #[serde(skip)]
    pub(super) voice: Vec<f32>,
    spans: Vec<(f64, f64)>,
    /// How many spans are written.
    pub(super) done: usize,
    pub(super) lines: Vec<Line>,
    pub(super) lang: Option<String>,
}

impl Draft {
    pub fn new(voice: Vec<f32>, notes: &[Note], duration: f64) -> Draft {
        Draft { voice, spans: sung_spans(notes, duration), done: 0, lines: Vec::new(), lang: None }
    }

    /// Seconds of singing.
    pub fn sung(&self) -> f64 {
        self.spans.iter().map(|(a, b)| b - a).sum()
    }

    /// How much of the singing is written, 0 to 1.
    pub fn part(&self) -> f32 {
        let written: f64 = self.spans[..self.done.min(self.spans.len())].iter().map(|(a, b)| b - a).sum();
        (written / self.sung().max(1e-6)) as f32
    }

    /// Is all of it written?
    pub(super) fn written(&self) -> bool {
        self.done >= self.spans.len()
    }

    /// Stretch `k` by itself, to be written again, in the language found. None if it's short or the
    /// language isn't known.
    pub(super) fn stretch(&self, k: usize) -> Option<Draft> {
        let (a, b) = *self.spans.get(k)?;
        let at = |t: f64| ((t * RATE as f64) as usize).min(self.voice.len());
        (b - a >= LONG && self.lang.is_some()).then(|| Draft {
            voice: self.voice[at(a)..at(b)].to_vec(),
            spans: vec![(0.0, b - a)],
            done: 0,
            lines: Vec::new(),
            lang: self.lang.clone(),
        })
    }

    /// A copy, with what's written so far.
    pub(super) fn again(&self) -> Draft {
        Draft {
            voice: self.voice.clone(),
            spans: self.spans.clone(),
            done: self.done,
            lines: self.lines.clone(),
            lang: self.lang.clone(),
        }
    }

    /// The written lines and their language, once all of it is written.
    pub fn finish(&mut self) -> (Vec<Line>, Option<String>) {
        let mut lines = std::mem::take(&mut self.lines);
        // Times only move forward.
        let mut last = 0.0;
        for l in &mut lines {
            for w in &mut l.words {
                w.start = w.start.max(last);
                w.end = w.end.max(w.start);
                last = w.start;
            }
            l.start = l.words.first().map(|w| w.start).unwrap_or(l.start);
            l.end = l.words.last().map(|w| w.end).unwrap_or(l.end);
        }
        (lines, self.lang.take())
    }
}

/// Lets whisper.cpp stop in the middle of a span. `stop` is the `AtomicBool` that says so.
unsafe extern "C" fn stopped(stop: *mut c_void) -> bool {
    // SAFETY: `write` passes a flag that outlives the call.
    unsafe { &*stop.cast::<AtomicBool>() }.load(Ordering::Relaxed)
}

impl Writer {
    /// `card` is the graphics card to run on, by its place in the list; None: the processor.
    pub fn load(model: &Path, card: Option<i32>) -> anyhow::Result<Writer> {
        anyhow::ensure!(supported(), "this computer's processor is too old to write lyrics");
        silence_logs();
        let mut params = WhisperContextParameters::default();
        params.use_gpu(card.is_some()).gpu_device(card.unwrap_or(0));
        // With Vulkan the other way of paying attention skips the first lines of many stretches.
        params.flash_attn(card.is_some() && cfg!(feature = "vulkan"));
        let path = model.to_str().ok_or_else(|| anyhow::anyhow!("model path isn't text"))?;
        let ctx = WhisperContext::new_with_params(path, params)
            .map_err(|e| anyhow::anyhow!("couldn't load the lyrics model: {e}"))?;
        Ok(Writer { ctx, threads: crate::work::threads() })
    }

    /// The language most heard in the telling stretches of `voice`.
    fn language(
        &self,
        state: &mut whisper_rs::WhisperState,
        voice: &[f32],
        spans: &[(f64, f64)],
        threads: usize,
    ) -> Option<String> {
        let mut heard: Vec<f32> = Vec::new();
        for (a, b) in telling(spans) {
            let at = |t: f64| ((t * RATE as f64) as usize).min(voice.len());
            let audio = &voice[at(a)..at(b)];
            if audio.len() < RATE as usize {
                continue;
            }
            let Ok((_, probs)) = state.pcm_to_mel(audio, threads).and_then(|_| state.lang_detect(0, threads)) else {
                continue;
            };
            let first = heard.is_empty();
            heard.resize(probs.len().max(heard.len()), 0.0);
            // A longer stretch says more.
            heard.iter_mut().zip(&probs).for_each(|(h, p)| *h += p * (b - a) as f32);
            if first && b - a >= LONG && probs.iter().any(|p| *p >= SURE) {
                break;
            }
        }
        let best = (0..heard.len()).max_by(|&i, &j| heard[i].total_cmp(&heard[j]))?;
        whisper_rs::get_lang_str(best as i32).map(str::to_string)
    }

    /// Writes what's left of a draft, telling `each` when it begins and after every stretch, for as
    /// long as that says to go on. Times are seconds from the start of the voice. After `stop` the
    /// draft can be given again to go on.
    pub fn write(
        &self,
        draft: &mut Draft,
        stop: &AtomicBool,
        mut each: impl FnMut(&Draft) -> anyhow::Result<bool>,
    ) -> anyhow::Result<()> {
        let mut state = self.ctx.create_state()?;
        let threads = self.threads as i32;
        if draft.lang.is_none() {
            draft.lang = self.language(&mut state, &draft.voice, &draft.spans, threads as usize);
        }
        while each(draft)? && !draft.written() {
            self.write_next(&mut state, draft, stop, threads)?;
        }
        Ok(())
    }

    /// Writes a draft's next stretch.
    fn write_next(
        &self,
        state: &mut whisper_rs::WhisperState,
        draft: &mut Draft,
        stop: &AtomicBool,
        threads: i32,
    ) -> anyhow::Result<()> {
        let Draft { voice, spans, done, lines, lang } = draft;
        let (a, b) = spans[*done];
        if stop.load(Ordering::Relaxed) {
            anyhow::bail!(super::stems::Cancelled);
        }
        let i0 = ((a * RATE as f64) as usize).min(voice.len());
        let i1 = ((b * RATE as f64) as usize).min(voice.len());
        if i1 - i0 < RATE as usize / 2 {
            *done += 1;
            return Ok(());
        }
        // Whisper wants at least a second; pad short bits with silence.
        let mut audio = voice[i0..i1].to_vec();
        if audio.len() < RATE as usize + RATE as usize / 10 {
            audio.resize(RATE as usize + RATE as usize / 10, 0.0);
        }
        let mut p = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
        p.set_n_threads(threads);
        p.set_language(Some(lang.as_deref().unwrap_or("auto")));
        p.set_token_timestamps(true);
        p.set_no_context(true);
        p.set_suppress_nst(true);
        p.set_print_special(false);
        p.set_print_progress(false);
        p.set_print_realtime(false);
        p.set_print_timestamps(false);
        // SAFETY: `stop` lives until after `full`, which is the last to use it.
        unsafe {
            p.set_abort_callback(Some(stopped));
            p.set_abort_callback_user_data(std::ptr::from_ref(stop).cast_mut().cast());
        }
        let wrote = state.full(p, &audio);
        if stop.load(Ordering::Relaxed) {
            anyhow::bail!(super::stems::Cancelled);
        }
        wrote?;
        // Nothing long enough to tell it from: the first stretch decides.
        if lang.is_none() {
            *lang = whisper_rs::get_lang_str(state.full_lang_id_from_state()).map(str::to_string);
        }
        for seg in state.as_iter() {
            if seg.no_speech_probability() > 0.6 {
                continue;
            }
            let mut words: Vec<Word> = Vec::new();
            let mut probs = (0.0f32, 0usize);
            for k in 0..seg.n_tokens() {
                let Some(tok) = seg.get_token(k) else { continue };
                if tok.token_id() >= self.ctx.token_eot() {
                    continue;
                }
                let d = tok.token_data();
                let text = tok.to_str_lossy().map(|c| c.into_owned()).unwrap_or_default();
                if text.is_empty() {
                    continue;
                }
                probs.0 += d.p;
                probs.1 += 1;
                let (t0, t1) = (a + d.t0 as f64 / 100.0, a + d.t1 as f64 / 100.0);
                let starts_word = text.starts_with(' ') || words.is_empty();
                if starts_word {
                    words.push(Word { start: t0, end: t1.max(t0), text: text.trim().to_string() });
                } else if let Some(w) = words.last_mut() {
                    w.text.push_str(&text);
                    w.end = w.end.max(t1);
                }
            }
            words.retain(|w| w.text.chars().any(char::is_alphanumeric));
            let text = words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ");
            let sure = probs.1 > 0 && probs.0 / probs.1 as f32 >= 0.3;
            if words.is_empty() || !sure || made_up(&text) {
                continue;
            }
            lines.extend(split_lines(words));
        }
        *done += 1;
        Ok(())
    }
}

/// One Whisper segment can hold several sung lines: break at breaths.
fn split_lines(words: Vec<Word>) -> Vec<Line> {
    let mut out: Vec<Vec<Word>> = vec![Vec::new()];
    for w in words {
        let cur = out.last_mut().unwrap();
        let breath = cur.last().is_some_and(|p| w.start - p.end > 0.8);
        if (breath && cur.len() >= 2) || cur.len() >= 12 {
            out.push(vec![w]);
        } else {
            cur.push(w);
        }
    }
    out.into_iter()
        .filter(|ws| !ws.is_empty())
        .map(|ws| Line {
            start: ws[0].start,
            end: ws[ws.len() - 1].end,
            text: ws.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" "),
            words: ws,
            voice: None,
        })
        .collect()
}

/// whisper.cpp prints a lot to stderr; keep it to the log at debug level.
fn silence_logs() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(whisper_rs::install_logging_hooks);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(start: f64, end: f64) -> Note {
        Note { start, end, midi: 60.0, level: 0.8, attack: true }
    }

    #[test]
    fn spans_follow_the_singing() {
        let notes = [note(10.0, 11.0), note(11.5, 12.0), note(40.0, 41.0)];
        let s = sung_spans(&notes, 100.0);
        assert_eq!(s.len(), 2);
        assert!((s[0].0 - 9.7).abs() < 1e-9 && (s[0].1 - 12.3).abs() < 1e-9);
        assert!((s[1].0 - 39.7).abs() < 1e-9);
        // A long run is cut into parts no longer than a chunk.
        let long: Vec<Note> = (0..70).map(|k| note(k as f64, k as f64 + 0.9)).collect();
        let s = sung_spans(&long, 100.0);
        assert!(s.len() >= 3 && s.iter().all(|(a, b)| b - a <= MAX_CHUNK + 1e-9));
    }

    #[test]
    fn the_language_is_told_from_all_over_the_song() {
        let s = [(0.0, 2.0), (5.0, 9.0), (10.0, 30.0), (31.0, 40.0), (50.0, 52.0), (60.0, 85.0)];
        assert_eq!(telling(&s), [(60.0, 85.0), (10.0, 30.0), (5.0, 9.0)]);
        assert_eq!(telling(&s[..1]), [(0.0, 2.0)]);
        assert!(telling(&[]).is_empty());
    }

    #[test]
    fn made_up_lines_are_dropped() {
        assert!(made_up(" Thank you."));
        assert!(made_up("Subtitles by the Amara.org community"));
        assert!(!made_up("thank you for the night"));
    }

    #[test]
    fn segments_break_at_breaths() {
        let w = |s: f64, t: &str| Word { start: s, end: s + 0.3, text: t.into() };
        let lines = split_lines(vec![w(0.0, "a"), w(0.4, "b"), w(2.0, "c"), w(2.4, "d")]);
        assert_eq!(lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(), ["a b", "c d"]);
    }
}
