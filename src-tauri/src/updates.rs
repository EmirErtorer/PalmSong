//! Updating PalmSong from inside PalmSong.
//!
//! Once a day at most it asks GitHub for the versions there are, sending nothing about the
//! computer or the music. A newer one is offered only when there's a build for this computer, and
//! downloaded only when asked for. The download must carry PalmSong's signature (see
//! `tauri.conf.json`), everything that can't be made again is backed up, and then the app is
//! swapped and starts again.

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use parking_lot::Mutex;
use semver::Version;
use serde::{Deserialize, Serialize};
use tauri::utils::platform::bundle_type;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_updater::UpdaterExt;

/// All versions, the ones being tried out too, newest first.
const RELEASES: &str = "https://api.github.com/repos/EmirErtorer/PalmSong/releases?per_page=50";
/// Where the newest version is downloaded by hand.
pub const PAGE: &str = "https://github.com/EmirErtorer/PalmSong/releases/latest";
/// What every version comes with: its files, their signatures and what to
/// know before updating (made by `tools/release.py`).
const MANIFEST: &str = "latest.json";
const DAY: u64 = 86_400;
/// An answer is small; more than this isn't one.
const LONGEST: u64 = 4_000_000;
/// Versions looked into for one that runs on this computer.
const TRIES: usize = 5;
/// Backups from before updates, in the data folder.
pub const BACKUP_DIR: &str = "update-backups";
/// Waits before a download that stopped goes on. They start over whenever something arrived.
const WAITS: [u64; 5] = [1, 2, 4, 8, 15];
/// This long without a byte counts as a lost connection.
const SILENCE: Duration = Duration::from_secs(40);

/// A version that can take this one's place.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Found {
    version: Version,
    /// Where its manifest is.
    manifest: String,
    notes: String,
    /// The download for this computer (bytes).
    size: u64,
    /// The oldest form of a prepared song it can use (`FIRST_KEPT`).
    songs: u32,
    /// What it wants to download besides itself, in words.
    downloads: Option<String>,
}

/// What GitHub said last, and how updating went.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Answer {
    /// When, in seconds since 1970.
    at: u64,
    stable: Option<Found>,
    /// Newer than the stable one, and still being tried out.
    early: Option<Found>,
    /// The version the window was shown for.
    shown: Option<Version>,
    /// The version that was being put in place when PalmSong closed.
    coming: Option<Version>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Newer {
    version: String,
    early: bool,
    notes: String,
    size: u64,
    /// It can't use the songs prepared here. Not expected ever to happen
    /// (see `engine::song::SONG_VERSION`), but then it has to be said first.
    songs_again: bool,
    downloads: Option<String>,
    /// It hasn't been pointed out yet, and is worth it.
    tell: bool,
}

/// Getting the newer version, step by step.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", tag = "at")]
pub enum Step {
    #[default]
    None,
    Getting {
        got: u64,
        total: u64,
        /// The connection was lost, and it's about to try again.
        lost: bool,
    },
    Ready,
    Installing,
    Failed {
        why: String,
    },
}

/// How this PalmSong can be updated.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Way {
    /// From in here.
    Here,
    /// Once it's in the Applications folder: macOS runs it from a hidden,
    /// read-only place until it has been moved.
    Move,
    /// By hand, from the download page.
    Page,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Update {
    /// The version that's running.
    version: String,
    newer: Option<Newer>,
    /// When GitHub last answered (s since 1970).
    checked_at: Option<u64>,
    way: Way,
    step: Step,
}

/// What's going on, for as long as PalmSong runs.
#[derive(Default)]
pub struct Updates {
    asking: Mutex<()>,
    step: Mutex<Step>,
    ready: Mutex<Option<(tauri_plugin_updater::Update, Vec<u8>)>>,
    getting: Mutex<Option<tauri::async_runtime::JoinHandle<()>>>,
    /// Counts downloads: one goes on only while it's the latest.
    turn: AtomicU64,
    /// As much of a version as has arrived, for the next try.
    part: Mutex<Option<(Version, Vec<u8>)>>,
}

