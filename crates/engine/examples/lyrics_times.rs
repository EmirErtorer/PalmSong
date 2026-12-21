//! How well plain lyrics are timed, on songs whose real times are known: takes the times away,
//! finds them again and compares line starts.
//!   lyrics_times <cache folder> <songs...>      the songs need `doctor write-lyrics` first
use engine::lyrics::{Source, by_transcript, from_text, lrc_path};
use engine::song::SongCache;
use std::path::Path;

fn main() {
    let mut args = std::env::args().skip(1);
    let cache = SongCache::new(args.next().expect("cache folder"));
    let mut all: Vec<(&str, Vec<f64>)> = Vec::new();
    for song in args {
        let p = Path::new(&song);
        let name: String = p.file_stem().unwrap().to_string_lossy().chars().take(28).collect();
        let text = lrc_path(p).and_then(|f| std::fs::read_to_string(f).ok());
        let Some(text) = text.or_else(|| engine::decode::FileDecoder::open(p).ok()?.tags.lyrics) else { continue };
        let real = from_text(&text, Source::Tags, None).unwrap();
        let plain = real.lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join("\n");
        let key = format!("{}-spleeter", engine::cache::file_key(p).unwrap());
        let (Some(map), Some(heard)) = (cache.load(&key), cache.load_lyrics(&key)) else {
            println!("{name}: no map or transcript");
            continue;
        };
        println!("{name}: {} lines, heard {} lines in {:?}", real.lines.len(), heard.lines.len(), heard.lang);
        let words = by_transcript(&plain, Source::Tags, &heard, &map.melody.notes);
        let ways = [("guessed", from_text(&plain, Source::Tags, Some(&map.melody))), ("words", words)];
        for (way, l) in ways {
            let Some(l) = l.filter(|l| l.lines.len() == real.lines.len()) else {
                println!("  {way:8} nothing, or other lines");
                continue;
            };
            let off: Vec<f64> = l.lines.iter().zip(&real.lines).map(|(a, b)| a.start - b.start).collect();
            // A file can be off as a whole: another master of the song.
            let whole = middle(&off);
            let off: Vec<f64> = off.iter().map(|o| o - whole).collect();
            say(way, whole, &off);
            match all.iter_mut().find(|(w, _)| *w == way) {
                Some((_, v)) => v.extend(off),
                None => all.push((way, off)),
            }
        }
    }
    println!("ALL");
    all.iter().for_each(|(way, off)| say(way, 0.0, off));
}

fn middle(v: &[f64]) -> f64 {
    let mut v = v.to_vec();
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

fn say(way: &str, whole: f64, off: &[f64]) {
    let size: Vec<f64> = off.iter().map(|o| o.abs()).collect();
    let over = |s: f64| 100.0 * size.iter().filter(|o| **o > s).count() as f64 / size.len() as f64;
    println!(
        "  {way:8} whole {whole:+.2} s  middle {:.2} s  over 0.5 s {:3.0}%  1 s {:3.0}%  3 s {:3.0}%  worst {:.1} s",
        middle(&size),
        over(0.5),
        over(1.0),
        over(3.0),
        size.iter().fold(0.0f64, |m, o| m.max(*o))
    );
}
