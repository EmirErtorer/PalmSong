//! What PalmSong knows about each song from work already done: tempo and
//! drive from the analysis, singing from the song map, the words and their
//! language from the lyrics. Nothing is worked out from the audio here; a
//! song is known as far as it was played or prepared.
//!
//! Kept in one file next to the caches. Each entry carries a stamp of the
//! files it came from (the song, its .lrc files, its cache files), so a
//! refresh reads again only the songs whose sources changed.

use std::collections::HashMap;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Facts {
    /// Beats per minute, once the song was analysed.
    pub tempo: Option<f32>,
    /// Drum hits per second on the drum part alone, once prepared for
    /// Song mode: 0 for songs without drums, 4 to 6 for dance songs.
    pub drums: Option<f32>,
    /// 90th percentile loudness, linear, once analysed.
    pub loudness: Option<f32>,
    /// Share of the song with a voice, once prepared for Song mode.
    pub singing: Option<f32>,
    /// Prepared for Song mode with the model in use.
    pub ready: bool,
    /// The language the words are in, when known or guessed.
    pub lang: Option<String>,
    /// The words, one line each; None when the song has none.
    pub words: Option<String>,
    /// Languages the words were translated to.
    pub translations: Vec<String>,
    /// Where the words come from: an .lrc file beside the song, its tags,
    /// or written by PalmSong from the singing. None when it has none.
    pub words_from: Option<crate::lyrics::Source>,
    /// The words come with times of their own (PalmSong's always do);
    /// plain ones are timed from the singing once the song is prepared.
    pub timed: bool,
    /// Languages of translation .lrc files beside the song.
    pub lrc_translations: Vec<String>,
}

/// Raised when `Facts` changes shape: the stored file is then read afresh.
const VERSION: u32 = 2;

#[derive(Default, Serialize, Deserialize)]
struct Stored {
    version: u32,
    entries: HashMap<PathBuf, (u64, Facts)>,
}

pub struct FactsStore {
    file: PathBuf,
    data: parking_lot::Mutex<Stored>,
}

impl FactsStore {
    pub fn load(file: PathBuf) -> FactsStore {
        let data = fs::read(&file)
            .ok()
            .and_then(|b| postcard::from_bytes::<Stored>(&b).ok())
            .filter(|d| d.version == VERSION)
            .unwrap_or(Stored { version: VERSION, entries: HashMap::new() });
        FactsStore { file, data: parking_lot::Mutex::new(data) }
    }

    pub fn all(&self) -> HashMap<PathBuf, Facts> {
        self.data.lock().entries.iter().map(|(p, (_, f))| (p.clone(), f.clone())).collect()
    }

    pub(crate) fn stamp_of(&self, path: &Path) -> Option<u64> {
        self.data.lock().entries.get(path).map(|e| e.0)
    }

    /// Keep these songs' facts and drop songs no longer asked about.
    /// Returns whether anything changed.
    pub(crate) fn update(&self, keep: &[PathBuf], fresh: Vec<(PathBuf, u64, Facts)>) -> bool {
        let mut d = self.data.lock();
        let before = d.entries.len();
        let keep: std::collections::HashSet<&PathBuf> = keep.iter().collect();
        d.entries.retain(|p, _| keep.contains(p));
        let mut changed = d.entries.len() != before;
        for (p, stamp, f) in fresh {
            let same = d.entries.get(&p).is_some_and(|(_, old)| *old == f);
            d.entries.insert(p, (stamp, f));
            changed |= !same;
        }
        if changed {
            if let Ok(b) = postcard::to_stdvec(&*d) {
                let tmp = self.file.with_extension("tmp");
                if fs::write(&tmp, b).is_ok() {
                    let _ = fs::rename(tmp, &self.file);
                }
            }
        }
        changed
    }
}

fn mtime(m: &fs::Metadata) -> u128 {
    m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos())
}

