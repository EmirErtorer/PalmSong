//! `doctor` commands for the song map: model download, stem separation and
//! the song map itself, with exports you can check without a controller.

use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::{Context, Result};
use std::sync::OnceLock;

use engine::song::models::{self, Model};
use engine::song::stems::{self, Backend, Separator};
use engine::song::{SongCache, SongMap, melody};

pub fn backend(name: &str) -> Backend {
    if name == "cpu" { Backend::Cpu } else { Backend::CoreMl }
}

static MODEL: OnceLock<Model> = OnceLock::new();

/// The `--model` option.
pub fn choose_model(name: &str) -> Result<()> {
    let m = match name {
        "spleeter" => Model::Spleeter,
        "htdemucs" => Model::HtDemucs,
        _ => anyhow::bail!("unknown model {name:?}: use spleeter or htdemucs"),
    };
    MODEL.set(m).ok();
    Ok(())
}

pub fn chosen() -> Model {
    *MODEL.get().unwrap_or(&Model::Spleeter)
}

/// The models folder with the chosen model in it, downloading it if needed.
pub fn model_dir() -> Result<PathBuf> {
    let dir = models::default_dir();
    let m = chosen();
    if m.installed(&dir) {
        return Ok(dir);
    }
    println!(
        "{}\n  downloading {} file(s), {:.0} MB, to {}",
        m.files()[0].description,
        m.files().len(),
        m.size() as f64 / 1e6,
        dir.display()
    );
    let mut last = 0u64;
    m.ensure(&dir, |got, total| {
        if got - last > 8 << 20 || got == total {
            last = got;
            println!("  {:5.1}%  {:.0} MB", got as f64 / total as f64 * 100.0, got as f64 / 1e6);
        }
    })?;
    println!("  verified (sha256)");
    Ok(dir)
}

pub fn model(action: &str) -> Result<()> {
    let dir = models::default_dir();
    let m = chosen();
    match action {
        "fetch" => {
            let p = model_dir()?;
            println!("model ready: {} in {}", m.name(), p.display());
        }
        "verify" => {
            for f in m.files() {
                let p = models::installed(&dir, f).context("model not downloaded yet")?;
                let t = Instant::now();
                let h = models::sha256_file(&p)?;
                println!(
                    "{}: {} ({:.1} s)",
                    p.display(),
                    if h == f.sha256 { "checksum OK" } else { "CHECKSUM WRONG" },
                    t.elapsed().as_secs_f32()
                );
            }
        }
        _ => {
            for m in Model::ALL {
                if m.installed(&dir) {
                    println!("{}: installed in {}", m.name(), dir.display());
                } else {
                    println!(
                        "{}: not downloaded ({:.0} MB). Run `doctor --model {} model fetch`.",
                        m.name(),
                        m.size() as f64 / 1e6,
                        if m == Model::Spleeter { "spleeter" } else { "htdemucs" }
                    );
                }
            }
        }
    }
    Ok(())
}

/// Separate (part of) a file and write the four stems as WAV files.
pub fn stems_cmd(path: &Path, out: &Path, start: f64, secs: f64, backend_name: &str) -> Result<()> {
    let dir = model_dir()?;
    let t = Instant::now();
    let mut sep = Separator::load(&dir, chosen(), backend(backend_name))?;
    println!("{} loaded on {:?} in {:.1} s", chosen().name(), sep.backend, t.elapsed().as_secs_f32());
    let mut mix = engine::song::decode_planar(path, stems::RATE)?;
    let a = ((start * stems::RATE as f64) as usize).min(mix[0].len());
    let b = if secs > 0.0 { (a + (secs * stems::RATE as f64) as usize).min(mix[0].len()) } else { mix[0].len() };
    for ch in mix.iter_mut() {
        *ch = ch[a..b].to_vec();
    }
    let dur = mix[0].len() as f64 / stems::RATE as f64;
    let t = Instant::now();
    let st = sep.separate(&mix, |p| eprint!("\r  separating {:3.0}%", p * 100.0))?;
    let el = t.elapsed().as_secs_f64();
    eprintln!();
    println!("separated {:.1} s of audio in {:.1} s ({:.2}x realtime)", dur, el, dur / el);
    std::fs::create_dir_all(out)?;
    // How well the stems add back up to the mix (a sanity check).
    let mut err = 0.0f64;
    let mut sig = 0.0f64;
    for (ch, chan) in mix.iter().enumerate() {
        for (i, &x) in chan.iter().enumerate() {
            let sum: f32 = st.stems.iter().map(|s| s[ch][i]).sum();
            err += ((sum - x) as f64).powi(2);
            sig += (x as f64).powi(2);
        }
    }
    println!("stems sum back to the mix within {:.1} dB", 10.0 * (err / sig.max(1e-12)).log10());
    for (s, name) in stems::STEM_NAMES.iter().enumerate() {
        let p = out.join(format!("{name}.wav"));
        let [l, r] = &st.stems[s];
        engine::wav::write_stereo(&p, stems::RATE, l, r)?;
        let rms = (l.iter().map(|v| v * v).sum::<f32>() / l.len().max(1) as f32).sqrt();
        println!("  {:6} rms {:6.1} dBFS -> {}", name, 20.0 * rms.max(1e-9).log10(), p.display());
    }
    Ok(())
}

