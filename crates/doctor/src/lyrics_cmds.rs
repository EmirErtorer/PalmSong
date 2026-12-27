//! Lyrics: reading, writing, translating them, and telling the singers apart.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use anyhow::{Context, Result};
use engine::song::SongCache;
use engine::song::stems::Separator;

use crate::song_cmds::{backend, cache_dir, chosen, model_dir, song_map};

/// The app's own analysis cache, so `doctor` and the app build each
/// song's analysis and song map only once between them.
pub fn lyrics_cmd(path: &Path, backend_name: &str, text: Option<&Path>, written: bool) -> Result<()> {
    use engine::lyrics::{self, Source};
    let map = song_map(path, backend_name, false)?;
    let l = match text {
        Some(t) => lyrics::from_text(&std::fs::read_to_string(t)?, Source::File, Some(&map.melody)),
        None if written => {
            let key = format!("{}{}", engine::cache::file_key(path)?, chosen().key_suffix());
            let mut w = SongCache::new(cache_dir()).load_lyrics(&key);
            if std::env::var_os("RAW").is_none()
                && let Some(w) = &mut w
            {
                lyrics::fit_to_voice(w, &map.melody.notes);
            }
            w
        }
        None => {
            let tag = engine::decode::FileDecoder::open(path)?.tags.lyrics;
            let key = format!("{}{}", engine::cache::file_key(path)?, chosen().key_suffix());
            let heard = if std::env::var_os("NOHEARD").is_some() {
                None
            } else {
                SongCache::new(cache_dir()).load_lyrics(&key)
            };
            lyrics::find(path, tag.as_deref(), Some(&map.melody), heard, 0.0)
        }
    };
    let Some(l) = l else {
        println!("no lyrics: no .lrc next to it and no lyrics tag");
        return Ok(());
    };
    println!(
        "{:?} lyrics from {:?}, {} lines, {} sung notes",
        l.timing,
        l.source,
        l.lines.len(),
        map.melody.notes.len()
    );
    for line in &l.lines {
        let m = |t: f64| format!("{}:{:05.2}", (t / 60.0) as u32, t % 60.0);
        println!("{} - {}  {}", m(line.start), m(line.end), line.text);
    }
    println!("{} syllables for the melody hand", l.syllable_times().len());
    // How long after each line shows the voice starts it: the first sung
    // note from 0.3 s before the line on. Big leads mean the line shows early.
    let notes = &map.melody.notes;
    let mut leads: Vec<f64> = Vec::new();
    for line in &l.lines {
        if let Some(n) = notes.iter().find(|n| n.end > line.start - 0.3 && n.level >= 0.08) {
            let lead = n.start - line.start;
            leads.push(lead);
            if lead.abs() > 0.6 {
                println!("  {:7.2}  voice {:+5.2} s  {}", line.start, lead, line.text);
            }
        }
    }
    if !leads.is_empty() {
        let mut s = leads.clone();
        s.sort_by(f64::total_cmp);
        let late = leads.iter().filter(|x| **x > 0.6).count();
        println!(
            "voice starts after the line shows: median {:+.2} s, {} of {} lines over 0.6 s early",
            s[s.len() / 2],
            late,
            leads.len()
        );
    }
    if std::env::var_os("LYRICS_DEBUG").is_some() {
        let n = &map.melody.notes;
        let attacks = n.iter().filter(|x| x.attack).count();
        for g in [0.2, 0.35, 0.6, 1.0] {
            let phrases = 1 + n.windows(2).filter(|w| w[1].start - w[0].end > g).count();
            println!("gap > {g}s: {phrases} phrases");
        }
        let short = n.iter().filter(|x| x.end - x.start < 0.08).count();
        println!("{attacks} attacks, {short} notes under 80 ms");
        // Phrases of loud notes, as the alignment sees them.
        let loud: Vec<_> = n.iter().filter(|x| x.level >= 0.12).collect();
        let mut start = 0;
        for i in 1..=loud.len() {
            if i == loud.len() || loud[i].start - loud[i - 1].end > 0.45 {
                let p = &loud[start..i];
                let a = p.iter().filter(|x| x.attack).count();
                if p[0].start < 120.0 {
                    println!(
                        "  phrase {:6.2}-{:6.2} {:3} notes {:3} attacks",
                        p[0].start,
                        p[p.len() - 1].end,
                        p.len(),
                        a
                    );
                }
                start = i;
            }
        }
    }
    Ok(())
}