fn running() -> Version {
    Version::parse(env!("CARGO_PKG_VERSION")).expect("a version")
}

/// "v1.2.3" or "1.2.3-beta.1". Anything else is never offered.
fn version_of(tag: &str) -> Option<Version> {
    Version::parse(tag.trim().trim_start_matches(['v', 'V'])).ok()
}

// ------------------------------------------------------------ this computer

/// This computer in a manifest: "darwin-aarch64-app", then "darwin-aarch64".
fn targets() -> Vec<String> {
    let os = if cfg!(target_os = "macos") { "darwin" } else { std::env::consts::OS };
    let plain = format!("{os}-{}", std::env::consts::ARCH);
    let kind = bundle_type().map(|b| format!("{plain}-{}", format!("{b:?}").to_lowercase()));
    kind.into_iter().chain([plain]).collect()
}

pub fn way() -> Way {
    let Ok(exe) = std::env::current_exe() else { return Way::Page };
    if cfg!(target_os = "macos") {
        return way_on_mac(&exe);
    }
    use tauri::utils::config::BundleType;
    match bundle_type() {
        // Without its file there's nothing to swap (it was unpacked).
        Some(BundleType::AppImage) if std::env::var_os("APPIMAGE").is_some() => Way::Here,
        Some(BundleType::Deb | BundleType::Nsis) => Way::Here,
        _ => Way::Page,
    }
}

fn way_on_mac(exe: &Path) -> Way {
    let exe = exe.to_string_lossy();
    if !exe.contains(".app/Contents/MacOS/") {
        Way::Page
    } else if exe.contains("/AppTranslocation/") {
        Way::Move
    } else {
        Way::Here
    }
}

/// Whether this system is at least `least` ("13.4"). Yes when either can't
/// be told.
fn new_enough(least: &str, have: &str) -> bool {
    let parts = |s: &str| s.trim().split('.').map(|p| p.parse::<u32>().ok()).collect::<Option<Vec<_>>>();
    match (parts(least), parts(have)) {
        (Some(l), Some(h)) => {
            h >= l || (h.len() < l.len() && l.starts_with(&h) && l[h.len()..].iter().all(|x| *x == 0))
        }
        _ => true,
    }
}

/// "26.5" on a Mac, "10.0.26100" on Windows.
#[cfg(target_os = "macos")]
pub fn system_version() -> Option<String> {
    let out = std::process::Command::new("sw_vers").arg("-productVersion").output().ok()?;
    Some(String::from_utf8(out.stdout).ok()?.trim().to_string())
}

#[cfg(windows)]
pub fn system_version() -> Option<String> {
    let mut v = windows::Win32::System::SystemInformation::OSVERSIONINFOW {
        dwOSVersionInfoSize: size_of::<windows::Win32::System::SystemInformation::OSVERSIONINFOW>() as u32,
        ..Default::default()
    };
    // SAFETY: fills the struct, which says how big it is.
    unsafe { windows::Wdk::System::SystemServices::RtlGetVersion(&mut v) }.ok().ok()?;
    Some(format!("{}.{}.{}", v.dwMajorVersion, v.dwMinorVersion, v.dwBuildNumber))
}

#[cfg(not(any(target_os = "macos", windows)))]
pub fn system_version() -> Option<String> {
    None
}

// ------------------------------------------------------------------- asking

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    browser_download_url: String,
    name: String,
    #[serde(default)]
    size: u64,
}

#[derive(Deserialize)]
struct Manifest {
    version: String,
    #[serde(default)]
    notes: String,
    platforms: HashMap<String, Platform>,
    /// The oldest system it runs on, by system ("macos": "13.4").
    #[serde(default)]
    minimum: HashMap<String, String>,
    #[serde(default)]
    songs: u32,
    #[serde(default)]
    downloads: Option<String>,
}

#[derive(Deserialize)]
struct Platform {
    url: String,
}

fn releases_url() -> String {
    // Debug builds can be pointed at a stand-in, to try updating for real.
    #[cfg(debug_assertions)]
    if let Ok(u) = std::env::var("PALMSONG_UPDATES") {
        return u;
    }
    RELEASES.to_string()
}

