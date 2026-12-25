//! The songs that play next: their order, shuffle and repeat.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::library::Track;

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Repeat {
    #[default]
    Off,
    /// Start again after the last song.
    All,
    /// The same song again and again.
    One,
}

/// Enough to bring the queue back after a restart.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Saved {
    /// Track ids, in the order they play.
    pub tracks: Vec<String>,
    /// Track ids before they were shuffled.
    pub unshuffled: Option<Vec<String>>,
    pub index: Option<usize>,
    /// Seconds into the song.
    pub position: f64,
}

#[derive(Default)]
pub struct Queue {
    pub tracks: Vec<Track>,
    pub index: Option<usize>,
    /// Where the next "add to queue" goes: right after the current track,
    /// then after the songs added since it started.
    next_insert: Option<usize>,
    /// The order before shuffling.
    unshuffled: Option<Vec<Track>>,
    shuffle: bool,
    /// Ids of favourites, which shuffle plays a little sooner.
    pub liked: HashSet<String>,
    pub repeat: Repeat,
    /// After a restart: where in the current song to go on. It isn't opened
    /// before it's played.
    pub resume: Option<f64>,
    seed: u64,
}

impl Queue {
    pub fn current(&self) -> Option<&Track> {
        self.index.and_then(|i| self.tracks.get(i))
    }

    /// Replace everything. Returns the index of the song to start with, which
    /// shuffle may have moved.
    pub fn set(&mut self, tracks: Vec<Track>, start: Option<usize>) -> Option<usize> {
        self.tracks = tracks;
        self.index = None;
        self.next_insert = None;
        self.unshuffled = None;
        self.resume = None;
        if self.shuffle {
            self.mix(start);
            return start.map(|_| 0);
        }
        start
    }

    /// Make this the current song.
    pub fn go(&mut self, index: usize) -> Option<Track> {
        let t = self.tracks.get(index).cloned()?;
        self.index = Some(index);
        self.next_insert = None;
        Some(t)
    }

    /// Add songs to play next.
    pub fn add(&mut self, tracks: Vec<Track>) {
        let len = self.tracks.len();
        let at = self.next_insert.unwrap_or_else(|| self.index.map_or(len, |i| i + 1)).min(len);
        self.next_insert = Some(at + tracks.len());
        self.tracks.splice(at..at, tracks);
    }

    /// Put a song right after the current one, to be played at once. Returns where it is.
    pub fn add_now(&mut self, track: Track) -> usize {
        let at = self.index.map_or(self.tracks.len(), |i| i + 1).min(self.tracks.len());
        self.tracks.insert(at, track);
        at
    }

    /// Add songs after everything else.
    pub fn add_end(&mut self, tracks: Vec<Track>) {
        self.tracks.extend(tracks);
    }

    /// Move a song to another place (`to` counts before the move).
    pub fn move_to(&mut self, from: usize, to: usize) {
        if from >= self.tracks.len() {
            return;
        }
        let to = to.min(self.tracks.len());
        let t = self.tracks.remove(from);
        let to = if to > from { to - 1 } else { to };
        self.tracks.insert(to, t);
        self.index = self.index.map(|i| {
            if i == from {
                to
            } else {
                let i2 = if i > from { i - 1 } else { i };
                if i2 >= to { i2 + 1 } else { i2 }
            }
        });
        self.next_insert = None;
    }

    /// Point songs at their cover's new file (covers were shrunk or restored).
    pub fn retarget_covers(&mut self, moved: &HashMap<std::path::PathBuf, std::path::PathBuf>) {
        self.fix(|t| {
            if let Some(n) = t.cover.as_ref().and_then(|c| moved.get(c)) {
                t.cover = Some(n.clone());
            }
        });
    }

    /// Songs whose details were changed, by id.
    pub fn refresh(&mut self, changed: &HashMap<String, Track>) {
        self.fix(|t| {
            if let Some(n) = changed.get(&t.id) {
                t.details_from(n);
            }
        });
    }