pub fn write_lyrics_cmd(path: &Path, model: &str, backend_name: &str, on: engine::song::card::RunOn) -> Result<()> {
    use engine::song::whisper::{Draft, LyricsModel};
    let lm = if model == "small" { LyricsModel::Small } else { LyricsModel::Turbo };
    let dir = model_dir()?;
    if !lm.installed(&dir) {
        eprintln!("downloading {} ({} MB)", lm.spec().file, lm.spec().size / 1_000_000);
        lm.ensure(&dir, |f| eprint!("\r  {:3.0}%", f.got as f64 / f.total as f64 * 100.0))?;
        eprintln!();
    }
    let t0 = std::time::Instant::now();
    let mut sep = Separator::load(&dir, chosen(), backend(backend_name))?;
    let (m, voice) = engine::song::build_with_voice(path, &mut sep, true, |_, _| {})?;
    drop(sep);
    let split = t0.elapsed().as_secs_f32();
    let mut draft = Draft::new(voice.audio.unwrap_or_default(), &m.melody.notes, m.duration);
    let sung = draft.sung();
    let t2 = std::time::Instant::now();
    let model = engine::song::models::installed(&dir, lm.spec()).unwrap();
    engine::song::card::write(&dir, &model, &mut draft, on, true, &AtomicBool::new(false), |d, trying| {
        eprintln!("{:6.1} s  {:3.0}%{}", t2.elapsed().as_secs_f32(), 100.0 * d.part(), if trying { "  trying the card" } else { "" });
    })?;
    let (lines, lang) = draft.finish();
    let write = t2.elapsed().as_secs_f32();
    for l in &lines {
        println!("{}:{:05.2}  {}", (l.start / 60.0) as u32, l.start % 60.0, l.text);
    }
    // Kept like the app keeps it: it writes lyrics for songs without any
    // and times the words of plain ones.
    let key = format!("{}{}", engine::cache::file_key(path)?, chosen().key_suffix());
    let l = engine::lyrics::Lyrics {
        lines: lines.clone(),
        timing: engine::lyrics::Timing::Words,
        source: engine::lyrics::Source::Written,
        lang: lang.clone(),
        translation: None,
        voices: Vec::new(),
        singers_set: false,
    };
    SongCache::new(cache_dir()).store_lyrics(&key, &l)?;
    println!(
        "{} lines, language {:?}. Song {:.0} s, singing {:.0} s. Split + map {split:.1} s, writing {write:.1} s",
        lines.len(),
        lang,
        m.duration,
        sung
    );
    Ok(())
}

pub fn translate_cmd(path: &Path, to: &str, from: Option<&str>) -> Result<()> {
    use engine::lyrics::{Source, find, from_text};
    use engine::translate::Kind;
    let dir = model_dir()?;
    for (kind, code) in std::iter::once((Kind::To, to)).chain(from.map(|f| (Kind::From, f))) {
        if !engine::translate::installed(&dir, kind, code) {
            eprintln!("downloading the {kind:?} model for {code}");
            engine::translate::ensure(&dir, kind, code, |f| {
                eprint!("\r  {:3.0}%", f.got as f64 / f.total as f64 * 100.0)
            })?;
            eprintln!();
        }
    }
    let text_file = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("lrc") || e.eq_ignore_ascii_case("txt"));
    let lyrics = if text_file {
        from_text(&std::fs::read_to_string(path)?, Source::File, None)
    } else {
        let tag = engine::decode::FileDecoder::open(path)?.tags.lyrics;
        find(path, tag.as_deref(), None, None, 0.0)
    }
    .context("no lyrics found")?;
    let lines: Vec<String> = lyrics.lines.iter().map(|l| l.text.clone()).collect();
    let t0 = std::time::Instant::now();
    let done = engine::translate::translate(&dir, to, None, &lines, &|| false, |_| {})?;
    let secs = t0.elapsed().as_secs_f32();
    if done.lines.is_empty() {
        println!("Nothing to translate: the lyrics are in that language already.");
    }
    for (a, b) in lines.iter().zip(&done.lines) {
        println!("{a}\n    {b}");
    }
    println!(
        "{} lines, read as {:?}, to English via {:?}. Translating (models loaded) took {secs:.1} s",
        lines.len(),
        done.source,
        done.via
    );
    Ok(())
}

