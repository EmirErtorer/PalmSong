//! Sound captions: what happens in a song that the words don't say, the way
//! subtitles write [music fades] or [drums]. Found from the analysis (the
//! whole mix: loudness, bass, bars) and, for prepared songs, the song map
//! (how much each part plays, the voice and the lead line).
//!
//! Only what the data shows reliably is written: a song can't say it's a
//! guitar, so a lead line over no singing is a [solo], not a [guitar solo].
//! Captions are kept sparse, at most one at a time and a few seconds apart,
//! so they read as events and not as a running commentary.

use serde::Serialize;

use crate::analysis::Analysis;
use crate::song::{ACTIVITY_RATE, STEM_BASS, STEM_DRUMS, STEM_OTHER, STEM_VOCALS, SongMap};

/// What a caption says; the app writes the words.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Cue {
    FadeIn,
    FadeOut,
    Silence,
    BuildUp,
    Drop,
    DrumsIn,
    DrumsOut,
    Instrumental,
    Solo,
    VoiceAlone,
}

impl Cue {
    /// Which wins when two would show at once.
    fn rank(self) -> u8 {
        match self {
            Cue::Drop => 9,
            Cue::Silence => 8,
            Cue::FadeOut => 7,
            Cue::FadeIn => 7,
            Cue::Solo => 6,
            Cue::VoiceAlone => 6,
            Cue::BuildUp => 5,
            Cue::Instrumental => 4,
            Cue::DrumsIn => 3,
            Cue::DrumsOut => 2,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Caption {
    pub start: f32,
    pub end: f32,
    pub cue: Cue,
}

/// Everything works on 10 frames a second: plenty for events seconds long.
const RATE: f32 = 10.0;
/// How long an instant caption (a drop, drums coming in) stays up.
const SHOW: f32 = 3.0;
/// The least time between two captions.
const GAP: f32 = 4.0;

/// Averages of `v` (at `rate` Hz) over frames of 1 / `RATE` s.
fn frames(v: impl ExactSizeIterator<Item = f32>, rate: f32) -> Vec<f32> {
    let step = (rate / RATE).max(1.0);
    let n = (v.len() as f32 / step).floor() as usize;
    let mut out = vec![0.0; n];
    let mut count = vec![0u32; n];
    for (i, x) in v.enumerate() {
        let j = (i as f32 / step) as usize;
        if j < n {
            out[j] += x;
            count[j] += 1;
        }
    }
    for (o, c) in out.iter_mut().zip(count) {
        *o /= c.max(1) as f32;
    }
    out
}

/// Centred moving average over `w` frames.
fn smooth(v: &[f32], w: usize) -> Vec<f32> {
    let h = w / 2;
    let mut sum = vec![0.0f64; v.len() + 1];
    for (i, &x) in v.iter().enumerate() {
        sum[i + 1] = sum[i] + x as f64;
    }
    (0..v.len())
        .map(|i| {
            let a = i.saturating_sub(h);
            let b = (i + h + 1).min(v.len());
            ((sum[b] - sum[a]) / (b - a) as f64) as f32
        })
        .collect()
}

fn percentile(v: &[f32], p: f32) -> f32 {
    let mut s: Vec<f32> = v.iter().copied().filter(|x| x.is_finite()).collect();
    if s.is_empty() {
        return 0.0;
    }
    s.sort_by(|a, b| a.total_cmp(b));
    s[((s.len() - 1) as f32 * p) as usize]
}

/// Runs of frames where `on(i)` holds, at least `min` frames long.
fn runs(n: usize, min: usize, on: impl Fn(usize) -> bool) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start = None;
    for i in 0..=n {
        let yes = i < n && on(i);
        match (yes, start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                if i - s >= min {
                    out.push((s, i));
                }
                start = None;
            }
            _ => {}
        }
    }
    out
}

fn mean(v: &[f32], a: usize, b: usize) -> f32 {
    let (a, b) = (a.min(v.len()), b.min(v.len()));
    if b <= a {
        return 0.0;
    }
    v[a..b].iter().sum::<f32>() / (b - a) as f32
}

const fn secs(f: usize) -> f32 {
    f as f32 / RATE
}

const fn at(s: f32) -> usize {
    (s * RATE) as usize
}

/// The loudness of the whole mix, 0..1 against its loud parts.
fn loudness(a: &Analysis) -> Vec<f32> {
    let e = frames(a.energy.iter().copied(), a.env_rate.max(1.0));
    let top = percentile(&e, 0.9).max(1e-6);
    smooth(&e, 5).into_iter().map(|x| (x / top).min(1.5)).collect()
}

/// [fades in] and [fades out]: a steady climb out of quiet at the start, a
/// long slide into it at the end. A song that just starts or stops gets none.
fn fades(e: &[f32], out: &mut Vec<Caption>) {
    let n = e.len();
    if n < at(20.0) {
        return;
    }
    // In: quiet at the start, then the first moment it's properly playing.
    if e[0] < 0.15 {
        if let Some(full) = (0..at(15.0)).find(|&i| e[i] > 0.6) {
            let from = (0..full).rev().find(|&i| e[i] < 0.08).unwrap_or(0);
            // A fade climbs half-second on half-second; a quiet intro with
            // a loud entry doesn't.
            let half = at(0.5);
            let steps: Vec<bool> = (from..full).step_by(half).map(|j| e[(j + half).min(full)] >= e[j] * 1.02).collect();
            let rising = steps.iter().filter(|&&r| r).count() as f32 >= 0.8 * steps.len() as f32;
            if full - from >= at(2.5) && rising {
                out.push(Caption { start: secs(from), end: secs(full), cue: Cue::FadeIn });
            }
        }
    }
    // Out: from the end back, as long as it keeps getting louder going back.
    let end = (0..n).rev().find(|&i| e[i] > 0.05).unwrap_or(0);
    let mut i = end;
    let step = at(1.0);
    while i >= step && e[i - step] >= e[i] * 0.97 && e[i - step] < 1.2 {
        i -= step;
        if e[i] > 0.75 {
            break;
        }
    }
    if end - i >= at(5.0) && e[i] > 0.4 && e[end] < 0.3 * e[i] {
        out.push(Caption { start: secs(i), end: secs(end), cue: Cue::FadeOut });
    }
}

/// [silence]: a real pause inside the song, not the ends.
fn silences(e: &[f32], out: &mut Vec<Caption>) {
    let n = e.len();
    let first = (0..n).find(|&i| e[i] > 0.2).unwrap_or(n);
    let last = (0..n).rev().find(|&i| e[i] > 0.2).unwrap_or(0);
    for (a, b) in runs(n, at(1.5), |i| e[i] < 0.04) {
        if a > first && b < last {
            out.push(Caption { start: secs(a), end: secs(b), cue: Cue::Silence });
        }
    }
}

/// The level of a part of the song map, 0..1, on `RATE` frames, smoothed.
fn part(map: &SongMap, stem: usize, offset: f64) -> Vec<f32> {
    let skip = (offset * ACTIVITY_RATE as f64).max(0.0) as usize;
    let v: Vec<f32> = map.activity[stem].iter().skip(skip).map(|&x| x as f32 / 255.0).collect();
    smooth(&frames(v.into_iter(), ACTIVITY_RATE), 10)
}

/// Lead-line notes per second around each frame.
fn note_rate(m: &crate::song::melody::Melody, offset: f64, n: usize) -> Vec<f32> {
    let mut hits = vec![0.0f32; n];
    for note in &m.notes {
        let i = at((note.start - offset) as f32);
        if i < n && note.level > 0.2 {
            hits[i] += 1.0;
        }
    }
    smooth(&hits, 40).into_iter().map(|x| x * RATE).collect()
}

/// [beat drops] (and the [building up] before one): a loud bar after a
/// quieter run, where the drums and bass come back in with it. The mix
/// alone (unprepared songs) needs the bass to jump too, since a louder
/// chorus isn't a drop.
fn drops(a: &Analysis, e: &[f32], drums: Option<&[f32]>, bass: &[f32], offset: f64, out: &mut Vec<Caption>) {
    // (how big the jump is, the drop, the climb before it)
    let mut found: Vec<(f32, Caption, Option<Caption>)> = Vec::new();
    for &d in &a.drops {
        let t = (d - offset) as f32;
        let i = at(t);
        if i < at(8.0) || i + at(2.0) >= e.len() {
            continue;
        }
        let before = |v: &[f32]| mean(v, i - at(6.0), i - at(1.0));
        let after = |v: &[f32]| mean(v, i, i + at(2.0));
        // With the parts known, the drums and bass coming back say it. The
        // mix alone needs a quiet, thin run and then a full, low one.
        let lift = match drums {
            Some(dr) => before(dr) < 0.35 && after(dr) > 0.55 && after(bass) > before(bass) + 0.15,
            None => {
                before(e) < 0.5
                    && after(e) > 0.85
                    && before(bass) < 0.4
                    && after(bass) > 0.85
                    && after(bass) > 2.2 * before(bass).max(0.05)
            }
        };
        if !lift {
            continue;
        }
        let jump = after(e) - before(e) + after(bass) - before(bass);
        let drop = Caption { start: t, end: t + SHOW, cue: Cue::Drop };
        // A climb into it: louder bar on bar for some seconds before.
        let mut s = i - at(1.0);
        while s > at(2.0) && e[s - at(1.0)] < e[s] * 0.98 && i - s < at(16.0) {
            s -= at(1.0);
        }
        let climb = (i - s >= at(4.0) && e[i - at(1.0)] > 1.4 * e[s]).then(|| Caption {
            start: secs(s),
            end: t,
            cue: Cue::BuildUp,
        });
        found.push((jump, drop, climb));
    }
    // A song has one or two real drops; more means choruses got in.
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (_, drop, climb) in found.into_iter().take(2) {
        out.push(drop);
        out.extend(climb);
    }
}

/// From the song map: the drums stopping and coming back, singing pausing
/// for the band (with a [solo] when a lead line runs through it), and the
/// voice on its own.
fn parts(map: &SongMap, offset: f64, n: usize, out: &mut Vec<Caption>) {
    let drums = part(map, STEM_DRUMS, offset);
    let bass = part(map, STEM_BASS, offset);
    let other = part(map, STEM_OTHER, offset);
    let voice = part(map, STEM_VOCALS, offset);
    let n = n.min(drums.len()).min(voice.len()).min(other.len()).min(bass.len());
    if n < at(20.0) {
        return;
    }
    let sung = |i: usize| voice[i] > 0.18;
    let band = |i: usize| other[i].max(bass[i]).max(drums[i]) > 0.3;

    // Drums: out for 8 s or more in the middle of a song that has them.
    let has_drums = percentile(&drums[..n], 0.7) > 0.3;
    if has_drums {
        let first = (0..n).find(|&i| drums[i] > 0.3).unwrap_or(n);
        for (a, b) in runs(n, at(8.0), |i| drums[i] < 0.12) {
            if a > first + at(4.0) {
                out.push(Caption { start: secs(a), end: secs(a) + SHOW, cue: Cue::DrumsOut });
            }
            if b + at(4.0) < n && a > first {
                out.push(Caption { start: secs(b), end: secs(b) + SHOW, cue: Cue::DrumsIn });
            }
        }
        // Drums that start well after the song does.
        if first > at(10.0) && first + at(4.0) < n {
            out.push(Caption { start: secs(first), end: secs(first) + SHOW, cue: Cue::DrumsIn });
        }
    }

    // The band without singing, between sung parts.
    let has_voice = (0..n).filter(|&i| sung(i)).count() > at(20.0);
    if has_voice {
        let first = (0..n).find(|&i| sung(i)).unwrap_or(n);
        let last = (0..n).rev().find(|&i| sung(i)).unwrap_or(0);
        let lead = note_rate(&map.instrument, offset, n);
        for (a, b) in runs(n, at(8.0), |i| !sung(i) && band(i)) {
            if a <= first || b >= last {
                continue;
            }
            let busy = mean(&lead, a, b) > 2.0 && mean(&other, a, b) > 0.45;
            let cue = if busy { Cue::Solo } else { Cue::Instrumental };
            out.push(Caption { start: secs(a), end: secs(b), cue });
        }
        // The voice alone: singing with the band all but gone.
        for (a, b) in
            runs(n, at(3.0), |i| sung(i) && voice[i] > 0.35 && drums[i] < 0.08 && bass[i] < 0.1 && other[i] < 0.15)
        {
            out.push(Caption { start: secs(a), end: secs(b), cue: Cue::VoiceAlone });
        }
    }
}

/// Keeps the captions apart: sorted, one at a time, `GAP` seconds between
/// starts, the stronger one winning a clash. Long ones show only their
/// start, for `SHOW` seconds or less, so a long [instrumental] isn't a
/// banner over a whole minute.
fn tidy(mut all: Vec<Caption>, duration: f32) -> Vec<Caption> {
    all.retain(|c| c.start.is_finite() && c.end.is_finite() && c.start >= 0.0 && c.start < duration);
    all.sort_by(|a, b| a.start.total_cmp(&b.start).then(b.cue.rank().cmp(&a.cue.rank())));
    let mut out: Vec<Caption> = Vec::new();
    for mut c in all {
        c.end = c.end.min(duration).max(c.start + 1.0).min(c.start + SHOW.max((c.end - c.start).min(6.0)));
        if let Some(last) = out.last_mut() {
            if c.start - last.start < GAP {
                if c.cue.rank() > last.cue.rank() {
                    *last = c;
                }
                continue;
            }
            last.end = last.end.min(c.start - 0.3);
        }
        out.push(c);
    }
    out
}

/// The captions of a song, on the track's timeline (`offset` as in
/// `picture::build`).
pub fn build(map: Option<&SongMap>, analysis: Option<&Analysis>, offset: f64) -> Vec<Caption> {
    let Some(a) = analysis else { return Vec::new() };
    if a.energy.is_empty() {
        return Vec::new();
    }
    let skip = at(offset.max(0.0) as f32);
    let e_all = loudness(a);
    let e = &e_all[skip.min(e_all.len())..];
    let mix_bass = {
        let b = frames(a.bass.iter().copied(), a.env_rate.max(1.0));
        let top = percentile(&b, 0.9).max(1e-6);
        let b: Vec<f32> = smooth(&b, 5).into_iter().map(|x| (x / top).min(1.5)).collect();
        b[skip.min(b.len())..].to_vec()
    };
    let mut all = Vec::new();
    fades(e, &mut all);
    silences(e, &mut all);
    match map {
        Some(m) => {
            let drums = part(m, STEM_DRUMS, offset);
            let bass = part(m, STEM_BASS, offset);
            drops(a, e, Some(&drums), &bass, offset, &mut all);
            parts(m, offset, e.len(), &mut all);
        }
        None => drops(a, e, None, &mix_bass, offset, &mut all),
    }
    // Nothing about the drums once the song is fading away.
    if let Some(f) = all.iter().find(|c| c.cue == Cue::FadeOut).map(|c| c.start) {
        all.retain(|c| !(matches!(c.cue, Cue::DrumsIn | Cue::DrumsOut | Cue::Instrumental) && c.start >= f - 1.0));
    }
    tidy(all, secs(e.len()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::Analysis;

    /// An analysis whose loudness and bass follow `f(t)`, `secs` long.
    fn song(secs: f64, f: impl Fn(f64) -> (f32, f32), drops: Vec<f64>) -> Analysis {
        let mut a = Analysis::empty(0);
        a.env_rate = 20.0;
        a.duration = secs;
        let n = (secs * 20.0) as usize;
        for i in 0..n {
            let (e, b) = f(i as f64 / 20.0);
            a.energy.push(e);
            a.bass.push(b);
        }
        a.drops = drops;
        a
    }

    fn cues(c: &[Caption]) -> Vec<Cue> {
        c.iter().map(|c| c.cue).collect()
    }

    #[test]
    fn a_steady_song_says_nothing() {
        let a = song(200.0, |t| (0.8 + 0.05 * (t * 3.0).sin() as f32, 0.5), vec![]);
        assert!(build(None, Some(&a), 0.0).is_empty());
    }

    #[test]
    fn fades_both_ways() {
        let a = song(
            180.0,
            |t| {
                let up = (t / 8.0).min(1.0) as f32;
                let down = ((170.0 - t) / 20.0).clamp(0.0, 1.0) as f32;
                (0.8 * up.min(if t > 150.0 { down } else { 1.0 }), 0.4)
            },
            vec![],
        );
        let c = build(None, Some(&a), 0.0);
        assert_eq!(cues(&c), vec![Cue::FadeIn, Cue::FadeOut], "{c:?}");
        assert!(c[1].start > 145.0 && c[1].start < 160.0, "{c:?}");
    }

    #[test]
    fn a_pause_in_the_middle() {
        let a = song(120.0, |t| (if (60.0..63.0).contains(&t) { 0.0 } else { 0.8 }, 0.4), vec![]);
        let c = build(None, Some(&a), 0.0);
        assert_eq!(cues(&c), vec![Cue::Silence]);
        assert!((c[0].start - 60.0).abs() < 0.6);
    }

    #[test]
    fn a_drop_needs_the_bass_to_jump() {
        // Quiet and thin, then loud with bass at 60 s.
        let drop = |t: f64| if t < 60.0 { (0.2 + (t as f32 - 40.0).max(0.0) * 0.01, 0.1) } else { (0.9, 0.9) };
        let a = song(120.0, drop, vec![60.0]);
        let c = build(None, Some(&a), 0.0);
        assert!(cues(&c).contains(&Cue::Drop), "{c:?}");
        assert!(cues(&c).contains(&Cue::BuildUp), "{c:?}");
        // Louder but the same bass: a chorus, not a drop.
        let chorus = |t: f64| if t < 60.0 { (0.4, 0.5) } else { (0.9, 0.5) };
        let a = song(120.0, chorus, vec![60.0]);
        assert!(!cues(&build(None, Some(&a), 0.0)).contains(&Cue::Drop));
    }

    #[test]
    fn one_at_a_time() {
        let all = vec![
            Caption { start: 10.0, end: 40.0, cue: Cue::Instrumental },
            Caption { start: 11.0, end: 14.0, cue: Cue::Drop },
            Caption { start: 30.0, end: 33.0, cue: Cue::DrumsIn },
            Caption { start: 31.0, end: 34.0, cue: Cue::DrumsOut },
        ];
        let c = tidy(all, 100.0);
        assert_eq!(cues(&c), vec![Cue::Drop, Cue::DrumsIn]);
        assert!(c.windows(2).all(|w| w[0].end <= w[1].start));
        assert!(c.iter().all(|c| c.end - c.start <= 6.0));
    }

    #[test]
    fn nothing_breaks_on_odd_input() {
        assert!(build(None, None, 0.0).is_empty());
        let empty = Analysis::empty(0);
        assert!(build(None, Some(&empty), 0.0).is_empty());
        // Shorter than a second, all silent, NaNs, an offset past the end.
        let short = song(0.5, |_| (0.5, 0.5), vec![0.1]);
        assert!(build(None, Some(&short), 0.0).is_empty());
        let silent = song(60.0, |_| (0.0, 0.0), vec![]);
        assert!(build(None, Some(&silent), 0.0).is_empty());
        let nan = song(60.0, |t| (if t > 30.0 { f32::NAN } else { 0.5 }, 0.2), vec![30.0]);
        let _ = build(None, Some(&nan), 0.0);
        let a = song(60.0, |_| (0.5, 0.5), vec![]);
        assert!(build(None, Some(&a), 500.0).is_empty());
    }
}
