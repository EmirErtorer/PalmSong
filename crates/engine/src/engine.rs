//! The engine as the app sees it: a queue of tracks, transport controls,
//! feel settings, analysis in the background, and status snapshots.

mod lyrics;
mod songs;
mod transport;

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;

use crossbeam_channel::{Receiver, Sender};
use lyrics::lyrics_tag;
use parking_lot::{Condvar, Mutex};
use serde::Serialize;

use crate::analysis::{Analysis, HAT, KICK, SNARE};
use crate::cache::AnalysisCache;
use crate::device::{DeviceCmd, DeviceManager, DeviceStatus};
use crate::feel::FeelParams;
use crate::library::Track;
use crate::listen::{ListenState, ListenStatus, Listener};
use crate::player::{PlayState, Player};
use crate::prepare::{FileKeys, Plan, PrepareStatus};
use crate::queue::Queue;
use crate::song::{SongCache, SongMap};

pub use lyrics::LyricsState;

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
        title: String,
        error: String,
    },
    /// Several songs in a row didn't open. `stopped`: none after them did either.
    PlaybackSkipped {
        stopped: bool,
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
    /// Writing or timing this song's lyrics didn't work.
    LyricsFailed {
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
        f.write_str("Song mode needs its download first")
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

impl MeterFrame {
    /// Whether the two look different. The position doesn't count, as windows work it out.
    pub fn differs(&self, o: &MeterFrame) -> bool {
        let levels = |m: &MeterFrame| {
            [m.out_l, m.out_r, m.sub, m.bass, m.kick, m.music_l, m.music_r, m.limiter_db, m.auto_gain_db]
                .into_iter()
                .chain([m.voice, m.instrument, m.drums])
                .chain(m.orient)
                .chain(m.triggers)
                .chain(m.touch)
        };
        self.buttons != o.buttons
            || levels(self).zip(levels(o)).any(|(a, b)| (a - b).abs() > 0.002)
            // A stick left alone flickers between readings up to 0.031 apart.
            || self.sticks.iter().zip(o.sticks).any(|(a, b)| (a - b).abs() > 0.05)
    }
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
    file_keys: FileKeys,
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
    /// What writes lyrics. On the Mac, songs are split there too.
    #[cfg(feature = "whisper")]
    lyrics_on: Mutex<crate::song::card::RunOn>,
    /// Lyrics still to write or finish, by song key, latest first.
    #[cfg(feature = "whisper")]
    drafts: Mutex<VecDeque<(String, crate::song::whisper::Draft)>>,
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
            file_keys: FileKeys::load(cache_dir.join("file-keys.bin")),
            cache: Arc::new(AnalysisCache::new(cache_dir)),
            queue: Arc::new(Mutex::new(Queue::default())),
            held: Mutex::new(None),
            results: Arc::new(Mutex::new(HashMap::new())),
            jobs: Arc::new(AnalysisJobs { queue: Mutex::new(VecDeque::new()), cv: Condvar::new() }),
            running_job: Arc::new(Mutex::new(None)),
            events,
            events_rx,
            songs: Arc::new(Mutex::new(HashMap::new())),
            song_jobs: Arc::new(SongJobs { plan: Mutex::new(Plan::default()), cv: Condvar::new() }),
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
            #[cfg(feature = "whisper")]
            lyrics_on: Mutex::default(),
            #[cfg(feature = "whisper")]
            drafts: Mutex::default(),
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

    /// What the UI needs to draw a song (see `picture`). `offset`: where
    /// the track starts in the file.
    pub fn picture_for(&self, path: &Path, offset: f64) -> Option<crate::picture::Picture> {
        let map =
            self.song_for(path).or_else(|| self.known_key(path).and_then(|k| self.song_cache.load(&k)).map(Arc::new));
        // A song that isn't loaded is drawn from its cached analysis.
        let analysis = self
            .analysis_for(path)
            .or_else(|| self.file_keys.known(path).and_then(|k| self.cache.load(&k)).map(Arc::new));
        crate::picture::build(map.as_deref(), analysis.as_deref(), offset)
    }

    /// Write what's still waiting to be, before PalmSong closes.
    pub fn flush(&self) {
        self.file_keys.flush();
    }

    /// What's known about each song, by file.
    pub fn facts(&self) -> HashMap<PathBuf, crate::facts::Facts> {
        self.facts.all()
    }

    /// Bring the facts of these songs up to date, reading only songs whose files changed; others
    /// are forgotten. True when anything changed.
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

    fn facts_now(
        &self,
        p: &Path,
        raw: Option<&str>,
        suffix: &str,
        ls: &mut crate::facts::Listings,
    ) -> crate::facts::Facts {
        let mut f = crate::facts::Facts::default();
        let mut written = None;
        if let Some(k) = raw {
            if let Some(a) = self.analysis_for(p).or_else(|| self.cache.load(k).map(Arc::new)) {
                f.tempo = (a.tempo > 0.0).then_some(a.tempo);
                f.loudness = (a.loudness > 0.0).then_some(a.loudness);
            }
            let key = format!("{k}{suffix}");
            f.ready = self.song_cache.has(&key);
            if f.ready
                && let Some(m) = self.song_for(p).or_else(|| self.song_cache.load(&key).map(Arc::new))
            {
                f.singing = Some(m.melody.voiced_fraction());
                f.bass = crate::facts::bass_share(&m);
                f.swing = crate::facts::swing(&m);
                f.drums = (m.duration > 1.0).then(|| m.drums.len() as f32 / m.duration as f32);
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
            f.lang = if own { None } else { heard_lang.clone() }
                .or_else(|| f.words.as_deref().and_then(crate::facts::guess_lang))
                .or(heard_lang);
        }
        f.lrc_translations = ls.lrc_translations(p);
        f.lrc_translations.sort();
        f.translations.extend(f.lrc_translations.iter().cloned());
        f.translations.sort();
        f.translations.dedup();
        f
    }

    pub fn cache(&self) -> &AnalysisCache {
        &self.cache
    }

    /// Turn loud songs down to match quieter ones.
    pub fn set_levelling(&self, on: bool) {
        self.player.set_levelling(on);
    }

    // ---- settings --------------------------------------------------------

    pub fn set_params(&self, p: FeelParams) {
        let was_song = self.player.params().mode == crate::feel::FeelMode::Song;
        self.player.set_params(p);
        self.song_jobs.plan.lock().words_later = !p.song.wait_for_lyrics;
        if (!p.song.wait_for_lyrics || !p.song.wait_until_ready)
            && let Some(cur) = self.current_path().filter(|c| self.song_for(c).is_some())
        {
            // Held for its lyrics alone: it needn't wait any more.
            self.release_autoplay(&cur);
        }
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

    pub fn status(&self) -> PlayerStatus {
        let sh = &self.player.shared;
        let (track, index, resume) = {
            let q = self.queue.lock();
            (q.current().cloned(), q.index, q.resume)
        };
        let start = track.as_ref().map_or(0.0, |t| t.start);
        let duration = track.as_ref().and_then(|t| t.duration).unwrap_or_else(|| sh.duration.get() - start);
        let listening = Some(self.listener.status()).filter(|l| l.state != ListenState::Off);
        let position = match (&listening, resume) {
            (_, Some(at)) => at,
            (Some(_), _) => *self.parked_at.lock(),
            _ => (self.player.position() - start).clamp(0.0, duration.max(0.0)),
        };
        let analysis =
            track.as_ref().and_then(|t| self.results.lock().get(&t.path).map(|(a, c)| AnalysisSummary::of(a, *c)));
        let analyzing = track.as_ref().is_some_and(|t| self.running_job.lock().as_deref() == Some(t.path.as_path()));
        let song = track.as_ref().and_then(|t| self.songs.lock().get(&t.path).map(|(m, c)| SongSummary::of(m, *c)));
        let song_building = track.as_ref().is_some_and(|t| self.song_jobs.plan.lock().building(&t.path));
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
                music_device: self.player.music_device_name(),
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

#[cfg(test)]
mod tests {
    use super::MeterFrame;

    #[test]
    fn a_resting_stick_isnt_news() {
        let still = MeterFrame { sticks: [-0.035, 0.0, 0.0, 0.0], ..Default::default() };
        assert!(!still.differs(&MeterFrame { sticks: [-0.027, 0.0, 0.0, 0.0], ..still }));
        assert!(still.differs(&MeterFrame { sticks: [-0.1, 0.0, 0.0, 0.0], ..still }));
    }
}