/// Captions for every analysed song in `dir`, with the song map when there
/// is one: counts per kind, the slowest song, and anything odd.
pub fn captions_cmd(dir: Option<std::path::PathBuf>, all: bool, songs: &[PathBuf]) -> Result<()> {
    use std::collections::BTreeMap;
    let dir = dir.unwrap_or_else(|| dirs_home().join("Library/Application Support/dev.emir.palmsong/analysis"));
    let analyses = engine::cache::AnalysisCache::new(&dir);
    let maps = engine::song::SongCache::new(&dir);
    let mut keys: Vec<String> = std::fs::read_dir(&dir)?
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| n.len() > 32 && n[32..].starts_with(".v") && n.ends_with(".bin"))
        .map(|n| n[..32].to_string())
        .collect();
    keys.sort();
    keys.dedup();
    let mut names = std::collections::HashMap::new();
    if !songs.is_empty() {
        keys = songs
            .iter()
            .filter_map(|p| {
                let k = engine::cache::file_key(p).ok()?;
                names.insert(k.clone(), p.file_stem()?.to_string_lossy().to_string());
                Some(k)
            })
            .collect();
    }
    let all = all || !songs.is_empty();
    let mut count: BTreeMap<String, usize> = BTreeMap::new();
    let (mut songs, mut with_map, mut none) = (0, 0, 0);
    let mut slowest = (0.0f64, String::new());
    let mut total = 0.0f64;
    let mut per_min = Vec::new();
    for k in &keys {
        let Some(a) = analyses.load(k) else { continue };
        let map = maps.load(&format!("{k}-spleeter")).or_else(|| maps.load(k));
        let t = std::time::Instant::now();
        let c = engine::captions::build(map.as_ref(), Some(&a), 0.0);
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        total += ms;
        if ms > slowest.0 {
            slowest = (ms, k.clone());
        }
        songs += 1;
        with_map += map.is_some() as usize;
        none += c.is_empty() as usize;
        per_min.push(c.len() as f64 / (a.duration / 60.0).max(0.5));
        // Nothing overlaps, nothing outside the song, nothing too close.
        for w in c.windows(2) {
            if w[0].end > w[1].start || w[1].start - w[0].start < 3.9 {
                println!("OVERLAP {k}: {:?}", w);
            }
        }
        for x in &c {
            if x.start < 0.0 || x.end as f64 > a.duration + 0.5 || x.end <= x.start {
                println!("OUTSIDE {k}: {x:?} (song {:.1} s)", a.duration);
            }
            *count.entry(format!("{:?}", x.cue)).or_default() += 1;
        }
        if all {
            let list: Vec<String> = c.iter().map(|x| format!("{:.0}s {:?}", x.start, x.cue)).collect();
            let name = names.get(k).cloned().unwrap_or_else(|| k.clone());
            println!("{name} {}{:.0}s: {}", if map.is_some() { "map " } else { "" }, a.duration, list.join(", "));
        }
    }
    per_min.sort_by(|a, b| a.total_cmp(b));
    let mid = per_min.get(per_min.len() / 2).copied().unwrap_or(0.0);
    let top = per_min.last().copied().unwrap_or(0.0);
    println!("{songs} songs ({with_map} with a song map), {none} with no caption");
    println!("captions per minute: median {mid:.2}, most {top:.2}");
    println!("time: {total:.0} ms in all, slowest {:.1} ms ({})", slowest.0, slowest.1);
    for (k, n) in count {
        println!("  {k}: {n}");
    }
    Ok(())
}