/// The text at `url`; None when there's nothing there.
fn fetch(url: &str) -> anyhow::Result<Option<String>> {
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .user_agent("PalmSong")
        .build()
        .new_agent();
    match agent.get(url).call() {
        Ok(mut r) => Ok(Some(r.body_mut().with_config().limit(LONGEST).read_to_string()?)),
        Err(ureq::Error::StatusCode(404)) => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// The releases newer than `than`, newest first, and whether each is stable.
/// One without its manifest is still being put together.
fn candidates(mut all: Vec<Release>, than: &Version) -> Vec<(Version, bool, Release)> {
    let mut out: Vec<_> = all
        .drain(..)
        .filter(|r| !r.draft && r.assets.iter().any(|a| a.name == MANIFEST))
        .filter_map(|r| version_of(&r.tag_name).map(|v| (v, r)))
        .filter(|(v, _)| v > than)
        .map(|(v, r)| (v.clone(), v.pre.is_empty() && !r.prerelease, r))
        .collect();
    out.sort_by(|a, b| b.0.cmp(&a.0));
    out
}

/// What a release has for this computer, if anything.
fn fits(version: &Version, r: &Release, m: &Manifest, targets: &[String], system: Option<&str>) -> Option<Found> {
    if version_of(&m.version).as_ref() != Some(version) {
        return None;
    }
    if let (Some(least), Some(have)) = (m.minimum.get(std::env::consts::OS), system)
        && !new_enough(least, have)
    {
        return None;
    }
    let p = targets.iter().find_map(|t| m.platforms.get(t))?;
    let manifest = r.assets.iter().find(|a| a.name == MANIFEST)?;
    Some(Found {
        version: version.clone(),
        manifest: manifest.browser_download_url.clone(),
        notes: m.notes.clone(),
        size: r.assets.iter().find(|a| a.browser_download_url == p.url).map_or(0, |a| a.size),
        songs: m.songs,
        downloads: m.downloads.clone().filter(|d| !d.trim().is_empty()),
    })
}

/// The newest stable version for this computer and, with `early`, a newer one
/// that's still being tried out.
fn ask(early: bool) -> anyhow::Result<(Option<Found>, Option<Found>)> {
    let Some(text) = fetch(&releases_url())? else { return Ok((None, None)) };
    let found = candidates(serde_json::from_str(&text)?, &running());
    let (targets, system) = (targets(), system_version());
    let first = |stable: bool| -> anyhow::Result<Option<Found>> {
        for (v, _, r) in found.iter().filter(|(_, s, _)| *s == stable).take(TRIES) {
            let Some(a) = r.assets.iter().find(|a| a.name == MANIFEST) else { continue };
            let Some(text) = fetch(&a.browser_download_url)? else { continue };
            match serde_json::from_str::<Manifest>(&text) {
                Ok(m) => {
                    if let Some(f) = fits(v, r, &m, &targets, system.as_deref()) {
                        return Ok(Some(f));
                    }
                    log::info!("PalmSong {v} isn't for this computer");
                }
                Err(e) => log::warn!("PalmSong {v}: its {MANIFEST} can't be read: {e}"),
            }
        }
        Ok(None)
    };
    Ok((first(true)?, if early { first(false)? } else { None }))
}

// ------------------------------------------------------------- what's known

fn file(data: &Path) -> PathBuf {
    data.join("update.json")
}

fn last(data: &Path) -> Answer {
    std::fs::read(file(data)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn write(data: &Path, a: &Answer) -> std::io::Result<()> {
    let tmp = file(data).with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec(a)?)?;
    std::fs::rename(tmp, file(data))
}

/// The version to offer someone running `me`.
fn offer(a: &Answer, early: bool, me: &Version) -> Option<(Found, bool)> {
    let stable = a.stable.clone().map(|f| (f, false));
    let trial = a.early.clone().filter(|_| early).map(|f| (f, true));
    stable.into_iter().chain(trial).filter(|(f, _)| f.version > *me).max_by(|a, b| a.0.version.cmp(&b.0.version))
}

/// Whether a day has passed. A clock that was set back counts as passed.
fn due(a: &Answer, now: u64) -> bool {
    a.at == 0 || now < a.at || now - a.at >= DAY
}

fn seconds_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Where PalmSong's data is, and whether early versions count.
fn here(app: &AppHandle) -> (PathBuf, bool) {
    let st = app.state::<crate::state::AppState>();
    let data = st.library.lock().data_dir().to_path_buf();
    let early = st.settings.lock().early_versions;
    (data, early)
}

/// What's known without asking anyone.
pub fn known(app: &AppHandle) -> Update {
    let (data, early) = here(app);
    let a = last(&data);
    let newer = offer(&a, early, &running()).map(|(f, early)| Newer {
        tell: !early && a.shown.as_ref() != Some(&f.version),
        songs_again: f.songs > engine::song::SONG_VERSION,
        version: f.version.to_string(),
        early,
        notes: f.notes,
        size: f.size,
        downloads: f.downloads,
    });
    Update {
        version: running().to_string(),
        newer,
        checked_at: (a.at > 0).then_some(a.at),
        way: way(),
        step: app.state::<Updates>().step.lock().clone(),
    }
}

/// Asks GitHub if a day has passed since it last answered, or anyway with `now`.
pub fn look(app: &AppHandle, now: bool) -> anyhow::Result<Update> {
    let up = app.state::<Updates>();
    let _one = up.asking.lock();
    let (data, early) = here(app);
    let before = last(&data);
    if !now && !due(&before, seconds_now()) {
        return Ok(known(app));
    }
    let (stable, trial) = ask(early)?;
    let was = offer(&before, early, &running()).map(|(f, _)| f.version);
    let mut a = last(&data);
    (a.at, a.stable, a.early) = (seconds_now(), stable, trial);
    let is = offer(&a, early, &running()).map(|(f, _)| f.version);
    log::info!("newest version for this computer: {}", is.as_ref().map_or("this one".into(), Version::to_string));
    write(&data, &a)?;
    if was != is {
        forget(app);
    }
    Ok(known(app))
}

/// Early versions were switched on or off: look again right away.
pub fn another_channel(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        if let Err(e) = look(&app, true) {
            log::info!("couldn't look for updates: {e}");
        }
        // What was downloaded may be from the other ones.
        forget(&app);
    });
}

/// The window about this version was shown; once is enough.
pub fn told(app: &AppHandle) {
    let (data, early) = here(app);
    let mut a = last(&data);
    if let Some((f, _)) = offer(&a, early, &running()) {
        a.shown = Some(f.version);
        let _ = write(&data, &a);
    }
}

/// How the update that was being put in place went: the version that's here
/// now, or None when there was none. Says it once.
#[derive(Serialize)]
pub struct Arrived {
    version: String,
    ok: bool,
}

pub fn arrived(app: &AppHandle) -> Option<Arrived> {
    let (data, _) = here(app);
    let mut a = last(&data);
    let to = a.coming.take()?;
    let _ = write(&data, &a);
    let ok = running() >= to;
    log::info!("update to {to}: {}", if ok { "done" } else { "not done" });
    Some(Arrived { version: running().to_string(), ok })
}

// ------------------------------------------------------ getting and swapping

fn step(app: &AppHandle, s: Step) {
    *app.state::<Updates>().step.lock() = s;
    let _ = app.emit("update", known(app));
}

/// Drops what was downloaded, or stops downloading.
pub fn forget(app: &AppHandle) {
    let up = app.state::<Updates>();
    if *up.step.lock() == Step::Installing {
        return;
    }
    if let Some(t) = up.getting.lock().take() {
        t.abort();
    }
    up.turn.fetch_add(1, Ordering::Relaxed);
    *up.ready.lock() = None;
    *up.part.lock() = None;
    step(app, Step::None);
}

fn words(e: &tauri_plugin_updater::Error) -> String {
    use tauri_plugin_updater::Error as E;
    match e {
        E::Minisign(_) | E::Base64(_) | E::SignatureUtf8(_) | E::MissingSignedVersion | E::SignedVersionMismatch { .. } => {
            "Download couldn't be verified. Try the download page.".into()
        }
        E::Reqwest(_) | E::Network(_) | E::ReleaseNotFound => "The download stopped. Check your internet connection and try again.".into(),
        E::Io(e) if e.kind() == std::io::ErrorKind::StorageFull => "There isn't enough free space for the update.".into(),
        E::Io(e) if e.kind() == std::io::ErrorKind::PermissionDenied => "PalmSong wasn't allowed to replace itself. Try again, or use the download page.".into(),
        e => format!("Update failed ({e}). Use the download page."),
    }
}

/// Download the newer version. `update` events say how it goes.
pub fn get(app: &AppHandle) -> Result<(), String> {
    let up = app.state::<Updates>();
    if matches!(*up.step.lock(), Step::Getting { .. } | Step::Ready | Step::Installing) {
        return Ok(());
    }
    let (data, early) = here(app);
    let (f, _) = offer(&last(&data), early, &running()).ok_or("There's no newer version.")?;
    if way() != Way::Here {
        return Err("This PalmSong can't update itself. Use the download page.".into());
    }
    step(app, Step::Getting { got: 0, total: f.size, lost: false });
    let turn = up.turn.fetch_add(1, Ordering::Relaxed) + 1;
    let app = app.clone();
    let task = tauri::async_runtime::spawn({
        let app = app.clone();
        async move {
            match download(&app, &f, turn).await {
                Ok(got) => {
                    *app.state::<Updates>().ready.lock() = Some(got);
                    step(&app, Step::Ready);
                }
                Err(e) => {
                    log::warn!("downloading {}: {e}", f.version);
                    step(&app, Step::Failed { why: words(&e) });
                }
            }
        }
    });
    *up.getting.lock() = Some(task);
    Ok(())
}

async fn download(app: &AppHandle, f: &Found, turn: u64) -> tauri_plugin_updater::Result<(tauri_plugin_updater::Update, Vec<u8>)> {
    use tauri_plugin_updater::Error;
    let url = f.manifest.parse().map_err(|_| Error::ReleaseNotFound)?;
    let leaving = app.clone();
    let update = app
        .updater_builder()
        .endpoints(vec![url])?
        // A connection that goes quiet is given up on, however long the
        // whole download takes.
        .configure_client(|c| c.connect_timeout(Duration::from_secs(20)).read_timeout(SILENCE))
        // Windows: the installer closes PalmSong without the usual goodbye.
        .on_before_exit(move || crate::state::leave(&leaving))
        .build()?
        .check()
        .await?
        .filter(|u| version_of(&u.version).as_ref() == Some(&f.version))
        .ok_or(Error::ReleaseNotFound)?;
    let (url, size, version) = (update.download_url.to_string(), f.size, f.version.clone());
    let task = app.clone();
    let bytes = tauri::async_runtime::spawn_blocking(move || {
        let up = task.state::<Updates>();
        let mut part = up.part.lock().take().filter(|(v, _)| *v == version).map_or(Vec::new(), |(_, b)| b);
        let mut said = Instant::now();
        let end = fetch_all(&url, &mut part, &WAITS.map(Duration::from_secs), |got, total, lost| {
            let on = up.turn.load(Ordering::Relaxed) == turn;
            if on && (lost || said.elapsed() > Duration::from_millis(120)) {
                said = Instant::now();
                step(&task, Step::Getting { got, total: if size > 0 { size } else { total }, lost });
            }
            on
        });
        if end.is_err() && up.turn.load(Ordering::Relaxed) == turn {
            *up.part.lock() = Some((version, std::mem::take(&mut part)));
        }
        end.map(|_| part)
    })
    .await
    .map_err(|e| Error::Network(e.to_string()))?
    .map_err(|e| Error::Network(e.to_string()))?;
    update.verify(&bytes)?;
    Ok((update, bytes))
}

/// Adds what's missing of a download to `part`. When the connection is lost it goes on from there,
/// after these waits. `far` hears how much there is, of how much, and whether the connection was
/// just lost; it says whether to go on.
fn fetch_all(url: &str, part: &mut Vec<u8>, waits: &[Duration], mut far: impl FnMut(u64, u64, bool) -> bool) -> anyhow::Result<()> {
    let agent = ureq::Agent::config_builder()
        .timeout_connect(Some(SILENCE))
        .timeout_recv_response(Some(SILENCE))
        .timeout_per_read(Some(SILENCE))
        .user_agent("PalmSong")
        .build()
        .new_agent();
    let (mut tries, mut total) = (0, 0);
    loop {
        let before = part.len();
        match fetch_rest(&agent, url, part, &mut total, &mut far) {
            Ok(()) => return Ok(()),
            // It isn't there, or it isn't wanted any more: trying again doesn't help.
            Err(e) if e.is::<Stopped>() => return Err(e),
            Err(e) => {
                log::warn!("the update stopped at {} of {total} bytes: {e}", part.len());
                if part.len() > before {
                    tries = 0;
                }
                let Some(wait) = waits.get(tries) else { return Err(e) };
                tries += 1;
                if !far(part.len() as u64, total, true) {
                    return Err(Stopped.into());
                }
                std::thread::sleep(*wait);
            }
        }
    }
}

/// Going on makes no sense.
#[derive(Debug)]
struct Stopped;

impl std::fmt::Display for Stopped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the download ended")
    }
}