    fn fix(&mut self, f: impl Fn(&mut Track)) {
        self.tracks.iter_mut().for_each(&f);
        if let Some(u) = self.unshuffled.as_mut() {
            u.iter_mut().for_each(&f);
        }
    }

    /// Drop everything after the current song.
    pub fn clear_next(&mut self) {
        let keep = self.index.map_or(0, |i| i + 1);
        self.tracks.truncate(keep);
        self.next_insert = None;
        self.unshuffled = None;
    }

    pub fn remove(&mut self, index: usize) {
        if index >= self.tracks.len() {
            return;
        }
        self.tracks.remove(index);
        self.index = match self.index {
            Some(i) if i == index => None,
            Some(i) if i > index => Some(i - 1),
            other => other,
        };
        self.next_insert = match self.next_insert {
            Some(n) if n > index => Some(n - 1),
            other => other,
        };
    }

    /// The song after this one. `by_itself`: because this one ended.
    pub fn next(&self, by_itself: bool) -> Option<usize> {
        let Some(i) = self.index else {
            return (!by_itself && !self.tracks.is_empty()).then_some(0);
        };
        if by_itself && self.repeat == Repeat::One {
            return Some(i);
        }
        if i + 1 < self.tracks.len() {
            return Some(i + 1);
        }
        (self.repeat == Repeat::All && !self.tracks.is_empty()).then_some(0)
    }

    pub fn prev(&self) -> usize {
        match self.index {
            Some(0) if self.repeat == Repeat::All => self.tracks.len().saturating_sub(1),
            Some(i) => i.saturating_sub(1),
            None => 0,
        }
    }

    /// True if the order changed.
    pub fn set_shuffle(&mut self, on: bool) -> bool {
        if self.shuffle == on {
            return false;
        }
        self.shuffle = on;
        if on {
            let cur = self.index;
            self.mix(cur);
            if cur.is_some() {
                self.index = Some(0);
            }
        } else if let Some(old) = self.unshuffled.take() {
            self.unmix(old);
        }
        self.next_insert = None;
        !self.tracks.is_empty()
    }

    /// Shuffle, with this song first.
    fn mix(&mut self, first: Option<usize>) {
        self.unshuffled = Some(self.tracks.clone());
        let head = first.filter(|&i| i < self.tracks.len());
        if let Some(i) = head {
            let t = self.tracks.remove(i);
            self.tracks.insert(0, t);
        }
        let rest = self.tracks.split_off(usize::from(head.is_some()));
        let rest = self.arrange(rest);
        self.tracks.extend(rest);
    }

    /// These songs in a shuffled order that goes on from the queue.
    fn arrange(&mut self, tracks: Vec<Track>) -> Vec<Track> {
        let after = self.tracks.last().cloned();
        let liked = std::mem::take(&mut self.liked);
        let out =
            crate::shuffle::arrange(tracks, after.as_ref(), &liked, || self.random() as f64 / (1u64 << 31) as f64);
        self.liked = liked;
        out
    }

    /// Replace everything with these songs in a shuffled order, whether or
    /// not shuffle is on.
    pub fn set_shuffled(&mut self, tracks: Vec<Track>) {
        let on = std::mem::replace(&mut self.shuffle, true);
        self.set(tracks, None);
        self.shuffle = on;
        if !on {
            self.unshuffled = None;
        }
    }

    /// Back to the old order. Songs added since come after the current one,
    /// songs removed since stay away.
    fn unmix(&mut self, old: Vec<Track>) {
        let cur = self.current().cloned();
        let mut left = std::mem::take(&mut self.tracks);
        let mut out = Vec::with_capacity(left.len());
        for t in old {
            if let Some(k) = left.iter().position(|x| x.id == t.id) {
                out.push(left.swap_remove(k));
            }
        }
        self.index = cur.as_ref().and_then(|c| out.iter().position(|t| t.id == c.id));
        let at = self.index.map_or(out.len(), |i| i + 1);
        out.splice(at..at, left);
        // The current song itself may have been added.
        self.index = self.index.or_else(|| cur.and_then(|c| out.iter().position(|t| t.id == c.id)));
        self.tracks = out;
    }

