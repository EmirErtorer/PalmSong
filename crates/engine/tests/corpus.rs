//! Decodes every file in testdata/corpus and checks it against manifest.json.
//! Run `tools/make-corpus.sh` first (the test runs it if the corpus is missing
//! and ffmpeg is installed).

use std::path::{Path, PathBuf};
use std::process::Command;

use engine::decode::{DecodeError, FileDecoder};
use engine::resample::StreamResampler;
use serde::Deserialize;

#[derive(Deserialize, Debug)]
struct Entry {
    file: String,
    rate: u32,
    channels: usize,
    frames: u64,
    tolerance: u64,
    lfreq: f32,
    rfreq: f32,
    #[serde(default)]
    bits: Option<u32>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    artist: Option<String>,
    #[serde(default)]
    cover: bool,
    #[serde(default)]
    chapters: Option<usize>,
    #[serde(default)]
    lfe: Option<f32>,
    #[serde(default)]
    expect_error: bool,
    #[serde(default)]
    expect_error_or_partial: bool,
    #[serde(default)]
    partial: bool,
}

fn corpus_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/corpus")
}

fn ensure_corpus() -> bool {
    let dir = corpus_dir();
    if dir.join("manifest.json").exists() {
        return true;
    }
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/make-corpus.sh");
    match Command::new("bash").arg(script).status() {
        Ok(s) if s.success() => true,
        _ => {
            eprintln!("corpus missing and tools/make-corpus.sh failed; skipping");
            false
        }
    }
}

/// Power of `f` in `x` (Goertzel).
fn goertzel(x: &[f32], rate: u32, f: f32) -> f32 {
    let w = std::f32::consts::TAU * f / rate as f32;
    let c = 2.0 * w.cos();
    let (mut s1, mut s2) = (0.0f32, 0.0f32);
    for &v in x {
        let s0 = v + c * s1 - s2;
        s2 = s1;
        s1 = s0;
    }
    (s1 * s1 + s2 * s2 - c * s1 * s2) / (x.len() as f32 * x.len() as f32)
}

struct Decoded {
    music: Vec<f32>,
    haptic: Vec<f32>,
    frames: u64,
}

fn decode_all(dec: &mut FileDecoder) -> Result<Decoded, DecodeError> {
    let (mut m, mut h) = (Vec::new(), Vec::new());
    let (mut music, mut haptic) = (Vec::new(), Vec::new());
    let mut frames = 0u64;
    while let Some(n) = dec.next_stereo(&mut m, &mut h)? {
        frames += n as u64;
        music.extend_from_slice(&m);
        haptic.extend_from_slice(&h);
    }
    Ok(Decoded {
        music,
        haptic,
        frames,
    })
}

fn channel(v: &[f32], c: usize) -> Vec<f32> {
    v.chunks(2).map(|f| f[c]).collect()
}

/// Middle second of a mono signal.
fn middle(x: &[f32], rate: u32) -> &[f32] {
    let n = rate as usize;
    let start = x.len().saturating_sub(n) / 2;
    &x[start..(start + n).min(x.len())]
}

fn check_tone(x: &[f32], rate: u32, want: f32, other: f32, what: &str) -> Result<(), String> {
    let mid = middle(x, rate);
    let p_want = goertzel(mid, rate, want);
    let p_other = goertzel(mid, rate, other);
    if p_want < 1e-4 {
        return Err(format!("{what}: no {want} Hz tone (power {p_want:.2e})"));
    }
    if want != other && p_want < p_other * 20.0 {
        return Err(format!(
            "{what}: {want} Hz ({p_want:.2e}) not dominant over {other} Hz ({p_other:.2e})"
        ));
    }
    Ok(())
}