/// File names and dates in a folder, read once per refresh.
#[derive(Default)]
pub(crate) struct Listings {
    dirs: HashMap<PathBuf, Vec<(String, u128)>>,
    /// Cache files by the 32-letter key they start with.
    cache: HashMap<String, Vec<(String, u128)>>,
}

impl Listings {
    pub(crate) fn with_cache(dir: &Path) -> Listings {
        let mut cache: HashMap<String, Vec<(String, u128)>> = HashMap::new();
        for e in fs::read_dir(dir).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.len() > 32 && name.as_bytes()[..32].iter().all(u8::is_ascii_hexdigit) {
                let t = e.metadata().map(|m| mtime(&m)).unwrap_or(0);
                cache.entry(name[..32].to_string()).or_default().push((name, t));
            }
        }
        for v in cache.values_mut() {
            v.sort();
        }
        Listings { dirs: HashMap::new(), cache }
    }

    fn dir(&mut self, dir: &Path) -> &[(String, u128)] {
        self.dirs.entry(dir.to_path_buf()).or_insert_with(|| {
            let mut v: Vec<(String, u128)> = fs::read_dir(dir)
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|e| {
                    let name = e.file_name().to_string_lossy().into_owned();
                    name.to_ascii_lowercase()
                        .ends_with(".lrc")
                        .then(|| (name, e.metadata().map(|m| mtime(&m)).unwrap_or(0)))
                })
                .collect();
            v.sort();
            v
        })
    }

    /// Languages of translations saved as `<song>.<lang>.lrc` beside it.
    pub(crate) fn lrc_translations(&mut self, song: &Path) -> Vec<String> {
        let Some(stem) = song.file_stem().map(|s| format!("{}.", s.to_string_lossy())) else { return vec![] };
        let Some(dir) = song.parent() else { return vec![] };
        self.dir(dir)
            .iter()
            .filter_map(|(n, _)| {
                let lang = n.strip_prefix(&stem)?.rsplit_once('.')?.0;
                (lang.len() >= 2 && lang.len() <= 3 && lang.chars().all(|c| c.is_ascii_lowercase()))
                    .then(|| lang.to_string())
            })
            .collect()
    }

    /// The song's cache files (any model's) by its file key.
    pub(crate) fn cache_files(&self, key: &str) -> &[(String, u128)] {
        self.cache.get(key).map_or(&[], Vec::as_slice)
    }

    /// A fingerprint of everything the song's facts come from: the song
    /// file, the .lrc files beside it and its cache files.
    pub(crate) fn stamp(&mut self, song: &Path, key: Option<&str>, suffix: &str) -> Option<u64> {
        let m = fs::metadata(song).ok()?;
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (m.len(), mtime(&m), suffix).hash(&mut h);
        let stem = song.file_stem()?.to_string_lossy().into_owned();
        if let Some(dir) = song.parent() {
            for (name, t) in self.dir(dir) {
                if name.starts_with(&stem) {
                    (name, t).hash(&mut h);
                }
            }
        }
        if let Some(k) = key {
            self.cache_files(k).hash(&mut h);
        }
        Some(h.finish())
    }
}

/// The words as plain lines.
pub(crate) fn words_of(l: &crate::lyrics::Lyrics) -> Option<String> {
    let w: Vec<&str> = l.lines.iter().map(|x| x.text.trim()).filter(|t| !t.is_empty()).collect();
    (!w.is_empty()).then(|| w.join("\n"))
}

/// Translation languages in a song's cache files (`<key>…tr-<lang>.json`)
/// that hold lines, and the .lrc translations beside it.
pub(crate) fn translations(files: &[(String, u128)], prefix: &str, read: impl Fn(&str) -> bool) -> Vec<String> {
    let mut v: Vec<String> = files
        .iter()
        .filter_map(|(n, _)| {
            let lang = n.strip_prefix(prefix)?.strip_prefix(".tr-")?.strip_suffix(".json")?;
            read(lang).then(|| lang.to_string())
        })
        .collect();
    v.sort();
    v.dedup();
    v
}

