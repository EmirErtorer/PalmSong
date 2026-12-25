//! File decoding with symphonia: packets in, interleaved f32 frames out.
//!
//! Gapless trimming (LAME/Xing delay and padding, FLAC, Vorbis, ALAC) is done
//! by symphonia's decoders because `AudioDecoderOptions::gapless` is on.

use std::fs::File;
use std::path::Path;

use symphonia::core::audio::{Channels, Position};
use symphonia::core::codecs::CodecParameters;
use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::io::{MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::{
    ChapterGroup, ChapterGroupItem, MetadataOptions, MetadataRevision, RawValue, StandardTag, StandardVisualKey, Tag,
};
use symphonia::core::units::Time;

#[derive(Debug, thiserror::Error)]
pub enum DecodeError {
    #[error("cannot open file: {0}")]
    Io(#[from] std::io::Error),
    #[error("unsupported or unrecognised format ({0})")]
    Unsupported(String),
    #[error("no audio track in file")]
    NoAudioTrack,
    #[error("file is damaged: {0}")]
    Corrupt(String),
    #[error("decoder error: {0}")]
    Other(String),
}

impl From<SymError> for DecodeError {
    fn from(e: SymError) -> Self {
        match e {
            SymError::IoError(io) => DecodeError::Io(io),
            SymError::Unsupported(s) => DecodeError::Unsupported(s.to_string()),
            SymError::DecodeError(s) => DecodeError::Corrupt(s.to_string()),
            other => DecodeError::Other(other.to_string()),
        }
    }
}

pub type Result<T> = std::result::Result<T, DecodeError>;

/// A chapter, from a FLAC CUESHEET block or a text cue sheet tag.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Chapter {
    pub title: Option<String>,
    pub performer: Option<String>,
    pub start: f64,
    pub end: Option<f64>,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct TrackTags {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub genre: Option<String>,
    pub track_number: Option<u64>,
    pub disc_number: Option<u64>,
    pub date: Option<String>,
    /// Lyrics, plain or LRC with time stamps.
    pub lyrics: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Cover {
    pub mime: String,
    pub data: Vec<u8>,
}

/// What we know about a file after opening it.
#[derive(Clone, Debug, serde::Serialize)]
pub struct StreamInfo {
    pub sample_rate: u32,
    pub channels: usize,
    pub channel_layout: String,
    pub bits_per_sample: Option<u32>,
    pub codec: String,
    pub container: String,
    /// Length in frames after gapless trimming, if the container says.
    pub frames: Option<u64>,
    pub delay: Option<u32>,
    pub padding: Option<u32>,
}

impl StreamInfo {
    pub fn duration_secs(&self) -> Option<f64> {
        self.frames.map(|f| f as f64 / self.sample_rate as f64)
    }
}

/// Per-channel weights for folding any layout into stereo.
#[derive(Clone, Debug)]
pub struct Downmix {
    /// (left, right) gain per source channel for the music output.
    pub music: Vec<(f32, f32)>,
    /// Same for the haptic feed; differs only in that LFE is included.
    pub haptic: Vec<(f32, f32)>,
}

impl Downmix {
    pub fn for_channels(ch: &Channels) -> Downmix {
        const C: f32 = std::f32::consts::FRAC_1_SQRT_2;
        let n = ch.count().max(1);
        let mut music = Vec::with_capacity(n);
        let mut haptic = Vec::with_capacity(n);
        match ch {
            _ if n == 1 => {
                // Mono, whatever position the container gives it.
                music.push((1.0, 1.0));
                haptic.push((1.0, 1.0));
            }
            Channels::Positioned(pos) => {
                // Channels are stored in ascending bit order of their position.
                for bit in 0..64 {
                    let p = Position::from_bits_truncate(1u64 << bit);
                    if p.is_empty() || !pos.contains(p) {
                        continue;
                    }
                    let (m, h) = if p == Position::FRONT_LEFT {
                        ((1.0, 0.0), (1.0, 0.0))
                    } else if p == Position::FRONT_RIGHT {
                        ((0.0, 1.0), (0.0, 1.0))
                    } else if p == Position::FRONT_CENTER {
                        ((C, C), (C, C))
                    } else if p == Position::LFE1 || p == Position::LFE2 {
                        ((0.0, 0.0), (C, C))
                    } else if is_left(p) {
                        ((C, 0.0), (C, 0.0))
                    } else if is_right(p) {
                        ((0.0, C), (0.0, C))
                    } else {
                        ((0.5, 0.5), (0.5, 0.5))
                    };
                    music.push(m);
                    haptic.push(h);
                }
            }
            _ => {
                if n == 1 {
                    music.push((1.0, 1.0));
                    haptic.push((1.0, 1.0));
                } else {
                    for i in 0..n {
                        let g = match i {
                            0 => (1.0, 0.0),
                            1 => (0.0, 1.0),
                            _ => (0.5, 0.5),
                        };
                        music.push(g);
                        haptic.push(g);
                    }
                }
            }
        }
        // Keep the worst case sum at or below 1, so a full-scale multichannel mix can't clip. The
        // haptic feed goes through a limiter, so it keeps full weights (LFE matters there).
        let norm = |v: &mut Vec<(f32, f32)>| {
            let l: f32 = v.iter().map(|g| g.0).sum();
            let r: f32 = v.iter().map(|g| g.1).sum();
            let m = l.max(r);
            if m > 1.0 {
                v.iter_mut().for_each(|g| {
                    g.0 /= m;
                    g.1 /= m;
                });
            }
        };
        norm(&mut music);
        while music.len() < n {
            music.push((0.0, 0.0));
            haptic.push((0.0, 0.0));
        }
        Downmix { music, haptic }
    }

    /// Fold `src` (interleaved, `music.len()` channels) into two stereo
    /// buffers. Output vectors are cleared first.
    pub fn apply(&self, src: &[f32], music: &mut Vec<f32>, haptic: &mut Vec<f32>) {
        let ch = self.music.len();
        let frames = src.len() / ch;
        music.clear();
        haptic.clear();
        music.reserve(frames * 2);
        haptic.reserve(frames * 2);
        if ch == 2 && self.music[0] == (1.0, 0.0) && self.music[1] == (0.0, 1.0) {
            music.extend_from_slice(&src[..frames * 2]);
            haptic.extend_from_slice(&src[..frames * 2]);
            return;
        }
        for f in src.chunks_exact(ch) {
            let (mut ml, mut mr, mut hl, mut hr) = (0.0, 0.0, 0.0, 0.0);
            for (i, &s) in f.iter().enumerate() {
                ml += s * self.music[i].0;
                mr += s * self.music[i].1;
                hl += s * self.haptic[i].0;
                hr += s * self.haptic[i].1;
            }
            music.extend_from_slice(&[ml, mr]);
            haptic.extend_from_slice(&[hl, hr]);
        }
    }
}

fn is_left(p: Position) -> bool {
    [
        Position::REAR_LEFT,
        Position::SIDE_LEFT,
        Position::FRONT_LEFT_CENTER,
        Position::FRONT_LEFT_WIDE,
        Position::TOP_FRONT_LEFT,
        Position::TOP_REAR_LEFT,
        Position::TOP_SIDE_LEFT,
        Position::BOTTOM_FRONT_LEFT,
    ]
    .contains(&p)
}

fn is_right(p: Position) -> bool {
    [
        Position::REAR_RIGHT,
        Position::SIDE_RIGHT,
        Position::FRONT_RIGHT_CENTER,
        Position::FRONT_RIGHT_WIDE,
        Position::TOP_FRONT_RIGHT,
        Position::TOP_REAR_RIGHT,
        Position::TOP_SIDE_RIGHT,
        Position::BOTTOM_FRONT_RIGHT,
    ]
    .contains(&p)
}

fn layout_name(ch: &Channels) -> String {
    match ch.count() {
        1 => "mono".into(),
        2 => "stereo".into(),
        4 => "quad".into(),
        6 => "5.1".into(),
        8 => "7.1".into(),
        n => format!("{n} channels"),
    }
}

pub struct FileDecoder {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track_id: u32,
    path: std::path::PathBuf,
    time_base: Option<symphonia::core::units::TimeBase>,
    pub info: StreamInfo,
    pub tags: TrackTags,
    pub cover: Option<Cover>,
    pub chapters: Vec<Chapter>,
    pub downmix: Downmix,
    /// Frames delivered since the last seek, plus the seek target.
    position: u64,
    scratch: Vec<f32>,
    /// Tail of a packet left over after an accurate seek.
    pending: Vec<f32>,
    corrupt_packets: u32,
}

impl FileDecoder {
    pub fn open(path: &Path) -> Result<FileDecoder> {
        let file = File::open(path)?;
        if file.metadata()?.len() == 0 {
            return Err(DecodeError::Corrupt("file is empty".into()));
        }
        let mss = MediaSourceStream::new(Box::new(file), MediaSourceStreamOptions::default());
        let mut hint = Hint::new();
        if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            hint.with_extension(&ext.to_lowercase());
        }
        let mut format = symphonia::default::get_probe()
            .probe(&hint, mss, FormatOptions::default(), MetadataOptions::default())
            .map_err(|e| match e {
                SymError::Unsupported(s) => DecodeError::Unsupported(s.to_string()),
                SymError::IoError(io) if io.kind() == std::io::ErrorKind::UnexpectedEof => {
                    DecodeError::Corrupt("file ends before the audio starts".into())
                }
                other => DecodeError::from(other),
            })?;

        let track = format.default_track(TrackType::Audio).ok_or(DecodeError::NoAudioTrack)?.clone();
        let params = match &track.codec_params {
            Some(CodecParameters::Audio(a)) => a.clone(),
            _ => return Err(DecodeError::NoAudioTrack),
        };
        let decoder = symphonia::default::get_codecs().make_audio_decoder(&params, &AudioDecoderOptions::default())?;
        let codec = decoder.codec_info().short_name.to_string();
        let container = format.format_info().short_name.to_string();
        let channels = params.channels.clone().unwrap_or(Channels::Discrete(2));
        let sample_rate = params.sample_rate.ok_or_else(|| DecodeError::Corrupt("sample rate unknown".into()))?;
        let info = StreamInfo {
            sample_rate,
            channels: channels.count(),
            channel_layout: layout_name(&channels),
            bits_per_sample: params.bits_per_sample,
            codec,
            container,
            frames: track.num_frames,
            delay: track.delay,
            padding: track.padding,
        };
        let downmix = Downmix::for_channels(&channels);

        let mut tags = TrackTags::default();
        let mut cover = None;
        let mut cue_text = None;
        let mut meta = format.metadata();
        if let Some(rev) = meta.skip_to_latest() {
            read_revision(rev, &mut tags, &mut cover, &mut cue_text);
        }
        let mut chapters = format.chapters().map(flatten_chapters).unwrap_or_default();
        if chapters.is_empty()
            && let Some(text) = cue_text
        {
            chapters = parse_cue_sheet(&text);
        }
        let total = info.duration_secs();
        fill_chapter_ends(&mut chapters, total);

        Ok(FileDecoder {
            track_id: track.id,
            path: path.to_path_buf(),
            time_base: track.time_base,
            format,
            decoder,
            info,
            tags,
            cover,
            chapters,
            downmix,
            position: 0,
            scratch: Vec::new(),
            pending: Vec::new(),
            corrupt_packets: 0,
        })
    }

    /// Packets that failed to decode and were skipped.
    pub fn damaged_packets(&self) -> u32 {
        self.corrupt_packets
    }

    /// Frames decoded so far (since the start or the last seek target).
    pub fn position(&self) -> u64 {
        self.position
    }

    /// Decode the next packet into `out`, interleaved, in the file's own channel count. Returns
    /// the number of frames, or `None` at the end.
    pub fn next_block(&mut self, out: &mut Vec<f32>) -> Result<Option<usize>> {
        if !self.pending.is_empty() {
            out.clear();
            out.extend_from_slice(&self.pending);
            self.pending.clear();
            let frames = out.len() / self.downmix.music.len().max(1);
            self.position += frames as u64;
            return Ok(Some(frames));
        }
        loop {
            let packet = match self.format.next_packet() {
                Ok(Some(p)) => p,
                Ok(None) => return Ok(None),
                Err(SymError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                    // Truncated file: play what we have.
                    return Ok(None);
                }
                Err(SymError::ResetRequired) => {
                    self.decoder.reset();
                    continue;
                }
                Err(e) => return Err(e.into()),
            };
            if packet.track_id != self.track_id {
                continue;
            }
            match self.decoder.decode(&packet) {
                Ok(buf) => {
                    let frames = buf.frames();
                    if frames == 0 {
                        continue;
                    }
                    let ch = buf.spec().channels().count();
                    buf.copy_to_vec_interleaved(out);
                    if ch != self.downmix.music.len() {
                        // Channel count changed mid-stream (rare MP3 joint
                        // stereo / mono switches): rebuild the downmix.
                        self.downmix = Downmix::for_channels(buf.spec().channels());
                    }
                    self.position += frames as u64;
                    return Ok(Some(frames));
                }
                Err(SymError::DecodeError(_)) => {
                    // One damaged packet: skip it, give up after many.
                    self.corrupt_packets += 1;
                    if self.corrupt_packets > 200 {
                        return Err(DecodeError::Corrupt("too many damaged packets".into()));
                    }
                    continue;
                }
                Err(SymError::ResetRequired) => {
                    self.decoder.reset();
                    continue;
                }
                Err(e) => return Err(e.into()),
            }
        }
    }

    /// Decode the next packet and fold it into music and haptic stereo.
    pub fn next_stereo(&mut self, music: &mut Vec<f32>, haptic: &mut Vec<f32>) -> Result<Option<usize>> {
        let mut scratch = std::mem::take(&mut self.scratch);
        let r = self.next_block(&mut scratch);
        if let Ok(Some(_)) = r {
            self.downmix.apply(&scratch, music, haptic);
        }
        self.scratch = scratch;
        r
    }

    /// Seek to `secs` and return the frame the next block starts at, exactly. Lossy codecs start
    /// ~150 ms early and drop it, so the MP3 bit reservoir and AAC overlap are filled.
    pub fn seek(&mut self, secs: f64) -> Result<u64> {
        let rate = self.info.sample_rate as f64;
        let target = (secs.max(0.0) * rate).round() as u64;
        let lossless =
            matches!(self.info.codec.as_str(), "flac" | "alac" | "wavpack") || self.info.codec.starts_with("pcm");
        let preroll = if lossless { 0 } else { (0.15 * rate) as u64 };
        // symphonia's Ogg reader seeks with the pre-skip counted in, while decoding trims it:
        // without this shift Vorbis ran 1024 frames ahead.
        let offset = if self.info.container == "ogg" { self.info.delay.unwrap_or(0) as u64 } else { 0 };
        let start_trimmed = target.saturating_sub(preroll);
        if start_trimmed < offset || target < preroll {
            return self.restart_and_skip(target);
        }
        let start = (start_trimmed - offset) as f64 / rate;
        let time = Time::try_from_secs_f64(start).unwrap_or_default();
        let seeked = self.format.seek(SeekMode::Accurate, SeekTo::Time { time, track_id: Some(self.track_id) })?;
        self.decoder.reset();
        let actual = self.ts_to_frames(seeked.actual_ts.get()) + offset;
        self.pending.clear();
        self.skip_frames(target.saturating_sub(actual))?;
        self.position = target.max(actual);
        Ok(self.position)
    }

    /// Reopen the file and decode from the very start up to `target`.
    fn restart_and_skip(&mut self, target: u64) -> Result<u64> {
        let fresh = FileDecoder::open(&self.path)?;
        self.format = fresh.format;
        self.decoder = fresh.decoder;
        self.pending.clear();
        self.position = 0;
        self.skip_frames(target)?;
        self.position = target;
        Ok(target)
    }

    /// Decode and drop `skip` frames, keeping the tail of the last packet.
    fn skip_frames(&mut self, mut skip: u64) -> Result<()> {
        let mut buf = Vec::new();
        while skip > 0 {
            let Some(n) = self.next_block(&mut buf)? else {
                break;
            };
            let ch = self.downmix.music.len();
            if (n as u64) > skip {
                // Keep the tail of this packet for the next read.
                self.pending.extend_from_slice(&buf[skip as usize * ch..]);
                break;
            }
            skip -= n as u64;
        }
        Ok(())
    }

    fn ts_to_frames(&self, ts: i64) -> u64 {
        let ts = ts.max(0);
        match self.time_base {
            Some(tb) => tb
                .calc_time(symphonia::core::units::Timestamp::new(ts))
                .map(|t| (t.as_secs_f64() * self.info.sample_rate as f64).round() as u64)
                .unwrap_or(ts as u64),
            None => ts as u64,
        }
    }
}

fn read_revision(rev: &MetadataRevision, tags: &mut TrackTags, cover: &mut Option<Cover>, cue: &mut Option<String>) {
    let all_tags = rev.media.tags.iter().chain(rev.per_track.iter().flat_map(|t| t.metadata.tags.iter()));
    let mut genres = Vec::new();
    for t in all_tags {
        apply_tag(t, tags, cue);
        if let Some(StandardTag::Genre(v)) = &t.std {
            genres.push(v.to_string());
        } else if let Some((Several::Genre, v)) = several(t) {
            genres.extend(v.iter().cloned());
        }
    }
    // A song can have several genre tags. An older kind of tag in the same file
    // often repeats them cut short, so only the first kind that has any counts.
    if tags.genre.is_none() {
        tags.genre = crate::library::genre_text(&genres);
    }
    let visuals = rev.media.visuals.iter().chain(rev.per_track.iter().flat_map(|t| t.metadata.visuals.iter()));
    for v in visuals {
        let front = v.usage == Some(StandardVisualKey::FrontCover);
        if cover.is_none() || front {
            let mime = v.media_type.clone().unwrap_or_else(|| sniff_image(&v.data).to_string());
            *cover = Some(Cover { mime, data: v.data.to_vec() });
            if front {
                break;
            }
        }
    }
}

fn sniff_image(d: &[u8]) -> &'static str {
    if d.starts_with(&[0x89, b'P', b'N', b'G']) {
        "image/png"
    } else if d.starts_with(&[0xFF, 0xD8]) {
        "image/jpeg"
    } else {
        "application/octet-stream"
    }
}

enum Several {
    Artist,
    AlbumArtist,
    Genre,
}

/// One tag with a list in it, as MP3 and APE files can have. Symphonia only
/// gives those as they are, without saying what they're for.
fn several(t: &Tag) -> Option<(Several, &[String])> {
    let (None, RawValue::StringList(list)) = (&t.std, &t.raw.value) else { return None };
    let what = match t.raw.key.to_ascii_uppercase().as_str() {
        "TPE1" | "TP1" | "ARTIST" => Several::Artist,
        "TPE2" | "TP2" | "ALBUM ARTIST" | "ALBUMARTIST" => Several::AlbumArtist,
        "TCON" | "TCO" | "GENRE" => Several::Genre,
        _ => return None,
    };
    Some((what, list))
}

fn apply_tag(t: &Tag, tags: &mut TrackTags, cue: &mut Option<String>) {
    let set = |slot: &mut Option<String>, v: &str| {
        if slot.is_none() && !v.trim().is_empty() {
            *slot = Some(v.trim().to_string());
        }
    };
    match several(t) {
        Some((Several::Artist, v)) => return set(&mut tags.artist, &v.join("; ")),
        Some((Several::AlbumArtist, v)) => return set(&mut tags.album_artist, &v.join("; ")),
        _ => {}
    }
    match &t.std {
        Some(StandardTag::TrackTitle(v)) => set(&mut tags.title, v),
        Some(StandardTag::Artist(v)) => set(&mut tags.artist, v),
        Some(StandardTag::Album(v)) => set(&mut tags.album, v),
        Some(StandardTag::AlbumArtist(v)) => set(&mut tags.album_artist, v),
        Some(StandardTag::TrackNumber(n)) => {
            tags.track_number.get_or_insert(*n);
        }
        Some(StandardTag::DiscNumber(n)) => {
            tags.disc_number.get_or_insert(*n);
        }
        Some(StandardTag::RecordingDate(v)) | Some(StandardTag::ReleaseDate(v)) => set(&mut tags.date, v),
        Some(StandardTag::Lyrics(v)) => set(&mut tags.lyrics, v),
        _ if ["LYRICS", "UNSYNCEDLYRICS", "UNSYNCED LYRICS"].iter().any(|k| t.raw.key.eq_ignore_ascii_case(k)) => {
            if let RawValue::String(v) = &t.raw.value {
                set(&mut tags.lyrics, v);
            }
        }
        _ => {
            if t.raw.key.eq_ignore_ascii_case("cuesheet")
                && let RawValue::String(s) = &t.raw.value
            {
                *cue = Some(s.to_string());
            }
        }
    }
}

fn flatten_chapters(group: &ChapterGroup) -> Vec<Chapter> {
    let mut out = Vec::new();
    for item in &group.items {
        match item {
            ChapterGroupItem::Group(g) => out.extend(flatten_chapters(g)),
            ChapterGroupItem::Chapter(c) => {
                let mut title = None;
                let mut performer = None;
                for t in &c.tags {
                    match &t.std {
                        Some(StandardTag::TrackTitle(v)) => title = Some(v.to_string()),
                        Some(StandardTag::Artist(v)) | Some(StandardTag::Performer(v)) => {
                            performer = Some(v.to_string())
                        }
                        _ => {}
                    }
                }
                out.push(Chapter {
                    title,
                    performer,
                    start: c.start_time.as_secs_f64(),
                    end: c.end_time.map(|t| t.as_secs_f64()),
                });
            }
        }
    }
    out.sort_by(|a, b| a.start.total_cmp(&b.start));
    out
}

fn fill_chapter_ends(ch: &mut Vec<Chapter>, total: Option<f64>) {
    // A FLAC CUESHEET ends with a lead-out track at the end of the stream.
    if let Some(t) = total {
        ch.retain(|c| c.start < t - 0.05);
    }
    for i in 0..ch.len() {
        if ch[i].end.is_none() {
            ch[i].end = ch.get(i + 1).map(|n| n.start).or(total);
        }
    }
}

/// Parse the TRACK / TITLE / PERFORMER / INDEX 01 lines of a text cue sheet.
pub fn parse_cue_sheet(text: &str) -> Vec<Chapter> {
    let mut out: Vec<Chapter> = Vec::new();
    let mut in_track = false;
    let mut title = None;
    let mut performer = None;
    let unquote = |s: &str| s.trim().trim_matches('"').to_string();
    for line in text.lines() {
        let l = line.trim();
        let (cmd, rest) = l.split_once(' ').unwrap_or((l, ""));
        match cmd.to_ascii_uppercase().as_str() {
            "TRACK" => {
                in_track = true;
                title = None;
                performer = None;
            }
            "TITLE" if in_track => title = Some(unquote(rest)),
            "PERFORMER" if in_track => performer = Some(unquote(rest)),
            "INDEX" if in_track => {
                let mut parts = rest.split_whitespace();
                if parts.next() == Some("01")
                    && let Some(t) = parts.next()
                {
                    let n: Vec<f64> = t.split(':').filter_map(|x| x.parse().ok()).collect();
                    if n.len() == 3 {
                        out.push(Chapter {
                            title: title.clone(),
                            performer: performer.clone(),
                            start: n[0] * 60.0 + n[1] + n[2] / 75.0,
                            end: None,
                        });
                    }
                }
            }
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cue_sheet_parses_index_01() {
        let cue = "FILE \"a.flac\" WAVE\n  TRACK 01 AUDIO\n    TITLE \"One\"\n    INDEX 01 00:00:00\n  TRACK 02 AUDIO\n    TITLE \"Two\"\n    INDEX 00 00:04:00\n    INDEX 01 00:05:37\n";
        let c = parse_cue_sheet(cue);
        assert_eq!(c.len(), 2);
        assert_eq!(c[1].title.as_deref(), Some("Two"));
        assert!((c[1].start - (5.0 + 37.0 / 75.0)).abs() < 1e-9);
    }

    #[test]
    fn downmix_51_keeps_lfe_for_haptics_only() {
        let pos = Position::FRONT_LEFT
            | Position::FRONT_RIGHT
            | Position::FRONT_CENTER
            | Position::LFE1
            | Position::REAR_LEFT
            | Position::REAR_RIGHT;
        let d = Downmix::for_channels(&Channels::Positioned(pos));
        assert_eq!(d.music.len(), 6);
        assert_eq!(d.music[3], (0.0, 0.0));
        assert!(d.haptic[3].0 > 0.3);
        let l: f32 = d.music.iter().map(|g| g.0).sum();
        assert!(l <= 1.0001);
    }

    #[test]
    fn mono_goes_to_both_sides() {
        let d = Downmix::for_channels(&Channels::Discrete(1));
        let (mut m, mut h) = (Vec::new(), Vec::new());
        d.apply(&[0.5, -0.25], &mut m, &mut h);
        assert_eq!(m, vec![0.5, 0.5, -0.25, -0.25]);
    }
}
