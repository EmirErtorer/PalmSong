//! A shuffled order that feels shuffled: no artist or album twice in a row
//! while there's anything else to play, and favourites tend to come sooner.

use std::collections::{BTreeSet, HashMap, HashSet};

use crate::library::Track;

/// How much likelier a favourite is to be next than another song.
const LIKED: f64 = 2.5;
/// Songs back that are kept apart, when the list allows it.
const APART: usize = 3;

/// The first name in an artist tag: "A; B" and "A, B" are A with a guest.
fn lead(tag: &str) -> String {
    let t = tag.to_lowercase();
    let end = [";", ", ", " feat", " ft.", " & "].iter().filter_map(|s| t.find(s)).min().unwrap_or(t.len());
    t[..end].trim().to_string()
}

/// Numbers for names, so that comparing songs is cheap. `None` is nobody's:
/// songs without an artist don't count as by the same one.
fn number(ids: &mut HashMap<String, usize>, name: Option<String>) -> Option<usize> {
    let name = name.filter(|n| !n.is_empty())?;
    let next = ids.len();
    Some(*ids.entry(name).or_insert(next))
}

/// `tracks` in a new order. `after`: the song that plays before them.
pub fn arrange(
    tracks: Vec<Track>,
    after: Option<&Track>,
    liked: &HashSet<String>,
    mut random: impl FnMut() -> f64,
) -> Vec<Track> {
    let mut ids = HashMap::new();
    let mut key = |t: &Track| {
        let who = t.artist.as_deref().or(t.album_artist.as_deref()).map(lead);
        let album = t.album.as_ref().map(|a| format!("\u{0}{}", a.to_lowercase()));
        [number(&mut ids, who), number(&mut ids, album)]
    };
    let mut recent: Vec<[Option<usize>; 2]> = after.map(&mut key).into_iter().collect();
    // A weighted draw: each song gets a place, favourites a lower one.
    let mut pool: Vec<(f64, usize, [Option<usize>; 2])> = tracks
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let weight = if liked.contains(&t.id) { LIKED } else { 1.0 };
            (-random().max(1e-12).ln() / weight, i, key(t))
        })
        .collect();
    pool.sort_by(|a, b| a.0.total_cmp(&b.0));

    // How many songs each artist has left, the most first.
    let mut left: HashMap<usize, usize> = HashMap::new();
    for a in pool.iter().filter_map(|p| p.2[0]) {
        *left.entry(a).or_default() += 1;
    }
    let mut most: BTreeSet<(usize, usize)> = left.iter().map(|(a, n)| (*n, *a)).collect();

    let mut order = Vec::with_capacity(tracks.len());
    while !pool.is_empty() {
        // An artist with half of what's left has to play every other song
        // from here on, or ends in a row of their own.
        let due = most.last().filter(|(n, _)| n * 2 > pool.len()).map(|(_, a)| *a);
        let last = recent.last().copied();
        let same = |a: Option<usize>, b: Option<usize>| a.is_some() && a == b;
        let far = |k: &[Option<usize>; 2], n: usize, what: usize| {
            !recent.iter().rev().take(n).any(|r| same(r[what], k[what]))
        };
        let pick = due
            .filter(|a| last.is_none_or(|l| l[0] != Some(*a)))
            .and_then(|a| pool.iter().position(|p| p.2[0] == Some(a)))
            .or_else(|| pool.iter().position(|p| far(&p.2, APART, 0) && far(&p.2, APART, 1)))
            .or_else(|| pool.iter().position(|p| far(&p.2, 1, 0) && far(&p.2, 1, 1)))
            .or_else(|| pool.iter().position(|p| far(&p.2, 1, 0)))
            .or_else(|| pool.iter().position(|p| far(&p.2, 1, 1)))
            .unwrap_or(0);
        let (_, i, k) = pool.remove(pick);
        if let Some(a) = k[0] {
            let n = left.get_mut(&a).expect("counted above");
            most.remove(&(*n, a));
            *n -= 1;
            if *n > 0 {
                most.insert((*n, a));
            }
        }
        recent.push(k);
        order.push(i);
    }
    let mut tracks: Vec<Option<Track>> = tracks.into_iter().map(Some).collect();
    order.into_iter().filter_map(|i| tracks[i].take()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::queue::tests::track;

    fn song(id: usize, artist: &str, album: &str) -> Track {
        Track { artist: Some(artist.into()), album: Some(album.into()), ..track(id) }
    }

    fn random(mut s: u64) -> impl FnMut() -> f64 {
        move || {
            s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (s >> 33) as f64 / (1u64 << 31) as f64
        }
    }

    fn in_a_row(l: &[Track], f: impl Fn(&Track) -> Option<String>) -> usize {
        l.windows(2).filter(|w| f(&w[0]).is_some() && f(&w[0]) == f(&w[1])).count()
    }

    #[test]
    fn nobody_plays_twice_in_a_row() {
        for seed in 1..60 {
            // One artist has half of the songs, in two albums.
            let songs: Vec<Track> = (0..40)
                .map(|i| {
                    if i < 20 {
                        song(i, "A", if i < 10 { "x" } else { "y" })
                    } else {
                        song(i, ["B", "C", "D, A"][i % 3], "z")
                    }
                })
                .collect();
            let out = arrange(songs, None, &HashSet::new(), random(seed));
            assert_eq!(in_a_row(&out, |t| t.artist.as_deref().map(lead)), 0, "seed {seed}");
            let mut ids: Vec<usize> = out.iter().map(|t| t.id.parse().unwrap()).collect();
            ids.sort_unstable();
            assert_eq!(ids, (0..40).collect::<Vec<_>>());
        }
    }

    #[test]
    fn starts_away_from_the_song_before() {
        let before = song(99, "A", "x");
        for seed in 1..40 {
            let songs = (0..12).map(|i| song(i, ["A", "B", "C"][i % 3], "x")).collect();
            let out = arrange(songs, Some(&before), &HashSet::new(), random(seed));
            assert_ne!(out[0].artist, before.artist);
        }
    }

    #[test]
    fn one_album_and_songs_without_tags_still_mix() {
        let album: Vec<Track> = (0..12).map(|i| song(i, "A", "x")).collect();
        let out = arrange(album, None, &HashSet::new(), random(3));
        assert_eq!(out.len(), 12);
        assert!(!out.is_sorted_by_key(|t| t.id.parse::<usize>().unwrap()));
        assert_eq!(arrange((0..9).map(track).collect(), None, &HashSet::new(), random(4)).len(), 9);
        assert!(arrange(vec![], None, &HashSet::new(), random(5)).is_empty());
    }

    #[test]
    fn favourites_come_sooner_but_not_first() {
        let liked: HashSet<String> = (0..10).map(|i| i.to_string()).collect();
        let (mut place, mut firsts) = (0.0, 0);
        for seed in 1..200 {
            let songs = (0..100).map(|i| song(i, &format!("artist {}", i % 25), &format!("{i}"))).collect();
            let out = arrange(songs, None, &liked, random(seed * 7919));
            let at: Vec<usize> =
                out.iter().enumerate().filter(|(_, t)| liked.contains(&t.id)).map(|(i, _)| i).collect();
            place += at.iter().sum::<usize>() as f64 / 10.0 / 199.0;
            firsts += usize::from(liked.contains(&out[0].id));
        }
        assert!((22.0..40.0).contains(&place), "{place} on average of 100");
        assert!(firsts < 80, "{firsts} of 199 start with a favourite");
    }

    #[test]
    fn a_big_library_takes_no_time() {
        let songs: Vec<Track> =
            (0..10_000).map(|i| song(i, &format!("a{}", i % 700), &format!("b{}", i % 1500))).collect();
        let t = std::time::Instant::now();
        assert_eq!(arrange(songs, None, &HashSet::new(), random(9)).len(), 10_000);
        assert!(t.elapsed().as_millis() < 1500, "{:?}", t.elapsed());
    }
}
