//! Offline exports of a song map, to check Song mode without a controller:
//! the haptic signal for each hand as WAV (left hand = left channel), the
//! same stretch in Subwoofer mode for comparison, the notes as CSV, and an
//! SVG chart of the melody, the felt frequency, drum hits and stem activity.

use std::fmt::Write as _;
use std::path::Path;

use anyhow::Result;
use engine::analysis::{HAT, KICK, SNARE};
use engine::feel::{FeelEngine, FeelMode, FeelParams, SongParams, melody_freq};
use engine::song::SongMap;

const RATE: u32 = 48_000;

/// Render a stretch of the song through the haptic engine, offline.
pub fn render(
    path: &Path,
    m: &SongMap,
    params: &FeelParams,
    from: f64,
    secs: f64,
) -> Result<(Vec<f32>, Vec<f32>)> {
    let analysis = engine::analysis::analyze_file(path, |_| {})?;
    let [ml, mr] = engine::song::decode_planar(path, RATE)?;
    let a = ((from * RATE as f64) as usize).min(ml.len());
    let b = ((from + secs) * RATE as f64).min(ml.len() as f64) as usize;
    let mut e = FeelEngine::new();
    e.set_analysis_gain(Some(&analysis));
    e.fade.fade_in();
    // Let the auto-gain and filters settle on the second before the stretch.
    let pre = a.saturating_sub(RATE as usize);
    let block = 480;
    let mut out_l = Vec::with_capacity(b - a);
    let mut out_r = Vec::with_capacity(b - a);
    let mut input = vec![[0.0f32; 2]; block];
    let mut out = vec![[0.0f32; 2]; block];
    let mut i = pre;
    while i < b {
        let n = block.min(b - i);
        for k in 0..n {
            input[k] = [ml[i + k], mr[i + k]];
        }
        let t0 = i as f64 / RATE as f64;
        e.process(&input[..n], &mut out[..n], t0, params, Some(&analysis), Some(m));
        if i >= a {
            for f in &out[..n] {
                out_l.push(f[0]);
                out_r.push(f[1]);
            }
        }
        i += n;
    }
    Ok((out_l, out_r))
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

pub fn export(path: &Path, m: &SongMap, dir: &Path, from: f64, secs: f64, song: &SongParams) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    let mut csv = String::from("start,end,midi,level,attack,felt_hz\n");
    for n in &m.melody.notes {
        let _ = writeln!(
            csv,
            "{:.3},{:.3},{:.2},{:.2},{},{:.1}",
            n.start,
            n.end,
            n.midi,
            n.level,
            n.attack,
            melody_freq(m, song, n.midi)
        );
    }
    std::fs::write(dir.join("notes.csv"), csv)?;
    let mut csv = String::from("time,strength,kick,snare,hat\n");
    for d in &m.drums {
        let _ = writeln!(csv, "{:.3},{:.2},{},{},{}", d.time, d.strength, d.is(KICK), d.is(SNARE), d.is(HAT));
    }
    std::fs::write(dir.join("drums.csv"), csv)?;

    let song_params = FeelParams {
        mode: FeelMode::Song,
        song: *song,
        ..Default::default()
    };
    let (l, r) = render(path, m, &song_params, from, secs)?;
    engine::wav::write_stereo(&dir.join("haptics-song.wav"), RATE, &l, &r)?;
    let sub = FeelParams::default();
    let (sl, sr) = render(path, m, &sub, from, secs)?;
    engine::wav::write_stereo(&dir.join("haptics-subwoofer.wav"), RATE, &sl, &sr)?;
    println!(
        "  Song mode {:.0}-{:.0} s: left hand rms {:.3}, right hand rms {:.3} (Subwoofer: {:.3} / {:.3})",
        from,
        from + secs,
        rms(&l),
        rms(&r),
        rms(&sl),
        rms(&sr)
    );
    std::fs::write(dir.join("song-map.svg"), svg(m, song, from, secs.min(30.0)))?;
    for f in ["haptics-song.wav", "haptics-subwoofer.wav", "notes.csv", "song-map.svg"] {
        println!("  wrote {}", dir.join(f).display());
    }
    Ok(())
}