impl std::error::Error for Stopped {}

fn fetch_rest(
    agent: &ureq::Agent,
    url: &str,
    part: &mut Vec<u8>,
    total: &mut u64,
    far: &mut impl FnMut(u64, u64, bool) -> bool,
) -> anyhow::Result<()> {
    let mut ask = agent.get(url);
    if !part.is_empty() {
        ask = ask.header("Range", format!("bytes={}-", part.len()));
    }
    let answer = match ask.call() {
        Ok(a) => a,
        // All of it was there already, or it's another file now: `verify` tells, from the start.
        Err(ureq::Error::StatusCode(416)) => {
            part.clear();
            anyhow::bail!("nothing left to send");
        }
        Err(ureq::Error::StatusCode(code)) if (400..500).contains(&code) && code != 408 && code != 429 => return Err(Stopped.into()),
        Err(e) => return Err(e.into()),
    };
    if answer.status() != 206 {
        part.clear();
    }
    let mut body = answer.into_body();
    let left = body.content_length();
    *total = left.map_or(0, |n| part.len() as u64 + n);
    let mut reader = body.as_reader();
    let mut buf = [0u8; 1 << 16];
    loop {
        match reader.read(&mut buf) {
            Ok(0) if left.is_none() || part.len() as u64 >= *total => return Ok(()),
            Ok(0) => anyhow::bail!("the server stopped sending"),
            Ok(n) => part.extend_from_slice(&buf[..n]),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e.into()),
        }
        if !far(part.len() as u64, *total, false) {
            return Err(Stopped.into());
        }
    }
}

