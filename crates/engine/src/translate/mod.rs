//! Translating lyrics line by line with Opus-MT (Marian) models through ONNX
//! Runtime. Runs while a song is prepared, never while it plays. A song in
//! another language than English goes through English (two models).

mod catalog;

use std::collections::HashMap;
use std::path::Path;

use anyhow::{Context, Result, bail};
use ort::session::Session;
use ort::session::builder::GraphOptimizationLevel;
use ort::value::Tensor;
use serde::Serialize;
use std::str::FromStr;
use tokenizers::Tokenizer;

use crate::song::models::{self, ModelSpec};

pub use catalog::{TARGETS, TO_ENGLISH};

/// One Opus-MT model: English into `code`, or (TO_ENGLISH) anything into English.
pub struct Pair {
    pub code: &'static str,
    pub name: &'static str,
    /// The language's name in itself.
    pub own_name: &'static str,
    /// Put before the text when the model serves several languages.
    pub tag: &'static str,
    pub start_token: i64,
    pub eos_token: i64,
    pub pad_token: i64,
    /// Encoder, decoder, tokenizer, vocabulary.
    pub files: [ModelSpec; 4],
}

/// A language lyrics can be translated to, for the settings list.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Language {
    pub code: String,
    pub name: String,
    pub own_name: String,
    /// The whole download for this language, in bytes.
    pub size: u64,
    pub installed: bool,
}

/// The models a target language needs: its own, and the one that brings
/// other languages to English (English needs only that one).
pub fn models_for(code: &str) -> Option<Vec<&'static Pair>> {
    if code == "en" {
        return Some(vec![&TO_ENGLISH]);
    }
    let p = TARGETS.iter().find(|p| p.code == code)?;
    Some(vec![p, &TO_ENGLISH])
}

pub fn languages(dir: &Path) -> Vec<Language> {
    let en = std::iter::once(("en", "English", "English"));
    en.chain(TARGETS.iter().map(|p| (p.code, p.name, p.own_name)))
        .map(|(code, name, own)| {
            let pairs = models_for(code).unwrap_or_default();
            Language {
                code: code.into(),
                name: name.into(),
                own_name: own.into(),
                size: pairs.iter().flat_map(|p| &p.files).map(|f| f.size).sum(),
                installed: installed(dir, code),
            }
        })
        .collect()
}

pub fn installed(dir: &Path, code: &str) -> bool {
    models_for(code).is_some_and(|ps| ps.iter().flat_map(|p| &p.files).all(|f| models::installed(dir, f).is_some()))
}

/// Download what `code` needs. `progress` gets (bytes so far, total).
pub fn ensure(dir: &Path, code: &str, mut progress: impl FnMut(u64, u64)) -> Result<()> {
    let files: Vec<&ModelSpec> = models_for(code)
        .with_context(|| format!("no translation into {code}"))?
        .into_iter()
        .flat_map(|p| &p.files)
        .collect();
    let total: u64 = files.iter().map(|f| f.size).sum();
    let mut done = 0;
    for f in files {
        models::ensure(dir, f, |got, _| progress(done + got, total))?;
        done += f.size;
    }
    Ok(())
}

/// A model's tokenizer. The ONNX exports write a text normaliser with an
/// empty table as `"precompiled_charsmap": null`, which means no
/// normalising but doesn't load as is.
fn read_tokenizer(path: &Path) -> Result<Tokenizer> {
    let mut json: serde_json::Value = serde_json::from_slice(&std::fs::read(path)?)?;
    let n = &json["normalizer"];
    if n["type"] == "Precompiled" && n["precompiled_charsmap"].is_null() {
        json["normalizer"] = serde_json::Value::Null;
    }
    Tokenizer::from_str(&json.to_string()).map_err(|e| anyhow::anyhow!("{e}"))
}

/// One loaded model.
pub struct Translator {
    pair: &'static Pair,
    encoder: Session,
    decoder: Session,
    tokenizer: Tokenizer,
    /// Word pieces to the model's numbers, and back. The tokenizer only
    /// splits text: its own numbers aren't the model's.
    ids: HashMap<String, i64>,
    pieces: HashMap<i64, String>,
    unk: i64,
}

