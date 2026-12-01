//! The engine as the app sees it: a queue of tracks, transport controls,
//! feel settings, analysis in the background, and status snapshots.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender};
use parking_lot::{Condvar, Mutex};
use serde::Serialize;

use crate::analysis::{Analysis, HAT, KICK, SNARE};
use crate::cache::AnalysisCache;
use crate::device::{DeviceCmd, DeviceManager, DeviceStatus};
use crate::feel::FeelParams;
use crate::library::Track;
use crate::player::{PlayState, Player};
use crate::song::{SongCache, SongMap};
use crate::source::LocalFileSource;

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum EngineEvent {
    TrackChanged {
        index: Option<usize>,
    },
    AnalysisProgress {
        path: PathBuf,
        progress: f32,
    },
    AnalysisReady {
        path: PathBuf,
        summary: AnalysisSummary,
    },
    AnalysisFailed {
        path: PathBuf,
        message: String,
    },
    PlaybackError {
        message: String,
    },
    /// Song map (stems + melody) build progress; stage is "decode",
    /// "separate" or "melody".
    SongProgress {
        path: PathBuf,
        stage: String,
        progress: f32,
    },
    SongReady {
        path: PathBuf,
        summary: SongSummary,
    },
    SongFailed {
        path: PathBuf,
        message: String,
    },
}

#[derive(Clone, Debug, Serialize)]
pub struct SongSummary {
    /// Fraction of the song where the voice sings.
    pub voiced: f32,
    pub notes: usize,
    /// Singing range (MIDI).
    pub low: f32,
    pub high: f32,
    pub drum_hits: usize,
    pub build_secs: f32,
    pub cached: bool,
}

