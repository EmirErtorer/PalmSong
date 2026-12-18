//! The engine as the app sees it: a queue of tracks, transport controls,
//! feel settings, analysis in the background, and status snapshots.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender};
use parking_lot::{Condvar, Mutex};
use serde::Serialize;

use crate::analysis::{Analysis, HAT, KICK, SNARE};
use crate::cache::AnalysisCache;
use crate::device::{DeviceCmd, DeviceManager, DeviceStatus};
use crate::feel::FeelParams;
use crate::library::Track;
use crate::listen::{ListenSettings, ListenState, ListenStatus, Listener};
use crate::player::{PlayState, Player};
use crate::prepare::{FileKeys, Job, Outcome, Plan, PrepareStatus};
use crate::queue::{Queue, Repeat, Saved};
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
    /// "separate", "melody" or "instrument", progress is the whole song's.
    SongProgress {
        path: PathBuf,
        stage: String,
        progress: f32,
    },
    /// PalmSong wrote lyrics for this song.
    LyricsReady {
        path: PathBuf,
    },
    SongReady {
        path: PathBuf,
        /// Missing for songs prepared in the background, which aren't loaded.
        summary: Option<SongSummary>,
    },
    SongFailed {
        path: PathBuf,
        message: String,
    },
    /// What's being prepared changed (a song began or ended, the background
    /// list was started, stopped or held back).
    Prepare {
        status: PrepareStatus,
    },
}

/// A song map was built but couldn't be written to disk.
#[derive(Debug)]
struct CannotSave {
    why: std::io::Error,
    map: Box<SongMap>,
}

impl std::fmt::Display for CannotSave {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "prepared songs can't be saved: {}", self.why)
    }
}

impl std::error::Error for CannotSave {}

#[derive(Debug)]
struct NoModel;

impl std::fmt::Display for NoModel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the stem separation model isn't downloaded yet")
    }
}

impl std::error::Error for NoModel {}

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
    /// Gain from loudness levelling for this song (1 = none).
    pub level: f32,
    pub offset_ms: f32,
    /// How fast the song plays (1 = as it is).
    pub speed: f64,
    pub analysis: Option<AnalysisSummary>,
    pub analyzing: bool,
    /// The current track's song map, once built (Song mode).
    pub song: Option<SongSummary>,
    pub song_building: bool,
    /// The current track is held until its song map is ready.
    pub waiting_for_song: bool,
    /// Playing along with other apps; `None` when it's off.
    pub listening: Option<ListenStatus>,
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

/// Finished analyses by file path, with whether they came from the cache.
type Results = Arc<Mutex<HashMap<PathBuf, (Arc<Analysis>, bool)>>>;
/// Finished song maps by file path, with whether they came from the cache.
type Songs = Arc<Mutex<HashMap<PathBuf, (Arc<SongMap>, bool)>>>;

/// Song maps to build: the plan, and the bell that wakes the builder.
struct SongJobs {
    plan: Mutex<Plan>,
    cv: Condvar,
}

/// The song being played and the one after it, for the loader. Only the
/// latest request counts.
#[derive(Default)]
struct SongRequest {
    latest: Mutex<Option<(PathBuf, Option<PathBuf>)>>,
    cv: Condvar,
}

struct AnalysisJobs {
    queue: Mutex<VecDeque<PathBuf>>,
    cv: Condvar,
}

pub struct Engine {
    pub player: Arc<Player>,
    listener: Listener,
    /// Where the song was when listening began.
    parked_at: Mutex<f64>,
    pub device: DeviceManager,
    cache: Arc<AnalysisCache>,
    queue: Arc<Mutex<Queue>>,
    /// The queue while a game or a calibration has the player.
    held: Mutex<Option<Queue>>,
    results: Results,
    jobs: Arc<AnalysisJobs>,
    running_job: Arc<Mutex<Option<PathBuf>>>,
    events: Sender<EngineEvent>,
    events_rx: Receiver<EngineEvent>,
    songs: Songs,
    song_cache: Arc<SongCache>,
    file_keys: Arc<FileKeys>,
    song_jobs: Arc<SongJobs>,
    song_request: Arc<SongRequest>,
    /// A song held paused until its song map is ready; it starts by itself.
    song_autoplay: Mutex<Option<PathBuf>>,
    /// Folder holding the stem separation model.
    pub models_dir: PathBuf,
    /// The model that splits songs for Song mode.
    #[cfg(feature = "stems")]
    separation: Mutex<crate::song::models::Model>,
    /// The model that writes lyrics for songs without any; None: off.
    #[cfg(feature = "whisper")]
    lyrics_model: Mutex<Option<crate::song::whisper::LyricsModel>>,
    /// The language to translate lyrics to, if any.
    translate_to: Mutex<Option<String>>,
    /// What's known about each song from work done (see facts.rs).
    facts: crate::facts::FactsStore,
}