// ------------------------------------------------------------- language

/// Common little words of each language, the ones that make up much of any
/// text. Enough to tell lyrics apart; nothing else is needed for a guess.
const STOPWORDS: &[(&str, &str)] = &[
    (
        "en",
        "the and you i to a me my it in is of that your on love all be for we what with this don't oh but just know like so",
    ),
    ("es", "que de la el y me no te en mi lo tu un por es se una yo los con amor para las como si qué más"),
    ("fr", "je de la le et tu que les pas un une me moi te des est en ne dans mon pour toi qui sur mais"),
    ("de", "ich und die der du nicht das ist es mich mir ein zu ein dich in wir sie so auf mit den was noch"),
    ("it", "che di e il la non mi ti un per è io tu me una con del mia ma se le più sei della amore"),
    ("pt", "que e de o a não eu me um você é no do da te uma meu se com na pra por mais minha"),
    ("tr", "bir ve bu ben sen ne de da mi için gibi çok ama var yok beni seni benim senin her o ki aşk"),
    ("nl", "ik de het en je een niet van is dat ze in mijn op we jij me wat maar met voor zijn"),
    ("sv", "jag och du det att en som är inte på för med mig har vi min till dig så kan"),
    ("pl", "nie i w się to na że jest mi z ja co tak jak do ty mnie ale już po"),
];

/// A guess at the language of some lyrics, by their little words. None when
/// there are too few words or no clear winner.
pub fn guess_lang(text: &str) -> Option<String> {
    let words: Vec<String> = text
        .split(|c: char| !(c.is_alphabetic() || c == '\''))
        .filter(|w| !w.is_empty())
        .map(|w| w.to_lowercase())
        .collect();
    if words.len() < 25 {
        return None;
    }
    let mut scores: Vec<(usize, &str)> = STOPWORDS
        .iter()
        .map(|(lang, list)| {
            let set: std::collections::HashSet<&str> = list.split(' ').collect();
            (words.iter().filter(|w| set.contains(w.as_str())).count(), *lang)
        })
        .collect();
    scores.sort_by(|a, b| b.0.cmp(&a.0));
    let (best, lang) = scores[0];
    let second = scores[1].0;
    // A real text in one language has many of its little words, and clearly
    // more than of any other language's.
    (best * 10 >= words.len() && best >= second * 3 / 2 + 2).then(|| lang.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guesses_languages() {
        let en = "I know you want me, and I can't let you go. Oh my love, it's all for you, so tell me what you know. \
                  We are dancing in the dark and you are the light of my life, the one I love";
        assert_eq!(guess_lang(en).as_deref(), Some("en"));
        let es = "Te quiero más que a mi vida, y no sé qué hacer sin ti. Por eso te digo que eres mi amor, \
                  la luz de mis días, y que si te vas no me queda nada en este mundo para mí";
        assert_eq!(guess_lang(es).as_deref(), Some("es"));
        let tr = "Sen benim her şeyimsin ama bu gece çok uzaksın, gel bana bir kez daha söyle seni seviyorum de \
                  ben senin için yaşarım ne olursa olsun bu aşk bitmez gibi gelir bana";
        assert_eq!(guess_lang(tr).as_deref(), Some("tr"));
        assert_eq!(guess_lang("la la la la la"), None);
    }

    #[test]
    fn translation_languages_from_names() {
        let files = vec![
            ("0123.tr-en.json".to_string(), 1),
            ("0123-spleeter.tr-es.json".to_string(), 1),
            ("0123.song.v13.bin".to_string(), 1),
        ];
        assert_eq!(translations(&files, "0123-spleeter", |_| true), vec!["es"]);
        assert_eq!(translations(&files, "0123", |_| true), vec!["en"]);
        assert_eq!(translations(&files, "0123", |l| l != "en"), Vec::<String>::new());
    }
}
