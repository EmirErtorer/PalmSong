//! `doctor listen`: checks for "any sound" (Core Audio process taps).

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, Result};
use clap::Subcommand;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use engine::clock::now_ns;
use engine::tap::{self, Tap, Target};

#[derive(Subcommand)]
pub enum ListenCmd {
    /// The apps that have sound open.
    Apps,
    /// How loud the captured sound is, for a few seconds.
    Levels {
        #[arg(long, default_value_t = 5)]
        secs: u64,
        /// Only this app (part of its name).
        #[arg(long)]
        app: Option<String>,
    },
    /// How late captured sound arrives. Nothing is heard: it listens to its
    /// own clicks and mutes them.
    Timing,
    /// Compare the hits found live with the whole-song analysis.
    Hits { paths: Vec<std::path::PathBuf> },
}

pub fn run(cmd: ListenCmd) -> Result<()> {
    println!(
        "process taps: {}",
        if tap::supported() {
            "available"
        } else {
            "need macOS 14.2"
        }
    );
    match cmd {
        ListenCmd::Apps => {
            for a in tap::sound_apps() {
                println!(
                    "{} {:<28} {:?} {}",
                    if a.playing { "▶" } else { " " },
                    a.name,
                    a.objects,
                    a.path.display()
                );
            }
            Ok(())
        }
        ListenCmd::Levels { secs, app } => levels(secs, app),
        ListenCmd::Timing => timing(),
        ListenCmd::Hits { paths } => hits(&paths),
    }
}

fn levels(secs: u64, app: Option<String>) -> Result<()> {
    let target = match app {
        None => Target::Everything,
        Some(n) => {
            let n = n.to_lowercase();
            let a = tap::sound_apps()
                .into_iter()
                .find(|a| a.name.to_lowercase().contains(&n));
            Target::Only(a.context("no such app has sound open")?.objects)
        }
    };
    let peak = Arc::new(AtomicU32::new(0));
    let frames = Arc::new(AtomicU64::new(0));
    let (p, f) = (peak.clone(), frames.clone());
    let t = Tap::start(
        &target,
        false,
        Box::new(move |s, _| {
            let m = s.iter().fold(0.0f32, |m, x| m.max(x.abs()));
            p.fetch_max((m * 1e6) as u32, Ordering::Relaxed);
            f.fetch_add(s.len() as u64 / 2, Ordering::Relaxed);
        }),
    )?;
    println!("{} Hz, {:?}", t.rate, t.output);
    for _ in 0..secs * 2 {
        std::thread::sleep(Duration::from_millis(500));
        println!(
            "peak {:.4}  frames {}",
            peak.swap(0, Ordering::Relaxed) as f32 / 1e6,
            frames.swap(0, Ordering::Relaxed)
        );
    }
    Ok(())
}

fn timing() -> Result<()> {
    let dev = cpal::default_host()
        .default_output_device()
        .context("no output device")?;
    let rate = dev.default_output_config()?.sample_rate();
    let cfg = cpal::StreamConfig {
        channels: 2,
        sample_rate: rate,
        buffer_size: cpal::BufferSize::Default,
    };
    let played = Arc::new(Mutex::new(Vec::<u64>::new()));
    let on = played.clone();
    let mut n = 0u64;
    let every = rate as u64 / 2;
    let stream = dev.build_output_stream::<f32, _, _>(
        cfg,
        move |d: &mut [f32], info: &cpal::OutputCallbackInfo| {
            let at = info.timestamp().playback.as_nanos() as u64;
            for (i, f) in d.chunks_mut(2).enumerate() {
                let k = n % every;
                f.fill(if k < 48 { 0.5 } else { 0.0 });
                if k == 0 {
                    on.lock()
                        .unwrap()
                        .push(at + i as u64 * 1_000_000_000 / rate as u64);
                }
                n += 1;
            }
        },
        |e| eprintln!("{e}"),
        None,
    )?;
    stream.play()?;
    std::thread::sleep(Duration::from_millis(300));
    let me = tap::own_process().context("this process has no sound object")?;
    let heard = Arc::new(Mutex::new(Vec::<(u64, u64, usize)>::new()));
    let h = heard.clone();
    let mut quiet = 1000usize;
    let rate_seen = Arc::new(AtomicU32::new(48_000));
    let rs = rate_seen.clone();
    let t = Tap::start(
        &Target::Only(vec![me]),
        true,
        Box::new(move |s, at| {
            let now = now_ns();
            let r = rs.load(Ordering::Relaxed) as u64;
            for (i, f) in s.chunks(2).enumerate() {
                if f[0].abs() > 0.1 {
                    if quiet > 500 {
                        h.lock().unwrap().push((
                            at + i as u64 * 1_000_000_000 / r,
                            now,
                            s.len() / 2,
                        ));
                    }
                    quiet = 0;
                } else {
                    quiet += 1;
                }
            }
        }),
    )?;
    rate_seen.store(t.rate, Ordering::Relaxed);
    println!("output {rate} Hz, tap {} Hz, {:?}", t.rate, t.output);
    std::thread::sleep(Duration::from_secs(5));
    drop(t);
    let (played, heard) = (played.lock().unwrap(), heard.lock().unwrap());
    if heard.is_empty() {
        println!("no clicks captured: macOS probably hasn't given permission");
    }
    let ms = |a: u64, b: u64| (a as f64 - b as f64) / 1e6;
    for (stamp, arrived, n) in heard.iter() {
        let p = played
            .iter()
            .min_by_key(|p| p.abs_diff(*stamp))
            .copied()
            .unwrap_or(0);
        println!(
            "time − heard {:+7.2} ms   arrival − heard {:+7.2} ms   {n} frames",
            ms(*stamp, p),
            ms(*arrived, p)
        );
    }
    Ok(())
}