impl Translator {
    pub fn load(dir: &Path, pair: &'static Pair) -> Result<Self> {
        let path = |k: usize| {
            models::installed(dir, &pair.files[k]).with_context(|| format!("{} isn't downloaded", pair.files[k].file))
        };
        let env = crate::song::stems::environment()?;
        let session = |p: &Path| -> Result<Session> {
            let err = |e: ort::Error<ort::session::builder::SessionBuilder>| anyhow::anyhow!("{e}");
            Session::builder(&env)?
                .with_optimization_level(GraphOptimizationLevel::All)
                .map_err(err)?
                .with_intra_threads(4)
                .map_err(err)?
                .commit_from_file(p)
                .with_context(|| format!("loading {}", p.display()))
        };
        let tokenizer = read_tokenizer(&path(2)?)?;
        let ids: HashMap<String, i64> = serde_json::from_slice(&std::fs::read(path(3)?)?)?;
        let pieces = ids.iter().map(|(p, &i)| (i, p.clone())).collect();
        let unk = *ids.get("<unk>").context("vocabulary has no <unk>")?;
        Ok(Self { pair, encoder: session(&path(0)?)?, decoder: session(&path(1)?)?, tokenizer, ids, pieces, unk })
    }

    /// Translate one line (greedy: the likeliest word each step).
    pub fn line(&mut self, text: &str) -> Result<String> {
        let enc = self.tokenizer.encode(text, true).map_err(|e| anyhow::anyhow!("{e}"))?;
        let mut ids: Vec<i64> = enc.get_tokens().iter().map(|t| *self.ids.get(t).unwrap_or(&self.unk)).collect();
        if !self.pair.tag.is_empty() {
            let tag = *self.ids.get(self.pair.tag).with_context(|| format!("no {} token", self.pair.tag))?;
            ids.insert(0, tag);
        }
        let n = ids.len();
        let mask = vec![1i64; n];
        let out = self.encoder.run(ort::inputs![
            "input_ids" => Tensor::from_array(([1usize, n], ids))?,
            "attention_mask" => Tensor::from_array(([1usize, n], mask.clone()))?,
        ])?;
        let (shape, hidden) = out["last_hidden_state"].try_extract_tensor::<f32>()?;
        let width = *shape.last().context("encoder output has no shape")? as usize;
        let hidden = hidden.to_vec();
        drop(out);

        let mut said = vec![self.pair.start_token];
        let limit = (n * 2 + 8).min(160);
        while said.len() < limit {
            let t = said.len();
            let out = self.decoder.run(ort::inputs![
                "input_ids" => Tensor::from_array(([1usize, t], said.clone()))?,
                "encoder_attention_mask" => Tensor::from_array(([1usize, n], mask.clone()))?,
                "encoder_hidden_states" => Tensor::from_array(([1usize, n, width], hidden.clone()))?,
            ])?;
            let (shape, logits) = out["logits"].try_extract_tensor::<f32>()?;
            let vocab = *shape.last().context("decoder output has no shape")? as usize;
            let last = &logits[(t - 1) * vocab..t * vocab];
            let next = last
                .iter()
                .enumerate()
                .filter(|&(i, _)| i as i64 != self.pair.pad_token)
                .max_by(|a, b| a.1.total_cmp(b.1))
                .map(|(i, _)| i as i64)
                .context("empty decoder output")?;
            if next == self.pair.eos_token {
                break;
            }
            // A model stuck on one word: stop rather than repeat it forever.
            if said.len() >= 4 && said[said.len() - 3..].iter().all(|&x| x == next) {
                break;
            }
            said.push(next);
        }
        let text: String = said[1..]
            .iter()
            .filter(|&&i| i != self.unk)
            .filter_map(|i| self.pieces.get(i))
            .map(|p| p.as_str())
            .collect();
        Ok(text.replace('\u{2581}', " ").split_whitespace().collect::<Vec<_>>().join(" "))
    }
}