    fn random(&mut self) -> u64 {
        if self.seed == 0 {
            self.seed =
                std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64)
                    | 1;
        }
        // xorshift64*
        self.seed ^= self.seed >> 12;
        self.seed ^= self.seed << 25;
        self.seed ^= self.seed >> 27;
        self.seed.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33
    }

    pub fn save(&self, position: f64) -> Saved {
        let ids = |t: &[Track]| t.iter().map(|t| t.id.clone()).collect();
        Saved {
            tracks: ids(&self.tracks),
            unshuffled: self.unshuffled.as_deref().map(ids),
            index: self.index,
            position,
        }
    }

    /// Bring a queue back. `find` gives the songs that are still there.
    pub fn restore(&mut self, s: &Saved, find: impl Fn(&str) -> Option<Track>) {
        let all = |ids: &[String]| ids.iter().filter_map(|id| find(id)).collect::<Vec<_>>();
        let cur = s.index.and_then(|i| s.tracks.get(i)).and_then(|id| find(id));
        // The current one by place, not by id: a song can be in it twice.
        let before = s.index.map_or(0, |i| all(&s.tracks[..i.min(s.tracks.len())]).len());
        self.tracks = all(&s.tracks);
        self.unshuffled = s.unshuffled.as_deref().map(all);
        self.index = cur.map(|_| before);
        self.resume = self.index.map(|_| s.position.max(0.0));
        self.next_insert = None;
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn track(id: usize) -> Track {
        Track { id: id.to_string(), path: format!("/{id}").into(), ..Track::default() }
    }

    fn ids(q: &Queue) -> Vec<usize> {
        q.tracks.iter().map(|t| t.id.parse().unwrap()).collect()
    }

    #[test]
    fn moving_keeps_the_current_song_current() {
        let mut q = Queue::default();
        q.set((0..5).map(track).collect(), Some(1));
        q.go(1);
        q.move_to(3, 0);
        assert_eq!(ids(&q), vec![3, 0, 1, 2, 4]);
        assert_eq!(q.index, Some(2));
        q.move_to(2, 5);
        assert_eq!(ids(&q), vec![3, 0, 2, 4, 1]);
        assert_eq!(q.index, Some(4));
    }

    #[test]
    fn clearing_keeps_what_played_and_the_current_song() {
        let mut q = Queue::default();
        q.set((0..5).map(track).collect(), Some(2));
        q.go(2);
        q.clear_next();
        assert_eq!(ids(&q), vec![0, 1, 2]);
        q.add_end(vec![track(9)]);
        assert_eq!(ids(&q), vec![0, 1, 2, 9]);
    }

    fn queue(n: usize, at: usize) -> Queue {
        let mut q = Queue::default();
        let i = q.set((0..n).map(track).collect(), Some(at));
        q.go(i.unwrap());
        q
    }

    #[test]
    fn shuffle_keeps_the_song_and_comes_back() {
        let mut q = queue(50, 7);
        assert!(q.set_shuffle(true));
        assert_eq!((q.index, q.current().unwrap().id.as_str()), (Some(0), "7"));
        assert_ne!(ids(&q), (0..50).collect::<Vec<_>>());
        let mut all = ids(&q);
        all.sort_unstable();
        assert_eq!(all, (0..50).collect::<Vec<_>>());
        // Two songs on, one added, one removed.
        q.go(2);
        let cur = q.current().unwrap().id.clone();
        q.add(vec![track(99)]);
        let gone = q.tracks[10].id.clone();
        q.remove(10);
        q.set_shuffle(false);
        assert_eq!(q.current().unwrap().id, cur);
        let now = ids(&q);
        assert_eq!(now[q.index.unwrap() + 1], 99);
        assert!(!now.contains(&gone.parse().unwrap()));
        let rest: Vec<_> = now.into_iter().filter(|&i| i != 99).collect();
        assert!(rest.is_sorted());
    }

    #[test]
    fn a_new_list_is_shuffled_too() {
        let mut q = Queue::default();
        q.set_shuffle(true);
        assert_eq!(q.set((0..30).map(track).collect(), Some(12)), Some(0));
        assert_eq!(q.tracks[0].id, "12");
        assert_eq!(q.set((0..30).map(track).collect(), None), None);
        assert_eq!(q.set(vec![], Some(0)), Some(0));
        assert_eq!(q.go(0), None);
    }

    #[test]
    fn a_shuffled_list_comes_back_too() {
        for on in [true, false] {
            let mut q = Queue::default();
            q.set_shuffle(on);
            q.set_shuffled((0..30).map(track).collect());
            assert_ne!(ids(&q), (0..30).collect::<Vec<_>>());
            q.go(0);
            let cur = q.current().unwrap().id.clone();
            q.set_shuffle(false);
            assert_eq!(q.current().unwrap().id, cur);
            assert_eq!(ids(&q).is_sorted(), on);
        }
        // Playing a song that was added while shuffled.
        let mut q = queue(9, 0);
        q.set_shuffle(true);
        q.add(vec![track(77)]);
        q.go(1);
        q.set_shuffle(false);
        assert_eq!(q.current().unwrap().id, "77");
    }

    #[test]
    fn repeat() {
        let mut q = queue(3, 2);
        assert_eq!((q.next(true), q.next(false), q.prev()), (None, None, 1));
        q.repeat = Repeat::All;
        assert_eq!((q.next(true), q.next(false)), (Some(0), Some(0)));
        q.go(0);
        assert_eq!(q.prev(), 2);
        q.repeat = Repeat::One;
        assert_eq!((q.next(true), q.next(false), q.prev()), (Some(0), Some(1), 0));
        // The current song was taken out: nothing follows by itself.
        q.remove(0);
        assert_eq!((q.next(true), q.next(false)), (None, Some(0)));
    }

    #[test]
    fn added_songs_play_in_the_order_added() {
        let mut q = queue(3, 0);
        q.add(vec![track(10)]);
        q.add(vec![track(11), track(12)]);
        assert_eq!(ids(&q), [0, 10, 11, 12, 1, 2]);
    }

    #[test]
    fn a_song_played_at_once_leaves_the_rest_as_it_was() {
        let mut q = queue(3, 0);
        q.add(vec![track(10)]);
        let at = q.add_now(track(20));
        q.go(at);
        assert_eq!((ids(&q), q.index), (vec![0, 20, 10, 1, 2], Some(1)));
        let mut empty = Queue::default();
        assert_eq!(empty.add_now(track(5)), 0);
    }

    #[test]
    fn comes_back_after_a_restart() {
        let mut q = queue(5, 1);
        q.add(vec![track(1)]);
        q.go(2);
        let s = q.save(42.5);
        let json = serde_json::to_string(&s).unwrap();
        let s: Saved = serde_json::from_str(&json).unwrap();
        let mut r = Queue::default();
        // Song 0 has been removed from the library.
        r.restore(&s, |id| (id != "0").then(|| track(id.parse().unwrap())));
        assert_eq!(ids(&r), [1, 1, 2, 3, 4]);
        assert_eq!((r.index, r.resume), (Some(1), Some(42.5)));
        // So has the one that played.
        r.restore(&s, |id| (id != "1").then(|| track(id.parse().unwrap())));
        assert_eq!((ids(&r), r.index, r.resume), (vec![0, 2, 3, 4], None, None));
    }
}
