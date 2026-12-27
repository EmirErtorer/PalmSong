//! What plays: the queue, the buttons, other apps, and who has the player.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use super::{Engine, EngineEvent};
use crate::library::Track;
use crate::listen::ListenSettings;
use crate::player::PlayState;
use crate::queue::{Repeat, Saved};
use crate::source::LocalFileSource;

impl Engine {
    pub fn set_queue(&self, tracks: Vec<Track>, start: Option<usize>) {
        // Picking a song ends what had the player.
        *self.held.lock() = None;
        self.start_queue(tracks, start);
    }

    /// Play these songs in a shuffled order, whether or not shuffle is on.
    pub fn play_shuffled(&self, tracks: Vec<Track>) {
        *self.held.lock() = None;
        let start = (!tracks.is_empty()).then_some(0);
        self.queue.lock().set_shuffled(tracks);
        self.queue_started(start);
    }

    /// Favourites, which shuffle plays a little sooner.
    pub fn set_liked(&self, ids: std::collections::HashSet<String>) {
        self.queue.lock().liked = ids;
    }

    pub(crate) fn start_queue(&self, tracks: Vec<Track>, start: Option<usize>) {
        let start = self.queue.lock().set(tracks, start);
        self.queue_started(start);
    }

    fn queue_started(&self, start: Option<usize>) {
        let paths: Vec<PathBuf> = self.queue.lock().tracks.iter().map(|t| t.path.clone()).collect();
        for p in paths.iter().take(30) {
            self.analyze_soon(p, false);
        }
        if let Some(i) = start {
            self.play_index(i);
        }
    }

    /// Queue songs to play next: after the current track and after songs
    /// added before them (so several adds play in the order added).
    pub fn add_to_queue(&self, tracks: Vec<Track>) {
        let paths: Vec<PathBuf> = tracks.iter().map(|t| t.path.clone()).collect();
        self.queue.lock().add(tracks);
        for p in &paths {
            self.analyze_soon(p, false);
        }
    }

    /// Play this song now and carry on with the queue after it.
    pub fn play_now(&self, track: Track) -> bool {
        let at = self.queue.lock().add_now(track);
        self.play_index(at)
    }

    pub fn queue(&self) -> (Vec<Track>, Option<usize>) {
        let q = self.queue.lock();
        (q.tracks.clone(), q.index)
    }

    pub fn remove_from_queue(&self, index: usize) {
        self.queue.lock().remove(index);
    }

    /// Queue songs after everything already queued.
    pub fn add_to_queue_end(&self, tracks: Vec<Track>) {
        let paths: Vec<PathBuf> = tracks.iter().map(|t| t.path.clone()).collect();
        self.queue.lock().add_end(tracks);
        for p in &paths {
            self.analyze_soon(p, false);
        }
    }

    pub fn move_in_queue(&self, from: usize, to: usize) {
        self.queue.lock().move_to(from, to);
    }

    pub fn clear_queue_next(&self) {
        self.queue.lock().clear_next();
    }

    /// Point queued songs at their cover's new file.
    pub fn retarget_covers(&self, moved: &std::collections::HashMap<PathBuf, PathBuf>) {
        self.queue.lock().retarget_covers(moved);
    }

    /// Show queued songs with their changed details.
    pub fn refresh_tracks(&self, changed: &HashMap<String, Track>) {
        self.queue.lock().refresh(changed);
    }

    pub fn set_shuffle(&self, on: bool) {
        if self.queue.lock().set_shuffle(on) {
            let index = self.queue.lock().index;
            let _ = self.events.send(EngineEvent::TrackChanged { index });
            self.prepare_song();
        }
    }

    pub fn set_repeat(&self, r: Repeat) {
        self.queue.lock().repeat = r;
    }

    /// The queue and the place in the song, to bring back later. None while
    /// it's put aside.
    pub fn save_queue(&self) -> Option<Saved> {
        if self.busy() {
            return None;
        }
        let position = self.status().position;
        Some(self.queue.lock().save(position))
    }

    /// A game or a calibration takes the player: stop, and put the queue
    /// aside until `give_back`.
    pub fn take_over(&self) {
        let position = self.status().position;
        {
            let mut held = self.held.lock();
            if held.is_none() {
                let mut q = std::mem::take(&mut *self.queue.lock());
                q.resume = q.index.map(|_| position);
                *held = Some(q);
            }
        }
        self.stop_listening();
        *self.song_autoplay.lock() = None;
        self.player.stop();
    }

    /// The queue comes back, with its song paused where it was.
    pub fn give_back(&self) {
        let Some(q) = self.held.lock().take() else {
            return;
        };
        self.player.stop();
        let index = q.index;
        *self.queue.lock() = q;
        let _ = self.events.send(EngineEvent::TrackChanged { index });
        self.prepare_song();
    }

    /// Does a game or a calibration have the player?
    pub fn busy(&self) -> bool {
        self.held.lock().is_some()
    }

    /// Bring back the songs from last time. Nothing is opened until it's
    /// played.
    pub fn restore_queue(&self, s: &Saved, find: impl Fn(&str) -> Option<Track>) {
        self.queue.lock().restore(s, find);
    }

