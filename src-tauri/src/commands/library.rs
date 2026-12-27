//! Adding, changing and removing songs.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::Ordering;

use engine::library::Track;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::commands::playback::emit_queue;
use crate::commands::playlists::{CoverFrom, choose_cover, relink_playlists};
use crate::state::{AppState, CmdResult, status_payload};
use crate::{covers, facts, library};

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ScanProgress {
    pub done: usize,
    pub total: usize,
    pub finished: bool,
}

/// How adding songs went.
#[derive(Serialize, Clone)]
struct ScanEnd {
    /// Music files there were.
    found: usize,
    added: usize,
    stopped: bool,
}

/// Stop adding songs. The ones found so far stay.
#[tauri::command]
pub fn scan_stop(st: State<'_, AppState>) {
    st.scans_stopped.fetch_add(1, Ordering::Relaxed);
}

/// Tell the windows about new or changed songs, and ones that left the library.
fn emit_songs(app: &AppHandle, put: Vec<Track>, gone: &[String]) {
    if !put.is_empty() || !gone.is_empty() {
        let _ = app.emit("songs", (put, gone));
    }
}

/// Add files or folders in the background, with `library` and `scan-progress` events. With
/// `play`, the first new track starts once it's scanned.
#[tauri::command]
pub fn library_add(app: AppHandle, st: State<'_, AppState>, paths: Vec<String>, play: bool) {
    let folders = remember_folders(&app, &st, &paths);
    let stopped = st.scans_stopped.load(Ordering::Relaxed);
    let lib = st.library.clone();
    let engine = st.engine.clone();
    let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    std::thread::spawn(move || {
        let mut started = !play;
        // New songs go to the windows about once a second.
        let mut sent = std::time::Instant::now();
        let mut unsent: Vec<Track> = Vec::new();
        let stop = || app.state::<AppState>().scans_stopped.load(Ordering::Relaxed) != stopped;
        let mut found = 0;
        let added = library::scan_into(&lib, paths, true, stop, |done, total, batch| {
            found = total;
            let _ = app.emit("scan-progress", ScanProgress { done, total, finished: done >= total });
            unsent.extend_from_slice(batch);
            if sent.elapsed() >= std::time::Duration::from_secs(1) || done >= total {
                sent = std::time::Instant::now();
                emit_songs(&app, std::mem::take(&mut unsent), &[]);
            }
            if !started && let Some(first) = batch.iter().find(|t| t.error.is_none()) {
                started = true;
                app.state::<AppState>().hush();
                engine.set_queue(vec![first.clone()], Some(0));
            }
        });
        if stop() && let Some((before, after)) = folders {
            // Or the rest would be added after all, the next time its folder is looked through.
            app.state::<AppState>().change(&app, |s| {
                if s.folders == after {
                    s.folders = before;
                }
            });
        }
        let _ = app.emit("scan-end", ScanEnd { found, added: added.len(), stopped: stop() });
        if play && !added.is_empty() {
            // Queue everything that was added, keeping the started track first.
            let (queue, idx) = engine.queue();
            if let Some(cur) = idx.and_then(|i| queue.get(i)).cloned() {
                let rest: Vec<Track> = added.into_iter().filter(|t| t.id != cur.id && t.error.is_none()).collect();
                engine.add_to_queue(rest);
            }
        }
        emit_queue(&app, &app.state::<AppState>());
        relink_playlists(&app);
    });
}

/// Marks songs whose files went away, and ones that came back. True if there were any.
fn find_missing(st: &AppState) -> bool {
    // Looked for without holding the library: a drive that has to wake up takes seconds.
    let mut changed = false;
    let paths: HashSet<PathBuf> = st.library.lock().tracks.iter().map(|t| t.path.clone()).collect();
    let here: HashMap<PathBuf, bool> = paths.into_iter().map(|p| (p.clone(), p.exists())).collect();
    for t in st.library.lock().tracks.iter_mut() {
        let Some(&there) = here.get(&t.path) else { continue };
        if !there && t.error.is_none() {
            t.error = Some("file not found".into());
            changed = true;
        } else if there && t.error.as_deref() == Some("file not found") {
            t.error = None;
            changed = true;
        }
    }
    changed
}

/// The first look at the library's files, as PalmSong starts.
pub fn check_files(app: &AppHandle) {
    let st = app.state::<AppState>();
    if find_missing(&st) {
        let _ = app.emit("library", st.library.lock().tracks.clone());
    }
}

