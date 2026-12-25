//! `doctor chart`, `doctor clicks`, `doctor game`: what Play along makes of a song, without the app.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use engine::analysis::Analysis;
use engine::chart::{Chart, Difficulty, Event, L2, LANES, Note, Part, Parts, R2, RIGHT, SQUARE, events, generate};
use engine::song::{ACTIVITY_RATE, STEM_DRUMS, STEM_OTHER, STEM_VOCALS, SongMap};

use crate::song_cmds::{cache_dir, chosen};

/// A song that Song mode has prepared with the chosen model. Only reads the cache.
fn load(path: &Path) -> Result<(SongMap, Analysis)> {
    let file = engine::cache::file_key(path)?;
    let key = format!("{file}{}", chosen().key_suffix());
    let map = engine::song::SongCache::new(cache_dir()).load(&key).context("not prepared for Song mode yet")?;
    let a = engine::cache::AnalysisCache::new(cache_dir()).load(&file).context("not analysed yet")?;
    Ok((map, a))
}

pub fn score(path: &Path) -> Result<()> {
    let (map, a) = load(path)?;
    let p = engine::picture::build(Some(&map), Some(&a), 0.0).context("nothing to draw")?;
    println!("{}", serde_json::to_string(&p)?);
    Ok(())
}

fn name(path: &Path) -> String {
    path.file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

pub fn chart(paths: &[PathBuf], svg: Option<&Path>, from: f64, secs: f64, only: Option<Parts>) -> Result<()> {
    for path in paths {
        let (map, a) = match load(path) {
            Ok(x) => x,
            Err(e) => {
                println!("{}: {e}", name(path));
                continue;
            }
        };
        if let Some(out) = svg {
            std::fs::write(out, picture(&map, &a, from, secs, only.unwrap_or_default()))?;
            println!("{} from {from} s: {}", name(path), out.display());
            return Ok(());
        }
        let all: Vec<Event> =
            [Parts::Drums, Parts::Instruments, Parts::Voice].into_iter().flat_map(|p| events(&map, &a, p)).collect();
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
        for asked in Parts::ALL.into_iter().filter(|p| only.is_none_or(|o| o == *p)) {
            for d in Difficulty::ALL {
                let c = generate(&map, &a, d, asked);
                println!("  {:27}{}", format!("{asked:?} as {:?}", c.parts), summary(&c));
                println!("          {}", thumbs(&c, &map, &a));
            }
        }
    }
    Ok(())
}

fn summary(c: &Chart) -> String {
    let total = c.notes.len().max(1);
    let share = |n: usize| format!("{:2}", 100 * n / total);
    let lanes: Vec<String> =
        (0..LANES).map(|l| share(c.notes.iter().filter(|n| n.lane as usize == l).count())).collect();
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

/// How much louder (dB) the stem that a note comes from gets at the note.
fn rise(map: &SongMap, n: &Note) -> f64 {
    let stem = match n.part {
        Part::Voice => STEM_VOCALS,
        Part::Instrument => STEM_OTHER,
        _ => STEM_DRUMS,
    };
    let c = (n.time * ACTIVITY_RATE as f64).round() as usize;
    let at = |i: usize| map.activity[stem].get(i).copied().unwrap_or(0) as f64 + 3.0;
    let before = (c.saturating_sub(6)..c.saturating_sub(1)).map(at).sum::<f64>() / 5.0;
    let after = (c..c + 6).map(at).fold(0.0, f64::max);
    20.0 * (after / before).log10()
}

/// The two thumb buttons: how clearly their notes start, and how often the part they follow
/// changes from one note to the next.
fn thumbs(c: &Chart, map: &SongMap, a: &Analysis) -> String {
    let notes: Vec<&Note> = c.notes.iter().filter(|n| n.lane == RIGHT || n.lane == SQUARE).collect();
    if notes.is_empty() {
        return "→ □ no notes".into();
    }
    let mut db: Vec<f64> = notes.iter().map(|n| rise(map, n)).collect();
    db.sort_by(f64::total_cmp);
    let q = |p: f64| db[((db.len() - 1) as f64 * p) as usize];
    let weak = db.iter().filter(|v| **v < 3.0).count();
    let switches = notes.windows(2).filter(|w| w[0].part != w[1].part).count();
    // The full song has an onset there too, found without the stems.
    let heard = |n: &&&Note| {
        let i = a.onsets.partition_point(|o| o.time < n.time - 0.035);
        a.onsets.get(i).is_some_and(|o| o.time < n.time + 0.035)
    };
    format!(
        "→ □ {} notes, their stem rises {:.1} dB (a tenth under {:.1}), {} % under 3 dB, the part changes {:.1} times a minute, {} % at an onset of the full song",
        notes.len(),
        q(0.5),
        q(0.1),
        100 * weak / notes.len(),
        switches as f64 / map.duration * 60.0,
        100 * notes.iter().filter(heard).count() / notes.len()
    )
}

/// The stems, the sung notes and the four charts over the beats, as SVG.
fn picture(map: &SongMap, a: &Analysis, from: f64, secs: f64, parts: Parts) -> String {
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
    for (row, (label, stem)) in
        [("drums", STEM_DRUMS), ("other", STEM_OTHER), ("vocals", STEM_VOCALS)].into_iter().enumerate()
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
        for n in generate(map, a, d, parts).notes.iter().filter(|n| seen(n.time)) {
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

/// `--part`.
pub fn parts(name: &str) -> Result<Parts, String> {
    serde_json::from_value(name.into()).map_err(|_| "drums, band, instruments or voice".into())
}

/// `--difficulty`.
pub fn difficulty(name: &str) -> Result<Difficulty, String> {
    serde_json::from_value(name.into()).map_err(|_| "easy, medium, hard or expert".into())
}

/// The click of a button, `t` seconds after its note; `noise` is -1..1.
fn click(lane: u8, t: f64, noise: f64) -> f64 {
    let tone = |hz: f64, fade: f64| (std::f64::consts::TAU * hz * t).sin() * (-t / fade).exp();
    match lane {
        L2 => tone(170.0, 0.05) + 0.5 * tone(340.0, 0.03),
        RIGHT => 0.8 * tone(900.0, 0.03),
        SQUARE => 0.8 * tone(1800.0, 0.03),
        _ => 0.7 * noise * (-t / 0.02).exp() + 0.4 * tone(3200.0, 0.02),
    }
}

/// A stretch of the song with a click on every note. The song is turned down, so that the clicks
/// stand out.
pub fn clicks(path: &Path, out: &Path, parts: Parts, d: Difficulty, from: f64, secs: f64) -> Result<()> {
    const RATE: u32 = 48_000;
    let (map, a) = load(path)?;
    let chart = generate(&map, &a, d, parts);
    let song = engine::song::decode_planar(path, RATE)?;
    let len = song[0].len();
    let at = |t: f64| ((t * RATE as f64) as usize).min(len);
    let to = if secs > 0.0 { from + secs } else { map.duration };
    let (start, end) = (at(from), at(to));
    let [mut l, mut r] = song.map(|ch| ch[start..end].iter().map(|v| 0.45 * v).collect::<Vec<f32>>());
    let notes: Vec<&Note> = chart.notes.iter().filter(|n| n.time >= from && n.time < to).collect();
    let mut seed = 1u32;
    for n in &notes {
        let first = at(n.time) - start;
        for i in first..(first + RATE as usize / 5).min(l.len()) {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = (seed >> 8) as f64 / (1u32 << 23) as f64 - 1.0;
            let v = 0.4 * click(n.lane, (i - first) as f64 / RATE as f64, noise) as f32;
            l[i] += v;
            r[i] += v;
        }
    }
    engine::wav::write_stereo(out, RATE, &l, &r)?;
    let on = |lane: u8| notes.iter().filter(|n| n.lane == lane).count();
    println!(
        "{}, {:?} {d:?}, {from} to {:.0} s: L2 {} → {} □ {} R2 {}: {}",
        name(path),
        chart.parts,
        from + (end - start) as f64 / RATE as f64,
        on(L2),
        on(RIGHT),
        on(SQUARE),
        on(R2),
        out.display()
    );
    Ok(())
}

pub fn game(path: &Path, d: Difficulty, parts: Parts, secs: f32) -> Result<()> {
    use engine::session::{GameEvent, GameTuning, start_game};
    let eng = engine::Engine::new(cache_dir())?;
    eng.set_volume(0.3);
    std::thread::sleep(Duration::from_millis(2500));
    let track = engine::library::scan_file(path, &std::env::temp_dir()).remove(0);
    let (tx, rx) = crossbeam_channel::unbounded();
    let tuning = GameTuning { offset_ms: 0.0, flashes: false, buttons: engine::session::DEFAULT_BUTTONS };
    let ctl = start_game(eng.clone(), track, d, parts, tuning, tx);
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
            GameEvent::Judgment { hit, score } => {
                println!("{:?} on button {} {:+.0} ms, combo {}", hit.judgment, hit.lane, hit.error_ms, score.combo)
            }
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
