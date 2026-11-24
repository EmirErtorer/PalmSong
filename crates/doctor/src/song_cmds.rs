//! `doctor` commands for the song map: model download, stem separation and
//! the song map itself, with exports you can check without a controller.

use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::{Context, Result};
use engine::song::models::{self, HTDEMUCS};
use engine::song::stems::{self, Backend, Separator};
use engine::song::{SongCache, SongMap, melody};

pub fn backend(name: &str) -> Backend {
    if name == "cpu" { Backend::Cpu } else { Backend::CoreMl }
}

/// Path of the separation model, downloading it if needed.
pub fn model_path() -> Result<PathBuf> {
    let dir = models::default_dir();
    if let Some(p) = models::installed(&dir, &HTDEMUCS) {
        return Ok(p);
    }
    println!(
        "{}\n  downloading {} ({:.0} MB) to {}",
        HTDEMUCS.description,
        HTDEMUCS.file,
        HTDEMUCS.size as f64 / 1e6,
        dir.display()
    );
    let mut last = 0u64;
    let p = models::ensure(&dir, &HTDEMUCS, |got, total| {
        if got - last > 8 << 20 || got == total {
            last = got;
            println!("  {:5.1}%  {:.0} MB", got as f64 / total as f64 * 100.0, got as f64 / 1e6);
        }
    })?;
    println!("  verified (sha256 {})", HTDEMUCS.sha256);
    Ok(p)
}

pub fn model(action: &str) -> Result<()> {
    let dir = models::default_dir();
    match action {
        "fetch" => {
            let p = model_path()?;
            println!("model ready: {}", p.display());
        }
        "verify" => {
            let p = models::installed(&dir, &HTDEMUCS).context("model not downloaded yet")?;
            let t = Instant::now();
            let h = models::sha256_file(&p)?;
            println!(
                "{}: {} ({:.1} s)",
                p.display(),
                if h == HTDEMUCS.sha256 { "checksum OK" } else { "CHECKSUM WRONG" },
                t.elapsed().as_secs_f32()
            );
        }
        _ => match models::installed(&dir, &HTDEMUCS) {
            Some(p) => println!("installed: {}", p.display()),
            None => println!(
                "not downloaded: {} ({:.0} MB). Run `doctor model fetch`.",
                HTDEMUCS.file,
                HTDEMUCS.size as f64 / 1e6
            ),
        },
    }
    Ok(())
}

/// Separate (part of) a file and write the four stems as WAV files.
pub fn stems_cmd(path: &Path, out: &Path, start: f64, secs: f64, backend_name: &str) -> Result<()> {
    let model = model_path()?;
    let t = Instant::now();
    let mut sep = Separator::load(&model, backend(backend_name))?;
    println!("model loaded on {:?} in {:.1} s", sep.backend, t.elapsed().as_secs_f32());
    let mut mix = engine::song::decode_planar(path, stems::RATE)?;
    let a = ((start * stems::RATE as f64) as usize).min(mix[0].len());
    let b = if secs > 0.0 {
        (a + (secs * stems::RATE as f64) as usize).min(mix[0].len())
    } else {
        mix[0].len()
    };
    for ch in mix.iter_mut() {
        *ch = ch[a..b].to_vec();
    }
    let dur = mix[0].len() as f64 / stems::RATE as f64;
    let t = Instant::now();
    let st = sep.separate(&mix, |p| eprint!("\r  separating {:3.0}%", p * 100.0))?;
    let el = t.elapsed().as_secs_f64();
    eprintln!();
    println!(
        "separated {:.1} s of audio in {:.1} s ({:.2}x realtime)",
        dur,
        el,
        dur / el
    );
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
    println!(
        "stems sum back to the mix within {:.1} dB",
        10.0 * (err / sig.max(1e-12)).log10()
    );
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
    let key = engine::cache::file_key(path)?;
    if !rebuild && let Some(m) = cache.load(&key) {
        return Ok(m);
    }
    let model = model_path()?;
    let mut sep = Separator::load(&model, backend(backend_name))?;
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
    let jumps = mel
        .notes
        .windows(2)
        .filter(|w| (w[1].start - w[0].end) < 0.05 && (w[1].midi - w[0].midi).abs() > 10.0)
        .count();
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
            if ch == '#'
                && mel
                    .notes
                    .iter()
                    .any(|n| n.start >= t && n.start < t + 0.1 && n.midi.round() as i32 == row)
            {
                ch = '|';
            }
            line.push(ch);
        }
        println!("  {:>4} {}", note_name(row as f32), line);
    }
    println!();
}