/// Puts the downloaded version in place of this one and starts it. `page`:
/// what the window keeps, for the backup.
pub fn install(app: &AppHandle, page: crate::commands::data::Page) -> Result<(), String> {
    let up = app.state::<Updates>();
    let Some((update, bytes)) = up.ready.lock().take() else { return Err("Download the update first.".into()) };
    step(app, Step::Installing);
    let (data, _) = here(app);
    let swap = || -> Result<(), String> {
        back_up(app, &data, &update.version, page)?;
        app.state::<crate::state::AppState>().engine.prepare_stop();
        let mut a = last(&data);
        a.coming = version_of(&update.version);
        write(&data, &a).map_err(|e| format!("Couldn't write in PalmSong's data folder: {e}"))?;
        log::info!("updating {} to {}", running(), update.version);
        // On Windows this doesn't come back.
        update.install(&bytes).map_err(|e| {
            log::error!("installing {}: {e}", update.version);
            a.coming = None;
            let _ = write(&data, &a);
            words(&e)
        })
    };
    match swap() {
        Ok(()) => {
            #[cfg(debug_assertions)]
            stay_behind(app);
            app.restart()
        }
        Err(why) => {
            // What was downloaded is still good: trying again needs no
            // second download.
            *up.ready.lock() = Some((update, bytes));
            step(app, Step::Ready);
            Err(why)
        }
    }
}