/// Pick up new files in the library's folders and mark ones that went away. A missing song that
/// turns up elsewhere stays in its playlists.
pub fn rescan_folders(app: &AppHandle) {
    let st = app.state::<AppState>();
    let folders: Vec<PathBuf> = st.settings.lock().folders.iter().map(PathBuf::from).filter(|p| p.is_dir()).collect();
    let mut changed = find_missing(&st);
    let added =
        if folders.is_empty() { Vec::new() } else { library::scan_into(&st.library, folders, false, || false, |_, _, _| {}) };
    let mut moved: Vec<(String, String)> = Vec::new();
    if !added.is_empty() {
        let mut lib = st.library.lock();
        let gone: Vec<Track> =
            lib.tracks.iter().filter(|t| t.error.as_deref() == Some("file not found")).cloned().collect();
        for g in gone {
            let same = added.iter().find(|n| {
                // Details changed in PalmSong aren't in the file: go by its name.
                let named = if g.edited {
                    n.path.file_name() == g.path.file_name()
                } else {
                    n.title == g.title && n.artist == g.artist
                };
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
                if let Some((_, new)) = moved.iter().find(|(old, _)| *old == e.id)
                    && let Some(t) = tracks.iter().find(|t| &t.id == new)
                {
                    e.id = t.id.clone();
                    e.path = t.path.clone();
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
pub fn refresh_tags(app: &AppHandle) {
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
                    t.artist = t.artist.take().or_else(|| f.artist.clone());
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
/// Gives the folders before and after, if that changed them.
fn remember_folders(app: &AppHandle, st: &AppState, paths: &[String]) -> Option<(Vec<String>, Vec<String>)> {
    let dirs: Vec<PathBuf> = paths.iter().map(PathBuf::from).filter(|p| p.is_dir()).collect();
    if dirs.is_empty() {
        return None;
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
        return None;
    }
    let before = std::mem::replace(&mut s.folders, folders.clone());
    st.store.save(&s);
    *st.settings.lock() = s.clone();
    let _ = app.emit("settings", s);
    Some((before, folders))
}

/// Change songs' details in the library; their files stay as they are.
#[tauri::command(async)]
pub fn details_edit(
    app: AppHandle,
    st: State<'_, AppState>,
    ids: Vec<String>,
    details: engine::library::Details,
    cover: Option<CoverFrom>,
) -> CmdResult<()> {
    let cover = cover.map(|c| choose_cover(&st, c)).transpose()?;
    change_tracks(&app, &st, &ids, |t| t.edit(&details, cover.as_deref()));
    Ok(())
}

/// Give songs the details in their files back.
#[tauri::command(async)]
pub fn details_reset(app: AppHandle, st: State<'_, AppState>, ids: Vec<String>) -> CmdResult<()> {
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
pub fn change_tracks(app: &AppHandle, st: &AppState, ids: &[String], change: impl Fn(&mut Track)) {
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
        changed
    };
    st.engine.refresh_tracks(&changed);
    emit_songs(app, changed.into_values().collect(), &[]);
    let _ = app.emit("status", status_payload(st));
    covers::tidy_chosen(st);
}

/// Keep one copy of songs that are there twice: each `[gone, kept]` pair is
/// swapped in the playlists, and the first leaves the library.
#[tauri::command(async)]
pub fn library_merge(app: AppHandle, st: State<'_, AppState>, pairs: Vec<(String, String)>) {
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

#[tauri::command(async)]
pub fn library_remove(app: AppHandle, st: State<'_, AppState>, ids: Vec<String>) {
    let mut lib = st.library.lock();
    let mut gone: HashSet<PathBuf> = lib.by_ids(&ids).into_iter().map(|t| t.path).collect();
    lib.remove(&ids);
    lib.save();
    // Several songs can share one file (cue sheets).
    for t in &lib.tracks {
        gone.remove(&t.path);
    }
    st.engine.prepare_forget(&gone);
    drop(lib);
    emit_songs(&app, Vec::new(), &ids);
}

/// Look in the library's folders again now.
#[tauri::command]
pub fn library_rescan(app: AppHandle) {
    std::thread::spawn(move || rescan_folders(&app));
}

/// Space the cover art uses, and how a shrink or restore is going.
#[tauri::command]
pub fn covers_info(st: State<'_, AppState>) -> covers::CoverInfo {
    covers::info(&st.library.lock().cover_dir)
}

/// What's known about each song in the library, by file.
#[tauri::command(async)]
pub fn song_facts(st: State<'_, AppState>) -> std::collections::HashMap<PathBuf, engine::facts::Facts> {
    st.engine.facts()
}

/// Look again soon (the library changed, lyrics were saved).
#[tauri::command]
pub fn song_facts_refresh() {
    facts::refresh();
}

/// What's needed to draw a song: notes, drum hits, beats, bass.
#[tauri::command(async)]
pub fn picture(st: State<'_, AppState>, id: String) -> Option<engine::picture::Picture> {
    let ids = [id];
    let track =
        st.library.lock().by_ids(&ids).pop().or_else(|| st.engine.queue().0.into_iter().find(|t| t.id == ids[0]))?;
    st.engine.picture_for(&track.path, track.start)
}

/// The track with this id, from the library or the queue.
pub fn track_by_id(st: &AppState, id: String) -> Result<engine::library::Track, String> {
    let ids = [id];
    st.library
        .lock()
        .by_ids(&ids)
        .pop()
        .or_else(|| st.engine.queue().0.into_iter().find(|t| t.id == ids[0]))
        .ok_or_else(|| "That song isn't in the library any more.".to_string())
}