impl SongSummary {
    fn of(m: &SongMap, cached: bool) -> SongSummary {
        SongSummary {
            voiced: m.melody.voiced_fraction(),
            notes: m.melody.notes.len(),
            low: m.melody.low,
            high: m.melody.high,
            drum_hits: m.drums.len(),
            build_secs: m.build_secs,
            cached,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct AnalysisSummary {
    pub tempo: f32,
    pub beats: usize,
    pub kicks: usize,
    pub snares: usize,
    pub hats: usize,
    pub drops: Vec<f64>,
    pub bass_loudness: f32,
    pub cached: bool,
}

impl AnalysisSummary {
    fn of(a: &Analysis, cached: bool) -> AnalysisSummary {
        let count = |k: u8| a.onsets.iter().filter(|o| o.is(k)).count();
        AnalysisSummary {
            tempo: a.tempo,
            beats: a.beats.len(),
            kicks: count(KICK),
            snares: count(SNARE),
            hats: count(HAT),
            drops: a.drops.clone(),
            bass_loudness: a.bass_loudness,
            cached,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Stats {
    pub music_underruns: u64,
    pub haptic_underruns: u64,
    pub music_callbacks: u64,
    pub haptic_callbacks: u64,
    pub sync_error_ms: f32,
    pub drift_ppm: f32,
    pub resyncs: u64,
    pub music_rate: u32,
    pub music_device: Option<String>,
    pub controller_stream: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct PlayerStatus {
    pub state: PlayState,
    /// Seconds into the current track (cue tracks start at 0).
    pub position: f64,
    pub duration: f64,
    pub index: Option<usize>,
    pub track: Option<Track>,
    pub volume: f32,
    pub offset_ms: f32,
    pub analysis: Option<AnalysisSummary>,
    pub analyzing: bool,
    /// The current track's song map, once built (Song mode).
    pub song: Option<SongSummary>,
    pub song_building: bool,
    /// The current track is held until its song map is ready.
    pub waiting_for_song: bool,
    pub stats: Stats,
}

/// One frame for the meters / visualiser.
#[derive(Clone, Copy, Debug, Serialize, Default)]
pub struct MeterFrame {
    pub out_l: f32,
    pub out_r: f32,
    pub sub: f32,
    pub bass: f32,
    pub kick: f32,
    pub music_l: f32,
    pub music_r: f32,
    pub limiter_db: f32,
    pub auto_gain_db: f32,
    /// Song mode layer levels.
    pub voice: f32,
    pub instrument: f32,
    pub drums: f32,
    /// Controller orientation (w, x, y, z) from its motion sensors.
    pub orient: [f32; 4],
    /// Held buttons (`Buttons::mask`, D-pad hat in bits 16..20), sticks
    /// (left x, y, right x, y in -1..1) and triggers (0..1).
    pub buttons: u32,
    pub sticks: [f32; 4],
    pub triggers: [f32; 2],
    /// Touchpad fingers (x0, y0, x1, y1 in 0..1 from the far left corner,
    /// -1 when not down).
    pub touch: [f32; 4],
    pub position: f64,
}

#[derive(Default)]
struct QueueState {
    tracks: Vec<Track>,
    index: Option<usize>,
    /// Where the next "add to queue" goes: right after the current track,
    /// then after the songs added since it started.
    next_insert: Option<usize>,
}

/// Finished analyses by file path, with whether they came from the cache.
type Results = Arc<Mutex<HashMap<PathBuf, (Arc<Analysis>, bool)>>>;
/// Finished song maps by file path, with whether they came from the cache.
type Songs = Arc<Mutex<HashMap<PathBuf, (Arc<SongMap>, bool)>>>;

struct AnalysisJobs {
    queue: Mutex<VecDeque<PathBuf>>,
    cv: Condvar,
}

pub struct Engine {
    pub player: Player,
    pub device: DeviceManager,
    cache: Arc<AnalysisCache>,
    queue: Arc<Mutex<QueueState>>,
    results: Results,
    jobs: Arc<AnalysisJobs>,
    running_job: Arc<Mutex<Option<PathBuf>>>,
    events: Sender<EngineEvent>,
    events_rx: Receiver<EngineEvent>,
    songs: Songs,
    song_cache: Arc<SongCache>,
    song_jobs: Arc<AnalysisJobs>,
    song_running: Arc<Mutex<Option<PathBuf>>>,
    /// Raised to stop the build that's running (the song was left).
    song_cancel: Arc<std::sync::atomic::AtomicBool>,
    /// A song held paused until its song map is ready; it starts by itself.
    song_autoplay: Mutex<Option<PathBuf>>,
    /// Folder holding the stem separation model.
    pub models_dir: PathBuf,
}

impl Engine {
    pub fn new(cache_dir: impl Into<PathBuf>) -> anyhow::Result<Arc<Engine>> {
        let player = Player::new()?;
        let device = DeviceManager::start(player.shared.clone(), player.haptic.clone());
        let (events, events_rx) = crossbeam_channel::unbounded();
        let cache_dir = cache_dir.into();
        let engine = Arc::new(Engine {
            player,
            device,
            song_cache: Arc::new(SongCache::new(cache_dir.clone())),
            cache: Arc::new(AnalysisCache::new(cache_dir)),
            queue: Arc::new(Mutex::new(QueueState::default())),
            results: Arc::new(Mutex::new(HashMap::new())),
            jobs: Arc::new(AnalysisJobs {
                queue: Mutex::new(VecDeque::new()),
                cv: Condvar::new(),
            }),
            running_job: Arc::new(Mutex::new(None)),
            events,
            events_rx,
            songs: Arc::new(Mutex::new(HashMap::new())),
            song_jobs: Arc::new(AnalysisJobs {
                queue: Mutex::new(VecDeque::new()),
                cv: Condvar::new(),
            }),
            song_running: Arc::new(Mutex::new(None)),
            song_cancel: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            song_autoplay: Mutex::new(None),
            #[cfg(feature = "stems")]
            models_dir: crate::song::models::default_dir(),
            #[cfg(not(feature = "stems"))]
            models_dir: PathBuf::new(),
        });
        Engine::spawn_analysis_worker(&engine);
        Engine::spawn_song_worker(&engine);
        Engine::spawn_watcher(&engine);
        Ok(engine)
    }

    /// Engine events for the UI (track changes, analysis progress, errors).
    pub fn events(&self) -> Receiver<EngineEvent> {
        self.events_rx.clone()
    }

    fn spawn_analysis_worker(this: &Arc<Engine>) {
        let weak = Arc::downgrade(this);
        let jobs = this.jobs.clone();
        std::thread::Builder::new()
            .name("analysis".into())
            .spawn(move || {
                loop {
                    let path = {
                        let mut q = jobs.queue.lock();
                        while q.is_empty() {
                            jobs.cv.wait_for(&mut q, Duration::from_millis(500));
                            if weak.strong_count() == 0 {
                                return;
                            }
                        }
                        q.pop_front().unwrap()
                    };
                    let Some(eng) = weak.upgrade() else { return };
                    if eng.results.lock().contains_key(&path) {
                        continue;
                    }
                    *eng.running_job.lock() = Some(path.clone());
                    let ev = eng.events.clone();
                    let p2 = path.clone();
                    let res = eng.cache.get_or_analyze(&path, |p| {
                        let _ = ev.send(EngineEvent::AnalysisProgress {
                            path: p2.clone(),
                            progress: p,
                        });
                    });
                    *eng.running_job.lock() = None;
                    match res {
                        Ok((_, a, cached)) => {
                            let summary = AnalysisSummary::of(&a, cached);
                            let a = Arc::new(a);
                            eng.results.lock().insert(path.clone(), (a.clone(), cached));
                            if eng.current_path().as_deref() == Some(path.as_path()) {
                                eng.player.set_analysis(Some(a));
                            }
                            let _ = eng
                                .events
                                .send(EngineEvent::AnalysisReady { path, summary });
                        }
                        Err(e) => {
                            let _ = eng.events.send(EngineEvent::AnalysisFailed {
                                path,
                                message: e.to_string(),
                            });
                        }
                    }
                }
            })
            .expect("spawn analysis worker");
    }

    /// Builds song maps (stem separation + melody) one at a time. Slow
    /// (about a third of the song's length on an M3), so only the current
    /// and next track are queued, and only while Song mode is on.
    fn spawn_song_worker(this: &Arc<Engine>) {
        let weak = Arc::downgrade(this);
        let jobs = this.song_jobs.clone();
        std::thread::Builder::new()
            .name("song-map".into())
            .spawn(move || {
                loop {
                    let path = {
                        let mut q = jobs.queue.lock();
                        while q.is_empty() {
                            jobs.cv.wait_for(&mut q, Duration::from_millis(500));
                            if weak.strong_count() == 0 {
                                return;
                            }
                        }
                        q.pop_front().unwrap()
                    };
                    let Some(eng) = weak.upgrade() else { return };
                    if eng.songs.lock().contains_key(&path) {
                        continue;
                    }
                    eng.song_cancel.store(false, Ordering::Relaxed);
                    *eng.song_running.lock() = Some(path.clone());
                    let res = eng.load_or_build_song(&path);
                    *eng.song_running.lock() = None;
                    #[cfg(feature = "stems")]
                    if res
                        .as_ref()
                        .err()
                        .is_some_and(|e| e.downcast_ref::<crate::song::stems::Cancelled>().is_some())
                    {
                        // Left for another song; it'll be built when played again.
                        continue;
                    }
                    match res {
                        Ok((m, cached)) => {
                            let summary = SongSummary::of(&m, cached);
                            let m = Arc::new(m);
                            eng.songs.lock().insert(path.clone(), (m.clone(), cached));
                            if eng.current_path().as_deref() == Some(path.as_path()) {
                                eng.player.set_song(Some(m));
                            }
                            eng.release_autoplay(&path);
                            let _ = eng.events.send(EngineEvent::SongReady { path, summary });
                        }
                        Err(e) => {
                            // Don't leave a held song stuck: play it anyway.
                            eng.release_autoplay(&path);
                            let _ = eng.events.send(EngineEvent::SongFailed {
                                path,
                                message: e.to_string(),
                            });
                        }
                    }
                }
            })
            .expect("spawn song worker");
    }

    fn load_or_build_song(&self, path: &Path) -> anyhow::Result<(SongMap, bool)> {
        let key = crate::cache::file_key(path)?;
        if let Some(m) = self.song_cache.load(&key) {
            return Ok((m, true));
        }
        #[cfg(feature = "stems")]
        {
            use crate::song::models::{HTDEMUCS, installed};
            use crate::song::stems::{Backend, Separator};
            let model = installed(&self.models_dir, &HTDEMUCS).ok_or_else(|| {
                anyhow::anyhow!("the stem separation model isn't downloaded yet")
            })?;
            let mut sep = Separator::load(&model, Backend::Cpu)?;
            sep.cancel = Some(self.song_cancel.clone());
            let ev = self.events.clone();
            let p2 = path.to_path_buf();
            let mut last = 0.0f32;
            let m = crate::song::build(path, &mut sep, |stage, p| {
                if (p - last).abs() > 0.02 || p >= 1.0 {
                    last = p;
                    let _ = ev.send(EngineEvent::SongProgress {
                        path: p2.clone(),
                        stage: stage.to_string(),
                        progress: p,
                    });
                }
            })?;
            if let Err(e) = self.song_cache.store(&key, &m) {
                log::warn!("could not cache song map: {e}");
            }
            Ok((m, false))
        }
        #[cfg(not(feature = "stems"))]
        anyhow::bail!("this build has no stem separation")
    }

    /// Start the song that was held for its song map, if it's this one and
    /// still the current track.
    fn release_autoplay(&self, path: &Path) {
        let mut held = self.song_autoplay.lock();
        if held.as_deref() == Some(path) {
            *held = None;
            if self.current_path().as_deref() == Some(path) {
                self.player.play();
            }
        }
    }

    /// Whether the current track is held until its song map is ready.
    pub fn waiting_for_song(&self) -> bool {
        self.song_autoplay.lock().is_some()
    }

    /// Should a song that's about to start wait for its song map?
    fn should_wait_for_song(&self, path: &Path) -> bool {
        let p = self.player.params();
        if p.mode != crate::feel::FeelMode::Song || !p.song.wait_until_ready || self.song_for(path).is_some() {
            return false;
        }
        #[cfg(feature = "stems")]
        {
            // Without the model nothing will be built: don't hold.
            crate::song::models::installed(&self.models_dir, &crate::song::models::HTDEMUCS).is_some()
        }
        #[cfg(not(feature = "stems"))]
        false
    }

    fn song_soon(&self, path: &Path, front: bool) {
        if self.songs.lock().contains_key(path) {
            return;
        }
        let mut q = self.song_jobs.queue.lock();
        q.retain(|p| p != path);
        if front {
            q.push_front(path.to_path_buf());
        } else {
            q.push_back(path.to_path_buf());
        }
        self.song_jobs.cv.notify_one();
    }

    pub fn song_for(&self, path: &Path) -> Option<Arc<SongMap>> {
        self.songs.lock().get(path).map(|(m, _)| m.clone())
    }

    /// Hand the current track's song map to the player, or queue it (and
    /// the next track's) when Song mode is on. Call again to retry after a
    /// failure (for example once the model has been downloaded).
    pub fn prepare_song(&self) {
        let (cur, next) = {
            let q = self.queue.lock();
            let cur = q.index.and_then(|i| q.tracks.get(i)).map(|t| t.path.clone());
            let next = q
                .index
                .and_then(|i| q.tracks.get(i + 1))
                .map(|t| t.path.clone());
            (cur, next)
        };
        let Some(cur) = cur else { return };
        // A build for a song that isn't playing any more gives way.
        if self
            .song_running
            .lock()
            .as_ref()
            .is_some_and(|running| running != &cur)
        {
            self.song_cancel.store(true, Ordering::Relaxed);
        }
        if let Some(m) = self.song_for(&cur) {
            self.player.set_song(Some(m));
        }
        if self.player.params().mode != crate::feel::FeelMode::Song {
            return;
        }
        self.song_soon(&cur, true);
        if let Some(n) = next {
            self.song_soon(&n, false);
        }
    }

    /// Advances the queue when a track ends.
    fn spawn_watcher(this: &Arc<Engine>) {
        let weak = Arc::downgrade(this);
        std::thread::Builder::new()
            .name("queue-watch".into())
            .spawn(move || {
                loop {
                    std::thread::sleep(Duration::from_millis(100));
                    let Some(eng) = weak.upgrade() else { return };
                    if eng.player.shared.ended() && eng.player.state() == PlayState::Playing {
                        let next = {
                            let q = eng.queue.lock();
                            q.index.map(|i| i + 1).filter(|&n| n < q.tracks.len())
                        };
                        match next {
                            Some(n) => eng.play_index(n),
                            None => {
                                eng.player.pause();
                                eng.player.seek(0.0);
                            }
                        }
                        // Wait for the flush so we don't advance twice.
                        std::thread::sleep(Duration::from_millis(400));
                    }
                }
            })
            .expect("spawn watcher");
    }

    fn analyze_soon(&self, path: &Path, front: bool) {
        if self.results.lock().contains_key(path) {
            return;
        }
        let mut q = self.jobs.queue.lock();
        q.retain(|p| p != path);
        if front {
            q.push_front(path.to_path_buf());
        } else {
            q.push_back(path.to_path_buf());
        }
        self.jobs.cv.notify_one();
    }

    fn current_path(&self) -> Option<PathBuf> {
        let q = self.queue.lock();
        q.index
            .and_then(|i| q.tracks.get(i))
            .map(|t| t.path.clone())
    }

    pub fn cache(&self) -> &AnalysisCache {
        &self.cache
    }

    pub fn analysis_for(&self, path: &Path) -> Option<Arc<Analysis>> {
        self.results.lock().get(path).map(|(a, _)| a.clone())
    }

    // ---- queue -----------------------------------------------------------

    pub fn set_queue(&self, tracks: Vec<Track>, start: Option<usize>) {
        {
            let mut q = self.queue.lock();
            q.tracks = tracks;
            q.index = None;
            q.next_insert = None;
        }
        let paths: Vec<PathBuf> = self
            .queue
            .lock()
            .tracks
            .iter()
            .map(|t| t.path.clone())
            .collect();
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
        {
            let mut q = self.queue.lock();
            let len = q.tracks.len();
            let at = q
                .next_insert
                .unwrap_or_else(|| q.index.map_or(len, |i| i + 1))
                .min(len);
            let n = tracks.len();
            q.tracks.splice(at..at, tracks);
            q.next_insert = Some(at + n);
        }
        for p in &paths {
            self.analyze_soon(p, false);
        }
    }

    pub fn queue(&self) -> (Vec<Track>, Option<usize>) {
        let q = self.queue.lock();
        (q.tracks.clone(), q.index)
    }

    pub fn remove_from_queue(&self, index: usize) {
        let mut q = self.queue.lock();
        if index < q.tracks.len() {
            q.tracks.remove(index);
            q.index = match q.index {
                Some(i) if i == index => None,
                Some(i) if i > index => Some(i - 1),
                other => other,
            };
            q.next_insert = match q.next_insert {
                Some(n) if n > index => Some(n - 1),
                other => other,
            };
        }
    }

    pub fn play_index(&self, index: usize) {
        let track = {
            let mut q = self.queue.lock();
            let Some(t) = q.tracks.get(index).cloned() else {
                return;
            };
            q.index = Some(index);
            q.next_insert = None;
            t
        };
        if let Some(e) = &track.error {
            let _ = self.events.send(EngineEvent::PlaybackError {
                message: format!("{}: {e}", track.title),
            });
            return;
        }
        match LocalFileSource::open_range(&track.path, track.start, track.end) {
            Ok(src) => {
                let wait = self.should_wait_for_song(&track.path);
                *self.song_autoplay.lock() = wait.then(|| track.path.clone());
                self.player.load(Box::new(src), track.start, !wait);
                if let Some(a) = self.analysis_for(&track.path) {
                    self.player.set_analysis(Some(a));
                } else {
                    self.analyze_soon(&track.path, true);
                }
                self.prepare_song();
                let _ = self
                    .events
                    .send(EngineEvent::TrackChanged { index: Some(index) });
            }
            Err(e) => {
                let _ = self.events.send(EngineEvent::PlaybackError {
                    message: format!("{}: {e}", track.title),
                });
            }
        }
    }

    /// Play a click track (for latency calibration) outside the queue.
    pub fn play_click_track(&self, bpm: f64) {
        self.queue.lock().index = None;
        self.player.load(
            Box::new(crate::source::ClickSource::new(bpm, 600.0)),
            0.0,
            true,
        );
        let _ = self.events.send(EngineEvent::TrackChanged { index: None });
    }

    /// Play (also starts a song held for its song map, as Hybrid for now).
    pub fn play(&self) {
        *self.song_autoplay.lock() = None;
        self.player.play();
    }

    pub fn toggle(&self) {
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
        let n = {
            let q = self.queue.lock();
            q.index.map_or(0, |i| i + 1)
        };
        if n < self.queue.lock().tracks.len() {
            self.play_index(n);
        }
    }

    pub fn prev(&self) {
        // Restart the track unless we are at its very beginning.
        if self.status().position > 3.0 {
            self.seek(0.0);
            return;
        }
        let i = self.queue.lock().index.unwrap_or(0);
        self.play_index(i.saturating_sub(1));
    }

    /// Seek within the current track (seconds from its start).
    pub fn seek(&self, secs: f64) {
        let start = {
            let q = self.queue.lock();
            q.index
                .and_then(|i| q.tracks.get(i))
                .map_or(0.0, |t| t.start)
        };
        self.player.seek(start + secs.max(0.0));
    }

    // ---- settings --------------------------------------------------------

    pub fn set_params(&self, p: FeelParams) {
        let was_song = self.player.params().mode == crate::feel::FeelMode::Song;
        self.player.set_params(p);
        if p.mode == crate::feel::FeelMode::Song && !was_song {
            self.prepare_song();
        }
    }

    pub fn params(&self) -> FeelParams {
        self.player.params()
    }

    pub fn set_volume(&self, v: f32) {
        self.player.shared.volume.set(v.clamp(0.0, 1.0));
    }

    pub fn set_offset_ms(&self, ms: f32) {
        self.player.shared.offset_ms.set(ms.clamp(-500.0, 500.0));
    }

    pub fn device_cmd(&self, c: DeviceCmd) {
        self.device.send(c);
    }

    pub fn device_status(&self) -> DeviceStatus {
        self.device.status()
    }

    // ---- snapshots -------------------------------------------------------

    pub fn status(&self) -> PlayerStatus {
        let sh = &self.player.shared;
        let (track, index) = {
            let q = self.queue.lock();
            (q.index.and_then(|i| q.tracks.get(i)).cloned(), q.index)
        };
        let start = track.as_ref().map_or(0.0, |t| t.start);
        let duration = track
            .as_ref()
            .and_then(|t| t.duration)
            .unwrap_or_else(|| sh.duration.get() - start);
        let position = (self.player.position() - start).clamp(0.0, duration.max(0.0));
        let analysis = track.as_ref().and_then(|t| {
            self.results
                .lock()
                .get(&t.path)
                .map(|(a, c)| AnalysisSummary::of(a, *c))
        });
        let analyzing = track
            .as_ref()
            .is_some_and(|t| self.running_job.lock().as_deref() == Some(t.path.as_path()));
        let song = track.as_ref().and_then(|t| {
            self.songs
                .lock()
                .get(&t.path)
                .map(|(m, c)| SongSummary::of(m, *c))
        });
        let song_building = track
            .as_ref()
            .is_some_and(|t| self.song_running.lock().as_deref() == Some(t.path.as_path()));
        let st = &sh.stats;
        PlayerStatus {
            state: self.player.state(),
            position,
            duration,
            index,
            track,
            volume: sh.volume.get(),
            offset_ms: sh.offset_ms.get(),
            analysis,
            analyzing,
            song,
            song_building,
            waiting_for_song: self.waiting_for_song(),
            stats: Stats {
                music_underruns: st.music_underruns.load(Ordering::Relaxed),
                haptic_underruns: st.haptic_underruns.load(Ordering::Relaxed),
                music_callbacks: st.music_callbacks.load(Ordering::Relaxed),
                haptic_callbacks: st.haptic_callbacks.load(Ordering::Relaxed),
                sync_error_ms: st.sync_error_ms.get(),
                drift_ppm: st.drift_ppm.get(),
                resyncs: st.resyncs.load(Ordering::Relaxed),
                music_rate: sh.music_rate.load(Ordering::Relaxed),
                music_device: self.player.music_device_name().map(str::to_owned),
                controller_stream: sh.controller_active.load(Ordering::Relaxed),
            },
        }
    }

    pub fn meters(&self) -> MeterFrame {
        let m = &self.player.shared.meters;
        MeterFrame {
            out_l: m.out_l.get(),
            out_r: m.out_r.get(),
            sub: m.sub.get(),
            bass: m.bass.get(),
            kick: m.kick.get(),
            music_l: m.music_l.get(),
            music_r: m.music_r.get(),
            limiter_db: m.limiter_db.get(),
            auto_gain_db: m.auto_gain_db.get(),
            voice: m.voice.get(),
            instrument: m.instrument.get(),
            drums: m.drums.get(),
            orient: [m.orient_w.get(), m.orient_x.get(), m.orient_y.get(), m.orient_z.get()],
            buttons: m.buttons.load(std::sync::atomic::Ordering::Relaxed),
            sticks: std::array::from_fn(|i| m.sticks[i].get()),
            triggers: [m.triggers[0].get(), m.triggers[1].get()],
            touch: std::array::from_fn(|i| m.touch[i].get()),
            position: self.player.position(),
        }
    }
}