/// Words that make up much of any English lyric.
const ENGLISH: [&str; 40] = [
    "the", "you", "i", "and", "to", "me", "my", "a", "is", "it", "in", "of", "your", "that", "on", "for", "we",
    "be", "i'm", "don't", "all", "so", "with", "this", "no", "can", "just", "what", "like", "oh", "know", "but",
    "it's", "are", "when", "now", "love", "never", "up", "out",
];

/// Whether lines read as English.
pub fn looks_english(lines: &[String]) -> bool {
    let words: Vec<String> = lines
        .iter()
        .flat_map(|l| l.split_whitespace())
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'').to_lowercase().replace('’', "'"))
        .filter(|w| !w.is_empty())
        .collect();
    if words.is_empty() {
        return false;
    }
    let hits = words.iter().filter(|w| ENGLISH.contains(&w.as_str())).count();
    hits as f32 / words.len() as f32 >= 0.2
}

/// Share of a line's words that also appear in another line.
fn overlap(a: &str, b: &str) -> f32 {
    let words = |s: &str| -> Vec<String> { s.split_whitespace().map(|w| w.to_lowercase()).collect() };
    let (a, b) = (words(a), words(b));
    if a.is_empty() {
        return 0.0;
    }
    a.iter().filter(|w| b.contains(w)).count() as f32 / a.len() as f32
}

/// Translate lyric lines into `target`. `source`: the language the lyrics
/// are in, when known (Whisper says). Empty result: nothing to translate
/// (the song is in that language already). `progress` goes 0..1.
pub fn translate(
    dir: &Path,
    target: &str,
    source: Option<&str>,
    lines: &[String],
    stop: &dyn Fn() -> bool,
    mut progress: impl FnMut(f32),
) -> Result<Vec<String>> {
    let english = match source {
        Some(s) => s == "en",
        None => looks_english(lines),
    };
    if source == Some(target) || (english && target == "en") {
        return Ok(Vec::new());
    }
    let mut steps: Vec<&'static Pair> = Vec::new();
    if !english {
        steps.push(&TO_ENGLISH);
    }
    if target != "en" {
        steps.push(TARGETS.iter().find(|p| p.code == target).with_context(|| format!("no translation into {target}"))?);
    }
    let mut text: Vec<String> = lines.to_vec();
    let total = (steps.len() * lines.len()).max(1) as f32;
    let mut done = 0.0;
    for pair in steps {
        let mut t = Translator::load(dir, pair)?;
        // Choruses come back: each line once.
        let mut seen: HashMap<String, String> = HashMap::new();
        for line in &mut text {
            if stop() {
                bail!(crate::song::stems::Cancelled);
            }
            if !line.trim().is_empty() {
                let out = match seen.get(line.as_str()) {
                    Some(o) => o.clone(),
                    None => t.line(line)?,
                };
                seen.insert(line.clone(), out.clone());
                *line = out;
            }
            done += 1.0;
            progress(done / total);
        }
    }
    // Lyrics of unknown language that came back mostly the same were in
    // the target language already.
    if source.is_none() && !english {
        let same = lines.iter().zip(&text).filter(|(a, b)| overlap(a, b) >= 0.5).count();
        if same * 10 >= lines.len() * 6 {
            return Ok(Vec::new());
        }
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_is_recognised() {
        let en = ["I don't know what you want from me".to_string(), "Hold on to the night".to_string()];
        let tr = ["Seni sevdim bir kere".to_string(), "Gel gör beni aşk neyledi".to_string()];
        assert!(looks_english(&en));
        assert!(!looks_english(&tr));
    }

    #[test]
    fn every_language_has_complete_pinned_files() {
        for p in TARGETS.iter().chain(std::iter::once(&TO_ENGLISH)) {
            for f in &p.files {
                assert_eq!(f.sha256.len(), 64, "{}", f.file);
                assert!(f.url.contains("/resolve/") && f.size > 0, "{}", f.file);
            }
        }
        assert_eq!(models_for("en").unwrap().len(), 1);
        assert_eq!(models_for("tr").unwrap().len(), 2);
        assert!(models_for("xx").is_none());
    }
}
