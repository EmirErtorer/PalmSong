//! Tauri shell: owns the engine, exposes commands, streams meters and status
//! to the windows, and runs the menu-bar extra.

#[cfg(debug_assertions)]
mod devbridge;
mod backup;
mod game;
mod covers;
mod facts;
mod keep;
mod library;
mod playlists;
mod media;
mod nowplaying;
mod remote;
mod report;
mod resume;
mod settings;
mod storage;
mod tray;
mod updates;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait};
use crossbeam_channel::{Receiver, Sender};
use engine::device::{DeviceCmd, DeviceStatus, TestRoute};
use engine::feel::{FeelMode, FeelParams};
use engine::library::Track;
use engine::listen::{ListenSettings, ListenState};
use engine::prepare::PrepareStatus;
use engine::song::models::Model;
use engine::tap::SoundApp;
use engine::testsignals::TestSignal;
use engine::tour::{self, Instrument};
use engine::{Engine, PlayerStatus};
use parking_lot::Mutex;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};

use library::Library;
use engine::song::whisper::LyricsModel;
use engine::translate::Kind as TranslateKind;
use playlists::{Entry, Playlist, Playlists};
use nowplaying::{NowPlaying, OtherSong};
use remote::Press;
use resume::Resume;
use settings::{Settings, SettingsStore};

pub struct AppState {
    pub engine: Arc<Engine>,
    pub library: Arc<Mutex<Library>>,
    pub playlists: Mutex<Playlists>,
    pub settings: Mutex<Settings>,
    store: SettingsStore,
    now: NowPlaying,
    resume: Resume,
    /// Which windows are in front: 1 the main one, 2 the panel.
    front: AtomicU8,
    /// The welcome is open and gets the controller's buttons.
    touring: AtomicBool,
    /// A page that uses the buttons is open.
    pads: AtomicBool,
}

/// What media keys and the controller ask for. It's done on a thread of its
/// own: opening a song can take long.
pub enum Do {
    Act(&'static str),
    Seek(f64),
    Press(Press),
}

/// Something changed with the controller, to show for a moment.
#[derive(Serialize, Clone)]
struct Hud {
    text: String,
    /// 0..1, if it's a level.
    value: Option<f32>,
}

impl AppState {
    /// Change the settings, use and save them, and tell the windows.
    pub fn change(&self, app: &AppHandle, f: impl FnOnce(&mut Settings)) {
        let (old, new) = {
            let mut s = self.settings.lock();
            let old = s.clone();
            f(&mut s);
            s.remember_sync();
            s.remember_feel();
            if *s != old {
                self.store.save(&s);
            }
            (old, s.clone())
        };
        self.apply_settings(&new, Some(&old));
        let _ = app.emit("settings", new);
    }

    /// The song that's heard from another app, if it says what it is.
    fn other(&self) -> Option<OtherSong> {
        let heard = self.engine.status().listening?.state == ListenState::Hearing;
        self.now.song(heard)
    }

    /// PalmSong is about to play something itself: pause the other app.
    pub fn hush(&self) {
        if self.other().is_some_and(|s| s.playing) {
            self.now.tell("pause");
        }
    }

    /// The play, pause, next and previous buttons, wherever they are. They
    /// are for what's shown: the song from the library, or the other app's.
    /// Nothing happens during a game or a calibration.
    pub fn act(&self, what: &str) {
        let e = &self.engine;
        if e.busy() {
            return;
        }
        let other = self.other();
        match what {
            "toggle" => match other {
                Some(s) => self.now.tell(if s.playing { "pause" } else { "play" }),
                // Without a song that's known, stop listening.
                None => e.toggle(),
            },
            // The song from the library, also while listening.
            "play" => {
                self.hush();
                e.play();
            }
            "pause" => e.pause(),
            "next" | "prev" if other.is_some() => self.now.tell(what),
            "next" | "prev" if e.listening() => {}
            "next" => e.next(),
            "prev" => e.prev(),
            "stop" => {
                e.stop_listening();
                e.player.stop();
            }
            _ => {}
        }
    }

    fn seek(&self, secs: f64) {
        match self.other() {
            Some(_) => self.now.tell(&format!("seek {secs}")),
            None => self.engine.seek(secs),
        }
    }

    /// A button on the controller, while PalmSong is in front.
    fn press(&self, app: &AppHandle, p: Press) {
        let hud = |text: &str, value| {
            let _ = app.emit("hud", Hud { text: text.into(), value });
        };
        match p {
            Press::Cross => self.act("toggle"),
            Press::L1 => self.act("prev"),
            Press::R1 => self.act("next"),
            Press::Up | Press::Down => {
                let step = if p == Press::Up { 0.1 } else { -0.1 };
                let mut now = 0.0;
                self.change(app, |s| {
                    // In whole steps of 10 %.
                    let m = (s.params.master * 10.0).round() / 10.0 + step;
                    s.params.master = (m * 10.0).round().clamp(0.0, 10.0) / 10.0;
                    now = s.params.master;
                });
                hud("Intensity", Some(now));
            }
            Press::Left | Press::Right => {
                let listening = self.engine.listening();
                let mut name = "";
                self.change(app, |s| {
                    let (m, n) = next_mode(s.params.mode, p == Press::Right, listening);
                    s.params.mode = m;
                    name = n;
                });
                hud(name, None);
            }
            Press::Circle => {}
        }
    }