/// How well hits match a reference: precision and recall, where every hit
/// counts as much as it's strong.
#[derive(Clone, Copy, Default)]
struct Score {
    right: f64,
    found: f64,
    caught: f64,
    real: f64,
}

impl Score {
    fn add(
        &mut self,
        got: &[engine::analysis::Onset],
        truth: &[engine::analysis::Onset],
        kind: u8,
    ) {
        let of = |v: &[engine::analysis::Onset]| -> Vec<(f64, f64)> {
            v.iter()
                .filter(|o| o.is(kind))
                .map(|o| (o.time, 0.4 + 0.6 * o.strength as f64))
                .collect()
        };
        let near = |v: &[(f64, f64)], t: f64| {
            let i = v.partition_point(|x| x.0 < t);
            [i.wrapping_sub(1), i]
                .iter()
                .any(|i| v.get(*i).is_some_and(|x| (x.0 - t).abs() < 0.04))
        };
        let (got, truth) = (of(got), of(truth));
        for g in &got {
            self.found += g.1;
            self.right += if near(&truth, g.0) { g.1 } else { 0.0 };
        }
        for t in &truth {
            self.real += t.1;
            self.caught += if near(&got, t.0) { t.1 } else { 0.0 };
        }
    }

    fn line(&self) -> String {
        let (p, r) = (
            self.right / self.found.max(1e-9),
            self.caught / self.real.max(1e-9),
        );
        format!("P{p:.2} R{r:.2} F{:.2}", 2.0 * p * r / (p + r).max(1e-9))
    }
}

/// The reference is the drum hits of prepared songs; others are skipped.
fn hits(paths: &[std::path::PathBuf]) -> Result<()> {
    use engine::analysis::{HAT, KICK, Onset, RATE, SNARE};
    let dir = std::path::PathBuf::from(std::env::var("HOME")?)
        .join("Library/Caches/dev.emir.palmsong/analysis");
    let (songs, analyses) = (
        engine::song::SongCache::new(&dir),
        engine::cache::AnalysisCache::new(&dir),
    );
    let mut total = [[Score::default(); 3]; 2];
    println!(
        "{:<30} | whole-song analysis: kick, snare, hat | live: kick, snare, hat",
        ""
    );
    for path in paths {
        let Some(map) = songs.load(&engine::cache::file_key(path)?) else {
            continue;
        };
        let (_, song, _) = analyses.get_or_analyze(path, |_| {})?;
        let mut dec = engine::decode::FileDecoder::open(path)?;
        let mut rs = engine::resample::StreamResampler::new(dec.info.sample_rate, RATE, 2);
        let (mut m, mut h, mut out) = (Vec::new(), Vec::new(), Vec::new());
        let mut ear = engine::live::Ear::new();
        let (mut live, mut late): (Vec<Onset>, Vec<f64>) = Default::default();
        let mut frames = 0u64;
        while dec.next_stereo(&mut m, &mut h)?.is_some() {
            out.clear();
            rs.process(&h, &mut out);
            for c in out.chunks(256) {
                frames += c.len() as u64 / 2;
                ear.push(c, |o| {
                    late.push(frames as f64 / RATE as f64 - o.time);
                    live.push(o);
                });
            }
        }
        late.sort_by(f64::total_cmp);
        print!(
            "{:<30.30}",
            path.file_stem().unwrap_or_default().to_string_lossy()
        );
        for (w, found) in [&song.onsets, &live].into_iter().enumerate() {
            for (k, kind) in [KICK, SNARE, HAT].into_iter().enumerate() {
                let mut s = Score::default();
                s.add(found, &map.drums, kind);
                total[w][k].add(found, &map.drums, kind);
                print!(" | {}", s.line());
            }
        }
        let at = |q: usize| late.get(late.len() * q / 100).unwrap_or(&0.0) * 1e3;
        println!(
            " | late {:.0} ({:.0}) ms, bass {:.3} ({:.3})",
            at(50),
            at(95),
            ear.bass_loudness(),
            song.bass_loudness
        );
    }
    for (w, t) in ["whole-song", "live"].iter().zip(total) {
        println!(
            "{w:<10} kick {}   snare {}   hat {}",
            t[0].line(),
            t[1].line(),
            t[2].line()
        );
    }
    Ok(())
}