fn dirs_home() -> std::path::PathBuf {
    std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_default()
}

/// For each song: its phrases grouped into voices, how clear the grouping
/// is, and the turns as a strip (A, B, . for unknown).
pub fn voices_cmd(songs: &[PathBuf], backend_name: &str) -> Result<()> {
    let dir = model_dir()?;
    let mut sep = Separator::load(&dir, chosen(), backend(backend_name))?;
    for path in songs {
        let t0 = Instant::now();
        // Kept in a scratch cache of its own, so a second run is quick.
        let scratch = SongCache::new(std::env::temp_dir().join("palmsong-voices"));
        let key = engine::cache::file_key(path)?;
        let (m, print) = match (scratch.load(&key), scratch.load_print(&key)) {
            (Some(m), Some(p)) => (m, p),
            _ => match engine::song::build_with_voice(path, &mut sep, false, |_, _| {}) {
                Ok((m, parts)) => {
                    scratch.store(&key, &m)?;
                    scratch.store_print(&key, &parts.print)?;
                    (m, parts.print)
                }
                Err(e) => {
                    println!("{}: {e}", path.display());
                    continue;
                }
            },
        };
        let build = t0.elapsed().as_secs_f32();
        let spans = engine::voices::windows(&m.melody);
        let t1 = Instant::now();
        let tags = engine::decode::FileDecoder::open(path).map(|d| d.tags).unwrap_or_default();
        let singers = engine::voices::credited(tags.title.as_deref(), tags.artist.as_deref());
        let v = engine::voices::by_ear(&spans, &m.melody, Some(&print), singers);
        let pitch_only = engine::voices::by_ear(&spans, &m.melody, None, singers);
        let ms = t1.elapsed().as_secs_f64() * 1000.0;
        // One letter per ~5 s of windows, by majority.
        let strip: String = v
            .groups
            .chunks(5)
            .map(|c| {
                let b = c.iter().filter(|x| **x == Some(1)).count();
                let a = c.iter().filter(|x| **x == Some(0)).count();
                if a + b == 0 {
                    '.'
                } else if b > a {
                    'B'
                } else {
                    'A'
                }
            })
            .collect();
        println!(
            "{}\n  {singers} credited, {} windows, {} | swaps {:.3}, silhouette {:.2}, apart {:.2}, pitch {:.1} / {:.1} | pitch only: {} | {:.1} s to build, {:.1} ms to group\n  {}",
            path.file_stem().unwrap_or_default().to_string_lossy(),
            spans.len(),
            v.why,
            v.swaps,
            v.silhouette,
            v.apart,
            v.pitch[0],
            v.pitch[1],
            pitch_only.why,
            build,
            ms,
            strip
        );
        if std::env::var_os("VOICES_SPANS").is_some() {
            for (s, g) in spans.iter().zip(&v.groups) {
                println!("    phrase {:6.1}-{:6.1} {:?}", s.0, s.1, g);
            }
        }
        // The song's own lyrics lines, when it's prepared in the app's cache.
        // One prepared before voice prints were kept gets its print there.
        let real = SongCache::new(cache_dir());
        let real_key = format!("{key}{}", chosen().key_suffix());
        if real.has(&real_key) && !real.has_print(&real_key) {
            real.store_print(&real_key, &print)?;
            println!("  voice print added to the app's cache");
        }
        if let Some(l) = real.load_lyrics(&real_key) {
            let spans: Vec<(f64, f64)> = l.lines.iter().map(|x| (x.start, x.end)).collect();
            let v = engine::voices::by_ear(&spans, &m.melody, Some(&print), singers);
            let strip: String = v
                .groups
                .iter()
                .map(|x| match x {
                    Some(0) => 'A',
                    Some(_) => 'B',
                    None => '.',
                })
                .collect();
            println!(
                "  lyrics: {} lines, {} | silhouette {:.2}, apart {:.2}, pitch {:.1} / {:.1}\n  {strip}",
                spans.len(),
                v.why,
                v.silhouette,
                v.apart,
                v.pitch[0],
                v.pitch[1]
            );
        }
    }
    Ok(())
}
