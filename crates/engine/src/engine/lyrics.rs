//! Lyrics: the file's own, the ones PalmSong writes, and their translations.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use super::{Engine, EngineEvent, NoModel};
use crate::prepare::Job;
use crate::song::SongMap;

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
pub(super) fn lyrics_step(r: anyhow::Result<()>, path: &Path, what: &str) -> anyhow::Result<()> {
    match r {
        Err(e) if e.is::<crate::song::stems::Cancelled>() => Err(e),
        Err(e) => {
            log::warn!("{what} for {} failed: {e:#}", path.display());
            Ok(())
        }
        Ok(()) => Ok(()),
    }
}

pub(super) fn lyrics_tag(path: &Path) -> Option<String> {
    crate::decode::FileDecoder::open(path).ok()?.tags.lyrics
}

/// The map with the times of its sung syllables, from the song's lyrics,
/// for the melody hand.
pub(super) fn with_syllables(path: &Path, mut m: SongMap, written: Option<crate::lyrics::Lyrics>) -> SongMap {
    if let Some(l) = crate::lyrics::find(path, lyrics_tag(path).as_deref(), Some(&m.melody), written, 0.0) {
        m.syllables = l.syllable_times();
    }
    m
}

impl Engine {
    /// The model to write this song's lyrics with, if it should get some:
    /// writing is on, the model is here, and the song has no lyrics yet.
    #[cfg(feature = "whisper")]
    pub(super) fn lyrics_wanted(&self, path: &Path, key: &str) -> Option<crate::song::whisper::LyricsModel> {
        let lm = (*self.lyrics_model.lock())?;
        if !lm.installed(&self.models_dir) || self.song_cache.has_lyrics(key) {
            return None;
        }
        // Songs without lyrics get them written; songs with plain lyrics (no
        // times) get a transcript too, which times their words.
        let tag = lyrics_tag(path);
        (!crate::lyrics::has_own(path, tag.as_deref()) || crate::lyrics::own_untimed(path, tag.as_deref()))
            .then_some(lm)
    }

    #[cfg(feature = "whisper")]
    pub(super) fn write_lyrics(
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
        let mut l = crate::lyrics::Lyrics::new(lines, crate::lyrics::Timing::Words, crate::lyrics::Source::Written);
        l.lang = lang;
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
    pub(super) fn translation_target(&self) -> Option<String> {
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
    pub(super) fn known_key(&self, path: &Path) -> Option<String> {
        self.file_keys.known(path).map(|k| format!("{k}{}", self.key_suffix()))
    }

    /// Whether a prepared song is missing written lyrics, a translation or
    /// what tells its singers apart.
    pub(super) fn lyrics_work_wanted(&self, path: &Path) -> bool {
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
    pub(super) fn catch_up_current(&self) {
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
    pub(super) fn lyrics_to_translate(&self, path: &Path, key: &str) -> Option<crate::lyrics::Lyrics> {
        crate::lyrics::find(path, lyrics_tag(path).as_deref(), None, self.song_cache.load_lyrics(key), 0.0)
    }

    /// The language to translate this song's lyrics to, if they need it:
    /// translating is on, its models are here, the song has lyrics, no
    /// edited translation is saved, and none was made from these lines.
    #[cfg(feature = "translate")]
    pub(super) fn translation_wanted(&self, path: &Path, key: &str) -> Option<String> {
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
            && t.source
                .as_deref()
                .is_some_and(|s| crate::translate::installed(&self.models_dir, crate::translate::Kind::From, s));
        (t.from != from || better).then_some(to)
    }

    #[cfg(feature = "translate")]
    pub(super) fn translate_song(
        &self,
        job: &Job,
        key: &str,
        to: &str,
        progress: impl FnMut(f32),
    ) -> anyhow::Result<()> {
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
    pub(super) fn translation_of(&self, path: &Path, l: &crate::lyrics::Lyrics) -> Option<crate::lyrics::Translation> {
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
        (t.from == crate::lyrics::text_key(&l.lines) && t.lines.len() == l.lines.len())
            .then_some(crate::lyrics::Translation { lines: t.lines, lang: to, edited: false })
    }

    /// Lyrics PalmSong wrote for a song, if any.
    pub(super) fn written_lyrics(&self, path: &Path) -> Option<crate::lyrics::Lyrics> {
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

    /// Put lines tapped by hand on the singing (see `lyrics::place_tapped`).
    /// Times are the track's own, which starts at `offset` of its file.
    pub fn place_tapped(
        &self,
        path: &Path,
        offset: f64,
        lines: &mut [crate::lyrics::Line],
        tapped: &[usize],
        timed: bool,
        end: f64,
    ) {
        let mut notes = self.melody_of(path).map(|m| m.notes).unwrap_or_default();
        for n in &mut notes {
            n.start -= offset;
            n.end -= offset;
        }
        notes.retain(|n| n.start >= 0.0 && n.start < end);
        crate::lyrics::place_tapped(lines, tapped, timed, end, &notes);
    }
}