fn check(e: &Entry) -> Result<String, String> {
    let path = corpus_dir().join(&e.file);
    let opened = FileDecoder::open(&path);
    if e.expect_error {
        return match opened {
            Err(err) => Ok(format!("error as expected: {err}")),
            Ok(_) => Err("opened a file that should fail".into()),
        };
    }
    let mut dec = match opened {
        Ok(d) => d,
        Err(err) if e.expect_error_or_partial => return Ok(format!("rejected: {err}")),
        Err(err) => return Err(format!("open failed: {err}")),
    };
    let info = dec.info.clone();
    let decoded = decode_all(&mut dec);
    if e.partial || e.expect_error_or_partial {
        return match decoded {
            Ok(d) => Ok(format!("partial decode, {} frames, no panic", d.frames)),
            Err(err) => Ok(format!("stopped with error (no panic): {err}")),
        };
    }
    let d = decoded.map_err(|err| format!("decode failed: {err}"))?;
    if info.sample_rate != e.rate {
        return Err(format!("rate {} != {}", info.sample_rate, e.rate));
    }
    if info.channels != e.channels {
        return Err(format!("channels {} != {}", info.channels, e.channels));
    }
    if let Some(bits) = e.bits
        && info.bits_per_sample.is_some_and(|b| b != bits)
    {
        return Err(format!("bits {:?} != {bits}", info.bits_per_sample));
    }
    let diff = d.frames.abs_diff(e.frames);
    if diff > e.tolerance {
        return Err(format!(
            "frames {} vs expected {} (off by {diff}, tolerance {}; delay {:?} padding {:?})",
            d.frames, e.frames, e.tolerance, info.delay, info.padding
        ));
    }
    let (l, r) = (channel(&d.music, 0), channel(&d.music, 1));
    if e.lfreq > 0.0 {
        check_tone(&l, e.rate, e.lfreq, e.rfreq, "left")?;
        check_tone(&r, e.rate, e.rfreq, e.lfreq, "right")?;
    }
    if let Some(lfe) = e.lfe {
        let hl = channel(&d.haptic, 0);
        if goertzel(middle(&hl, e.rate), e.rate, lfe) < 1e-4 {
            return Err("LFE missing from haptic feed".into());
        }
        if goertzel(middle(&l, e.rate), e.rate, lfe) > 1e-5 {
            return Err("LFE leaked into music downmix".into());
        }
    }
    if let Some(t) = &e.title
        && dec.tags.title.as_ref() != Some(t)
    {
        return Err(format!("title {:?} != {t:?}", dec.tags.title));
    }
    if let Some(a) = &e.artist
        && dec.tags.artist.as_ref() != Some(a)
    {
        return Err(format!("artist {:?} != {a:?}", dec.tags.artist));
    }
    if e.cover && dec.cover.is_none() {
        return Err("cover art missing".into());
    }
    if let Some(n) = e.chapters
        && dec.chapters.len() != n
    {
        return Err(format!("{} chapters, expected {n}", dec.chapters.len()));
    }
    // Resample to 48 kHz: exact length and the left tone at the same pitch.
    let mut rs = StreamResampler::new(e.rate, 48_000, 2);
    let mut out = Vec::new();
    for block in d.music.chunks(2 * 4096) {
        rs.process(block, &mut out);
    }
    rs.finish(&mut out);
    let want = (d.frames as f64 * 48_000.0 / e.rate as f64).round() as usize;
    if out.len() / 2 != want {
        return Err(format!(
            "resampled to {} frames, expected {want}",
            out.len() / 2
        ));
    }
    if e.lfreq > 0.0 && e.lfreq < 0.45 * e.rate.min(48_000) as f32 {
        check_tone(&channel(&out, 0), 48_000, e.lfreq, e.rfreq, "left @48k")?;
    }
    Ok(format!(
        "{} {} Hz {} ch {:?} bit, {} frames (Δ{diff}), {}{}",
        info.codec,
        info.sample_rate,
        info.channels,
        info.bits_per_sample,
        d.frames,
        if dec.cover.is_some() { "cover, " } else { "" },
        if dec.chapters.is_empty() {
            String::new()
        } else {
            format!("{} chapters", dec.chapters.len())
        }
    ))
}

#[test]
fn corpus_decodes() {
    if !ensure_corpus() {
        return;
    }
    let manifest: Vec<Entry> =
        serde_json::from_str(&std::fs::read_to_string(corpus_dir().join("manifest.json")).unwrap())
            .unwrap();
    let mut failures = Vec::new();
    for e in &manifest {
        let r = std::panic::catch_unwind(|| check(e)).unwrap_or_else(|p| {
            let msg = p
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string()))
                .unwrap_or_default();
            Err(format!("PANIC: {msg}"))
        });
        match r {
            Ok(msg) => println!("ok   {:34} {msg}", e.file),
            Err(msg) => {
                println!("FAIL {:34} {msg}", e.file);
                failures.push(format!("{}: {msg}", e.file));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn gapless_pair_joins_exactly() {
    if !ensure_corpus() {
        return;
    }
    let mut total = 0;
    let mut joined = Vec::new();
    for f in ["gapless_part1.mp3", "gapless_part2.mp3"] {
        let mut d = FileDecoder::open(&corpus_dir().join(f)).unwrap();
        let dd = decode_all(&mut d).unwrap();
        total += dd.frames;
        joined.extend(channel(&dd.music, 0));
    }
    assert_eq!(total, 176_400, "two halves of a 4 s file");
    // The 200 Hz tone must run through the seam without a gap: the largest
    // sample step across the join should look like the rest of the signal.
    let seam = 88_200;
    let max_step = |r: std::ops::Range<usize>| {
        joined[r]
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0f32, f32::max)
    };
    let normal = max_step(40_000..41_000);
    let at_seam = max_step(seam - 50..seam + 50);
    assert!(
        at_seam < normal * 1.5,
        "seam step {at_seam} vs normal {normal}"
    );
}

#[test]
fn seek_lands_on_the_right_frame() {
    if !ensure_corpus() {
        return;
    }
    for f in [
        "flac_s24_96000.flac",
        "flac_s32_48000.flac",
        "mp3_mpeg1_vbr_v0_44k.mp3",
        "mp3_mpeg2_vbr_v4_22k.mp3",
        "mp3_mpeg1_cbr320_48k.mp3",
        "wav_s16_44100.wav",
        "aiff_s24_96000.aif",
        "m4a_alac_s16_44100.m4a",
        "ogg_vorbis_44100.ogg",
    ] {
        let path = corpus_dir().join(f);
        let mut full = FileDecoder::open(&path).unwrap();
        let reference = decode_all(&mut full).unwrap();
        let rate = full.info.sample_rate as u64;
        let mut d = FileDecoder::open(&path).unwrap();
        for secs in [0.01, 1.5, 3.2, 0.5] {
            let pos = d.seek(secs).unwrap();
            assert_eq!(pos, (rate as f64 * secs).round() as u64, "{f} @ {secs}");
            let (mut m, mut h) = (Vec::new(), Vec::new());
            d.next_stereo(&mut m, &mut h).unwrap().unwrap();
            let start = pos as usize * 2;
            let n = 64.min(m.len());
            let want = &reference.music[start..start + n];
            let err = m[..n]
                .iter()
                .zip(want)
                .map(|(a, b)| (a - b).abs())
                .fold(0.0f32, f32::max);
            assert!(
                err < 1e-3,
                "{f} @ {secs}: samples after seek differ by {err}"
            );
        }
    }
}
