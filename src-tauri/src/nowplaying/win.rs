//! Windows: the system media controls (the media flyout's sessions).

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;

use crossbeam_channel::Receiver;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Storage::Streams::DataReader;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};

use super::{Line, cover_file, follow, unix};

/// Windows' clock starts in 1601, in 100 ns steps.
const UNIX_EPOCH_100NS: i64 = 116_444_736_000_000_000;

/// Follows the sessions until the input ends. See the module above.
pub fn run(rx: &Receiver<String>, covers: &Path, emit: &mut dyn FnMut(Option<Line>)) {
    // SAFETY: plain call; "already initialised" is fine too.
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let Ok(manager) = Manager::RequestAsync().and_then(|op| op.join()) else {
        log::warn!("can't see what other apps play: no media sessions");
        return;
    };
    follow(rx, emit, |app, what| {
        let p = session(&manager, app)?;
        match what {
            Some(what) => {
                act(&p, what);
                None
            }
            None => read(&p, covers),
        }
    });
}

/// The followed app's session (its id contains the program's name, like
/// `Spotify.exe`), or the one Windows shows.
fn session(manager: &Manager, app: &str) -> Option<Session> {
    if app.is_empty() {
        return manager.GetCurrentSession().ok();
    }
    let want = app.trim_end_matches(".exe");
    manager
        .GetSessions()
        .ok()?
        .into_iter()
        .find(|s| s.SourceAppUserModelId().is_ok_and(|id| id.to_string().to_lowercase().contains(want)))
}

fn act(s: &Session, what: &str) {
    let r = match what {
        "play" => s.TryPlayAsync(),
        "pause" => s.TryPauseAsync(),
        "next" => s.TrySkipNextAsync(),
        "prev" => s.TrySkipPreviousAsync(),
        _ => match what.strip_prefix("seek ").and_then(|t| t.parse::<f64>().ok()) {
            Some(to) => s.TryChangePlaybackPositionAsync((to * 1e7) as i64),
            None => return,
        },
    };
    let _ = r.and_then(|op| op.join());
}

/// A program name from a session id: `Spotify.exe` or `Publisher.App_xyz!App`.
fn app_name(id: &str) -> String {
    let id = id.rsplit('!').next().unwrap_or(id);
    let id = id.rsplit(['\\', '/']).next().unwrap_or(id);
    id.trim_end_matches(".exe").trim_end_matches(".EXE").to_string()
}

/// The same, as the app calls itself: `MSEdge` is Microsoft Edge.
fn shown_name(id: &str) -> String {
    thread_local!(static KNOWN: RefCell<HashMap<String, String>> = RefCell::default());
    if let Some(name) = KNOWN.with_borrow(|k| k.get(id).cloned()) {
        return name;
    }
    let short = app_name(id);
    let same = |a: &engine::tap::SoundApp| a.path.file_stem().is_some_and(|f| f.eq_ignore_ascii_case(&short));
    match engine::tap::sound_apps().into_iter().find(same) {
        Some(a) => {
            KNOWN.with_borrow_mut(|k| k.insert(id.to_string(), a.name.clone()));
            a.name
        }
        None => short,
    }
}

fn read(s: &Session, covers: &Path) -> Option<Line> {
    let props = s.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
    let title = props.Title().ok()?.to_string();
    if title.is_empty() {
        return None;
    }
    let artist = props.Artist().map(|a| a.to_string()).unwrap_or_default();
    let info = s.GetPlaybackInfo().ok()?;
    let controls = info.Controls().ok()?;
    let t = s.GetTimelineProperties().ok()?;
    let secs = |d: i64| d as f64 / 1e7;
    let start = t.StartTime().map_or(0, |x| x.Duration);
    let updated = t.LastUpdatedTime().map_or(0, |x| x.UniversalTime);
    let playing = info.PlaybackStatus().is_ok_and(|st| st == Status::Playing);
    let cover = cover_file(covers, &title, &artist);
    if !cover.exists() {
        save_cover(&props, &cover);
    }
    Some(Line {
        app: shown_name(&s.SourceAppUserModelId().map(|x| x.to_string()).unwrap_or_default()),
        album: props.AlbumTitle().map(|a| a.to_string()).unwrap_or_default(),
        title,
        artist,
        duration: secs(t.EndTime().map_or(0, |x| x.Duration) - start).max(0.0),
        elapsed: secs(t.Position().map_or(0, |x| x.Duration) - start).max(0.0),
        at: if updated > 0 { (updated - UNIX_EPOCH_100NS) as f64 / 1e7 } else { unix() },
        rate: info.PlaybackRate().and_then(|r| r.Value()).unwrap_or(1.0),
        playing,
        can_next: controls.IsNextEnabled().unwrap_or(false),
        can_prev: controls.IsPreviousEnabled().unwrap_or(false),
        can_seek: controls.IsPlaybackPositionEnabled().unwrap_or(false),
        cover: cover.exists().then_some(cover),
    })
}

/// Writes the session's picture to `to`, if it has one.
fn save_cover(props: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties, to: &Path) {
    let bytes = (|| -> windows::core::Result<Vec<u8>> {
        let stream = props.Thumbnail()?.OpenReadAsync()?.join()?;
        let n = stream.Size()? as u32;
        let reader = DataReader::CreateDataReader(&stream)?;
        reader.LoadAsync(n)?.join()?;
        let mut buf = vec![0u8; n as usize];
        reader.ReadBytes(&mut buf)?;
        Ok(buf)
    })();
    if let Ok(b) = bytes
        && !b.is_empty()
    {
        let _ = std::fs::write(to, b);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn names_come_from_session_ids() {
        assert_eq!(super::app_name("Spotify.exe"), "Spotify");
        assert_eq!(super::app_name("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"), "Spotify");
        assert_eq!(super::app_name("Chrome"), "Chrome");
    }
}
