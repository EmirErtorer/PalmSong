//! Analysing songs and building their song maps, in the background and for what's playing.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::lyrics::{lyrics_step, ready_to_play};
use super::{AnalysisSummary, CannotSave, Engine, EngineEvent, NoModel, SongSummary};
use crate::analysis::Analysis;
use crate::library::Track;
use crate::player::PlayState;
use crate::prepare::{Job, Outcome, PrepareStatus};
use crate::queue::Repeat;
use crate::song::SongMap;
use crate::source::LocalFileSource;

/// Songs kept in memory before the old ones go.
const KEPT_SONGS: usize = 8;

/// What a build made.
struct Built {
    /// The map, if it was built just now for the player.
    map: Option<SongMap>,
    /// Seconds of work per second of music, if it was built just now.
    pace: Option<f32>,
}

impl Engine {
    pub(super) fn spawn_analysis_worker(this: &Arc<Engine>) {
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
                    let res = eng.file_keys.key(&path).map_err(Into::into).and_then(|key| {
                        eng.cache.get_or_analyze_as(key, &path, |p| {
                            let _ = ev.send(EngineEvent::AnalysisProgress { path: p2.clone(), progress: p });
                        })
                    });
                    *eng.running_job.lock() = None;
                    match res {
                        Ok((_, a, cached)) => {
                            let summary = AnalysisSummary::of(&a, cached);
                            let a = Arc::new(a);
                            eng.results.lock().insert(path.clone(), (a.clone(), cached));
                            eng.forget_old_songs(&path);
                            if eng.current_path().as_deref() == Some(path.as_path()) {
                                eng.player.set_analysis(Some(a));
                            }
                            let _ = eng.events.send(EngineEvent::AnalysisReady { path, summary });
                        }
                        // The player says it when the file isn't there.
                        Err(_) if !path.exists() => {}
                        Err(e) => {
                            let _ = eng.events.send(EngineEvent::AnalysisFailed { path, message: e.to_string() });
                        }
                    }
                }
            })
            .expect("spawn analysis worker");
    }

    /// Fetches the song maps the player wants: prepared ones straight from disk, even while
    /// another song is being built, the rest from the builder.
    pub(super) fn spawn_song_loader(this: &Arc<Engine>) {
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
                        // One that's ready but still getting its words goes on.
                        if eng.song_jobs.plan.lock().at_work(&path) {
                            missing.push(path);
                            continue;
                        }
                        if eng.song_for(&path).is_some() || missing.contains(&path) {
                            // Its words may have come just as it was held for them.
                            eng.release_autoplay(&path);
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

    /// Builds song maps one at a time: in Song mode the song being played and the next one, then
    /// the background list. Takes about a third of a song's length on an M3.
    pub(super) fn spawn_song_builder(this: &Arc<Engine>) {
        let weak = Arc::downgrade(this);
        let jobs = this.song_jobs.clone();
        std::thread::Builder::new()
            .name("song-map".into())
            .spawn(move || {
                crate::work::go_easy();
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
                    crate::work::tidy_memory();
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
                let Built { map: built, pace } = built;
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
                if e.is::<NoModel>() {
                    // Nothing wrong with the song: the windows ask for the download.
                    return;
                }
                let _ = self.events.send(EngineEvent::SongFailed { path, message });
            }
        }
    }

    /// Makes a song ready: its map, then its words. If songs don't wait for those, the player gets
    /// the map alone and the words come after it (`song_arrived`).
    fn build_song(&self, job: &Job) -> anyhow::Result<Built> {
        let t0 = Instant::now();
        let key = self.song_key(&job.path)?;
        if self.song_cache.has(&key) && (job.background || self.song_cache.load(&key).is_some()) {
            if job.background {
                self.finish_words(job, &key, self.tell_progress(&job.path))?;
            }
            return Ok(Built { map: None, pace: None });
        }
        let map = self.split_song(job, &key)?;
        let duration = map.duration as f32;
        let map = if job.background {
            // Whoever plays it needn't wait for the words.
            if self.current_path().as_deref() == Some(job.path.as_path()) {
                self.song_arrived(&job.path, map, false);
            } else {
                let _ = self.events.send(EngineEvent::SongReady { path: job.path.clone(), summary: None });
            }
            self.finish_words(job, &key, self.tell_progress(&job.path))?;
            None
        } else {
            if !self.song_jobs.plan.lock().words_later {
                self.use_song(&job.path, map.clone(), false);
                self.finish_words(job, &key, self.tell_progress(&job.path))?;
            }
            Some(map)
        };
        let pace = (duration > 1.0).then(|| t0.elapsed().as_secs_f32() / duration);
        Ok(Built { map, pace })
    }

    /// Tells the windows how far a song is, one stage after the other, a percent at a time.
    fn tell_progress(&self, path: &Path) -> impl FnMut(&str, f32) {
        let mut last = (String::new(), 0.0f32);
        let (events, path) = (self.events.clone(), path.to_path_buf());
        move |stage, progress| {
            if stage == last.0 && progress - last.1 < 0.01 && progress < 1.0 {
                return;
            }
            last = (stage.to_string(), progress);
            let _ = events.send(EngineEvent::SongProgress { path: path.clone(), stage: stage.to_string(), progress });
        }
    }

    /// Builds a song's map and stores it, with the voice kept for its lyrics if it should get some.
    #[cfg(feature = "stems")]
    fn split_song(&self, job: &Job, key: &str) -> anyhow::Result<SongMap> {
        let path = &job.path;
        let split = self.separation().split_share();
        #[cfg(feature = "whisper")]
        let keep_voice = self.lyrics_wanted(path, key).is_some();
        #[cfg(not(feature = "whisper"))]
        let keep_voice = false;
        let mut tell = self.tell_progress(path);
        let (m, voice) = self.with_separator(job, |sep| {
            crate::song::build_with_voice(path, sep, keep_voice, |stage, p| {
                tell(stage, crate::prepare::overall(stage, p, split))
            })
        })?;
        // Kept even when the map can't be: it's small and stands alone.
        if let Err(e) = self.song_cache.store_print(key, &voice.print) {
            log::warn!("voice print of {}: {e}", path.display());
        }
        #[cfg(feature = "whisper")]
        if let Some(audio) = voice.audio {
            self.keep_draft(key, crate::song::whisper::Draft::new(audio, &m.melody.notes, m.duration));
        }
        match self.song_cache.store(key, &m) {
            Ok(()) => Ok(m),
            Err(why) => Err(CannotSave { why, map: Box::new(m) }.into()),
        }
    }

    #[cfg(not(feature = "stems"))]
    fn split_song(&self, _: &Job, _: &str) -> anyhow::Result<SongMap> {
        anyhow::bail!("this build has no stem separation")
    }

    /// Splits a song with `f`, once more on the processor if the Mac's graphics chip can't.
    #[cfg(feature = "stems")]
    fn with_separator<T>(
        &self,
        job: &Job,
        mut f: impl FnMut(&mut crate::song::stems::Separator) -> anyhow::Result<T>,
    ) -> anyhow::Result<T> {
        // Read for every song, so songs on the list follow what's chosen meanwhile.
        #[cfg(feature = "whisper")]
        let chip = *self.lyrics_on.lock() != crate::song::card::RunOn::Processor;
        #[cfg(not(feature = "whisper"))]
        let chip = true;
        let mut sep = self.separator(job, chip)?;
        log::info!("splitting {} on {:?}", job.path.display(), sep.backend);
        match f(&mut sep) {
            Err(e)
                if sep.backend == crate::song::stems::Backend::CoreMl
                    && !e.is::<crate::song::stems::Cancelled>() =>
            {
                log::warn!("the graphics chip couldn't split {}, the processor does: {e:#}", job.path.display());
                drop(sep);
                f(&mut self.separator(job, false)?)
            }
            done => done,
        }
    }

    /// The model that splits songs, on the Mac's graphics chip if `chip` and if it's Spleeter:
    /// much faster there, while HT-Demucs is much slower.
    #[cfg(feature = "stems")]
    fn separator(&self, job: &Job, chip: bool) -> anyhow::Result<crate::song::stems::Separator> {
        use crate::song::models::Model;
        use crate::song::stems::{Backend, Separator};
        let model = self.separation();
        if !model.installed(&self.models_dir) {
            return Err(NoModel.into());
        }
        let load = if job.background { Separator::load_background } else { Separator::load };
        let chip = chip && cfg!(target_os = "macos") && model == Model::Spleeter;
        let mut sep = load(&self.models_dir, model, if chip { Backend::CoreMl } else { Backend::Cpu })?;
        sep.cancel = Some(job.cancel.clone());
        Ok(sep)
    }

    /// What a prepared song's words are missing: writing them down, who sings them, a translation.
    #[allow(unused_mut, unused_variables)]
    fn finish_words(&self, job: &Job, key: &str, mut tell: impl FnMut(&str, f32)) -> anyhow::Result<()> {
        let path = &job.path;
        #[cfg(feature = "whisper")]
        if let Some(lm) = self.lyrics_wanted(path, key) {
            let written = self
                .draft_of(job, key, |p| tell("separate", p))
                .and_then(|d| self.write_lyrics(job, key, lm, d, &mut tell));
            if written.as_ref().is_err_and(|e| !e.is::<crate::song::stems::Cancelled>()) {
                let _ = self.events.send(EngineEvent::LyricsFailed { path: path.clone() });
            }
            lyrics_step(written, path, "writing lyrics")?;
        }
        #[cfg(feature = "stems")]
        if self.print_wanted(path, key) {
            lyrics_step(self.add_print(job, key, |p| tell("singers", p)), path, "telling the singers apart")?;
        }
        #[cfg(feature = "translate")]
        if let Some(to) = self.translation_wanted(path, key) {
            let r = self.translate_song(job, key, &to, |p| tell("translate", p));
            lyrics_step(r, path, "translating lyrics")?;
        }
        Ok(())
    }

    /// The voice to write a prepared song's lyrics from: kept from its split, or split again.
    #[cfg(feature = "whisper")]
    fn draft_of(
        &self,
        job: &Job,
        key: &str,
        mut progress: impl FnMut(f32),
    ) -> anyhow::Result<crate::song::whisper::Draft> {
        if let Some(d) = self.take_draft(key) {
            return Ok(d);
        }
        let map = self.song_cache.load(key).ok_or_else(|| anyhow::anyhow!("its song map is gone"))?;
        let voice = self.with_separator(job, |sep| crate::song::voice_of(&job.path, sep, &mut progress))?;
        self.song_cache.store_print(key, &voice.print)?;
        Ok(crate::song::whisper::Draft::new(voice.audio.unwrap_or_default(), &map.melody.notes, map.duration))
    }

    /// Whether a prepared song with words that don't name their singers lacks the voice print to
    /// tell them apart by.
    #[cfg(feature = "stems")]
    pub fn print_wanted(&self, path: &Path, key: &str) -> bool {
        if self.song_cache.has_print(key) || !self.song_cache.has(key) || !self.separation().installed(&self.models_dir)
        {
            return false;
        }
        let Ok(tags) = crate::decode::FileDecoder::open(path).map(|d| d.tags) else { return false };
        let Some(mut l) =
            crate::lyrics::find(path, tags.lyrics.as_deref(), None, self.song_cache.load_lyrics(key), 0.0)
        else {
            return false;
        };
        crate::voices::label(&mut l, None, None, 2);
        !l.lines.is_empty() && l.voices.is_empty() && !l.singers_set
    }

    /// Makes the voice print of a prepared song.
    #[cfg(feature = "stems")]
    fn add_print(&self, job: &Job, key: &str, mut progress: impl FnMut(f32)) -> anyhow::Result<()> {
        let voice = self.with_separator(job, |sep| crate::song::voice_of(&job.path, sep, &mut progress))?;
        self.song_cache.store_print(key, &voice.print)?;
        let _ = self.events.send(EngineEvent::LyricsReady { path: job.path.clone() });
        Ok(())
    }

    /// A song is ready for the player: use it, start it if it was held, and see to its words.
    fn song_arrived(&self, path: &Path, m: SongMap, cached: bool) {
        self.use_song(path, m, cached);
        self.release_autoplay(path);
        if !cached {
            self.catch_up_lyrics(path);
        }
    }

    /// Keeps a song map in memory, and gives it to the player if the song is on.
    fn use_song(&self, path: &Path, m: SongMap, cached: bool) {
        let summary = SongSummary::of(&m, cached);
        let m = Arc::new(ready_to_play(path, m, self.written_lyrics(path)));
        self.songs.lock().insert(path.to_path_buf(), (m.clone(), cached));
        self.forget_old_songs(path);
        if self.current_path().as_deref() == Some(path) {
            self.player.set_song(Some(m));
        }
        let _ = self.events.send(EngineEvent::SongReady { path: path.to_path_buf(), summary: Some(summary) });
    }

    /// Songs take megabytes each, so only a few stay in memory: the current one, the next, and
    /// `latest`. The others are read from the disk again when they're played.
    fn forget_old_songs(&self, latest: &Path) {
        let near: Vec<PathBuf> = {
            let q = self.queue.lock();
            let next = q.next(true).and_then(|i| q.tracks.get(i));
            q.current().into_iter().chain(next).map(|t| t.path.clone()).collect()
        };
        let stays = |p: &PathBuf| p == latest || near.contains(p);
        let mut songs = self.songs.lock();
        if songs.len() > KEPT_SONGS {
            songs.retain(|p, _| stays(p));
        }
        drop(songs);
        let mut results = self.results.lock();
        if results.len() > KEPT_SONGS {
            results.retain(|p, _| stays(p));
        }
    }

    /// Start the song that was held for its song map, if it's this one and
    /// still the current track.
    pub(super) fn release_autoplay(&self, path: &Path) {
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

    /// Should a song that's about to start wait for its song map, or for words on their way?
    pub(super) fn should_wait_for_song(&self, path: &Path) -> bool {
        let p = self.player.params();
        if p.mode != crate::feel::FeelMode::Song || !p.song.wait_until_ready {
            return false;
        }
        if self.song_for(path).is_some() {
            let plan = self.song_jobs.plan.lock();
            return plan.at_work(path) && !plan.words_later;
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

    pub(super) fn key_suffix(&self) -> &'static str {
        #[cfg(feature = "stems")]
        return self.separation().key_suffix();
        #[cfg(not(feature = "stems"))]
        ""
    }

    /// A file's key in the song cache, for the model in use.
    pub(super) fn song_key(&self, path: &Path) -> std::io::Result<String> {
        Ok(format!("{}{}", self.file_keys.key(path)?, self.key_suffix()))
    }

    /// The sung melody of a prepared song. One not played yet has its map
    /// only on disk: lyrics asked for then must still be timed.
    pub(super) fn melody_of(&self, path: &Path) -> Option<crate::song::melody::Melody> {
        match self.song_for(path) {
            Some(m) => Some(m.melody.clone()),
            None => self.known_key(path).and_then(|k| self.song_cache.load(&k)).map(|m| m.melody),
        }
    }

    pub fn song_for(&self, path: &Path) -> Option<Arc<SongMap>> {
        self.songs.lock().get(path).map(|(m, _)| m.clone())
    }

    /// The parts of a song for a game, prepared first if needed. None if
    /// `stop` is set meanwhile.
    pub(crate) fn parts_of(
        &self,
        path: &Path,
        stop: &AtomicBool,
    ) -> anyhow::Result<Option<(Arc<SongMap>, Arc<Analysis>)>> {
        let key = self.song_key(path)?;
        let stored = || {
            let m = Arc::new(ready_to_play(path, self.song_cache.load(&key)?, self.song_cache.load_lyrics(&key)));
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
    pub(crate) fn load_for_game(
        &self,
        track: &Track,
        map: Arc<SongMap>,
        analysis: Arc<Analysis>,
    ) -> anyhow::Result<()> {
        let src = LocalFileSource::open_range(&track.path, track.start, track.end)?;
        let index = self.queue.lock().set(vec![track.clone()], Some(0));
        self.player.load(Box::new(src), track.start, false);
        self.player.set_analysis(Some(analysis));
        self.player.set_song(Some(map));
        let _ = self.events.send(EngineEvent::TrackChanged { index });
        Ok(())
    }

    /// Hand the current track's song map to the player, or in Song mode queue it and the next
    /// track's. Call again to retry after a failure (once the model is here, say).
    pub fn prepare_song(&self) {
        let (cur, next) = {
            let q = self.queue.lock();
            let cur = q.index.and_then(|i| q.tracks.get(i)).map(|t| t.path.clone());
            let next = q.next(true).and_then(|i| q.tracks.get(i)).map(|t| t.path.clone());
            (cur, next)
        };
        let Some(cur) = cur else { return };
        if let Some(m) = self.song_for(&cur) {
            self.player.set_song(Some(m));
        }
        self.catch_up_lyrics(&cur);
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
    pub(super) fn spawn_watcher(this: &Arc<Engine>) {
        let weak = Arc::downgrade(this);
        std::thread::Builder::new()
            .name("queue-watch".into())
            .spawn(move || {
                loop {
                    std::thread::sleep(Duration::from_millis(100));
                    let Some(eng) = weak.upgrade() else { return };
                    if eng.player.shared.ended() && eng.player.state() == PlayState::Playing {
                        eng.play_on();
                        // Wait for the flush so we don't advance twice.
                        std::thread::sleep(Duration::from_millis(400));
                    }
                }
            })
            .expect("spawn watcher");
    }

    /// Goes on to the next song that opens. Many may not (their drive is gone), which is said once.
    fn play_on(&self) {
        let tries = {
            let q = self.queue.lock();
            if q.repeat == Repeat::One { 1 } else { q.tracks.len() }
        };
        let (mut first, mut failed) = (None, 0);
        let opened = loop {
            let next = self.queue.lock().next(true).filter(|_| failed < tries);
            let Some(n) = next else { break false };
            match self.try_index(n) {
                Ok(()) => break true,
                Err(why) => {
                    first.get_or_insert((n, why));
                    failed += 1;
                }
            }
        };
        if let Some((n, why)) = first {
            if let Some(e) = if failed > 1 { Some(EngineEvent::PlaybackSkipped { stopped: !opened }) } else { why } {
                let _ = self.events.send(e);
            }
            if !opened {
                // The play button tries the first of them again.
                self.queue.lock().go(n);
                self.player.stop();
                let _ = self.events.send(EngineEvent::TrackChanged { index: Some(n) });
            }
        } else if !opened {
            self.player.pause();
            self.player.seek(0.0);
        }
    }

    pub(super) fn analyze_soon(&self, path: &Path, front: bool) {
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

    pub fn analysis_for(&self, path: &Path) -> Option<Arc<Analysis>> {
        self.results.lock().get(path).map(|(a, _)| a.clone())
    }

    /// Prepare these songs for Song mode in the background, skipping the
    /// ones that are ready. While it runs, more can be added.
    pub fn prepare_all(&self, paths: Vec<PathBuf>) {
        #[allow(unused_mut)]
        let mut ready: std::collections::HashSet<PathBuf> = self.prepared(&paths).into_iter().collect();
        // Prepared songs still go through when something's missing for their
        // words.
        ready.retain(|p| !self.lyrics_work_wanted(p));
        self.song_jobs.plan.lock().start_batch(paths.into_iter().filter(|p| !ready.contains(p)));
        self.song_jobs.cv.notify_one();
        self.send_prepare_status();
    }

    /// Stop the background list. Finished songs stay prepared; only the one
    /// in progress is dropped.
    pub fn prepare_stop(&self) {
        self.song_jobs.plan.lock().stop_batch();
        self.send_prepare_status();
    }

    /// Take these songs off the background list. Ready ones stay ready.
    pub fn prepare_forget(&self, paths: &std::collections::HashSet<PathBuf>) {
        self.song_jobs.plan.lock().forget(paths);
        self.send_prepare_status();
    }

    /// Delete what was prepared for these songs, with every model. Their lyrics stay, and the song
    /// that's playing keeps its feel until it ends. Gives the bytes freed.
    pub fn unprepare(&self, paths: &std::collections::HashSet<PathBuf>) -> u64 {
        self.prepare_forget(paths);
        let playing = self.current_path();
        self.songs.lock().retain(|p, _| !paths.contains(p) || playing.as_ref() == Some(p));
        #[cfg(feature = "stems")]
        let suffixes = [crate::song::models::Model::Spleeter, crate::song::models::Model::HtDemucs].map(|m| m.key_suffix());
        #[cfg(not(feature = "stems"))]
        let suffixes = [self.key_suffix()];
        let keys = paths.iter().filter_map(|p| self.file_keys.known(p));
        keys.map(|k| suffixes.iter().map(|s| self.song_cache.remove(&format!("{k}{s}"))).sum::<u64>()).sum()
    }

    /// The keys of songs that left the library, whose files nobody needs. A key counts only when
    /// it's known whose it was, so what belongs to a song that just isn't found is never in here.
    pub fn left_keys(&self, library: &std::collections::HashSet<PathBuf>) -> std::collections::HashSet<String> {
        let queued: std::collections::HashSet<PathBuf> = self.queue().0.into_iter().map(|t| t.path).collect();
        self.file_keys.left(|p| library.contains(p) || queued.contains(p))
    }

    pub fn prepare_status(&self) -> PrepareStatus {
        self.song_jobs.plan.lock().status()
    }

    pub(super) fn send_prepare_status(&self) {
        // Locked while sending, so that the last event is the latest state.
        let plan = self.song_jobs.plan.lock();
        let _ = self.events.send(EngineEvent::Prepare { status: plan.status() });
    }

    /// Which of these songs are prepared, as far as known without reading whole files: from being
    /// prepared, played or looked at before.
    pub fn prepared(&self, paths: &[PathBuf]) -> Vec<PathBuf> {
        paths
            .iter()
            .filter(|p| {
                self.file_keys.known(p).is_some_and(|k| self.song_cache.has(&format!("{k}{}", self.key_suffix())))
            })
            .cloned()
            .collect()
    }
}