    /// Use these settings; with `old`, only what's different.
    fn apply_settings(&self, s: &Settings, old: Option<&Settings>) {
        let e = &self.engine;
        macro_rules! changed {
            ($f:ident) => {
                old.is_none_or(|o| o.$f != s.$f)
            };
        }
        if changed!(params) {
            e.set_params(s.params);
        }
        if changed!(volume) {
            e.set_volume(s.volume);
        }
        if changed!(offset_ms) {
            e.set_offset_ms(s.offset_ms);
        }
        if changed!(shuffle) {
            e.set_shuffle(s.shuffle);
        }
        if changed!(shrink_covers) {
            engine::covers::set_shrink(s.shrink_covers);
        }
        if changed!(level_volume) {
            e.set_levelling(s.level_volume);
        }
        if changed!(repeat) {
            e.set_repeat(s.repeat);
        }
        if changed!(haptics_path) {
            e.device_cmd(DeviceCmd::SetPath(s.haptics_path));
        }
        if changed!(lowpass) {
            e.device_cmd(DeviceCmd::SetLowPass(s.lowpass));
        }
        if changed!(lights) {
            e.device_cmd(DeviceCmd::SetLights(s.lights));
        }
        if changed!(triggers) {
            e.device_cmd(DeviceCmd::SetTriggers(s.triggers));
        }
        // HT-Demucs's weights may not be shared, so release builds always use
        // Spleeter; the choice is only for testing in debug builds.
        if changed!(separation) && cfg!(debug_assertions) {
            e.set_separation(s.separation);
        }
        if changed!(translate_to) {
            e.set_translate_to(s.translate_to.clone());
        }
        if changed!(write_lyrics) || changed!(lyrics_model) {
            e.set_lyrics_model(s.write_lyrics.then_some(s.lyrics_model));
        }
    }
}

/// The mode before or after this one, and its name.
fn next_mode(m: FeelMode, forward: bool, listening: bool) -> (FeelMode, &'static str) {
    const MODES: [(FeelMode, &str); 4] = [
        (FeelMode::Song, "Song"),
        (FeelMode::Subwoofer, "Subwoofer"),
        (FeelMode::Beat, "Beat"),
        (FeelMode::Hybrid, "Hybrid"),
    ];
    // Song mode needs a file; other apps' sound feels like Hybrid instead.
    let (modes, m) = match (listening, m) {
        (true, FeelMode::Song) => (&MODES[1..], FeelMode::Hybrid),
        (true, m) => (&MODES[1..], m),
        (false, m) => (&MODES[..], m),
    };
    let i = modes.iter().position(|x| x.0 == m).unwrap_or(0);
    let n = modes.len();
    modes[(i + if forward { 1 } else { n - 1 }) % n]
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct StatusPayload {
    player: PlayerStatus,
    /// What another app plays, while listening.
    other: Option<OtherSong>,
    device: DeviceStatus,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Bootstrap {
    settings: Settings,
    library: Vec<Track>,
    queue: Vec<Track>,
    queue_index: Option<usize>,
    player: PlayerStatus,
    other: Option<OtherSong>,
    device: DeviceStatus,
    /// Can this macOS let PalmSong hear other apps?
    can_listen: bool,
}

type CmdResult<T> = Result<T, String>;

fn status_payload(st: &AppState) -> StatusPayload {
    StatusPayload {
        player: st.engine.status(),
        other: st.other(),
        device: st.engine.device_status(),
    }
}

#[tauri::command]
fn bootstrap(st: State<'_, AppState>) -> Bootstrap {
    let (queue, queue_index) = st.engine.queue();
    Bootstrap {
        settings: st.settings.lock().clone(),
        library: st.library.lock().tracks.clone(),
        queue,
        queue_index,
        player: st.engine.status(),
        other: st.other(),
        device: st.engine.device_status(),
        can_listen: engine::tap::supported(),
    }
}

#[tauri::command]
fn get_status(st: State<'_, AppState>) -> StatusPayload {
    status_payload(&st)
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct ScanProgress {
    done: usize,
    total: usize,
    finished: bool,
}

/// Add files or folders. Scans in the background and emits `library`
/// (the full list) and `scan-progress` events. With `play`, the first new
/// track starts playing as soon as it is scanned.
#[tauri::command]
fn library_add(app: AppHandle, st: State<'_, AppState>, paths: Vec<String>, play: bool) {
    remember_folders(&app, &st, &paths);
    let lib = st.library.clone();
    let engine = st.engine.clone();
    let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    std::thread::spawn(move || {
        let mut started = !play;
        // The whole list goes to the window at most once a second: a big
        // folder would otherwise resend thousands of songs every few files.
        let mut sent = std::time::Instant::now();
        let added = library::scan_into(&lib, paths, true, |done, total, batch| {
            let _ = app.emit(
                "scan-progress",
                ScanProgress {
                    done,
                    total,
                    finished: done >= total,
                },
            );
            if sent.elapsed() >= std::time::Duration::from_secs(1) {
                sent = std::time::Instant::now();
                let _ = app.emit("library", lib.lock().tracks.clone());
            }
            if !started && let Some(first) = batch.iter().find(|t| t.error.is_none()) {
                started = true;
                app.state::<AppState>().hush();
                engine.set_queue(vec![first.clone()], Some(0));
            }
        });
        if play && !added.is_empty() {
            // Queue everything that was added, keeping the started track first.
            let (queue, idx) = engine.queue();
            if let Some(cur) = idx.and_then(|i| queue.get(i)).cloned() {
                let rest: Vec<Track> = added
                    .into_iter()
                    .filter(|t| t.id != cur.id && t.error.is_none())
                    .collect();
                engine.add_to_queue(rest);
            }
        }
        let _ = app.emit("library", lib.lock().tracks.clone());
        let (q, i) = engine.queue();
        let _ = app.emit("queue", (q, i));
        relink_playlists(&app);
    });
}

/// Pick up new files in the library's folders, mark files that went away,
/// and when a missing song turns up elsewhere (moved or renamed), keep it
/// in its playlists under the new place.
fn rescan_folders(app: &AppHandle) {
    let st = app.state::<AppState>();
    let folders: Vec<PathBuf> = st.settings.lock().folders.iter().map(PathBuf::from).filter(|p| p.is_dir()).collect();
    // Files that went away or came back.
    let mut changed = false;
    for t in st.library.lock().tracks.iter_mut() {
        let there = t.path.exists();
        if !there && t.error.is_none() {
            t.error = Some("file not found".into());
            changed = true;
        } else if there && t.error.as_deref() == Some("file not found") {
            t.error = None;
            changed = true;
        }
    }
    let added = if folders.is_empty() { Vec::new() } else { library::scan_into(&st.library, folders, false, |_, _, _| {}) };
    let mut moved: Vec<(String, String)> = Vec::new();
    if !added.is_empty() {
        let mut lib = st.library.lock();
        let gone: Vec<Track> = lib.tracks.iter().filter(|t| t.error.as_deref() == Some("file not found")).cloned().collect();
        for g in gone {
            let same = added.iter().find(|n| {
                // Details changed in PalmSong aren't in the file: go by its name.
                let named = if g.edited { n.path.file_name() == g.path.file_name() } else { n.title == g.title && n.artist == g.artist };
                n.error.is_none()
                    && named
                    && match (n.duration, g.duration) {
                        (Some(a), Some(b)) => (a - b).abs() < 1.0,
                        _ => false,
                    }
            });
            if let Some(n) = same {
                moved.push((g.id.clone(), n.id.clone()));
                if let Some(t) = lib.tracks.iter_mut().find(|t| t.id == n.id).filter(|_| g.edited) {
                    t.details_from(&g);
                }
            }
        }
        let gone_ids: Vec<String> = moved.iter().map(|(o, _)| o.clone()).collect();
        lib.remove(&gone_ids);
        changed = true;
    }
    if changed {
        st.library.lock().save();
        let _ = app.emit("library", st.library.lock().tracks.clone());
    }
    if !moved.is_empty() {
        let tracks = st.library.lock().tracks.clone();
        let mut pl = st.playlists.lock();
        for p in &mut pl.lists {
            for e in &mut p.entries {
                if let Some((_, new)) = moved.iter().find(|(old, _)| *old == e.id) {
                    if let Some(t) = tracks.iter().find(|t| &t.id == new) {
                        e.id = t.id.clone();
                        e.path = t.path.clone();
                    }
                }
            }
        }
        pl.save();
        let _ = app.emit("playlists", pl.lists.clone());
    }
    if !added.is_empty() {
        relink_playlists(app);
    }
}

/// Tags read by an older version (no year, genre, disc) are read again,
/// quietly, a few files at a time.
fn refresh_tags(app: &AppHandle) {
    let st = app.state::<AppState>();
    let (old, cover_dir): (Vec<PathBuf>, PathBuf) = {
        let lib = st.library.lock();
        let mut seen = std::collections::HashSet::new();
        (
            lib.tracks
                .iter()
                .filter(|t| t.tags < engine::library::TAGS_VERSION && t.error.is_none())
                .filter(|t| seen.insert(t.path.clone()))
                .map(|t| t.path.clone())
                .collect(),
            lib.cover_dir.clone(),
        )
    };
    if old.is_empty() {
        return;
    }
    for (n, path) in old.iter().enumerate() {
        let fresh = engine::library::scan_file(path, &cover_dir);
        {
            let mut lib = st.library.lock();
            for t in lib.tracks.iter_mut().filter(|t| &t.path == path) {
                let Some(f) = fresh.iter().find(|f| f.id == t.id) else { continue };
                t.cover = t.cover.take().or_else(|| f.cover.clone());
                // Details changed by hand stay.
                if !t.edited {
                    t.year = f.year;
                    t.genre = f.genre.clone();
                    t.album_artist = f.album_artist.clone();
                    t.disc_number = f.disc_number;
                }
            }
            for t in lib.tracks.iter_mut().filter(|t| &t.path == path) {
                t.tags = engine::library::TAGS_VERSION;
            }
        }
        if n % 200 == 199 {
            let _ = app.emit("library", st.library.lock().tracks.clone());
        }
    }
    st.library.lock().save();
    let _ = app.emit("library", st.library.lock().tracks.clone());
}

/// Folders added to the library are watched from then on (one inside a
/// watched folder isn't added twice; one around watched folders replaces them).
fn remember_folders(app: &AppHandle, st: &AppState, paths: &[String]) {
    let dirs: Vec<PathBuf> = paths.iter().map(PathBuf::from).filter(|p| p.is_dir()).collect();
    if dirs.is_empty() {
        return;
    }
    let mut s = st.settings.lock().clone();
    let mut list: Vec<PathBuf> = s.folders.iter().map(PathBuf::from).collect();
    for d in dirs {
        if list.iter().any(|f| d.starts_with(f)) {
            continue;
        }
        list.retain(|f| !f.starts_with(&d));
        list.push(d);
    }
    let folders: Vec<String> = list.iter().map(|p| p.to_string_lossy().to_string()).collect();
    if folders == s.folders {
        return;
    }
    s.folders = folders;
    st.store.save(&s);
    *st.settings.lock() = s.clone();
    let _ = app.emit("settings", s);
}

/// After songs were added, lists that knew them by file find them again.
fn relink_playlists(app: &AppHandle) {
    let st = app.state::<AppState>();
    let tracks = st.library.lock().tracks.clone();
    let mut pl = st.playlists.lock();
    if pl.relink(&tracks) {
        pl.save();
        let _ = app.emit("playlists", pl.lists.clone());
    }
}

#[tauri::command]
fn playlists_get(st: State<'_, AppState>) -> Vec<Playlist> {
    st.playlists.lock().lists.clone()
}

/// Make a list or change one: the whole list is sent each time.
#[tauri::command]
fn playlist_put(app: AppHandle, st: State<'_, AppState>, playlist: Playlist) {
    let mut pl = st.playlists.lock();
    pl.put(playlist);
    pl.save();
    let _ = app.emit("playlists", pl.lists.clone());
    drop(pl);
    covers::tidy_chosen(&st);
}

#[tauri::command]
fn playlist_delete(app: AppHandle, st: State<'_, AppState>, id: String) {
    let mut pl = st.playlists.lock();
    pl.delete(&id);
    pl.save();
    let _ = app.emit("playlists", pl.lists.clone());
    drop(pl);
    covers::tidy_chosen(&st);
}

/// A cover from a picture file or a song's cover art.
#[derive(serde::Deserialize)]
struct CoverFrom {
    file: Option<String>,
    song: Option<String>,
}

/// A copy of it to keep (see `engine::covers::save_chosen`).
fn choose_cover(st: &AppState, from: CoverFrom) -> CmdResult<PathBuf> {
    let from = match (from.file, from.song) {
        (Some(f), _) => PathBuf::from(f),
        (None, Some(id)) => track_by_id(st, id)?.cover.ok_or("That song has no cover art.")?,
        (None, None) => return Err("No picture given.".into()),
    };
    let len = std::fs::metadata(&from).map_err(|_| "That file isn't there any more.".to_string())?.len();
    if len > engine::covers::MAX_CHOSEN_BYTES {
        return Err(format!("That picture is too big (over {} MB).", engine::covers::MAX_CHOSEN_BYTES >> 20));
    }
    let data = std::fs::read(&from).map_err(|e| format!("Couldn't read that file: {e}"))?;
    Ok(engine::covers::save_chosen(&covers::chosen_dir(st), &data)?)
}

/// Make a playlist cover (the list itself is saved by playlist_put).
#[tauri::command(async)]
fn playlist_cover_make(st: State<'_, AppState>, from: CoverFrom) -> CmdResult<PathBuf> {
    choose_cover(&st, from)
}

/// Change songs' details in the library; their files stay as they are.
#[tauri::command(async)]
fn details_edit(app: AppHandle, st: State<'_, AppState>, ids: Vec<String>, details: engine::library::Details, cover: Option<CoverFrom>) -> CmdResult<()> {
    let cover = cover.map(|c| choose_cover(&st, c)).transpose()?;
    change_tracks(&app, &st, &ids, |t| t.edit(&details, cover.as_deref()));
    Ok(())
}

/// Give songs the details in their files back.
#[tauri::command(async)]
fn details_reset(app: AppHandle, st: State<'_, AppState>, ids: Vec<String>) -> CmdResult<()> {
    let (tracks, cover_dir) = {
        let lib = st.library.lock();
        (lib.by_ids(&ids), lib.cover_dir.clone())
    };
    let mut fresh: HashMap<String, Track> = HashMap::new();
    for t in tracks.iter().filter(|t| t.edited) {
        if !fresh.contains_key(&t.id) {
            fresh.extend(engine::library::scan_file(&t.path, &cover_dir).into_iter().map(|f| (f.id.clone(), f)));
        }
    }
    fresh.retain(|_, f| f.error.is_none());
    if fresh.is_empty() {
        return Err("The file can't be read right now, so its details stay as they are.".into());
    }
    change_tracks(&app, &st, &ids, |t| {
        if let Some(f) = fresh.get(&t.id) {
            t.details_from(f);
        }
    });
    Ok(())
}

/// Change songs in the library and wherever they're queued, and show it.
fn change_tracks(app: &AppHandle, st: &AppState, ids: &[String], change: impl Fn(&mut Track)) {
    let ids: HashSet<&String> = ids.iter().collect();
    let changed: HashMap<String, Track> = {
        let mut lib = st.library.lock();
        let changed = lib
            .tracks
            .iter_mut()
            .filter(|t| ids.contains(&t.id))
            .map(|t| {
                change(t);
                (t.id.clone(), t.clone())
            })
            .collect();
        lib.save();
        let _ = app.emit("library", lib.tracks.clone());
        changed
    };
    st.engine.refresh_tracks(&changed);
    emit_queue(app, st);
    let _ = app.emit("status", status_payload(st));
    covers::tidy_chosen(st);
}

/// Read an .m3u: songs that exist join the library, the rest stay in the
/// list greyed out. Returns the new list's id.
#[tauri::command(async)]
fn playlist_import(app: AppHandle, st: State<'_, AppState>, path: String) -> CmdResult<String> {
    let path = PathBuf::from(path);
    let bytes = std::fs::read(&path).map_err(|e| format!("Couldn't read {}: {e}", path.display()))?;
    let text = String::from_utf8(bytes.clone()).unwrap_or_else(|_| bytes.iter().map(|&b| b as char).collect());
    let dir = path.parent().unwrap_or(std::path::Path::new("/"));
    let items = playlists::read_m3u(&text, dir);
    if items.is_empty() {
        return Err("That playlist has no songs in it.".into());
    }
    let found: Vec<PathBuf> = items.iter().map(|i| i.path.clone()).filter(|p| p.is_file()).collect();
    if !found.is_empty() {
        library::scan_into(&st.library, found, true, |_, _, _| {});
        let _ = app.emit("library", st.library.lock().tracks.clone());
    }
    let tracks = st.library.lock().tracks.clone();
    // A list from someone else: their songs are found here by name.
    let names = playlists::ByName::new(&tracks);
    let mut entries = Vec::new();
    for it in items {
        let mut matched: Vec<Entry> = tracks.iter().filter(|t| t.path == it.path).map(Entry::of).collect();
        if matched.is_empty() && let Some(t) = it.title.as_deref().and_then(|n| names.find(n)) {
            take_lyrics(&st, t, &it.path.with_extension("lrc"));
            matched.push(Entry::of(t));
        }
        if matched.is_empty() {
            let stem = it.path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            matched.push(Entry {
                id: format!("missing:{}", it.path.display()),
                path: it.path,
                title: it.title.unwrap_or(stem),
                artist: None,
            });
        }
        entries.append(&mut matched);
    }
    let id = playlists::new_id();
    let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Imported".into());
    let mut pl = st.playlists.lock();
    pl.put(Playlist { id: id.clone(), name, entries, smart: None, cover: None });
    pl.save();
    let _ = app.emit("playlists", pl.lists.clone());
    Ok(id)
}

/// Write a picture or video made in the window (the body of the request) to
/// the file chosen for it.
#[tauri::command(async)]
fn save_shared(request: tauri::ipc::Request<'_>) -> CmdResult<()> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err("There's nothing to save.".into());
    };
    let path = request.headers().get("path").and_then(|p| p.to_str().ok()).unwrap_or_default();
    let path = PathBuf::from(percent_encoding::percent_decode_str(path).decode_utf8_lossy().as_ref());
    if !path.extension().is_some_and(|e| ["png", "mp4", "webm"].iter().any(|k| e.eq_ignore_ascii_case(k))) {
        return Err("That isn't a picture or a video.".into());
    }
    std::fs::write(&path, bytes).map_err(|e| format!("It couldn't be saved: {e}"))
}

/// Put a PNG made in the window (the body of the request) on the clipboard.
/// On the main thread, where the Mac wants its clipboard used.
#[tauri::command]
fn copy_picture(request: tauri::ipc::Request<'_>) -> CmdResult<()> {
    let tauri::ipc::InvokeBody::Raw(png) = request.body() else {
        return Err("There's nothing to copy.".into());
    };
    if !png.starts_with(b"\x89PNG") {
        return Err("That isn't a picture.".into());
    }
    to_clipboard(c"public.png", png)
}

/// Put a text on the clipboard.
#[tauri::command]
fn copy_text(text: String) -> CmdResult<()> {
    to_clipboard(c"public.utf8-plain-text", text.as_bytes())
}

/// The Mac's web view refuses to copy, so the app does it there.
#[cfg(target_os = "macos")]
fn to_clipboard(kind: &std::ffi::CStr, bytes: &[u8]) -> CmdResult<()> {
    use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};
    // SAFETY: plain AppKit calls with the types they're declared with;
    // NSData copies the bytes, and the string ends in 0.
    let done: bool = unsafe {
        let data: Retained<AnyObject> =
            msg_send![class!(NSData), dataWithBytes: bytes.as_ptr().cast::<std::ffi::c_void>(), length: bytes.len()];
        let kind: Retained<AnyObject> = msg_send![class!(NSString), stringWithUTF8String: kind.as_ptr()];
        let board: Retained<AnyObject> = msg_send![class!(NSPasteboard), generalPasteboard];
        let _: isize = msg_send![&*board, clearContents];
        msg_send![&*board, setData: &*data, forType: &*kind]
    };
    if done { Ok(()) } else { Err("The clipboard didn't take it. Try again.".into()) }
}

#[cfg(not(target_os = "macos"))]
fn to_clipboard(_: &std::ffi::CStr, _: &[u8]) -> CmdResult<()> {
    Err("Copying is done by the window here.".into())
}

/// Write these songs as an .m3u8.
#[tauri::command(async)]
fn playlist_export(st: State<'_, AppState>, path: String, entries: Vec<Entry>) -> CmdResult<()> {
    let text = playlists::write_m3u(&entries, &st.library.lock().tracks, |_, e| e.path.display().to_string());
    std::fs::write(&path, text).map_err(|e| format!("Couldn't save the playlist: {e}"))
}

/// Lyrics that came with a list go beside a song that has none.
fn take_lyrics(st: &AppState, t: &Track, lrc: &std::path::Path) {
    let own = t.path.with_extension("lrc");
    if !lrc.is_file() || own.exists() || st.engine.lyrics_for(&t.path, t.start).is_some() {
        return;
    }
    if std::fs::copy(lrc, &own).is_ok() {
        st.engine.lyrics_changed(&t.path);
    }
}

/// Make a folder to pass on: the list, and the lyrics of its songs beside it.
/// Anyone with the same songs gets the list and the words by importing it.
/// Returns how many songs have lyrics in it.
#[tauri::command(async)]
fn playlist_share(st: State<'_, AppState>, path: String, entries: Vec<Entry>) -> CmdResult<usize> {
    let dir = PathBuf::from(path);
    let cant = |e: std::io::Error| format!("Couldn't save the playlist: {e}");
    let tracks = st.library.lock().tracks.clone();
    let mut seen = HashSet::new();
    let names: Vec<String> = entries
        .iter()
        .map(|e| {
            let name = playlists::file_name(&playlists::name_of(e, &tracks));
            (1..).map(|n| if n == 1 { name.clone() } else { format!("{name} ({n})") }).find(|n| seen.insert(n.to_lowercase())).unwrap_or(name.clone())
        })
        .collect();
    std::fs::create_dir_all(&dir).map_err(cant)?;
    let list = playlists::file_name(&dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
    let text = playlists::write_m3u(&entries, &tracks, |i, e| {
        let ext = e.path.extension().map(|x| x.to_string_lossy().into_owned()).unwrap_or_else(|| "mp3".into());
        format!("{}.{ext}", names[i])
    });
    std::fs::write(dir.join(format!("{list}.m3u8")), text).map_err(cant)?;
    let mut with = 0;
    for (e, name) in entries.iter().zip(&names) {
        let Some(t) = tracks.iter().find(|t| t.id == e.id) else { continue };
        let Some(l) = st.engine.lyrics_for(&t.path, t.start) else { continue };
        let text = if l.timing == engine::lyrics::Timing::None {
            l.lines.iter().map(|x| format!("{}\n", x.text)).collect()
        } else {
            engine::lyrics::to_lrc(&l.lines, &l.voices, l.singers_set, 0.0)
        };
        std::fs::write(dir.join(format!("{name}.lrc")), text).map_err(cant)?;
        with += 1;
    }
    Ok(with)
}

#[tauri::command(async)]
fn storage_info(st: State<'_, AppState>) -> Vec<storage::Space> {
    storage::info(&st)
}

#[tauri::command(async)]
fn storage_clear(st: State<'_, AppState>, kind: storage::Kind) -> Vec<storage::Space> {
    storage::clear(&st, kind);
    if kind == storage::Kind::Words
        && let Some(p) = st.engine.current_path()
    {
        st.engine.lyrics_changed(&p);
    }
    facts::refresh();
    storage::info(&st)
}

#[tauri::command(async)]
fn bug_report(st: State<'_, AppState>) -> report::Report {
    report::make(&st)
}

/// Something went wrong in a window: into the log with it.
#[tauri::command]
fn window_error(text: String) {
    log::error!("window: {}", text.chars().take(2000).collect::<String>());
}

fn backup_places(app: &AppHandle, st: &AppState) -> CmdResult<backup::Places> {
    let (data, covers) = {
        let lib = st.library.lock();
        (lib.data_dir().to_path_buf(), lib.cover_dir.clone())
    };
    Ok(backup::Places {
        data,
        config: app.path().app_config_dir().map_err(|e| e.to_string())?,
        covers,
        chosen: covers::chosen_dir(st),
        analysis: st.engine.cache().dir().to_path_buf(),
    })
}

type Page = std::collections::BTreeMap<String, String>;

#[tauri::command(async)]
fn backup_make(app: AppHandle, st: State<'_, AppState>, path: String, page: Page) -> CmdResult<backup::Contents> {
    let b = backup::Backup::make(&backup_places(&app, &st)?, page);
    b.save(&PathBuf::from(path))?;
    Ok(b.contents())
}

/// What's in a backup, without using it.
#[tauri::command(async)]
fn backup_look(path: String) -> CmdResult<backup::Contents> {
    Ok(backup::Backup::read(&PathBuf::from(path))?.contents())
}

/// Use a backup in place of what's here, which is kept as a backup itself.
/// Returns what the window kept; PalmSong must start again right after.
#[tauri::command(async)]
fn backup_restore(app: AppHandle, st: State<'_, AppState>, path: String, page: Page) -> CmdResult<Page> {
    let b = backup::Backup::read(&PathBuf::from(path))?;
    let at = backup_places(&app, &st)?;
    backup::Backup::make(&at, page).save(&at.data.join("before-restore.palmsong"))?;
    let now = st.settings.lock().clone();
    st.engine.prepare_stop();
    b.restore(&at, &now)?;
    Ok(b.page)
}

#[tauri::command]
fn start_again(app: AppHandle) {
    app.restart();
}

/// Keep one copy of songs that are there twice: each `[gone, kept]` pair is
/// swapped in the playlists, and the first leaves the library.
#[tauri::command]
fn library_merge(app: AppHandle, st: State<'_, AppState>, pairs: Vec<(String, String)>) {
    let (gone, kept): (Vec<String>, Vec<String>) = pairs.into_iter().unzip();
    let kept = st.library.lock().by_ids(&kept);
    if kept.len() != gone.len() {
        return;
    }
    let to: HashMap<&String, &Track> = gone.iter().zip(&kept).collect();
    {
        let mut pl = st.playlists.lock();
        pl.swap(&to);
        pl.save();
        let _ = app.emit("playlists", pl.lists.clone());
    }
    st.change(&app, |s| gone.iter().zip(&kept).for_each(|(g, k)| s.move_feel(g, &k.id)));
    library_remove(app.clone(), app.state(), gone);
}

#[tauri::command]
fn library_remove(app: AppHandle, st: State<'_, AppState>, ids: Vec<String>) {
    let mut lib = st.library.lock();
    let mut gone: HashSet<PathBuf> = lib.by_ids(&ids).into_iter().map(|t| t.path).collect();
    lib.remove(&ids);
    lib.save();
    // Several songs can share one file (cue sheets).
    for t in &lib.tracks {
        gone.remove(&t.path);
    }
    st.engine.prepare_forget(&gone);
    let _ = app.emit("library", lib.tracks.clone());
}

#[tauri::command]
fn library_clear(app: AppHandle, st: State<'_, AppState>) {
    let mut lib = st.library.lock();
    st.engine.prepare_stop();
    let all: Vec<String> = lib.tracks.iter().map(|t| t.id.clone()).collect();
    lib.remove(&all);
    lib.save();
    let _ = app.emit("library", Vec::<Track>::new());
}

fn emit_queue(app: &AppHandle, st: &AppState) {
    let (q, i) = st.engine.queue();
    let _ = app.emit("queue", (q, i));
    st.resume.save(&st.engine);
}

// Commands that open a song run off the main thread. The first time macOS may
// ask about the folder it's in, and opening then waits for the answer.
#[tauri::command(async)]
fn queue_set(app: AppHandle, st: State<'_, AppState>, ids: Vec<String>, start: Option<usize>) {
    let tracks = st.library.lock().by_ids(&ids);
    if start.is_some() {
        st.hush();
    }
    st.engine.set_queue(tracks, start);
    emit_queue(&app, &st);
}

/// Play these songs shuffled.
#[tauri::command]
fn play_shuffled(app: AppHandle, st: State<'_, AppState>, ids: Vec<String>) {
    let tracks = st.library.lock().by_ids(&ids);
    st.hush();
    st.engine.play_shuffled(tracks);
    emit_queue(&app, &st);
}

/// The favourites (the pages keep them), which shuffle plays sooner.
#[tauri::command]
fn set_liked(st: State<'_, AppState>, ids: std::collections::HashSet<String>) {
    st.engine.set_liked(ids);
}

#[tauri::command]
fn queue_add(app: AppHandle, st: State<'_, AppState>, ids: Vec<String>) {
    let tracks = st.library.lock().by_ids(&ids);
    st.engine.add_to_queue(tracks);
    emit_queue(&app, &st);
}

/// Queue songs after everything already queued.
#[tauri::command(async)]
fn queue_add_end(app: AppHandle, st: State<'_, AppState>, ids: Vec<String>) {
    let tracks = st.library.lock().by_ids(&ids);
    st.engine.add_to_queue_end(tracks);
    emit_queue(&app, &st);
}

#[tauri::command(async)]
fn queue_move(app: AppHandle, st: State<'_, AppState>, from: usize, to: usize) {
    st.engine.move_in_queue(from, to);
    emit_queue(&app, &st);
}

/// Drop everything queued after the current song.
#[tauri::command(async)]
fn queue_clear(app: AppHandle, st: State<'_, AppState>) {
    st.engine.clear_queue_next();
    emit_queue(&app, &st);
}

/// Show a song's file in Finder (Explorer, the file manager).
#[tauri::command]
fn reveal_file(path: String) -> CmdResult<()> {
    let p = PathBuf::from(&path);
    if !p.exists() {
        return Err("The file isn't there any more".into());
    }
    #[cfg(target_os = "macos")]
    let r = std::process::Command::new("open").arg("-R").arg(&p).spawn();
    #[cfg(target_os = "windows")]
    let r = std::process::Command::new("explorer").arg(format!("/select,{}", p.display())).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let r = std::process::Command::new("xdg-open").arg(p.parent().unwrap_or(&p)).spawn();
    r.map(|_| ()).map_err(|e| e.to_string())
}

/// Look in the library's folders again now.
#[tauri::command]
fn library_rescan(app: AppHandle) {
    std::thread::spawn(move || rescan_folders(&app));
}

#[tauri::command(async)]
fn queue_remove(app: AppHandle, st: State<'_, AppState>, index: usize) {
    st.engine.remove_from_queue(index);
    emit_queue(&app, &st);
}

#[tauri::command(async)]
fn play_index(st: State<'_, AppState>, index: usize) {
    st.hush();
    st.engine.play_index(index);
}

#[tauri::command(async)]
fn transport(app: AppHandle, st: State<'_, AppState>, action: String) {
    st.act(&action);
    if st.now.on() {
        let _ = app.emit("status", status_payload(&st));
    }
}

/// Apps whose sound can be picked, the ones playing first.
#[tauri::command(async)]
fn sound_apps() -> Vec<SoundApp> {
    engine::tap::pickable_apps()
}

/// Play along with what other apps play. The choice is remembered.
#[tauri::command(async)]
fn listen_start(app: AppHandle, st: State<'_, AppState>, gs: State<'_, game::GameState>, listen: ListenSettings) {
    if let Some(game) = gs.session.lock().take() {
        game.stop();
    }
    st.change(&app, |s| s.listen = listen.clone());
    let id = listen.app.as_deref().and_then(engine::tap::bundle_id);
    st.engine.listen(listen);
    st.now.follow(id.as_deref());
    let _ = app.emit("status", status_payload(&st));
}

#[tauri::command(async)]
fn listen_stop(app: AppHandle, st: State<'_, AppState>) {
    st.engine.stop_listening();
    st.now.stop();
    let _ = app.emit("status", status_payload(&st));
}

/// Opens a link or settings page with the system's own handler.
fn open_link(link: &str) -> CmdResult<()> {
    #[cfg(target_os = "macos")]
    let mut cmd = std::process::Command::new("open");
    #[cfg(windows)]
    let mut cmd = std::process::Command::new("explorer");
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut cmd = std::process::Command::new("xdg-open");
    cmd.arg(link).spawn().map(|_| ()).map_err(|e| e.to_string())
}

/// Where macOS keeps the switch that lets PalmSong hear other apps. Windows
/// and Linux ask for no permission.
#[tauri::command]
fn open_listen_permission() -> CmdResult<()> {
    if cfg!(target_os = "macos") {
        open_link("x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture")
    } else {
        Ok(())
    }
}

/// The developer's Buy Me a Coffee page, opened in the default browser.
#[tauri::command]
fn open_support() -> CmdResult<()> {
    open_link("https://buymeacoffee.com/emirertorer")
}

/// Whether there's a newer PalmSong. `now`: ask GitHub whatever the setting.
#[tauri::command(async)]
fn update_look(app: AppHandle, st: State<'_, AppState>, now: bool) -> CmdResult<updates::Update> {
    if !now && !st.settings.lock().look_for_updates {
        return Ok(updates::known(&app));
    }
    updates::look(&app, now).or_else(|e| {
        log::info!("couldn't look for updates: {e}");
        if now {
            Err("GitHub couldn't be reached. Check your internet connection and try again.".into())
        } else {
            Ok(updates::known(&app))
        }
    })
}

/// The window about the newer version was shown.
#[tauri::command(async)]
fn update_told(app: AppHandle) -> updates::Update {
    updates::told(&app);
    updates::known(&app)
}

/// How the last update went, once, right after it.
#[tauri::command(async)]
fn update_arrived(app: AppHandle) -> Option<updates::Arrived> {
    updates::arrived(&app)
}

/// Download the newer version.
#[tauri::command(async)]
fn update_get(app: AppHandle) -> CmdResult<()> {
    updates::get(&app)
}

/// Stop downloading it, or drop it.
#[tauri::command(async)]
fn update_cancel(app: AppHandle) {
    updates::forget(&app);
}

/// Put the downloaded version in place and start it. `page`: what the window
/// keeps.
#[tauri::command(async)]
fn update_install(app: AppHandle, page: Page) -> CmdResult<()> {
    let others = [
        MODEL.lock().downloading,
        LYRICS_MODEL.lock().as_ref().is_some_and(|m| m.downloading),
        TRANSLATION_DL.lock().as_ref().is_some_and(|d| d.downloading),
    ];
    if others.contains(&true) {
        return Err("Something else is still downloading, and would have to start over. Restart when it's done.".into());
    }
    updates::install(&app, page)
}

/// The page with the newest version, in the default browser.
#[tauri::command]
fn open_update() -> CmdResult<()> {
    open_link(updates::PAGE)
}

/// The words of a song in the library or the queue, with their times.
#[tauri::command(async)]
fn lyrics(st: State<'_, AppState>, id: String) -> Option<engine::lyrics::Lyrics> {
    let ids = [id];
    let track = st
        .library
        .lock()
        .by_ids(&ids)
        .pop()
        .or_else(|| st.engine.queue().0.into_iter().find(|t| t.id == ids[0]))?;
    st.engine.lyrics_for(&track.path, track.start)
}

/// What's known about each song in the library, by file.
#[tauri::command(async)]
fn song_facts(st: State<'_, AppState>) -> std::collections::HashMap<PathBuf, engine::facts::Facts> {
    st.engine.facts()
}

/// Look again soon (the library changed, lyrics were saved).
#[tauri::command]
fn song_facts_refresh() {
    facts::refresh();
}

/// What's needed to draw a song: notes, drum hits, beats, bass.
#[tauri::command(async)]
fn picture(st: State<'_, AppState>, id: String) -> Option<engine::picture::Picture> {
    let ids = [id];
    let track = st
        .library
        .lock()
        .by_ids(&ids)
        .pop()
        .or_else(|| st.engine.queue().0.into_iter().find(|t| t.id == ids[0]))?;
    st.engine.picture_for(&track.path, track.start)
}

#[tauri::command]
fn seek(st: State<'_, AppState>, secs: f64) {
    st.seek(secs);
}

/// Play the song slower, at the same pitch (until the next song).
#[tauri::command]
fn playback_speed(st: State<'_, AppState>, speed: f64) {
    st.engine.set_speed(speed);
}

#[tauri::command]
fn set_params(app: AppHandle, st: State<'_, AppState>, params: FeelParams, feel_of: Option<String>) {
    st.change(&app, |s| s.take_params(params, &feel_of));
}

/// The stem separation model Song mode needs: is it there, and is a
/// download running.
#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
struct ModelStatus {
    /// The chosen model, which the rest is about.
    model: Model,
    installed: bool,
    size_mb: f32,
    downloading: bool,
    progress: f32,
    error: Option<String>,
}

static MODEL: Mutex<ModelStatus> = Mutex::new(ModelStatus {
    model: Model::Spleeter,
    installed: false,
    size_mb: 0.0,
    downloading: false,
    progress: 0.0,
    error: None,
});

#[tauri::command]
fn model_status(st: State<'_, AppState>) -> ModelStatus {
    let mut m = MODEL.lock();
    let model = st.engine.separation();
    if m.model != model && !m.downloading {
        m.error = None;
        m.progress = 0.0;
    }
    m.model = model;
    m.installed = model.installed(&st.engine.models_dir);
    m.size_mb = model.size() as f32 / 1e6;
    m.clone()
}

/// Download (and verify) the model in the background, emitting
/// `model-progress` with a ModelStatus. When it's ready, Song mode starts
/// preparing the current song.
#[tauri::command]
fn model_download(app: AppHandle, st: State<'_, AppState>) {
    let model = st.engine.separation();
    {
        let mut m = MODEL.lock();
        if m.downloading {
            return;
        }
        m.model = model;
        m.size_mb = model.size() as f32 / 1e6;
        m.downloading = true;
        m.progress = 0.0;
        m.error = None;
    }
    let engine = st.engine.clone();
    std::thread::spawn(move || {
        let emit = |app: &AppHandle| {
            let _ = app.emit("model-progress", MODEL.lock().clone());
        };
        let mut last = 0.0f32;
        let res = model.ensure(&engine.models_dir, |got, total| {
            let p = got as f32 / total.max(1) as f32;
            if p - last > 0.01 || got == total {
                last = p;
                MODEL.lock().progress = p;
                emit(&app);
            }
        });
        {
            let mut m = MODEL.lock();
            m.downloading = false;
            match &res {
                Ok(_) => {
                    m.installed = model == engine.separation();
                    m.progress = 1.0;
                }
                Err(e) => m.error = Some(e.to_string()),
            }
        }
        emit(&app);
        if res.is_ok() {
            engine.prepare_song();
        }
    });
}

/// The lyrics model: is it there, and is a download running.
#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
struct LyricsModelStatus {
    model: LyricsModel,
    installed: bool,
    size_mb: f32,
    downloading: bool,
    progress: f32,
    error: Option<String>,
}

static LYRICS_MODEL: Mutex<Option<LyricsModelStatus>> = Mutex::new(None);

#[tauri::command]
fn lyrics_model_status(st: State<'_, AppState>, model: LyricsModel) -> LyricsModelStatus {
    let mut g = LYRICS_MODEL.lock();
    let m = g.get_or_insert_with(LyricsModelStatus::default);
    if m.model != model && !m.downloading {
        m.error = None;
        m.progress = 0.0;
        m.model = model;
    }
    let mut out = m.clone();
    out.model = model;
    out.installed = model.installed(&st.engine.models_dir);
    out.size_mb = model.spec().size as f32 / 1e6;
    out
}

/// Download (and verify) a lyrics model in the background, emitting
/// `lyrics-model-progress`. Songs prepared from then on get lyrics.
#[tauri::command]
fn lyrics_model_download(app: AppHandle, st: State<'_, AppState>, model: LyricsModel) {
    {
        let mut g = LYRICS_MODEL.lock();
        let m = g.get_or_insert_with(LyricsModelStatus::default);
        if m.downloading {
            return;
        }
        *m = LyricsModelStatus {
            model,
            installed: false,
            size_mb: model.spec().size as f32 / 1e6,
            downloading: true,
            progress: 0.0,
            error: None,
        };
    }
    let engine = st.engine.clone();
    std::thread::spawn(move || {
        let emit = |app: &AppHandle| {
            if let Some(m) = LYRICS_MODEL.lock().clone() {
                let _ = app.emit("lyrics-model-progress", m);
            }
        };
        let mut last = 0.0f32;
        let res = model.ensure(&engine.models_dir, |got, total| {
            let p = got as f32 / total.max(1) as f32;
            if p - last > 0.01 || got == total {
                last = p;
                if let Some(m) = LYRICS_MODEL.lock().as_mut() {
                    m.progress = p;
                }
                emit(&app);
            }
        });
        if let Some(m) = LYRICS_MODEL.lock().as_mut() {
            m.downloading = false;
            match &res {
                Ok(()) => {
                    m.installed = true;
                    m.progress = 1.0;
                }
                Err(e) => m.error = Some(e.to_string()),
            }
        }
        emit(&app);
        // The engine checks for the model when it prepares a song; the one
        // playing gets its lyrics now.
        if res.is_ok() {
            engine.prepare_song();
            if let Some(cur) = engine.current_path() {
                engine.catch_up_lyrics(&cur);
            }
        }
    });
}

/// Where a song's lyrics stand: its own, written, none found, waiting, off.
#[tauri::command(async)]
fn lyrics_state(st: State<'_, AppState>, id: String) -> CmdResult<engine::engine::LyricsState> {
    let track = track_by_id(&st, id)?;
    Ok(st.engine.lyrics_state(&track.path))
}

/// Delete a lyrics model (writing lyrics stops until it's downloaded again).
#[tauri::command(async)]
fn lyrics_model_delete(st: State<'_, AppState>, model: LyricsModel) -> CmdResult<()> {
    let p = st.engine.models_dir.join(model.spec().file);
    if p.exists() {
        std::fs::remove_file(&p).map_err(|e| format!("Couldn't delete the model: {e}"))?;
    }
    if let Some(m) = LYRICS_MODEL.lock().as_mut() {
        if m.model == model {
            m.installed = false;
            m.progress = 0.0;
        }
    }
    Ok(())
}

/// Lines whose starts were tapped along with the song.
#[derive(serde::Deserialize)]
struct Taps {
    lines: Vec<usize>,
    /// The other lines have times of their own.
    timed: bool,
    /// Where the song ends (seconds).
    end: f64,
}

/// Save edited lyrics as an .lrc next to the song, which then comes first.
/// `singers_set`: who sings each line was set by hand.
#[tauri::command(async)]
fn lyrics_save(
    st: State<'_, AppState>,
    id: String,
    mut lines: Vec<engine::lyrics::Line>,
    voices: Vec<String>,
    singers_set: bool,
    taps: Option<Taps>,
) -> CmdResult<()> {
    let track = track_by_id(&st, id)?;
    if let Some(t) = taps {
        st.engine.place_tapped(&track.path, track.start, &mut lines, &t.lines, t.timed, t.end);
    }
    // An .lrc that's there already is the one being edited.
    let file = engine::lyrics::lrc_path(&track.path).unwrap_or_else(|| track.path.with_extension("lrc"));
    std::fs::write(&file, engine::lyrics::to_lrc(&lines, &voices, singers_set, track.start))
        .map_err(|e| format!("Couldn't save the lyrics next to the song ({}): {e}", file.display()))?;
    st.engine.lyrics_changed(&track.path);
    // New words need a new translation.
    if st.settings.lock().translate_to.is_some() {
        st.engine.catch_up_lyrics(&track.path);
    }
    Ok(())
}

/// The track with this id, from the library or the queue.
fn track_by_id(st: &AppState, id: String) -> Result<engine::library::Track, String> {
    let ids = [id];
    st.library
        .lock()
        .by_ids(&ids)
        .pop()
        .or_else(|| st.engine.queue().0.into_iter().find(|t| t.id == ids[0]))
        .ok_or_else(|| "That song isn't in the library any more.".to_string())
}

/// Save a corrected translation as `Song.<lang>.lrc` next to the song; it
/// then comes before the machine one. `lines`: one per lyrics line.
#[tauri::command(async)]
fn translation_save(st: State<'_, AppState>, id: String, lang: String, lines: Vec<String>) -> CmdResult<()> {
    let track = track_by_id(&st, id)?;
    let lyrics = st.engine.lyrics_for(&track.path, track.start).ok_or("That song has no lyrics.")?;
    let out: Vec<engine::lyrics::Line> = lyrics
        .lines
        .iter()
        .zip(&lines)
        .filter(|(_, t)| !t.trim().is_empty())
        .map(|(l, t)| engine::lyrics::Line { text: t.trim().to_string(), words: Vec::new(), ..l.clone() })
        .collect();
    let file = engine::lyrics::translation_lrc(&track.path, &lang).ok_or("That song's file name can't be used.")?;
    std::fs::write(&file, engine::lyrics::to_lrc(&out, &[], false, track.start))
        .map_err(|e| format!("Couldn't save the translation next to the song ({}): {e}", file.display()))?;
    Ok(())
}

/// Every translation language, what each is for, and what's downloaded.
#[tauri::command(async)]
fn translation_catalog(st: State<'_, AppState>) -> engine::translate::Catalog {
    engine::translate::catalog(&st.engine.models_dir)
}

/// Delete a language's translation models (all of them with no `code`).
#[tauri::command(async)]
fn translation_remove(st: State<'_, AppState>, kind: Option<TranslateKind>, code: Option<String>) -> CmdResult<()> {
    let dir = &st.engine.models_dir;
    let res = match (kind, code) {
        (Some(kind), Some(code)) => engine::translate::remove(dir, kind, &code),
        _ => engine::translate::remove_all(dir),
    };
    res.map_err(|e| format!("Couldn't delete the models: {e}"))?;
    Ok(())
}

/// A translation download: which language, and how far.
#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
struct TranslationDownload {
    kind: Option<TranslateKind>,
    lang: String,
    downloading: bool,
    progress: f32,
    error: Option<String>,
    installed: bool,
}

static TRANSLATION_DL: Mutex<Option<TranslationDownload>> = Mutex::new(None);

/// Download (and verify) what translating into `lang` needs, emitting
/// `translation-progress`. The song playing gets its translation after.
#[tauri::command]
fn translation_download(app: AppHandle, st: State<'_, AppState>, kind: TranslateKind, lang: String) {
    {
        let mut g = TRANSLATION_DL.lock();
        if g.as_ref().is_some_and(|d| d.downloading) {
            return;
        }
        *g = Some(TranslationDownload { kind: Some(kind), lang: lang.clone(), downloading: true, ..Default::default() });
    }
    let engine = st.engine.clone();
    std::thread::spawn(move || {
        let emit = |app: &AppHandle| {
            if let Some(d) = TRANSLATION_DL.lock().clone() {
                let _ = app.emit("translation-progress", d);
            }
        };
        emit(&app);
        let mut last = 0.0f32;
        let res = engine::translate::ensure(&engine.models_dir, kind, &lang, |got, total| {
            let p = got as f32 / total.max(1) as f32;
            if p - last > 0.01 || got == total {
                last = p;
                if let Some(d) = TRANSLATION_DL.lock().as_mut() {
                    d.progress = p;
                }
                emit(&app);
            }
        });
        if let Some(d) = TRANSLATION_DL.lock().as_mut() {
            d.downloading = false;
            match &res {
                Ok(()) => {
                    d.installed = true;
                    d.progress = 1.0;
                }
                Err(e) => d.error = Some(e.to_string()),
            }
        }
        emit(&app);
        if res.is_ok() {
            if let Some(cur) = engine.current_path() {
                engine.catch_up_lyrics(&cur);
            }
        }
    });
}

/// Try building the current song's map again (after a failure).
#[tauri::command]
fn song_retry(st: State<'_, AppState>) {
    st.engine.prepare_song();
}

#[derive(Serialize)]
struct Prepared {
    status: PrepareStatus,
    /// Files in the library that are ready for Song mode.
    ready: Vec<PathBuf>,
}

/// What's prepared for Song mode and what's being prepared.
#[tauri::command(async)]
fn prepared(st: State<'_, AppState>) -> Prepared {
    let paths: Vec<PathBuf> = st.library.lock().tracks.iter().map(|t| t.path.clone()).collect();
    Prepared {
        ready: st.engine.prepared(&paths),
        status: st.engine.prepare_status(),
    }
}

/// Prepare these songs in the background, in this order. Progress comes as
/// `engine-event`s; ready songs are skipped.
#[tauri::command(async)]
fn prepare_all(st: State<'_, AppState>, ids: Vec<String>) {
    let tracks = st.library.lock().by_ids(&ids);
    let paths = tracks.into_iter().filter(|t| t.error.is_none()).map(|t| t.path);
    st.engine.prepare_all(paths.collect());
}

#[tauri::command]
fn prepare_stop(st: State<'_, AppState>) {
    st.engine.prepare_stop();
}

#[tauri::command]
fn set_settings(app: AppHandle, st: State<'_, AppState>, settings: Settings) {
    let hide = settings.hide_dock;
    if st.settings.lock().hide_dock != hide {
        show_in_dock(&app, !hide);
    }
    let shrink = settings.shrink_covers;
    let was = st.settings.lock().shrink_covers;
    let early = st.settings.lock().early_versions != settings.early_versions;
    st.change(&app, |s| *s = settings.keeping_output(s));
    if shrink != was {
        covers::start(app.clone());
    }
    if early {
        updates::another_channel(&app);
    }
}

/// Keep the feel of the song playing for itself, its genre or all songs.
#[tauri::command]
fn feel_for(app: AppHandle, st: State<'_, AppState>, what: settings::FeelFor) {
    if let Some(t) = st.engine.status().track {
        st.change(&app, |s| s.feel_for(what, &t));
    }
}

/// Space the cover art uses, and how a shrink or restore is going.
#[tauri::command]
fn covers_info(st: State<'_, AppState>) -> covers::CoverInfo {
    covers::info(&st.library.lock().cover_dir)
}

#[tauri::command]
fn device_test(st: State<'_, AppState>, signal: String, route: TestRoute) -> CmdResult<()> {
    let sig = TestSignal::from_name(&signal).ok_or_else(|| format!("unknown signal {signal}"))?;
    st.engine.device_cmd(DeviceCmd::PlayTest(sig, route));
    Ok(())
}

#[tauri::command]
fn device_stop_test(st: State<'_, AppState>) {
    st.engine.device_cmd(DeviceCmd::StopTest);
}

#[tauri::command]
fn device_blink(st: State<'_, AppState>) {
    st.engine.device_cmd(DeviceCmd::Blink);
}

/// One kind of instrument on the controller, as it feels in a song. Returns
/// its strength over time for the left and the right hand, 100 values per
/// second.
#[tauri::command(async)]
fn tour_play(st: State<'_, AppState>, instrument: Instrument) -> [Vec<f32>; 2] {
    let samples = tour::render(instrument, &st.engine.params());
    let shape = tour::envelope(&samples);
    let name = instrument.name().to_owned();
    st.engine.device_cmd(DeviceCmd::PlaySamples(name, Arc::new(samples)));
    shape
}

/// A page with its own use for the controller's buttons opens or closes. It
/// gets them as `pad` events.
#[tauri::command]
fn pads(st: State<'_, AppState>, on: bool) {
    st.pads.store(on, Ordering::Relaxed);
}

/// The welcome is open: music stops, and the buttons of the controller go to
/// it (as `pad` events).
#[tauri::command(async)]
fn touring(st: State<'_, AppState>, on: bool) {
    if on && !st.touring.swap(on, Ordering::Relaxed) {
        st.engine.stop_listening();
        st.engine.pause();
    }
    st.touring.store(on, Ordering::Relaxed);
    if !on {
        st.engine.device_cmd(DeviceCmd::StopTest);
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AudioDeviceInfo {
    name: String,
    max_channels: u16,
    rates: Vec<String>,
    is_default: bool,
    is_controller: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct HidInfo {
    product: Option<String>,
    product_id: String,
    link: dualsense::Link,
    interface: i32,
    path: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Diagnostics {
    hid: Vec<HidInfo>,
    audio: Vec<AudioDeviceInfo>,
    device: DeviceStatus,
    player: PlayerStatus,
    hid_error: Option<String>,
}

/// Everything `doctor report` shows, for the Diagnostics page.
/// Hardware survey for the Diagnose page. Runs off the main thread (a slow
/// Core Audio or HID call must never freeze the window), and asks the
/// device thread for the HID list instead of opening HID a second time.
#[tauri::command]
async fn diagnostics(app: AppHandle) -> Result<Diagnostics, String> {
    tauri::async_runtime::spawn_blocking(move || diagnostics_blocking(&app.state::<AppState>()))
        .await
        .map_err(|e| e.to_string())
}

fn diagnostics_blocking(st: &AppState) -> Diagnostics {
    let mut hid = Vec::new();
    let mut hid_error = None;
    let (tx, rx) = crossbeam_channel::bounded(1);
    st.engine.device_cmd(DeviceCmd::ListHid(tx));
    match rx.recv_timeout(Duration::from_secs(3)) {
        Ok(list) => {
            for c in list {
                hid.push(HidInfo {
                    product: c.product,
                    product_id: format!("0x{:04x}", c.product_id),
                    link: c.link,
                    interface: c.interface,
                    path: c.path,
                });
            }
        }
        Err(_) => hid_error = Some("the controller thread didn't answer".into()),
    }
    let host = cpal::default_host();
    let default_name = host
        .default_output_device()
        .and_then(|d| d.description().ok())
        .map(|d| d.name().to_string());
    let mut audio = Vec::new();
    if let Ok(devs) = host.output_devices() {
        for d in devs {
            let name = d
                .description()
                .map(|x| x.name().to_string())
                .unwrap_or_default();
            let mut max_channels = 0;
            let mut rates = Vec::new();
            if let Ok(cfgs) = d.supported_output_configs() {
                for c in cfgs {
                    max_channels = max_channels.max(c.channels());
                    let r = if c.min_sample_rate() == c.max_sample_rate() {
                        format!("{}", c.min_sample_rate())
                    } else {
                        format!("{}–{}", c.min_sample_rate(), c.max_sample_rate())
                    };
                    if !rates.contains(&r) {
                        rates.push(r);
                    }
                }
            }
            audio.push(AudioDeviceInfo {
                is_default: Some(&name) == default_name.as_ref(),
                is_controller: engine::player::is_controller_name(&name),
                name,
                max_channels,
                rates,
            });
        }
    }
    Diagnostics {
        hid,
        audio,
        device: st.engine.device_status(),
        player: st.engine.status(),
        hid_error,
    }
}

#[tauri::command]
fn calibration_start(st: State<'_, AppState>, bpm: f64) {
    st.hush();
    st.engine.play_click_track(bpm);
}

#[tauri::command]
fn calibration_stop(st: State<'_, AppState>) {
    st.engine.give_back();
}

#[tauri::command]
fn open_main(app: AppHandle) {
    tray::show_main(&app);
}

/// Full screen on or off for the main window. On a Mac with Apple silicon it
/// turns on Game Mode, which full haptics over Bluetooth need.
#[tauri::command(async)]
fn full_screen(app: AppHandle, st: State<'_, AppState>, on: bool) -> CmdResult<()> {
    let w = app.get_webview_window("main").ok_or("no main window")?;
    if on {
        if st.settings.lock().hide_dock {
            // macOS has no full screen for an app that's hidden from the Dock.
            show_in_dock(&app, true);
            hide_dock_after_full_screen(app.clone(), w.clone());
            std::thread::sleep(Duration::from_millis(400));
        }
        tray::show_main(&app);
    }
    w.set_fullscreen(on).map_err(|e| e.to_string())
}

/// The Dock icon is a Mac thing; elsewhere the app is always in the taskbar.
fn show_in_dock(app: &AppHandle, visible: bool) {
    #[cfg(target_os = "macos")]
    let _ = app.set_dock_visibility(visible);
    #[cfg(not(target_os = "macos"))]
    let _ = (app, visible);
}

fn hide_dock_after_full_screen(app: AppHandle, w: tauri::WebviewWindow) {
    std::thread::spawn(move || {
        // Until it's on.
        std::thread::sleep(Duration::from_secs(3));
        while w.is_fullscreen().unwrap_or(false) {
            std::thread::sleep(Duration::from_millis(500));
        }
        let hide = app.state::<AppState>().settings.lock().hide_dock;
        show_in_dock(&app, !hide);
    });
}

#[tauri::command]
fn quit_app(app: AppHandle) {
    app.exit(0);
}

/// Streams meters at display rate and status a few times a second.
fn spawn_emitter(app: AppHandle, todo: Sender<Do>) {
    std::thread::Builder::new()
        .name("ui-emitter".into())
        .spawn(move || {
            let st = app.state::<AppState>();
            let events = st.engine.events();
            let mut tick = 0u64;
            let mut pulse = tray::Pulse::default();
            let mut remote = remote::Remote::default();
            let mut keys = media::MediaKeys::new(todo.clone(), &app);
            loop {
                std::thread::sleep(Duration::from_millis(8));
                tick += 1;
                let m = st.engine.meters();
                let _ = app.emit("meters", m);
                if let Some(p) = remote.step(m.buttons, Instant::now())
                    && st.front.load(Ordering::Relaxed) != 0
                {
                    let remote = !st.engine.busy() && st.settings.lock().controller_remote;
                    if st.touring.load(Ordering::Relaxed) || (remote && st.pads.load(Ordering::Relaxed)) {
                        let _ = app.emit("pad", p.name());
                    } else if remote {
                        let _ = todo.send(Do::Press(p));
                    }
                }
                if tick.is_multiple_of(30) {
                    // A song from the library also ends the listening.
                    if st.now.on() && !st.engine.listening() {
                        st.now.stop();
                    }
                    let now = status_payload(&st);
                    follow_song(&app, &st, &now.player);
                    keys.update(&now.player, now.player.listening.is_none() && !st.engine.busy());
                    let _ = app.emit("status", now);
                }
                while let Ok(ev) = events.try_recv() {
                    let queue_changed = matches!(ev, engine::EngineEvent::TrackChanged { .. });
                    if matches!(
                        ev,
                        engine::EngineEvent::AnalysisReady { .. } | engine::EngineEvent::SongReady { .. } | engine::EngineEvent::LyricsReady { .. }
                    ) {
                        facts::refresh();
                    }
                    let _ = app.emit("engine-event", ev);
                    if queue_changed {
                        emit_queue(&app, &st);
                        let now = status_payload(&st);
                        follow_song(&app, &st, &now.player);
                        let _ = app.emit("status", now);
                    }
                }
                let enabled = st.settings.lock().tray_pulse
                    && st.engine.player.state() == engine::player::PlayState::Playing;
                pulse.update(&app, enabled, m.kick.max(m.sub * 0.8));
            }
        })
        .expect("spawn emitter");
}

/// Each song feels the way it's kept for it. Sound from other apps feels the
/// way all songs do, and a game has its own.
fn follow_song(app: &AppHandle, st: &AppState, p: &PlayerStatus) {
    if st.engine.busy() {
        return;
    }
    let song = p.track.as_ref().filter(|_| p.listening.is_none());
    let mut s = st.settings.lock().clone();
    let was = s.feel_of.clone();
    s.use_feel(song);
    if s.feel_of != was {
        st.change(app, |s| s.use_feel(song));
    }
}

/// Does what media keys and the controller ask for.
fn spawn_doer(app: AppHandle, todo: Receiver<Do>) {
    std::thread::Builder::new()
        .name("buttons".into())
        .spawn(move || {
            let st = app.state::<AppState>();
            for d in todo {
                match d {
                    Do::Act(what) => st.act(what),
                    Do::Seek(secs) if !st.engine.busy() => st.seek(secs),
                    Do::Seek(_) => {}
                    Do::Press(p) => st.press(&app, p),
                }
                let _ = app.emit("status", status_payload(&st));
            }
        })
        .expect("spawn buttons");
}

/// Once a second: is the sound coming out somewhere else now? And now and
/// then, remember where the song is.
fn spawn_caretaker(app: AppHandle) {
    std::thread::Builder::new()
        .name("caretaker".into())
        .spawn(move || {
            let st = app.state::<AppState>();
            loop {
                for _ in 0..15 {
                    std::thread::sleep(Duration::from_secs(1));
                    follow_output(&app, &st);
                }
                st.resume.save(&st.engine);
            }
        })
        .expect("spawn caretaker");
}

fn follow_output(app: &AppHandle, st: &AppState) {
    let Some((id, name)) = engine::tap::Output::current().and_then(|o| o.who()) else {
        return;
    };
    // The music never goes to the controller.
    if st.settings.lock().output != id && !engine::player::is_controller_name(&name) {
        log::info!("sound output: {name}");
        st.change(app, |s| s.use_output(&id, &name));
    }
}

/// What has to be done before PalmSong closes.
fn leave(app: &AppHandle) {
    let st = app.state::<AppState>();
    st.resume.save(&st.engine);
    st.now.stop();
    // A rumble level stays until the next one comes.
    let (tx, rx) = crossbeam_channel::bounded(1);
    st.engine.device_cmd(DeviceCmd::Quiet(tx));
    let _ = rx.recv_timeout(Duration::from_millis(400));
}

pub fn run() {
    report::start_logging();
    let builder = tauri::Builder::default();
    // A debug build started with PALMSONG_BACKGROUND stays behind the
    // windows in use (for recording and tests that must not take focus).
    #[cfg(target_os = "macos")]
    let builder = builder.activate_ignoring_other_apps(
        !(cfg!(debug_assertions) && std::env::var_os("PALMSONG_BACKGROUND").is_some()),
    );
    builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_positioner::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(updates::Updates::default())
        .setup(|app| {
            report::keep_log(&app.path().app_log_dir()?);
            let cache = app.path().app_cache_dir()?;
            let data = app.path().app_data_dir()?;
            let config = app.path().app_config_dir()?;
            let engine = Engine::new(cache.join("analysis"))?;
            let store = SettingsStore::new(&config);
            let settings = store.load();
            let state = AppState {
                engine,
                library: Arc::new(Mutex::new(Library::load(&data, &cache))),
                playlists: Mutex::new(Playlists::load(&data)),
                settings: Mutex::new(settings.clone()),
                store,
                now: NowPlaying::new(cache.join("now"), {
                    let app = app.handle().clone();
                    move || {
                        let _ = app.emit("status", status_payload(&app.state::<AppState>()));
                    }
                }),
                resume: Resume::load(&data),
                front: AtomicU8::new(0),
                touring: AtomicBool::new(false),
                pads: AtomicBool::new(false),
            };
            state.apply_settings(&settings, None);
            state.resume.restore(&state.engine, &state.library.lock().tracks);
            if settings.hide_dock {
                show_in_dock(app.handle(), false);
            }
            app.manage(state);
            let (gtx, grx) = crossbeam_channel::unbounded();
            app.manage(game::GameState {
                session: Mutex::new(None),
                tx: gtx,
                scores: Mutex::new(game::Scores::load(&data)),
            });
            game::spawn_forwarder(app.handle().clone(), grx);
            tray::build(app.handle())?;
            follow_output(app.handle(), &app.state::<AppState>());
            let (todo, asked) = crossbeam_channel::unbounded();
            spawn_doer(app.handle().clone(), asked);
            spawn_caretaker(app.handle().clone());
            facts::start(app.handle().clone());
            spawn_emitter(app.handle().clone(), todo);
            // The library catches up: older tags, then new files in its
            // folders, again every ten minutes.
            {
                let app = app.handle().clone();
                std::thread::Builder::new()
                    .name("library-watch".into())
                    .spawn(move || {
                        covers::tidy_now(&app);
                        refresh_tags(&app);
                        loop {
                            rescan_folders(&app);
                            std::thread::sleep(Duration::from_secs(600));
                        }
                    })?;
            }
            #[cfg(debug_assertions)]
            devbridge::start(app.handle().clone());
            #[cfg(debug_assertions)]
            devbridge::keep_behind(app.handle());
            Ok(())
        })
        .on_window_event(|window, event| match event {
            WindowEvent::CloseRequested { api, .. } if window.label() == "main" => {
                // Keep running in the menu bar.
                api.prevent_close();
                if !window.is_fullscreen().unwrap_or(false) {
                    let _ = window.hide();
                    return;
                }
                // Hiding a full-screen window leaves a black screen behind,
                // so let it shrink first.
                let _ = window.set_fullscreen(false);
                let window = window.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(900));
                    let _ = window.hide();
                });
            }
            WindowEvent::Focused(on) => {
                let panel = window.label() == "panel";
                if let Some(st) = window.try_state::<AppState>() {
                    let bit = if panel { 2 } else { 1 };
                    if *on {
                        st.front.fetch_or(bit, Ordering::Relaxed);
                    } else {
                        st.front.fetch_and(!bit, Ordering::Relaxed);
                    }
                }
                if panel && !on {
                    let _ = window.hide();
                }
            }
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![
            #[cfg(debug_assertions)]
            devbridge::dev_reply,
            #[cfg(debug_assertions)]
            devbridge::dev_hold,
            bootstrap,
            song_facts,
            song_facts_refresh,
            game::game_key,
            get_status,
            library_add,
            library_remove,
            library_merge,
            library_clear,
            queue_set,
            queue_add,
            play_shuffled,
            set_liked,
            queue_remove,
            play_index,
            transport,
            seek,
            sound_apps,
            listen_start,
            listen_stop,
            open_listen_permission,
            open_support,
            update_look,
            update_told,
            update_arrived,
            update_get,
            update_cancel,
            update_install,
            open_update,
            lyrics,
            lyrics_model_status,
            lyrics_model_download,
            lyrics_model_delete,
            lyrics_state,
            picture,
            queue_add_end,
            queue_move,
            queue_clear,
            reveal_file,
            library_rescan,
            covers_info,
            translation_catalog,
            translation_remove,
            translation_download,
            translation_save,
            lyrics_save,
            playback_speed,
            playlists_get,
            playlist_put,
            playlist_delete,
            playlist_cover_make,
            details_edit,
            details_reset,
            playlist_import,
            playlist_export,
            save_shared,
            copy_picture,            copy_text,
            playlist_share,
            storage_info,
            storage_clear,
            bug_report,
            window_error,
            backup_make,
            backup_look,
            backup_restore,
            start_again,
            set_params,
            set_settings,
            feel_for,
            device_test,
            device_stop_test,
            tour_play,
            touring,
            pads,
            device_blink,
            diagnostics,
            calibration_start,
            calibration_stop,
            model_status,
            model_download,
            song_retry,
            prepared,
            prepare_all,
            prepare_stop,
            game::game_start,
            game::game_stop,
            game::game_pause,
            game::game_scores,
            open_main,
            full_screen,
            quit_app,
        ])
        .build(tauri::generate_context!())
        .expect("error while building the app")
        .run(|app, event| match event {
            #[cfg(target_os = "macos")]
            tauri::RunEvent::Reopen { .. } => tray::show_main(app),
            tauri::RunEvent::Exit => {
                leave(app);
            }
            _ => {}
        });
}