    /// What the restored song shows. It reads the song's files, which waits as long as macOS asks
    /// whether PalmSong may open their folder: not for the thread the windows are on.
    pub fn load_restored(&self) {
        // The restored song waits paused. Load its map now if it's prepared, so its facts and
        // lyrics show; one that isn't waits for play, as launch does no heavy work.
        let Some(cur) = self.current_path() else { return };
        // Its beat analysis too, if one was saved (the BPM readout).
        if let Some(a) = self.file_keys.known(&cur).and_then(|k| self.cache.load(&k)) {
            self.results.lock().insert(cur.clone(), (Arc::new(a), true));
        }
        if !self.prepared(&[cur]).is_empty() {
            self.prepare_song();
        }
    }

    /// Play this song from the start, or from where it was after a restart.
    /// False if it can't be played.
    pub fn play_index(&self, index: usize) -> bool {
        match self.try_index(index) {
            Ok(()) => true,
            Err(why) => {
                if let Some(e) = why {
                    let _ = self.events.send(e);
                }
                false
            }
        }
    }

    /// Opens a song of the queue, or gives what to say about it.
    pub(super) fn try_index(&self, index: usize) -> Result<(), Option<EngineEvent>> {
        let (track, from) = {
            let mut q = self.queue.lock();
            let resume = q.resume.take().filter(|_| q.index == Some(index));
            let Some(t) = q.go(index) else {
                return Err(None);
            };
            (t, resume.unwrap_or(0.0))
        };
        if let Some(e) = &track.error {
            return Err(Some(EngineEvent::PlaybackError { title: track.title.clone(), error: e.clone() }));
        }
        let opened = LocalFileSource::open_range(&track.path, track.start, track.end);
        // Opening can take long (macOS asking for permission, a sleeping
        // disk), and another song may have been picked by then.
        {
            let q = self.queue.lock();
            if q.index != Some(index) || q.tracks.get(index).is_none_or(|t| t.id != track.id) {
                return Ok(());
            }
        }
        self.stop_listening();
        match opened {
            Ok(src) => {
                let wait = self.should_wait_for_song(&track.path);
                *self.song_autoplay.lock() = wait.then(|| track.path.clone());
                self.player.load(Box::new(src), track.start + from, !wait);
                if let Some(a) = self.analysis_for(&track.path) {
                    self.player.set_analysis(Some(a));
                } else {
                    self.analyze_soon(&track.path, true);
                }
                self.prepare_song();
                let _ = self.events.send(EngineEvent::TrackChanged { index: Some(index) });
                Ok(())
            }
            Err(e) => Err(Some(EngineEvent::PlaybackError { title: track.title, error: e.to_string() })),
        }
    }

    /// Play a click track (for latency calibration) outside the queue.
    pub fn play_click_track(&self, bpm: f64) {
        self.take_over();
        self.player.load(Box::new(crate::source::ClickSource::new(bpm, 600.0)), 0.0, true);
        let _ = self.events.send(EngineEvent::TrackChanged { index: None });
    }

    /// Play (also starts a song held for its song map, as Hybrid for now).
    pub fn play(&self) {
        self.stop_listening();
        *self.song_autoplay.lock() = None;
        let index = self.queue.lock().index;
        match index {
            Some(i) if self.player.state() == PlayState::Stopped => {
                self.play_index(i);
            }
            _ => self.player.play(),
        }
    }

    /// Pause the song, or stop listening to other apps.
    pub fn pause(&self) {
        if self.listener.on() {
            return self.stop_listening();
        }
        *self.song_autoplay.lock() = None;
        if self.player.state() == PlayState::Playing {
            self.player.pause();
        }
    }

    pub fn toggle(&self) {
        if self.listener.on() {
            return self.stop_listening();
        }
        match self.player.state() {
            PlayState::Playing => {
                *self.song_autoplay.lock() = None;
                self.player.pause();
            }
            PlayState::Paused => self.play(),
            PlayState::Stopped => {
                let idx = self.queue.lock().index.unwrap_or(0);
                self.play_index(idx);
            }
        }
    }

    pub fn next(&self) {
        let n = self.queue.lock().next(false);
        if let Some(n) = n {
            self.play_index(n);
        }
    }

    pub fn prev(&self) {
        // Restart the track unless we are at its very beginning.
        if self.status().position > 3.0 {
            self.seek(0.0);
            return;
        }
        let i = self.queue.lock().prev();
        self.play_index(i);
    }

    /// Play along with what other apps play. A song that's on is paused.
    pub fn listen(&self, s: ListenSettings) {
        if !self.listener.on() {
            *self.parked_at.lock() = self.status().position;
            // A song held for its song map must not start in the middle.
            *self.song_autoplay.lock() = None;
            // The song itself waits from the first sound on, which may be a
            // while if the chosen app isn't open.
            if self.player.state() == PlayState::Playing {
                self.player.pause();
            }
        }
        self.listener.listen(s);
    }

    /// Back to the songs: the one that was on is paused where it was.
    pub fn stop_listening(&self) {
        self.listener.stop();
    }

    pub fn listening(&self) -> bool {
        self.listener.on()
    }

    /// Seek within the current track (seconds from its start).
    pub fn seek(&self, secs: f64) {
        if self.listener.on() {
            return;
        }
        let start = {
            let mut q = self.queue.lock();
            if q.resume.is_some() {
                q.resume = Some(secs.max(0.0));
                return;
            }
            q.index.and_then(|i| q.tracks.get(i)).map_or(0.0, |t| t.start)
        };
        self.player.seek(start + secs.max(0.0));
    }

    pub fn current_path(&self) -> Option<PathBuf> {
        let q = self.queue.lock();
        q.index.and_then(|i| q.tracks.get(i)).map(|t| t.path.clone())
    }
}