impl Engine {
    pub fn new(cache_dir: impl Into<PathBuf>) -> anyhow::Result<Arc<Engine>> {
        let player = Arc::new(Player::new()?);
        let device = DeviceManager::start(player.shared.clone(), player.haptic.clone());
        let (events, events_rx) = crossbeam_channel::unbounded();
        let cache_dir = cache_dir.into();
        let engine = Arc::new(Engine {
            listener: Listener::start(player.clone()),
            parked_at: Mutex::new(0.0),
            player,
            device,
            facts: crate::facts::FactsStore::load(cache_dir.join("facts.bin")),
            song_cache: Arc::new(SongCache::new(cache_dir.clone())),
            file_keys: Arc::new(FileKeys::load(cache_dir.join("file-keys.bin"))),
            cache: Arc::new(AnalysisCache::new(cache_dir)),
            queue: Arc::new(Mutex::new(Queue::default())),
            held: Mutex::new(None),
            results: Arc::new(Mutex::new(HashMap::new())),
            jobs: Arc::new(AnalysisJobs {
                queue: Mutex::new(VecDeque::new()),
                cv: Condvar::new(),
            }),
            running_job: Arc::new(Mutex::new(None)),
            events,
            events_rx,
            songs: Arc::new(Mutex::new(HashMap::new())),
            song_jobs: Arc::new(SongJobs {
                plan: Mutex::new(Plan::default()),
                cv: Condvar::new(),
            }),
            song_request: Arc::new(SongRequest::default()),
            song_autoplay: Mutex::new(None),
            #[cfg(feature = "stems")]
            models_dir: crate::song::models::default_dir(),
            #[cfg(not(feature = "stems"))]
            models_dir: PathBuf::new(),
            #[cfg(feature = "stems")]
            separation: Mutex::new(Default::default()),
            #[cfg(feature = "whisper")]
            lyrics_model: Mutex::new(None),
            translate_to: Mutex::new(None),
        });
        Engine::spawn_analysis_worker(&engine);
        Engine::spawn_song_loader(&engine);
        Engine::spawn_song_builder(&engine);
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

    /// Fetches the song maps the player wants. Prepared ones come straight
    /// from disk, even while another song is being built; the rest go to the
    /// builder.
    fn spawn_song_loader(this: &Arc<Engine>) {
        let weak = Arc::downgrade(this);
        let request = this.song_request.clone();
        std::thread::Builder::new()
            .name("song-load".into())
            .spawn(move || {
                loop {
                    let (current, next) = {
                        let mut r = request.latest.lock();
                        loop {
                            if let Some(r) = r.take() {
                                break r;
                            }
                            request.cv.wait_for(&mut r, Duration::from_millis(500));
                            if weak.strong_count() == 0 {
                                return;
                            }
                        }
                    };
                    let Some(eng) = weak.upgrade() else { return };
                    let mut missing = Vec::new();
                    for path in std::iter::once(current.clone()).chain(next) {
                        if eng.song_for(&path).is_some() || missing.contains(&path) {
                            continue;
                        }
                        let stored = eng.song_key(&path).ok().and_then(|k| eng.song_cache.load(&k));
                        match stored {
                            Some(m) => eng.song_arrived(&path, m, true),
                            // Build it (or say what's wrong with it).
                            None => missing.push(path),
                        }
                    }
                    // The song may have changed while reading: that request
                    // is already waiting, and decides.
                    let latest = request.latest.lock();
                    if latest.is_none()
                        && eng.player.params().mode == crate::feel::FeelMode::Song
                        && eng.current_path().as_deref() == Some(current.as_path())
                    {
                        eng.song_jobs.plan.lock().want(&missing, &current);
                        eng.song_jobs.cv.notify_one();
                    }
                    drop(latest);
                    eng.send_prepare_status();
                }
            })
            .expect("spawn song loader");
    }

    /// Builds song maps (stem separation + melody) one at a time: the song
    /// being played and the next one in Song mode, then the background list.
    /// Slow (about a third of the song's length on an M3).
    fn spawn_song_builder(this: &Arc<Engine>) {
        let weak = Arc::downgrade(this);
        let jobs = this.song_jobs.clone();
        std::thread::Builder::new()
            .name("song-map".into())
            .spawn(move || {
                let mut awake = None;
                let mut power_checked: Option<Instant> = None;
                loop {
                    let active = jobs.plan.lock().active();
                    if !active {
                        (awake, power_checked) = (None, None);
                    } else if power_checked.is_none_or(|t| t.elapsed() > Duration::from_secs(10)) {
                        power_checked = Some(Instant::now());
                        let low = crate::power::battery_low();
                        let changed = jobs.plan.lock().set_paused(low);
                        if awake.is_none() {
                            awake = crate::power::KeepAwake::start();
                        }
                        if changed && let Some(eng) = weak.upgrade() {
                            eng.send_prepare_status();
                        }
                    }
                    let job = {
                        let mut plan = jobs.plan.lock();
                        match plan.take() {
                            Some(j) => j,
                            None => {
                                jobs.cv.wait_for(&mut plan, Duration::from_millis(500));
                                if weak.strong_count() == 0 {
                                    return;
                                }
                                continue;
                            }
                        }
                    };
                    let Some(eng) = weak.upgrade() else { return };
                    eng.send_prepare_status();
                    eng.build_job(job);
                    eng.send_prepare_status();
                }
            })
            .expect("spawn song builder");
    }

    fn build_job(&self, job: Job) {
        let path = job.path.clone();
        #[cfg(feature = "stems")]
        let model = self.separation();
        // A panic on one odd file must not end preparing for good.
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.build_song(&job)))
            .unwrap_or_else(|_| Err(anyhow::anyhow!("something in this file can't be handled")));
        let finish = |o| self.song_jobs.plan.lock().finish(o);
        #[cfg(feature = "stems")]
        if model != self.separation() && res.is_ok() {
            // Built with the model that was chosen before: it's kept on
            // disk for that model, and this song is wanted with the new one.
            finish(Outcome::Ready { pace: None });
            self.prepare_song();
            return;
        }
        match res {
            Ok(built) => {
                let pace = built
                    .as_ref()
                    .filter(|m| m.duration > 1.0)
                    .map(|m| m.build_secs / m.duration as f32);
                let wanted = finish(Outcome::Ready { pace });
                // Background songs stay on disk until they're played.
                if wanted || self.current_path().as_deref() == Some(path.as_path()) {
                    let cached = built.is_none();
                    let map = built.or_else(|| {
                        let key = self.song_key(&path).ok()?;
                        self.song_cache.load(&key)
                    });
                    if let Some(m) = map {
                        return self.song_arrived(&path, m, cached);
                    }
                    self.release_autoplay(&path);
                }
                let _ = self.events.send(EngineEvent::SongReady { path, summary: None });
            }
            #[cfg(feature = "stems")]
            Err(e) if e.is::<crate::song::stems::Cancelled>() => {
                finish(Outcome::Cancelled);
            }
            Err(e) => {
                let message = e.to_string();
                if let Some(CannotSave { map, .. }) = e.downcast_ref::<CannotSave>() {
                    // The song itself is fine: use it now, but a long list
                    // of songs that can't be kept would be wasted work.
                    let wanted = finish(Outcome::Fatal(message));
                    if wanted || self.current_path().as_deref() == Some(path.as_path()) {
                        self.song_arrived(&path, (**map).clone(), false);
                    }
                    return;
                }
                if e.is::<NoModel>() {
                    finish(Outcome::Fatal(message.clone()));
                    if job.background {
                        return;
                    }
                } else {
                    finish(Outcome::Failed);
                }
                // Don't leave a held song stuck: play it anyway.
                self.release_autoplay(&path);
                let _ = self.events.send(EngineEvent::SongFailed { path, message });
            }
        }
    }

    /// Build a song's map and store it. None: it was stored already. When
    /// lyrics are to be written for it, that happens after the split, with
    /// the separation model unloaded.
    fn build_song(&self, job: &Job) -> anyhow::Result<Option<SongMap>> {
        let path = &job.path;
        let key = self.song_key(path)?;
        #[cfg(feature = "whisper")]
        let write = self.lyrics_wanted(path, &key);
        #[cfg(not(feature = "whisper"))]
        let write: Option<()> = None;
        let stored = self.song_cache.has(&key) && (job.background || self.song_cache.load(&key).is_some());
        if stored && write.is_none() {
            #[cfg(feature = "stems")]
            if self.print_wanted(path, &key) {
                lyrics_step(self.add_print(job, &key), path, "telling the singers apart")?;
            }
            #[cfg(feature = "translate")]
            if let Some(to) = self.translation_wanted(path, &key) {
                let r = self.translate_song(job, &key, &to, |p| {
                    let _ = self.events.send(EngineEvent::SongProgress {
                        path: path.clone(),
                        stage: "translate".into(),
                        progress: p,
                    });
                });
                lyrics_step(r, path, "translating lyrics")?;
            }
            return Ok(None);
        }
        #[cfg(feature = "stems")]
        {
            use crate::song::stems::{Backend, Separator};
            let model = self.separation();
            if !model.installed(&self.models_dir) {
                return Err(NoModel.into());
            }
            let mut sep = if job.background {
                Separator::load_background(&self.models_dir, model, Backend::Cpu)?
            } else {
                Separator::load(&self.models_dir, model, Backend::Cpu)?
            };
            sep.cancel = Some(job.cancel.clone());
            // Writing lyrics and translating them take the last part of the bar.
            #[cfg(feature = "translate")]
            let end = if self.translation_target().is_some() { 0.95 } else { 1.0 };
            #[cfg(not(feature = "translate"))]
            let end = 1.0;
            let share = if write.is_some() { 0.85 * end } else { end };
            let mut last = -1.0f32;
            let mut send = |p: f32, stage: &str| {
                if p - last >= 0.01 || p >= 1.0 {
                    last = p;
                    let _ = self.events.send(EngineEvent::SongProgress {
                        path: path.clone(),
                        stage: stage.to_string(),
                        progress: p,
                    });
                }
            };
            let (m, voice) = crate::song::build_with_voice(path, &mut sep, write.is_some(), |stage, p| {
                send(share * crate::prepare::overall(stage, p, model.split_share()), stage)
            })?;
            drop(sep);
            // Kept even when the map can't be: it's small and stands alone.
            if let Err(e) = self.song_cache.store_print(&key, &voice.print) {
                log::warn!("voice print of {}: {e}", path.display());
            }
            #[cfg(not(feature = "whisper"))]
            let _ = voice;
            #[cfg(feature = "whisper")]
            if let (Some(lm), Some(voice)) = (write, voice.audio) {
                let r = self.write_lyrics(job, &key, lm, &m, &voice, |p| send(share + (end - share) * p, "lyrics"));
                lyrics_step(r, path, "writing lyrics")?;
            }
            #[cfg(feature = "translate")]
            if let Some(to) = self.translation_wanted(path, &key) {
                let r = self.translate_song(job, &key, &to, |p| send(end + (1.0 - end) * p, "translate"));
                lyrics_step(r, path, "translating lyrics")?;
            }
            if stored {
                return Ok(None);
            }
            match self.song_cache.store(&key, &m) {
                Ok(()) => Ok(Some(m)),
                Err(why) => Err(CannotSave { why, map: Box::new(m) }.into()),
            }
        }
        #[cfg(not(feature = "stems"))]
        anyhow::bail!("this build has no stem separation")
    }

    /// Whether a prepared song has no voice print to tell its singers apart
    /// by: it was prepared before they were kept, and has words that don't
    /// name who sings them.
    #[cfg(feature = "stems")]
    pub fn print_wanted(&self, path: &Path, key: &str) -> bool {
        if self.song_cache.has_print(key) || !self.song_cache.has(key) || !self.separation().installed(&self.models_dir) {
            return false;
        }
        let Ok(tags) = crate::decode::FileDecoder::open(path).map(|d| d.tags) else { return false };
        let Some(mut l) = crate::lyrics::find(path, tags.lyrics.as_deref(), None, self.song_cache.load_lyrics(key), 0.0) else { return false };
        crate::voices::label(&mut l, None, None, 2);
        !l.lines.is_empty() && l.voices.is_empty() && !l.singers_set
    }

    /// Makes the voice print of a prepared song.
    #[cfg(feature = "stems")]
    fn add_print(&self, job: &Job, key: &str) -> anyhow::Result<()> {
        use crate::song::stems::{Backend, Separator};
        let mut sep = Separator::load_background(&self.models_dir, self.separation(), Backend::Cpu)?;
        sep.cancel = Some(job.cancel.clone());
        let mut last = -1.0f32;
        let print = crate::song::voice_print(&job.path, &mut sep, |p| {
            if p - last >= 0.01 || p >= 1.0 {
                last = p;
                let _ = self.events.send(EngineEvent::SongProgress {
                    path: job.path.clone(),
                    stage: "singers".into(),
                    progress: p,
                });
            }
        })?;
        self.song_cache.store_print(key, &print)?;
        let _ = self.events.send(EngineEvent::LyricsReady { path: job.path.clone() });
        Ok(())
    }

    /// The model to write this song's lyrics with, if it should get some:
    /// writing is on, the model is here, and the song has no lyrics yet.
    #[cfg(feature = "whisper")]
    fn lyrics_wanted(&self, path: &Path, key: &str) -> Option<crate::song::whisper::LyricsModel> {
        let lm = (*self.lyrics_model.lock())?;
        if !lm.installed(&self.models_dir) || self.song_cache.has_lyrics(key) {
            return None;
        }
        // Songs without lyrics get them written; songs with plain lyrics (no
        // times) get a transcript too, which times their words.
        let tag = lyrics_tag(path);
        (!crate::lyrics::has_own(path, tag.as_deref()) || crate::lyrics::own_untimed(path, tag.as_deref())).then_some(lm)
    }

    #[cfg(feature = "whisper")]
    fn write_lyrics(
        &self,
        job: &Job,
        key: &str,
        lm: crate::song::whisper::LyricsModel,
        m: &SongMap,
        voice: &[f32],
        progress: impl FnMut(f32),
    ) -> anyhow::Result<()> {
        use crate::song::whisper::{Writer, sung_spans};
        let t0 = std::time::Instant::now();
        let model = crate::song::models::installed(&self.models_dir, lm.spec()).ok_or(NoModel)?;
        let writer = Writer::load(&model)?;
        let spans = sung_spans(&m.melody.notes, m.duration);
        let cancel = job.cancel.clone();
        let stop = move || cancel.load(Ordering::Relaxed);
        let (lines, lang) = writer.write(voice, &spans, &stop, progress)?;
        log::info!(
            "wrote lyrics for {}: {} lines, language {:?}, {:.1} s for {:.0} s of singing",
            job.path.display(),
            lines.len(),
            lang,
            t0.elapsed().as_secs_f32(),
            spans.iter().map(|(a, b)| b - a).sum::<f64>()
        );
        let l = crate::lyrics::Lyrics {
            lines,
            timing: crate::lyrics::Timing::Words,
            source: crate::lyrics::Source::Written,
            lang,
            translation: None,
            voices: Vec::new(),
            singers_set: false,
        };
        self.song_cache.store_lyrics(key, &l)?;
        let _ = self.events.send(EngineEvent::LyricsReady { path: job.path.clone() });
        Ok(())
    }

    /// Write lyrics for songs without any from now on (None: stop).
    #[cfg(feature = "whisper")]
    pub fn set_lyrics_model(&self, m: Option<crate::song::whisper::LyricsModel>) {
        *self.lyrics_model.lock() = m;
        self.catch_up_current();
    }

    /// The language to translate lyrics to, when its models are here.
    #[cfg(feature = "translate")]
    fn translation_target(&self) -> Option<String> {
        let to = self.translate_to.lock().clone()?;
        crate::translate::installed(&self.models_dir, crate::translate::Kind::To, &to).then_some(to)
    }

    /// Where a song's lyrics stand, for the Feel stage.
    pub fn lyrics_state(&self, path: &Path) -> LyricsState {
        if crate::lyrics::has_own(path, lyrics_tag(path).as_deref()) {
            return LyricsState::Own;
        }
        if let Some(key) = self.known_key(path) {
            if let Some(l) = self.song_cache.load_lyrics(&key) {
                return if l.lines.is_empty() { LyricsState::NoneFound } else { LyricsState::Written };
            }
        }
        #[cfg(feature = "whisper")]
        if self.lyrics_model.lock().is_some_and(|m| m.installed(&self.models_dir)) {
            return LyricsState::Waiting;
        }
        LyricsState::Off
    }

    /// A song's cache key, if its file was read before (no hashing here).
    fn known_key(&self, path: &Path) -> Option<String> {
        self.file_keys.known(path).map(|k| format!("{k}{}", self.key_suffix()))
    }

    /// Whether a prepared song is missing written lyrics, a translation or
    /// what tells its singers apart.
    fn lyrics_work_wanted(&self, path: &Path) -> bool {
        let Some(key) = self.known_key(path) else { return false };
        #[cfg(feature = "stems")]
        if self.print_wanted(path, &key) {
            return true;
        }
        #[cfg(feature = "whisper")]
        if self.lyrics_wanted(path, &key).is_some() {
            return true;
        }
        #[cfg(feature = "translate")]
        if self.translation_wanted(path, &key).is_some() {
            return true;
        }
        let _ = key;
        false
    }

    /// The song playing gets what it's missing now (after a lyrics setting
    /// changed, or when it starts).
    fn catch_up_current(&self) {
        if let Some(cur) = self.current_path() {
            if self.lyrics_work_wanted(&cur) {
                self.catch_up_lyrics(&cur);
            }
        }
    }

    /// A prepared song gets the lyrics work it's missing (written lyrics, a
    /// translation) in the background. Songs not prepared yet get it when
    /// they are.
    pub fn catch_up_lyrics(&self, path: &Path) {
        let p = vec![path.to_path_buf()];
        if !self.prepared(&p).is_empty() {
            self.prepare_all(p);
        }
    }

    /// Translate lyrics into this language from now on (None: stop).
    pub fn set_translate_to(&self, lang: Option<String>) {
        *self.translate_to.lock() = lang;
        self.catch_up_current();
    }

    /// The lyrics a translation is made from: the song's own, else written.
    #[cfg(feature = "translate")]
    fn lyrics_to_translate(&self, path: &Path, key: &str) -> Option<crate::lyrics::Lyrics> {
        crate::lyrics::find(path, lyrics_tag(path).as_deref(), None, self.song_cache.load_lyrics(key), 0.0)
    }

    /// The language to translate this song's lyrics to, if they need it:
    /// translating is on, its models are here, the song has lyrics, no
    /// edited translation is saved, and none was made from these lines.
    #[cfg(feature = "translate")]
    fn translation_wanted(&self, path: &Path, key: &str) -> Option<String> {
        let to = self.translation_target()?;
        if crate::lyrics::translation_lrc(path, &to).is_some_and(|p| p.is_file()) {
            return None;
        }
        let l = self.lyrics_to_translate(path, key)?;
        let from = crate::lyrics::text_key(&l.lines);
        let Some(t) = self.song_cache.load_translation(key, &to) else { return Some(to) };
        // Made with the general model, and the song's own language model
        // has arrived since: again, better.
        let better = t.via.as_deref() == Some("mul")
            && t.source.as_deref().is_some_and(|s| crate::translate::installed(&self.models_dir, crate::translate::Kind::From, s));
        (t.from != from || better).then_some(to)
    }

    #[cfg(feature = "translate")]
    fn translate_song(&self, job: &Job, key: &str, to: &str, progress: impl FnMut(f32)) -> anyhow::Result<()> {
        let Some(l) = self.lyrics_to_translate(&job.path, key) else { return Ok(()) };
        let t0 = std::time::Instant::now();
        let texts: Vec<String> = l.lines.iter().map(|x| x.text.clone()).collect();
        let cancel = job.cancel.clone();
        let stop = move || cancel.load(Ordering::Relaxed);
        let done = crate::translate::translate(&self.models_dir, to, l.lang.as_deref(), &texts, &stop, progress)?;
        log::info!(
            "translated lyrics of {} from {:?} into {to} via {:?}: {} lines in {:.1} s",
            job.path.display(),
            done.source,
            done.via,
            done.lines.len(),
            t0.elapsed().as_secs_f32()
        );
        let t = crate::lyrics::StoredTranslation {
            from: crate::lyrics::text_key(&l.lines),
            lines: done.lines,
            source: done.source,
            via: done.via,
        };
        self.song_cache.store_translation(key, to, &t)?;
        let _ = self.events.send(EngineEvent::LyricsReady { path: job.path.clone() });
        Ok(())
    }

    /// The translation to show with these lyrics (lines as found, before any
    /// cue-track shift): an edited one next to the song wins.
    fn translation_of(&self, path: &Path, l: &crate::lyrics::Lyrics) -> Option<crate::lyrics::Translation> {
        let to = self.translate_to.lock().clone()?;
        if let Some(text) = crate::lyrics::translation_lrc(path, &to).and_then(|p| std::fs::read_to_string(p).ok()) {
            return Some(crate::lyrics::Translation {
                lines: crate::lyrics::match_translation(&l.lines, &text),
                lang: to,
                edited: true,
            });
        }
        let key = self.song_key(path).ok()?;
        let t = self.song_cache.load_translation(&key, &to)?;
        (t.from == crate::lyrics::text_key(&l.lines) && t.lines.len() == l.lines.len()).then_some(crate::lyrics::Translation {
            lines: t.lines,
            lang: to,
            edited: false,
        })
    }

    /// Lyrics PalmSong wrote for a song, if any.
    fn written_lyrics(&self, path: &Path) -> Option<crate::lyrics::Lyrics> {
        self.song_cache.load_lyrics(&self.song_key(path).ok()?)
    }

    /// Forget the written lyrics of a song (after its .lrc was saved).
    pub fn lyrics_changed(&self, path: &Path) {
        if let Some(m) = self.song_for(path) {
            let fresh = Arc::new(with_syllables(path, (*m).clone(), self.written_lyrics(path)));
            self.songs.lock().entry(path.to_path_buf()).and_modify(|e| e.0 = fresh.clone());
            if self.current_path().as_deref() == Some(path) {
                self.player.set_song(Some(fresh));
            }
        }
    }

    /// A song map for the player is here: keep it, use it, and start the
    /// song if it was held.
    fn song_arrived(&self, path: &Path, m: SongMap, cached: bool) {
        let summary = SongSummary::of(&m, cached);
        let m = Arc::new(with_syllables(path, m, self.written_lyrics(path)));
        self.songs.lock().insert(path.to_path_buf(), (m.clone(), cached));
        if self.current_path().as_deref() == Some(path) {
            self.player.set_song(Some(m));
        }
        self.release_autoplay(path);
        let _ = self.events.send(EngineEvent::SongReady {
            path: path.to_path_buf(),
            summary: Some(summary),
        });
    }

    // ---- preparing many songs --------------------------------------------

    /// Prepare these songs for Song mode in the background, skipping the
    /// ones that are ready. While it runs, more can be added.
    pub fn prepare_all(&self, paths: Vec<PathBuf>) {
        #[allow(unused_mut)]
        let mut ready: std::collections::HashSet<PathBuf> = self.prepared(&paths).into_iter().collect();
        // Prepared songs still go through when something's missing for their
        // words.
        ready.retain(|p| !self.lyrics_work_wanted(p));
        self.song_jobs
            .plan
            .lock()
            .start_batch(paths.into_iter().filter(|p| !ready.contains(p)));
        self.song_jobs.cv.notify_one();
        self.send_prepare_status();
    }

    /// Stop the background list. Finished songs stay prepared; only the one
    /// in progress is dropped.
    pub fn prepare_stop(&self) {
        self.song_jobs.plan.lock().stop_batch();
        self.send_prepare_status();
    }

    /// Songs removed from the library needn't be prepared any more.
    pub fn prepare_forget(&self, paths: &std::collections::HashSet<PathBuf>) {
        self.song_jobs.plan.lock().forget(paths);
        self.send_prepare_status();
    }

    pub fn prepare_status(&self) -> PrepareStatus {
        self.song_jobs.plan.lock().status()
    }

    fn send_prepare_status(&self) {
        // Locked while sending, so that the last event is the latest state.
        let plan = self.song_jobs.plan.lock();
        let _ = self.events.send(EngineEvent::Prepare { status: plan.status() });
    }

    /// Which of these songs are prepared, as far as known without reading
    /// whole files: a song is known once it was prepared, played or looked
    /// at for "prepare all".
    pub fn prepared(&self, paths: &[PathBuf]) -> Vec<PathBuf> {
        paths
            .iter()
            .filter(|p| {
                self.file_keys
                    .known(p)
                    .is_some_and(|k| self.song_cache.has(&format!("{k}{}", self.key_suffix())))
            })
            .cloned()
            .collect()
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
            self.separation().installed(&self.models_dir)
        }
        #[cfg(not(feature = "stems"))]
        false
    }

    /// The model that splits songs for Song mode.
    #[cfg(feature = "stems")]
    pub fn separation(&self) -> crate::song::models::Model {
        *self.separation.lock()
    }

    /// Split songs with another model from now on. Each model keeps its own
    /// prepared songs, so switching back finds them again.
    #[cfg(feature = "stems")]
    pub fn set_separation(&self, model: crate::song::models::Model) {
        {
            let mut cur = self.separation.lock();
            if *cur == model {
                return;
            }
            *cur = model;
        }
        self.song_jobs.plan.lock().model_changed();
        self.songs.lock().clear();
        self.player.set_song(None);
        self.prepare_song();
        self.send_prepare_status();
    }

    fn key_suffix(&self) -> &'static str {
        #[cfg(feature = "stems")]
        return self.separation().key_suffix();
        #[cfg(not(feature = "stems"))]
        ""
    }

    /// A file's key in the song cache, for the model in use.
    fn song_key(&self, path: &Path) -> std::io::Result<String> {
        Ok(format!("{}{}", self.file_keys.key(path)?, self.key_suffix()))
    }

    /// A song's lyrics, timed against its song map when they have no times
    /// of their own. `offset`: where the track starts in the file.
    pub fn lyrics_for(&self, path: &Path, offset: f64) -> Option<crate::lyrics::Lyrics> {
        let melody = self.melody_of(path);
        let tags = crate::decode::FileDecoder::open(path).map(|d| d.tags).unwrap_or_default();
        let mut l = crate::lyrics::find(path, tags.lyrics.as_deref(), melody.as_ref(), self.written_lyrics(path), 0.0)?;
        let print = self.known_key(path).and_then(|k| self.song_cache.load_print(&k));
        let singers = crate::voices::credited(tags.title.as_deref(), tags.artist.as_deref());
        // Translations are matched to the lines as written, names and all.
        l.translation = self.translation_of(path, &l);
        crate::voices::label(&mut l, melody.as_ref(), print.as_ref(), singers);
        crate::lyrics::shift(&mut l, offset);
        Some(l)
    }

    /// The sung melody of a prepared song. One not played yet has its map
    /// only on disk: lyrics asked for then must still be timed.
    fn melody_of(&self, path: &Path) -> Option<crate::song::melody::Melody> {
        match self.song_for(path) {
            Some(m) => Some(m.melody.clone()),
            None => self.known_key(path).and_then(|k| self.song_cache.load(&k)).map(|m| m.melody),
        }
    }

    /// What the UI needs to draw a song (see `picture`). `offset`: where
    /// the track starts in the file.
    pub fn picture_for(&self, path: &Path, offset: f64) -> Option<crate::picture::Picture> {
        let map = self
            .song_for(path)
            .or_else(|| self.known_key(path).and_then(|k| self.song_cache.load(&k)).map(Arc::new));
        // A song that isn't loaded is drawn from its cached analysis.
        let analysis = self
            .analysis_for(path)
            .or_else(|| self.file_keys.known(path).and_then(|k| self.cache.load(&k)).map(Arc::new));
        crate::picture::build(map.as_deref(), analysis.as_deref(), offset)
    }

    /// What's known about each song, by file.
    pub fn facts(&self) -> HashMap<PathBuf, crate::facts::Facts> {
        self.facts.all()
    }

    /// Bring the facts of these songs up to date, reading again only songs
    /// whose files changed; songs not listed are forgotten. True when
    /// anything changed.
    pub fn refresh_facts(&self, paths: &[PathBuf]) -> bool {
        let mut ls = crate::facts::Listings::with_cache(self.song_cache.dir());
        let suffix = self.key_suffix();
        let mut fresh = Vec::new();
        for p in paths {
            let raw = self.file_keys.known(p);
            let Some(stamp) = ls.stamp(p, raw.as_deref(), suffix) else { continue };
            if self.facts.stamp_of(p) == Some(stamp) {
                continue;
            }
            let f = self.facts_now(p, raw.as_deref(), suffix, &mut ls);
            fresh.push((p.clone(), stamp, f));
        }
        self.facts.update(paths, fresh)
    }

    fn facts_now(&self, p: &Path, raw: Option<&str>, suffix: &str, ls: &mut crate::facts::Listings) -> crate::facts::Facts {
        let mut f = crate::facts::Facts::default();
        let mut written = None;
        if let Some(k) = raw {
            if let Some(a) = self.analysis_for(p).or_else(|| self.cache.load(k).map(Arc::new)) {
                f.tempo = (a.tempo > 0.0).then_some(a.tempo);
                f.loudness = (a.loudness > 0.0).then_some(a.loudness);
            }
            let key = format!("{k}{suffix}");
            f.ready = self.song_cache.has(&key);
            if f.ready {
                if let Some(m) = self.song_for(p).or_else(|| self.song_cache.load(&key).map(Arc::new)) {
                    f.singing = Some(m.melody.voiced_fraction());
                    f.drums = (m.duration > 1.0).then(|| m.drums.len() as f32 / m.duration as f32);
                }
            }
            written = self.song_cache.load_lyrics(&key);
            f.translations = crate::facts::translations(ls.cache_files(k), &key, |lang| {
                self.song_cache.load_translation(&key, lang).is_some_and(|t| !t.lines.is_empty())
            });
        }
        let heard_lang = written.as_ref().and_then(|w| w.lang.clone());
        if let Some(l) = crate::lyrics::find(p, lyrics_tag(p).as_deref(), None, written, 0.0) {
            f.words = crate::facts::words_of(&l);
            f.words_from = f.words.is_some().then_some(l.source);
            f.timed = matches!(l.timing, crate::lyrics::Timing::Words | crate::lyrics::Timing::Lines);
            let own = !matches!(l.source, crate::lyrics::Source::Written);
            f.lang = if own { None } else { heard_lang.clone() }.or_else(|| f.words.as_deref().and_then(crate::facts::guess_lang)).or(heard_lang);
        }
        f.lrc_translations = ls.lrc_translations(p);
        f.lrc_translations.sort();
        f.translations.extend(f.lrc_translations.iter().cloned());
        f.translations.sort();
        f.translations.dedup();
        f
    }

    pub fn song_for(&self, path: &Path) -> Option<Arc<SongMap>> {
        self.songs.lock().get(path).map(|(m, _)| m.clone())
    }

    /// The parts of a song for a game, prepared first if needed. None if
    /// `stop` is set meanwhile.
    pub(crate) fn parts_of(&self, path: &Path, stop: &AtomicBool) -> anyhow::Result<Option<(Arc<SongMap>, Arc<Analysis>)>> {
        let key = self.song_key(path)?;
        let stored = || {
            let m = Arc::new(with_syllables(path, self.song_cache.load(&key)?, self.song_cache.load_lyrics(&key)));
            self.songs.lock().insert(path.to_path_buf(), (m.clone(), true));
            Some(m)
        };
        let mut map = self.song_for(path).or_else(stored);
        if map.is_none() {
            #[cfg(feature = "stems")]
            if !self.separation().installed(&self.models_dir) {
                return Err(NoModel.into());
            }
            self.song_jobs.plan.lock().want(&[path.to_path_buf()], path);
            self.song_jobs.cv.notify_one();
            while self.song_jobs.plan.lock().building(path) {
                if stop.load(Ordering::Acquire) {
                    // Nothing is wanted any more.
                    self.song_jobs.plan.lock().want(&[], Path::new(""));
                    self.send_prepare_status();
                    return Ok(None);
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            map = self.song_for(path).or_else(stored);
        }
        let Some(map) = map else {
            anyhow::bail!("This song couldn't be prepared. Try another one.");
        };
        let analysis = match self.analysis_for(path) {
            Some(a) => a,
            None => Arc::new(self.cache.get_or_analyze(path, |_| {})?.1),
        };
        Ok((!stop.load(Ordering::Acquire)).then_some((map, analysis)))
    }

    /// Open a song for a game, paused at its start. Its queue is put aside.
    pub(crate) fn load_for_game(&self, track: &Track, map: Arc<SongMap>, analysis: Arc<Analysis>) -> anyhow::Result<()> {
        let src = LocalFileSource::open_range(&track.path, track.start, track.end)?;
        let index = self.queue.lock().set(vec![track.clone()], Some(0));
        self.player.load(Box::new(src), track.start, false);
        self.player.set_analysis(Some(analysis));
        self.player.set_song(Some(map));
        let _ = self.events.send(EngineEvent::TrackChanged { index });
        Ok(())
    }

    /// Hand the current track's song map to the player, or queue it (and
    /// the next track's) when Song mode is on. Call again to retry after a
    /// failure (for example once the model has been downloaded).
    pub fn prepare_song(&self) {
        let (cur, next) = {
            let q = self.queue.lock();
            let cur = q.index.and_then(|i| q.tracks.get(i)).map(|t| t.path.clone());
            let next = q
                .next(true)
                .and_then(|i| q.tracks.get(i))
                .map(|t| t.path.clone());
            (cur, next)
        };
        let Some(cur) = cur else { return };
        if let Some(m) = self.song_for(&cur) {
            self.player.set_song(Some(m));
        }
        if self.lyrics_work_wanted(&cur) {
            self.catch_up_lyrics(&cur);
        }
        if self.player.params().mode != crate::feel::FeelMode::Song {
            // A song that isn't playing any more needn't be built.
            *self.song_request.latest.lock() = None;
            self.song_jobs.plan.lock().want(&[], &cur);
            return;
        }
        *self.song_request.latest.lock() = Some((cur, next));
        self.song_request.cv.notify_one();
    }

    /// Advances the queue when a track ends.
    fn spawn_watcher(this: &Arc<Engine>) {
        let weak = Arc::downgrade(this);
        std::thread::Builder::new()
            .name("queue-watch".into())
            .spawn(move || {
                // Songs in a row that didn't open: repeat must not go round
                // and round with them.
                let mut failed = 0;
                loop {
                    std::thread::sleep(Duration::from_millis(100));
                    let Some(eng) = weak.upgrade() else { return };
                    if eng.player.shared.ended() && eng.player.state() == PlayState::Playing {
                        let next = {
                            let q = eng.queue.lock();
                            let tries = if q.repeat == Repeat::One { 1 } else { q.tracks.len() };
                            q.next(true).filter(|_| failed < tries)
                        };
                        match next {
                            Some(n) => failed = if eng.play_index(n) { 0 } else { failed + 1 },
                            None => {
                                failed = 0;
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

    pub fn current_path(&self) -> Option<PathBuf> {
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
        self.queue.lock().add(tracks);
        for p in &paths {
            self.analyze_soon(p, false);
        }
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

    /// Turn loud songs down to match quieter ones.
    pub fn set_levelling(&self, on: bool) {
        self.player.set_levelling(on);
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
        // The restored song waits paused: load its song map now (from disk
        // when it was prepared) so its facts and lyrics show before play.
        // An unprepared one waits for play: no heavy work at launch.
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
        let (track, from) = {
            let mut q = self.queue.lock();
            let resume = q.resume.take().filter(|_| q.index == Some(index));
            let Some(t) = q.go(index) else {
                return false;
            };
            (t, resume.unwrap_or(0.0))
        };
        if let Some(e) = &track.error {
            let _ = self.events.send(EngineEvent::PlaybackError {
                message: format!("{}: {e}", track.title),
            });
            return false;
        }
        let opened = LocalFileSource::open_range(&track.path, track.start, track.end);
        // Opening can take long (macOS asking for permission, a sleeping
        // disk), and another song may have been picked by then.
        {
            let q = self.queue.lock();
            if q.index != Some(index) || q.tracks.get(index).is_none_or(|t| t.id != track.id) {
                return true;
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
                let _ = self
                    .events
                    .send(EngineEvent::TrackChanged { index: Some(index) });
                true
            }
            Err(e) => {
                let _ = self.events.send(EngineEvent::PlaybackError {
                    message: format!("{}: {e}", track.title),
                });
                false
            }
        }
    }

    /// Play a click track (for latency calibration) outside the queue.
    pub fn play_click_track(&self, bpm: f64) {
        self.take_over();
        self.player.load(
            Box::new(crate::source::ClickSource::new(bpm, 600.0)),
            0.0,
            true,
        );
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

    // ---- other apps ------------------------------------------------------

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

    /// Play this song slower, at the same pitch (0.5 to 1).
    pub fn set_speed(&self, speed: f64) {
        self.player.set_speed(speed);
    }

    /// Put lines tapped by hand on the singing (see `lyrics::place_tapped`).
    /// Times are the track's own, which starts at `offset` of its file.
    pub fn place_tapped(&self, path: &Path, offset: f64, lines: &mut [crate::lyrics::Line], tapped: &[usize], timed: bool, end: f64) {
        let mut notes = self.melody_of(path).map(|m| m.notes).unwrap_or_default();
        for n in &mut notes {
            n.start -= offset;
            n.end -= offset;
        }
        notes.retain(|n| n.start >= 0.0 && n.start < end);
        crate::lyrics::place_tapped(lines, tapped, timed, end, &notes);
    }

    pub fn set_offset_ms(&self, ms: f32) {
        self.player.shared.offset_ms.set(ms.clamp(-500.0, 500.0));
    }

    pub fn device_cmd(&self, c: DeviceCmd) {
        self.device.send(c);
    }

    pub fn device_status(&self) -> DeviceStatus {
        #[cfg(debug_assertions)]
        {
            // For recording the README animations without a controller.
            if std::env::var_os("PALMSONG_FILM").is_some() {
                return DeviceStatus {
                    connected: true,
                    link: Some(dualsense::Link::Usb),
                    product: Some("DualSense Wireless Controller".into()),
                    battery: Some(100),
                    haptic_stream: true,
                    ..self.device.status()
                };
            }
            if std::env::var_os("PALMSONG_BOT").is_some() {
                return DeviceStatus { connected: true, ..self.device.status() };
            }
        }
        self.device.status()
    }

    // ---- snapshots -------------------------------------------------------

    pub fn status(&self) -> PlayerStatus {
        let sh = &self.player.shared;
        let (track, index, resume) = {
            let q = self.queue.lock();
            (q.current().cloned(), q.index, q.resume)
        };
        let start = track.as_ref().map_or(0.0, |t| t.start);
        let duration = track
            .as_ref()
            .and_then(|t| t.duration)
            .unwrap_or_else(|| sh.duration.get() - start);
        let listening = Some(self.listener.status()).filter(|l| l.state != ListenState::Off);
        let position = match (&listening, resume) {
            (_, Some(at)) => at,
            (Some(_), _) => *self.parked_at.lock(),
            _ => (self.player.position() - start).clamp(0.0, duration.max(0.0)),
        };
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
            .is_some_and(|t| self.song_jobs.plan.lock().building(&t.path));
        let st = &sh.stats;
        PlayerStatus {
            state: self.player.state(),
            position,
            duration,
            index,
            track,
            volume: sh.volume.get(),
            level: if sh.level_on.load(Ordering::Relaxed) { sh.level.get() } else { 1.0 },
            offset_ms: sh.offset_ms.get(),
            speed: sh.clock.speed.get(),
            analysis,
            analyzing,
            song,
            song_building,
            waiting_for_song: self.waiting_for_song(),
            listening,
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

/// The lyrics tag of a song file.
/// Where a song's lyrics stand.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum LyricsState {
    /// An .lrc or the song's tags.
    Own,
    /// PalmSong wrote them.
    Written,
    /// PalmSong listened and found no words.
    NoneFound,
    /// Writing is on: they come when the song is (re)prepared.
    Waiting,
    /// No lyrics, and writing is off.
    Off,
}

/// Lyrics are extra: a failure to write or translate them is logged and
/// the song stays ready. Only a stop request goes on up.
#[cfg(any(feature = "whisper", feature = "translate"))]
fn lyrics_step(r: anyhow::Result<()>, path: &Path, what: &str) -> anyhow::Result<()> {
    match r {
        Err(e) if e.is::<crate::song::stems::Cancelled>() => Err(e),
        Err(e) => {
            log::warn!("{what} for {} failed: {e:#}", path.display());
            Ok(())
        }
        Ok(()) => Ok(()),
    }
}

fn lyrics_tag(path: &Path) -> Option<String> {
    crate::decode::FileDecoder::open(path).ok()?.tags.lyrics
}

/// The map with the times of its sung syllables, from the song's lyrics,
/// for the melody hand.
fn with_syllables(path: &Path, mut m: SongMap, written: Option<crate::lyrics::Lyrics>) -> SongMap {
    if let Some(l) = crate::lyrics::find(path, lyrics_tag(path).as_deref(), Some(&m.melody), written, 0.0) {
        m.syllables = l.syllable_times();
    }
    m
}