/// Song map for a file: from the cache, or built now.
pub fn song_map(path: &Path, backend_name: &str, rebuild: bool) -> Result<SongMap> {
    let cache = SongCache::new(cache_dir());
    let key = format!("{}{}", engine::cache::file_key(path)?, chosen().key_suffix());
    if !rebuild && let Some(m) = cache.load(&key) {
        return Ok(m);
    }
    let dir = model_dir()?;
    let mut sep = Separator::load(&dir, chosen(), backend(backend_name))?;
    let mut last = String::new();
    let m = engine::song::build(path, &mut sep, |stage, p| {
        let line = format!("  {stage} {:3.0}%", p * 100.0);
        if line != last {
            eprint!("\r{line}   ");
            last = line;
        }
    })?;
    eprintln!();
    cache.store(&key, &m)?;
    Ok(m)
}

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

pub fn write_lyrics_cmd(path: &Path, model: &str, backend_name: &str) -> Result<()> {
    use engine::song::whisper::{LyricsModel, Writer, sung_spans};
    let lm = if model == "small" { LyricsModel::Small } else { LyricsModel::Turbo };
    let dir = model_dir()?;
    if !lm.installed(&dir) {
        eprintln!("downloading {} ({} MB)", lm.spec().file, lm.spec().size / 1_000_000);
        lm.ensure(&dir, |got, total| eprint!("\r  {:3.0}%", got as f64 / total as f64 * 100.0))?;
        eprintln!();
    }
    let t0 = std::time::Instant::now();
    let mut sep = Separator::load(&dir, chosen(), backend(backend_name))?;
    let (m, voice) = engine::song::build_with_voice(path, &mut sep, true, |_, _| {})?;
    drop(sep);
    let split = t0.elapsed().as_secs_f32();
    let t1 = std::time::Instant::now();
    let writer = Writer::load(&engine::song::models::installed(&dir, lm.spec()).unwrap())?;
    let load = t1.elapsed().as_secs_f32();
    let spans = sung_spans(&m.melody.notes, m.duration);
    let sung: f64 = spans.iter().map(|(a, b)| b - a).sum();
    let t2 = std::time::Instant::now();
    let (lines, lang) = writer.write(voice.audio.as_deref().unwrap_or(&[]), &spans, &|| false, |_| {})?;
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
        "{} lines, language {:?}. Song {:.0} s, singing {:.0} s in {} stretches. Split + map {split:.1} s, model load {load:.1} s, writing {write:.1} s",
        lines.len(),
        lang,
        m.duration,
        sung,
        spans.len()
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
            engine::translate::ensure(&dir, kind, code, |got, total| {
                eprint!("\r  {:3.0}%", got as f64 / total as f64 * 100.0)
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

pub fn photo_data_cmd(path: &Path, out: &Path, backend_name: &str) -> Result<()> {
    use engine::song::{ACTIVITY_RATE, BASS_RATE};
    let map = song_map(path, backend_name, false)?;
    let a = engine::analysis::analyze_file(path, |_| {})?;
    let tags = engine::decode::FileDecoder::open(path)?.tags;
    const RATE: f64 = 20.0;
    let frames = (map.duration * RATE) as usize;
    // Bass swell: RMS of the bass stem per frame.
    let step = (BASS_RATE as f64 / RATE) as usize;
    let bass: Vec<f32> = (0..frames)
        .map(|i| {
            let s = &map.bass[(i * step).min(map.bass.len())..((i + 1) * step).min(map.bass.len())];
            let ms =
                s.iter().map(|&x| (x as f32 / 32767.0 * map.bass_scale).powi(2)).sum::<f32>() / s.len().max(1) as f32;
            (ms.sqrt() / map.bass_loudness.max(1e-6)).min(2.0)
        })
        .collect();
    let activity: Vec<Vec<u8>> = map
        .activity
        .iter()
        .map(|v| (0..frames).map(|i| *v.get((i as f64 / RATE * ACTIVITY_RATE as f64) as usize).unwrap_or(&0)).collect())
        .collect();
    let r = |x: f64| (x * 1000.0).round() / 1000.0;
    let json = serde_json::json!({
        "title": tags.title.unwrap_or_else(|| path.file_stem().unwrap_or_default().to_string_lossy().into_owned()),
        "artist": tags.artist,
        "duration": r(map.duration),
        "tempo": a.tempo,
        "rate": RATE,
        "low": map.melody.low,
        "high": map.melody.high,
        "notes": map.melody.notes.iter().map(|n| [r(n.start), r(n.end), n.midi as f64, n.level as f64]).collect::<Vec<_>>(),
        "instrument": map.instrument.notes.iter().map(|n| [r(n.start), r(n.end), n.midi as f64, n.level as f64]).collect::<Vec<_>>(),
        "bass": bass,
        "drums": map.drums.iter().map(|d| serde_json::json!([r(d.time), d.kinds, d.strength])).collect::<Vec<_>>(),
        "activity": activity,
        "drops": a.drops,
        "beats": a.downbeats.iter().map(|&x| r(x)).collect::<Vec<_>>(),
    });
    std::fs::write(out, serde_json::to_vec(&json)?)?;
    println!(
        "wrote {} ({} notes, {} drum hits, {} drops)",
        out.display(),
        map.melody.notes.len(),
        map.drums.len(),
        a.drops.len()
    );
    Ok(())
}

pub fn cache_dir() -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    home.join("Library/Caches/dev.emir.palmsong/analysis")
}

fn note_name(m: f32) -> String {
    const N: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
    let r = m.round() as i32;
    format!("{}{}", N[r.rem_euclid(12) as usize], r.div_euclid(12) - 1)
}

/// Print a song map summary and a text plot of the melody.
pub fn song_cmd(
    path: &Path,
    backend_name: &str,
    rebuild: bool,
    plot_from: f64,
    plot_secs: f64,
    export: Option<&Path>,
    song_params: engine::feel::SongParams,
) -> Result<()> {
    let t = Instant::now();
    let m = song_map(path, backend_name, rebuild)?;
    let mel = &m.melody;
    println!(
        "{}\n  {:.1} s | built in {:.1} s (loaded in {:.2} s)",
        path.file_name().unwrap_or_default().to_string_lossy(),
        m.duration,
        m.build_secs,
        t.elapsed().as_secs_f32()
    );
    let dur_notes: f64 = mel.notes.iter().map(|n| n.end - n.start).sum();
    println!(
        "  voice: sings {:.0}% of the song, {} notes ({:.1}/s while singing), range {} to {} ({:.1} semitones, 10th-90th percentile), {} attacks",
        mel.voiced_fraction() * 100.0,
        mel.notes.len(),
        mel.notes.len() as f64 / dur_notes.max(1e-6),
        note_name(mel.low),
        note_name(mel.high),
        mel.high - mel.low,
        mel.notes.iter().filter(|n| n.attack).count()
    );
    let inst = &m.instrument;
    println!(
        "  instruments: lead line pitched {:.0}% of the song, {} notes, range {} to {}",
        inst.voiced_fraction() * 100.0,
        inst.notes.len(),
        note_name(inst.low),
        note_name(inst.high)
    );
    // Octave jumps between neighbouring notes are a typical tracking error.
    let jumps =
        mel.notes.windows(2).filter(|w| (w[1].start - w[0].end) < 0.05 && (w[1].midi - w[0].midi).abs() > 10.0).count();
    println!("  big leaps (> 10 semitones, legato): {jumps}");
    use engine::analysis::{HAT, KICK, SNARE};
    let count = |k: u8| m.drums.iter().filter(|o| o.is(k)).count();
    println!(
        "  drums: {} accents, {} on the pulse (kick {}, snare {}, hat {})",
        m.drums.len(),
        m.drums.iter().filter(|o| o.kinds & engine::song::BEAT != 0).count(),
        count(KICK),
        count(SNARE),
        count(HAT)
    );
    let mut st: Vec<f32> = m.drums.iter().map(|o| o.strength).collect();
    st.sort_by(|a, b| a.total_cmp(b));
    if !st.is_empty() {
        let q = |p: f32| st[((st.len() - 1) as f32 * p) as usize];
        println!(
            "  drum strength: 10% {:.2}, 25% {:.2}, median {:.2}, 75% {:.2}, 90% {:.2}",
            q(0.1),
            q(0.25),
            q(0.5),
            q(0.75),
            q(0.9)
        );
    }
    let names = ["drums", "bass", "other", "vocals"];
    let act: Vec<String> = (0..4)
        .map(|s| {
            let a = &m.activity[s];
            let on = a.iter().filter(|&&v| v > 40).count() as f32 / a.len().max(1) as f32;
            format!("{} {:.0}% (loud {:.3})", names[s], on * 100.0, m.stem_loudness[s])
        })
        .collect();
    println!("  stems playing: {}", act.join(", "));
    println!(
        "  bass stem: {} samples at {} Hz, loudness {:.3}",
        m.bass.len(),
        engine::song::BASS_RATE,
        m.bass_loudness
    );
    if plot_secs > 0.0 {
        plot(mel, plot_from, plot_secs);
    }
    if let Some(dir) = export {
        let secs = plot_secs.max(30.0).min(m.duration - plot_from).max(1.0);
        crate::song_render::export(path, &m, dir, plot_from, secs, &song_params)?;
    }
    Ok(())
}

/// Track the melody of a whole file (mono mix at 44.1 kHz) and write the
/// frames and notes as CSV.
pub fn melody_cmd(path: &Path, out: &Path) -> Result<()> {
    let [l, r] = engine::song::decode_planar(path, stems::RATE)?;
    let mono: Vec<f32> = l.iter().zip(&r).map(|(a, b)| 0.5 * (a + b)).collect();
    let t = Instant::now();
    let mel = melody::track(&mono, stems::RATE, |_| {});
    println!(
        "{:.1} s tracked in {:.2} s: voiced {:.0}%, {} notes, range {:.1}..{:.1}",
        mono.len() as f64 / stems::RATE as f64,
        t.elapsed().as_secs_f32(),
        mel.voiced_fraction() * 100.0,
        mel.notes.len(),
        mel.low,
        mel.high
    );
    let mut csv = String::from("time,midi,level\n");
    for (i, (m, lv)) in mel.midi.iter().zip(&mel.level).enumerate() {
        csv.push_str(&format!("{:.2},{:.3},{:.3}\n", i as f32 / melody::FRAME_RATE, m, lv));
    }
    std::fs::write(out, csv)?;
    let notes = out.with_extension("notes.csv");
    let mut csv = String::from("start,end,midi,level,attack\n");
    for n in &mel.notes {
        csv.push_str(&format!("{:.3},{:.3},{:.2},{:.2},{}\n", n.start, n.end, n.midi, n.level, n.attack));
    }
    std::fs::write(&notes, csv)?;
    println!("wrote {} and {}", out.display(), notes.display());
    Ok(())
}

/// Text piano roll: one column per 0.1 s, one row per semitone.
fn plot(mel: &melody::Melody, from: f64, secs: f64) {
    let cols = (secs * 10.0) as usize;
    let mut lo = mel.low.floor() as i32 - 2;
    let mut hi = mel.high.ceil() as i32 + 2;
    if hi <= lo {
        lo = 55;
        hi = 75;
    }
    println!("\n  melody {:.1}-{:.1} s (one column = 0.1 s, # = sung, | = note start)", from, from + secs);
    for row in (lo..=hi).rev() {
        let mut line = String::new();
        for c in 0..cols {
            let t = from + c as f64 * 0.1;
            let mut ch = ' ';
            // Any frame in this column at this semitone?
            for k in 0..10 {
                let mm = mel.midi_at(t + k as f64 * 0.01);
                if mm > 0.0 && mm.round() as i32 == row {
                    ch = '#';
                }
            }
            if ch == '#' && mel.notes.iter().any(|n| n.start >= t && n.start < t + 0.1 && n.midi.round() as i32 == row)
            {
                ch = '|';
            }
            line.push(ch);
        }
        println!("  {:>4} {}", note_name(row as f32), line);
    }
    println!();
}

/// Captions for every analysed song in `dir`, with the song map when there
/// is one: counts per kind, the slowest song, and anything odd.
pub fn captions_cmd(dir: Option<std::path::PathBuf>, all: bool, songs: &[PathBuf]) -> Result<()> {
    use std::collections::BTreeMap;
    let dir = dir.unwrap_or_else(|| dirs_home().join("Library/Caches/dev.emir.palmsong/analysis"));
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