/// Chart of a stretch: melody (contour and notes) with the felt frequency
/// on the right axis, drum hits and stem activity underneath.
pub fn svg(m: &SongMap, sp: &SongParams, from: f64, secs: f64) -> String {
    let w = 1600.0;
    let left = 70.0;
    let right = 90.0;
    let plot_w = w - left - right;
    let mel = &m.melody;
    let lo = (mel.low.floor() - 3.0).max(30.0);
    let hi = (mel.high.ceil() + 3.0).max(lo + 12.0);
    let row = 16.0;
    let mel_h = (hi - lo) as f64 * row;
    let top = 40.0;
    let drums_y = top + mel_h + 30.0;
    let lanes_y = drums_y + 70.0;
    let lane_h = 34.0;
    let h = lanes_y + 4.0 * (lane_h + 8.0) + 50.0;
    let x = |t: f64| left + (t - from) / secs * plot_w;
    let y = |midi: f32| top + (hi - midi) as f64 * row;
    let mut s = String::new();
    let _ = write!(
        s,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}" font-family="-apple-system, Helvetica, sans-serif" font-size="12">
<rect width="100%" height="100%" fill="#fbfaf7"/>
<text x="{left}" y="24" font-size="15" fill="#222">Song map {from:.1}–{to:.1} s: voice (orange, blue line) and instruments (teal, dashed); left: note, right: felt frequency of the voice</text>
"##,
        to = from + secs
    );
    // Semitone grid with note names and felt Hz.
    const N: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
    let mut k = lo.ceil();
    while k <= hi {
        let yy = y(k);
        let c = k as i32;
        let natural = !N[c.rem_euclid(12) as usize].contains('#');
        let _ = writeln!(
            s,
            r##"<line x1="{left}" x2="{x2}" y1="{yy}" y2="{yy}" stroke="{col}" stroke-width="1"/>"##,
            x2 = left + plot_w,
            col = if c.rem_euclid(12) == 0 { "#c9c4b8" } else { "#ece8df" }
        );
        if natural {
            let _ = writeln!(
                s,
                r##"<text x="{tx}" y="{ty}" text-anchor="end" fill="#666">{name}{oct}</text><text x="{rx}" y="{ty}" fill="#8a6d3b">{hz:.0} Hz</text>"##,
                tx = left - 8.0,
                ty = yy + 4.0,
                name = N[c.rem_euclid(12) as usize],
                oct = c.div_euclid(12) - 1,
                rx = left + plot_w + 8.0,
                hz = melody_freq(m, sp, k)
            );
        }
        k += 1.0;
    }
    // Seconds.
    let mut t = from.ceil();
    while t <= from + secs {
        let xx = x(t);
        let _ = writeln!(
            s,
            r##"<line x1="{xx}" x2="{xx}" y1="{top}" y2="{b}" stroke="#ece8df"/><text x="{xx}" y="{ty}" text-anchor="middle" fill="#888">{t:.0}s</text>"##,
            b = top + mel_h,
            ty = top + mel_h + 16.0
        );
        t += 1.0;
    }
    // Notes.
    for n in mel.notes.iter().filter(|n| n.end > from && n.start < from + secs) {
        let x0 = x(n.start.max(from));
        let x1 = x(n.end.min(from + secs));
        let _ = writeln!(
            s,
            r##"<rect x="{x0:.1}" y="{y0:.1}" width="{wd:.1}" height="{row}" rx="3" fill="#e9a23b" fill-opacity="{op:.2}"/>"##,
            y0 = y(n.midi) - row / 2.0,
            wd = (x1 - x0).max(1.0),
            op = 0.25 + 0.5 * n.level
        );
        if n.attack && n.start >= from {
            let _ = writeln!(
                s,
                r##"<line x1="{x0:.1}" x2="{x0:.1}" y1="{a:.1}" y2="{b:.1}" stroke="#b5651d" stroke-width="2"/>"##,
                a = y(n.midi) - row * 0.8,
                b = y(n.midi) + row * 0.8
            );
        }
    }
    // Instrument lead line (dashed), in its own colour.
    for n in m.instrument.notes.iter().filter(|n| n.end > from && n.start < from + secs) {
        let x0 = x(n.start.max(from));
        let x1 = x(n.end.min(from + secs));
        let yy = y(n.midi.clamp(lo, hi));
        let _ = writeln!(
            s,
            r##"<line x1="{x0:.1}" x2="{x1:.1}" y1="{yy:.1}" y2="{yy:.1}" stroke="#2e8b8b" stroke-width="3" stroke-dasharray="4 2" stroke-opacity="0.8"/>"##
        );
    }
    // Contour.
    let f0 = (from * 100.0) as usize;
    let f1 = (((from + secs) * 100.0) as usize).min(mel.midi.len());
    let mut run = String::new();
    let flush = |run: &mut String, s: &mut String| {
        if !run.is_empty() {
            let _ = writeln!(s, r##"<polyline points="{run}" fill="none" stroke="#2f5d8a" stroke-width="1.6"/>"##);
            run.clear();
        }
    };
    for f in f0..f1 {
        let v = mel.midi[f];
        if v > 0.0 {
            let _ = write!(run, "{:.1},{:.1} ", x(f as f64 / 100.0), y(v));
        } else {
            flush(&mut run, &mut s);
        }
    }
    flush(&mut run, &mut s);
    // Drum hits.
    let _ = writeln!(
        s,
        r##"<text x="{tx}" y="{ty}" text-anchor="end" fill="#666">drums</text>"##,
        tx = left - 8.0,
        ty = drums_y + 24.0
    );
    for d in m.drums.iter().filter(|d| d.time >= from && d.time < from + secs) {
        let (col, y0, y1) = if d.is(KICK) {
            ("#7a3b8f", drums_y + 22.0, drums_y + 44.0)
        } else if d.is(SNARE) {
            ("#c0392b", drums_y + 8.0, drums_y + 30.0)
        } else if d.is(HAT) {
            ("#7f8c8d", drums_y, drums_y + 12.0)
        } else {
            continue;
        };
        let xx = x(d.time);
        // The pulse (what Simple plays) bold, other accents thin.
        let (sw, op) = if d.kinds & engine::song::BEAT != 0 { (3.5, 1.0) } else { (1.2, 0.45) };
        let _ = writeln!(
            s,
            r##"<line x1="{xx:.1}" x2="{xx:.1}" y1="{y0}" y2="{y1}" stroke="{col}" stroke-width="{sw}" stroke-opacity="{op}"/>"##
        );
    }
    let _ = writeln!(
        s,
        r##"<text x="{lx}" y="{ly}" fill="#7a3b8f">kick</text><text x="{lx2}" y="{ly}" fill="#c0392b">snare</text><text x="{lx3}" y="{ly}" fill="#7f8c8d">hat</text><text x="{lx4}" y="{ly}" fill="#555">(bold = the pulse, played in Simple)</text>"##,
        lx = left,
        lx2 = left + 40.0,
        lx3 = left + 90.0,
        lx4 = left + 130.0,
        ly = drums_y + 60.0
    );
    // Stem activity lanes.
    let names = ["drums", "bass", "other", "voice"];
    let cols = ["#7a3b8f", "#2e7d5b", "#7f8c8d", "#e9a23b"];
    for st in 0..4 {
        let base = lanes_y + st as f64 * (lane_h + 8.0) + lane_h;
        let mut pts = format!("{left},{base} ");
        let a = &m.activity[st];
        let mut f = f0;
        while f < f1.min(a.len()) {
            let _ = write!(pts, "{:.1},{:.1} ", x(f as f64 / 100.0), base - a[f] as f64 / 255.0 * lane_h);
            f += 2;
        }
        let _ = write!(pts, "{:.1},{base}", x((f1.min(a.len()).max(f0)) as f64 / 100.0));
        let _ = writeln!(
            s,
            r##"<polygon points="{pts}" fill="{c}" fill-opacity="0.55"/><text x="{tx}" y="{ty}" text-anchor="end" fill="#666">{n}</text>"##,
            c = cols[st],
            tx = left - 8.0,
            ty = base - 10.0,
            n = names[st]
        );
    }
    s.push_str("</svg>\n");
    s
}