/// A test copy starts again with the same home folder and behind the other
/// windows; the usual way starts it afresh, with neither.
#[cfg(debug_assertions)]
fn stay_behind(app: &AppHandle) {
    if std::env::var_os("PALMSONG_BACKGROUND").is_none() {
        return;
    }
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::process::Command::new("sh").arg("-c").arg("sleep 2; exec \"$0\"").arg(exe).spawn();
    }
    crate::state::leave(app);
    std::process::exit(0);
}

/// Everything that can't be made again, as it was before the update.
fn back_up(app: &AppHandle, data: &Path, to: &str, page: crate::commands::data::Page) -> Result<(), String> {
    let b = crate::backup::Backup::make(
        &crate::commands::data::backup_places(app, &app.state::<crate::state::AppState>())?,
        page,
    );
    b.keep(&data.join(BACKUP_DIR), &format!("before {} to {to}", running()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    fn found(version: &str) -> Found {
        Found { version: v(version), manifest: String::new(), notes: String::new(), size: 0, songs: 1, downloads: None }
    }

    fn release(tag: &str, prerelease: bool, files: &[&str]) -> Release {
        let assets = files
            .iter()
            .map(|n| Asset { name: n.to_string(), browser_download_url: format!("https://x/{tag}/{n}"), size: 7 })
            .collect();
        Release { tag_name: tag.into(), draft: false, prerelease, assets }
    }

    #[test]
    fn only_finished_newer_releases_count() {
        let m = [MANIFEST];
        let mut all = vec![
            release("v1.2.0", false, &m),
            release("v1.10.0", false, &m),
            release("v2.0.0-beta.2", true, &m),
            // Marked as a trial on GitHub only.
            release("v1.11.0", true, &m),
            // Still without its files, not a version, and older.
            release("v3.0.0", false, &[]),
            release("nightly", false, &m),
            release("v0.9.0", false, &m),
            release("v1.1.0", false, &m),
        ];
        all.push(Release { draft: true, ..release("v9.0.0", false, &m) });
        let got: Vec<(String, bool)> =
            candidates(all, &v("1.1.0")).into_iter().map(|(v, s, _)| (v.to_string(), s)).collect();
        let want = [("2.0.0-beta.2", false), ("1.11.0", false), ("1.10.0", true), ("1.2.0", true)];
        assert_eq!(got, want.map(|(v, s)| (v.to_string(), s)));
    }

    #[test]
    fn offers_the_right_channel_and_never_goes_back() {
        let a = Answer { stable: Some(found("1.2.0")), early: Some(found("1.3.0-beta.1")), ..Default::default() };
        let get = |a: &Answer, early, me: &str| offer(a, early, &v(me)).map(|(f, e)| (f.version.to_string(), e));
        assert_eq!(get(&a, false, "1.1.0"), Some(("1.2.0".into(), false)));
        assert_eq!(get(&a, true, "1.1.0"), Some(("1.3.0-beta.1".into(), true)));
        assert_eq!(get(&a, false, "1.2.0"), None);
        // Early versions switched off on a newer one: it stays until a
        // stable one passes it.
        assert_eq!(get(&a, false, "1.3.0-beta.1"), None);
        let done = Answer { stable: Some(found("1.3.0")), ..a };
        assert_eq!(get(&done, false, "1.3.0-beta.1"), Some(("1.3.0".into(), false)));
        assert_eq!(get(&done, true, "1.3.0-beta.1"), Some(("1.3.0".into(), false)));
        assert_eq!(get(&Answer::default(), true, "0.1.0"), None);
    }

    #[test]
    fn only_what_runs_on_this_computer() {
        let os = std::env::consts::OS;
        let m = |text: &str| serde_json::from_str::<Manifest>(text).unwrap();
        let r = release("v1.0.0", false, &[MANIFEST, "mac.tar.gz"]);
        let t = ["darwin-aarch64-app".to_string(), "darwin-aarch64".to_string()];
        let good = format!(
            r#"{{"version":"1.0.0","notes":"- x","platforms":{{"darwin-aarch64":{{"url":"https://x/v1.0.0/mac.tar.gz","signature":"s"}}}},"minimum":{{"{os}":"13.4"}},"songs":99}}"#
        );
        let f = fits(&v("1.0.0"), &r, &m(&good), &t, Some("14.1")).unwrap();
        assert_eq!((f.size, f.songs, f.manifest.as_str()), (7, 99, "https://x/v1.0.0/latest.json"));
        assert!(fits(&v("1.0.0"), &r, &m(&good), &t, Some("13.3")).is_none());
        assert!(fits(&v("1.0.0"), &r, &m(&good), &["windows-x86_64".into()], None).is_none());
        // A manifest of another version isn't this release's.
        assert!(fits(&v("1.0.1"), &r, &m(&good), &t, None).is_none());
        assert!(
            new_enough("13.4", "13.4")
                && new_enough("13.4", "26.0.1")
                && new_enough("14.0", "14")
                && !new_enough("14.1", "14")
        );
        assert!(new_enough("13.4", "odd"));
    }

    #[test]
    fn where_it_can_swap_itself() {
        assert_eq!(way_on_mac(Path::new("/Applications/PalmSong.app/Contents/MacOS/palmsong")), Way::Here);
        assert_eq!(
            way_on_mac(Path::new("/private/var/folders/x/T/AppTranslocation/1/d/PalmSong.app/Contents/MacOS/palmsong")),
            Way::Move
        );
        assert_eq!(way_on_mac(Path::new("/code/target/debug/palmsong")), Way::Page);
    }

    #[test]
    fn asks_once_a_day() {
        let a = Answer { at: 1_000_000, ..Default::default() };
        assert!(due(&Answer::default(), 5));
        assert!(!due(&a, 1_000_000 + DAY - 1));
        assert!(due(&a, 1_000_000 + DAY));
        assert!(due(&a, 999_999));
        // What older versions kept is still understood.
        let old: Answer = serde_json::from_str(r#"{"at":5,"newest":"v0.2.0"}"#).unwrap();
        assert_eq!(old, Answer { at: 5, ..Default::default() });
    }

    #[test]
    fn an_update_goes_on_where_it_stopped() {
        use std::io::Write;
        let data: Vec<u8> = (0..300_000u32).map(|i| (i * 7 + i / 251) as u8).collect();
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/u", l.local_addr().unwrap());
        let sent = data.clone();
        std::thread::spawn(move || {
            for s in l.incoming() {
                let mut s = s.unwrap();
                let mut b = [0u8; 4096];
                let n = s.read(&mut b).unwrap();
                let ask = String::from_utf8_lossy(&b[..n]).to_lowercase();
                let from: usize = ask.split_once("range: bytes=").map_or(0, |(_, r)| r[..r.find('-').unwrap()].parse().unwrap());
                let left = &sent[from..];
                let code = if from > 0 { "206 Partial Content" } else { "200 OK" };
                write!(s, "HTTP/1.1 {code}\r\nContent-Length: {}\r\n\r\n", left.len()).unwrap();
                s.write_all(&left[..left.len().min(100_000)]).unwrap();
            }
        });
        let (mut part, mut lost) = (Vec::new(), 0);
        fetch_all(&url, &mut part, &[Duration::ZERO], |_, total, l| {
            assert_eq!(total, 300_000);
            lost += l as u32;
            true
        })
        .unwrap();
        assert!(part == data);
        assert_eq!(lost, 2);
        // Cancelled.
        let mut part = Vec::new();
        assert!(fetch_all(&url, &mut part, &[Duration::ZERO], |_, _, _| false).unwrap_err().is::<Stopped>());
    }

    /// Asks the real GitHub: `cargo test -p palmsong asks_github -- --ignored`.
    #[test]
    #[ignore]
    fn asks_github() {
        ask(true).unwrap();
    }
}
