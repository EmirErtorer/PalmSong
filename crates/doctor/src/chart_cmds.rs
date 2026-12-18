//! `doctor chart`, `doctor game`: what Play along makes of a song, without the app.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use engine::analysis::Analysis;
use engine::chart::{Chart, Difficulty, LANES, Part, events, generate};
use engine::song::{STEM_DRUMS, STEM_OTHER, STEM_VOCALS, SongMap};

use crate::song_cmds::cache_dir;

/// A song that Song mode has prepared.
fn load(path: &Path) -> Result<(SongMap, Analysis)> {
    let key = engine::cache::file_key(path)?;
    let map = engine::song::SongCache::new(cache_dir())
        .load(&key)
        .context("not prepared for Song mode yet")?;
    let (_, a, _) = engine::cache::AnalysisCache::new(cache_dir()).get_or_analyze(path, |_| {})?;
    Ok((map, a))
}

fn name(path: &Path) -> String {
    path.file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

pub fn chart(paths: &[PathBuf], svg: Option<&Path>, from: f64, secs: f64) -> Result<()> {
    for path in paths {
        let (map, a) = match load(path) {
            Ok(x) => x,
            Err(e) => {
                println!("{}: {e}", name(path));
                continue;
            }
        };
        if let Some(out) = svg {
            std::fs::write(out, picture(&map, &a, from, secs))?;
            println!("{} from {from} s: {}", name(path), out.display());
            return Ok(());
        }
        let all = events(&map, &a);
        let per_s = |p: Part| all.iter().filter(|e| e.part == p).count() as f64 / map.duration;
        println!(
            "{} ({:.0} BPM), in the song per second: kick {:.2} snare {:.2} hat {:.2} voice {:.2} instruments {:.2}",
            name(path),
            a.tempo,
            per_s(Part::Kick),
            per_s(Part::Snare),
            per_s(Part::Hat),
            per_s(Part::Voice),
            per_s(Part::Instrument)
        );
        for d in Difficulty::ALL {
            println!("  {}", summary(&generate(&map, &a, d)));
        }
    }
    Ok(())
}

fn summary(c: &Chart) -> String {
    let total = c.notes.len().max(1);
    let share = |n: usize| format!("{:2}", 100 * n / total);
    let lanes: Vec<String> = (0..LANES)
        .map(|l| share(c.notes.iter().filter(|n| n.lane as usize == l).count()))
        .collect();
    let part = |p: Part| share(c.notes.iter().filter(|n| n.part == p).count());
    let mut times: Vec<f64> = c.notes.iter().map(|n| n.time).collect();
    times.dedup();
    let gaps = || times.windows(2).map(|w| w[1] - w[0]);
    format!(
        "{:7}{:5} notes {:.2}/s  L2 → □ R2 {} %  kick {} snare {} hat {} voice {} instruments {} %  holds {:3}  together {:3}  gaps {:.0} ms to {:.1} s",
        format!("{:?}", c.difficulty),
        c.notes.len(),
        c.notes.len() as f64 / c.duration,
        lanes.join(" "),
        part(Part::Kick),
        part(Part::Snare),
        part(Part::Hat),
        part(Part::Voice),
        part(Part::Instrument),
        c.notes.iter().filter(|n| n.hold > 0.0).count(),
        c.notes.len() - times.len(),
        gaps().fold(f64::MAX, f64::min) * 1000.0,
        gaps().fold(0.0, f64::max),
    )
}

/// The stems, the sung notes and the four charts over the beats, as SVG.
fn picture(map: &SongMap, a: &Analysis, from: f64, secs: f64) -> String {
    use std::fmt::Write;
    let x = |t: f64| 60.0 + (t - from) / secs * 1720.0;
    let seen = |t: f64| t >= from && t < from + secs;
    let mut s = String::from(
        "<svg xmlns='http://www.w3.org/2000/svg' width='1800' height='900' font-family='monospace' font-size='11'>\
         <rect width='1800' height='900' fill='#120c0d'/>",
    );
    for b in a.beats.iter().filter(|b| seen(**b)) {
        let bar = a.downbeats.iter().any(|d| (d - b).abs() < 0.02);
        let _ = write!(s, "<path d='M{:.1} 10V880' stroke='{}'/>", x(*b), if bar { "#776666" } else { "#332222" });
    }
    for (row, (label, stem)) in [("drums", STEM_DRUMS), ("other", STEM_OTHER), ("vocals", STEM_VOCALS)]
        .into_iter()
        .enumerate()
    {
        let y = 100.0 + row as f64 * 95.0;
        let _ = write!(s, "<text x='4' y='{y}' fill='#aaa'>{label}</text><polyline fill='none' stroke='#b98' points='");
        let to = (((from + secs) * 100.0) as usize).min(map.activity[stem].len());
        for f in (from * 100.0) as usize..to {
            let _ = write!(s, "{:.1},{:.1} ", x(f as f64 / 100.0), y - map.activity[stem][f] as f64 / 255.0 * 75.0);
        }
        s.push_str("'/>");
    }
    for n in map.melody.notes.iter().filter(|n| seen(n.start)) {
        let _ = write!(
            s,
            "<rect x='{:.1}' y='{:.1}' width='{:.1}' height='3' fill='{}'/>",
            x(n.start),
            300.0 - (n.midi as f64 - 55.0) * 3.0,
            (x(n.end) - x(n.start)).max(2.0),
            if n.attack { "#ff3d7f" } else { "#aa3366" }
        );
    }
    for (row, d) in Difficulty::ALL.into_iter().enumerate() {
        let top = 330.0 + row as f64 * 138.0;
        let _ = write!(s, "<text x='4' y='{}' fill='#eee'>{d:?}</text>", top + 12.0);
        for n in generate(map, a, d).notes.iter().filter(|n| seen(n.time)) {
            let y = top + 20.0 + n.lane as f64 * 26.0;
            let _ = write!(
                s,
                "<rect x='{:.1}' y='{y}' width='{:.1}' height='20' rx='4' fill='{}'/><text x='{:.1}' y='{}'>{}</text>",
                x(n.time) - 5.0,
                (x(n.time + n.hold) - x(n.time)).max(10.0),
                ["#d3162f", "#ffb4c8", "#ff3d7f", "#f4ecea"][n.lane as usize],
                x(n.time) - 3.0,
                y + 14.0,
                &format!("{:?}", n.part)[..1]
            );
        }
    }
    s + "</svg>"
}

pub fn game(path: &Path, difficulty: &str, secs: f32) -> Result<()> {
    use engine::session::{GameEvent, GameTuning, start_game};
    let Ok(d) = serde_json::from_value(difficulty.into()) else {
        bail!("easy, medium, hard or expert, not {difficulty}");
    };
    let eng = engine::Engine::new(cache_dir())?;
    eng.set_volume(0.3);
    std::thread::sleep(Duration::from_millis(2500));
    let track = engine::library::scan_file(path, &std::env::temp_dir()).remove(0);
    let (tx, rx) = crossbeam_channel::unbounded();
    let tuning = GameTuning {
        offset_ms: 0.0,
        flashes: false,
        buttons: engine::session::DEFAULT_BUTTONS,
    };
    let ctl = start_game(eng.clone(), track, d, tuning, tx);
    let mut t0 = Instant::now();
    let mut last = None;
    while t0.elapsed().as_secs_f32() < secs {
        let Ok(ev) = rx.recv_timeout(Duration::from_millis(50)) else { continue };
        match ev {
            GameEvent::Preparing => println!("preparing"),
            GameEvent::Chart { notes, tempo, start, .. } => {
                t0 = Instant::now();
                let first: Vec<f64> = notes.iter().take(3).map(|n| n.time).collect();
                println!("{} notes at {tempo:.1} BPM, starts at {start:.2} s, first notes at {first:.2?}", notes.len());
            }
            GameEvent::Judgment { hit, score } => println!(
                "{:?} on button {} {:+.0} ms, combo {}",
                hit.judgment, hit.lane, hit.error_ms, score.combo
            ),
            GameEvent::Learned { offset_ms } => println!("timing learned: {offset_ms:+.0} ms"),
            GameEvent::Paused { paused, no_controller } => println!("paused {paused}, no controller {no_controller}"),
            GameEvent::State { time, score, .. } => last = Some((time, score)),
            GameEvent::Over { results } => {
                println!("over: {results:?}");
                break;
            }
            GameEvent::Error { message } => {
                println!("error: {message}");
                break;
            }
            _ => {}
        }
    }
    if let Some((t, s)) = last {
        println!("at {t:.2} s: {s:?}");
    }
    ctl.stop();
    eng.player.stop();
    std::thread::sleep(Duration::from_millis(300));
    Ok(())
}
