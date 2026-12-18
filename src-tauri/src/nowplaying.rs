//! The song another app plays: its title, artist and cover, and the buttons.
//!
//! A helper follows the system's media sessions and talks in lines: it gets
//! `app <id>`, `play`, `pause`, `next`, `prev` or `seek <seconds>`, and
//! answers with one JSON [`Line`] per change (`{}` if nothing plays).
//!
//! macOS knows the song from the media keys and Control Center, but tells
//! only programs that come with macOS. So there the helper is
//! `native/nowplaying.m`, run inside Apple's perl. On Windows (the system
//! media controls) and Linux (MPRIS) it's a thread in the app. It only runs
//! while PalmSong listens to other apps. Without it, everything else works.

use std::io::Write;
#[cfg(target_os = "macos")]
use std::io::{BufRead, BufReader};
#[cfg(target_os = "macos")]
use std::path::Path;
use std::path::PathBuf;
use std::process::Child;
#[cfg(target_os = "macos")]
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod win;

#[cfg(target_os = "macos")]
const PERL: &str = r#"use DynaLoader;
my $lib = DynaLoader::dl_load_file($ARGV[0], 0) or die DynaLoader::dl_error();
my $go = DynaLoader::dl_find_symbol($lib, "palmsong_now_playing") or die "no function";
DynaLoader::dl_install_xsub("main::go", $go);
go();"#;

/// A paused song isn't what's heard if there's still sound after this long.
const STALE: Duration = Duration::from_secs(3);

/// A line from the library.
#[derive(Deserialize, Clone, Debug, PartialEq)]
struct Line {
    app: String,
    title: String,
    artist: String,
    album: String,
    duration: f64,
    /// Where it was at the time `at` (seconds since 1970).
    elapsed: f64,
    at: f64,
    rate: f64,
    playing: bool,
    #[serde(default)]
    can_next: bool,
    #[serde(default)]
    can_prev: bool,
    #[serde(default)]
    can_seek: bool,
    cover: Option<PathBuf>,
}

/// Follows one app ("" for whichever plays) until the input ends, telling
/// `emit` when its song changes. `ask` does something to the app's player, or
/// with nothing to do, reads what it plays.
#[cfg(any(windows, target_os = "linux"))]
fn follow(
    rx: &crossbeam_channel::Receiver<String>,
    emit: &mut dyn FnMut(Option<Line>),
    ask: impl Fn(&str, Option<&str>) -> Option<Line>,
) {
    use crossbeam_channel::RecvTimeoutError;
    let mut app = String::new();
    let mut last: Option<Line> = None;
    let mut fresh = true;
    loop {
        match rx.recv_timeout(std::time::Duration::from_millis(500)) {
            Ok(cmd) => match cmd.strip_prefix("app") {
                Some(a) => {
                    app = a.trim().to_lowercase();
                    fresh = true;
                }
                None => {
                    ask(&app, Some(cmd.trim()));
                }
            },
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        let line = ask(&app, None);
        if fresh || news(&last, &line) {
            emit(line.clone());
            last = line;
            fresh = false;
        }
    }
}

/// What another app plays, for the windows.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct OtherSong {
    pub app: String,
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub cover: Option<PathBuf>,
    /// 0 for something without an end.
    pub duration: f64,
    pub position: f64,
    /// Song seconds per second.
    pub rate: f64,
    pub playing: bool,
    pub can_next: bool,
    pub can_prev: bool,
    pub can_seek: bool,
}

impl Line {
    /// As it will be when the app has done what it's told.
    fn after(&mut self, what: &str, now: f64) {
        let mut at = self.song(now).position;
        match what {
            "play" => (self.playing, self.rate) = (true, 1.0),
            "pause" => self.playing = false,
            _ => match what.strip_prefix("seek ").and_then(|s| s.parse().ok()) {
                Some(to) => at = to,
                None => return,
            },
        }
        (self.elapsed, self.at) = (at, now);
    }

    fn song(&self, now: f64) -> OtherSong {
        let word = |s: &str| Some(s.trim().to_owned()).filter(|s| !s.is_empty());
        let since = if self.playing && self.at > 0.0 { (now - self.at).max(0.0) * self.rate } else { 0.0 };
        let end = if self.duration > 0.0 { self.duration } else { f64::MAX };
        OtherSong {
            app: self.app.clone(),
            title: self.title.clone(),
            artist: word(&self.artist),
            album: word(&self.album),
            cover: self.cover.clone(),
            duration: self.duration.max(0.0),
            position: (self.elapsed + since).clamp(0.0, end),
            rate: self.rate,
            playing: self.playing,
            can_next: self.can_next,
            can_prev: self.can_prev,
            can_seek: self.can_seek,
        }
    }
}

struct Helper {
    /// The perl process on the Mac; `None` for a thread in the app.
    child: Option<Child>,
    tell: Box<dyn Write + Send>,
    /// For a thread: it still runs.
    running: Arc<AtomicBool>,
}

impl Helper {
    fn alive(&mut self) -> bool {
        match &mut self.child {
            Some(c) => matches!(c.try_wait(), Ok(None)),
            None => self.running.load(Ordering::Acquire),
        }
    }
}

/// The helper's input when it's a thread: each line it's told, as a message.
#[cfg(not(target_os = "macos"))]
struct Tell(crossbeam_channel::Sender<String>, Vec<u8>);

#[cfg(not(target_os = "macos"))]
impl Write for Tell {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.1.extend_from_slice(buf);
        while let Some(i) = self.1.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = self.1.drain(..=i).collect();
            let text = String::from_utf8_lossy(&line[..i]).into_owned();
            self.0.send(text).map_err(|_| std::io::Error::from(std::io::ErrorKind::BrokenPipe))?;
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[derive(Default)]
struct Now {
    line: Option<Line>,
    /// When it was paused.
    paused: Option<Instant>,
}

impl Now {
    fn set(&mut self, line: Option<Line>) {
        self.paused = match &line {
            Some(l) if !l.playing => self.paused.or_else(|| Some(Instant::now())),
            _ => None,
        };
        self.line = line;
    }
}

pub struct NowPlaying {
    #[cfg(target_os = "macos")]
    library: Option<PathBuf>,
    covers: PathBuf,
    helper: Mutex<Option<Helper>>,
    now: Arc<Mutex<Now>>,
    changed: Arc<dyn Fn() + Send + Sync>,
}

impl NowPlaying {
    /// `covers`: a folder of its own; `changed` is called from another thread.
    pub fn new(covers: PathBuf, changed: impl Fn() + Send + Sync + 'static) -> NowPlaying {
        NowPlaying {
            #[cfg(target_os = "macos")]
            library: library(),
            covers,
            helper: Mutex::new(None),
            now: Arc::default(),
            changed: Arc::new(changed),
        }
    }

    /// Follow this app (its bundle id), or whichever plays.
    pub fn follow(&self, app: Option<&str>) {
        if film_song().is_some() {
            return;
        }
        let mut h = self.helper.lock();
        if h.as_mut().is_none_or(|h| !h.alive()) {
            *h = self.start();
        }
        // The last app's song isn't this one's.
        self.now.lock().set(None);
        if let Some(h) = h.as_mut() {
            let _ = writeln!(h.tell, "app {}", app.unwrap_or_default());
        }
    }

    pub fn stop(&self) {
        let Some(h) = self.helper.lock().take() else {
            return;
        };
        // It ends when its input does, and takes the cover with it.
        drop(h.tell);
        let Some(mut child) = h.child else { return self.now.lock().set(None) };
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(500));
            let _ = child.kill();
            let _ = child.wait();
        });
        self.now.lock().set(None);
    }

    pub fn on(&self) -> bool {
        self.helper.lock().is_some()
    }

    /// The song, unless it's paused and something else is `heard`.
    pub fn song(&self, heard: bool) -> Option<OtherSong> {
        if let Some(s) = film_song() {
            return Some(s);
        }
        let now = self.now.lock();
        if heard && now.paused.is_some_and(|t| t.elapsed() > STALE) {
            return None;
        }
        now.line.as_ref().map(|l| l.song(unix()))
    }

    /// `play`, `pause`, `next`, `prev` or `seek <seconds>`.
    pub fn tell(&self, what: &str) {
        if let Some(h) = self.helper.lock().as_mut() {
            let _ = writeln!(h.tell, "{what}");
            let mut now = self.now.lock();
            let mut line = now.line.clone();
            if let Some(l) = &mut line {
                l.after(what, unix());
            }
            now.set(line);
        }
    }

    #[cfg(target_os = "macos")]
    fn start(&self) -> Option<Helper> {
        let library = self.library.as_ref()?;
        // Left over if the app was killed.
        let _ = std::fs::remove_dir_all(&self.covers);
        std::fs::create_dir_all(&self.covers).ok()?;
        let mut child = Command::new("/usr/bin/perl")
            .args(["-e", PERL])
            .arg(library)
            .env("PALMSONG_COVERS", &self.covers)
            .env_remove("PERL5LIB")
            .env_remove("PERL5OPT")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .inspect_err(|e| log::warn!("can't see what other apps play: {e}"))
            .ok()?;
        let tell = Box::new(child.stdin.take()?);
        let lines = BufReader::new(child.stdout.take()?).lines();
        let (now, changed) = (self.now.clone(), self.changed.clone());
        std::thread::Builder::new()
            .name("now-playing".into())
            .spawn(move || {
                for line in lines.map_while(Result::ok) {
                    // `{}` if nothing plays.
                    now.lock().set(serde_json::from_str(&line).ok());
                    changed();
                }
                now.lock().set(None);
            })
            .ok()?;
        Some(Helper { child: Some(child), tell, running: Arc::default() })
    }

    /// A thread that follows the system's media sessions.
    #[cfg(not(target_os = "macos"))]
    fn start(&self) -> Option<Helper> {
        let _ = std::fs::remove_dir_all(&self.covers);
        std::fs::create_dir_all(&self.covers).ok()?;
        let (tx, rx) = crossbeam_channel::unbounded();
        let running = Arc::new(AtomicBool::new(true));
        let (now, changed, covers, on) = (self.now.clone(), self.changed.clone(), self.covers.clone(), running.clone());
        std::thread::Builder::new()
            .name("now-playing".into())
            .spawn(move || {
                let mut emit = |line: Option<Line>| {
                    now.lock().set(line);
                    changed();
                };
                #[cfg(windows)]
                win::run(&rx, &covers, &mut emit);
                #[cfg(target_os = "linux")]
                linux::run(&rx, &covers, &mut emit);
                now.lock().set(None);
                on.store(false, Ordering::Release);
            })
            .ok()?;
        Some(Helper { child: None, tell: Box::new(Tell(tx, Vec::new())), running })
    }
}

/// For helpers that ask again and again: is `b` worth telling after `a`?
/// Not when only the clock moved on as expected.
#[cfg(not(target_os = "macos"))]
fn news(a: &Option<Line>, b: &Option<Line>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => {
            let expected = a.song(b.at).position;
            let mut same = a.clone();
            (same.elapsed, same.at) = (b.elapsed, b.at);
            same != *b || (expected - b.elapsed).abs() > 1.0
        }
        (None, None) => false,
        _ => true,
    }
}

/// Where a helper keeps a song's cover: one file per title and artist.
#[cfg(windows)]
fn cover_file(covers: &std::path::Path, title: &str, artist: &str) -> PathBuf {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (title, artist).hash(&mut h);
    covers.join(format!("{:016x}.img", h.finish()))
}

/// For recording the README clips (debug builds): the made-up "Music" app
/// that PALMSONG_FILM_SOUND plays from shows PALMSONG_FILM_SONG
/// ("title|artist|seconds"), started when the app was.
fn film_song() -> Option<OtherSong> {
    #[cfg(debug_assertions)]
    {
        static START: std::sync::LazyLock<f64> = std::sync::LazyLock::new(unix);
        let v = std::env::var("PALMSONG_FILM_SONG").ok()?;
        let mut p = v.split('|');
        let (title, artist) = (p.next()?.to_string(), p.next().map(str::to_string));
        let duration: f64 = p.next()?.parse().ok()?;
        return Some(OtherSong {
            app: "Music".into(),
            title,
            artist,
            album: None,
            cover: None,
            duration,
            position: (unix() - *START).clamp(0.0, duration),
            rate: 1.0,
            playing: true,
            can_next: true,
            can_prev: true,
            can_seek: false,
        });
    }
    #[allow(unreachable_code)]
    None
}

/// Seconds since 1970.
fn unix() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

/// In the app's Frameworks folder, or where the build put it.
#[cfg(target_os = "macos")]
fn library() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let bundled = exe.parent()?.parent()?.join("Frameworks/libpalmsong_nowplaying.dylib");
    let built = option_env!("PALMSONG_NOWPLAYING").filter(|_| cfg!(debug_assertions));
    [Some(bundled.as_path()), built.map(Path::new)].into_iter().flatten().find(|p| p.exists()).map(Path::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINE: &str = r#"{"album":"","app":"Spotify","artist":" A ","at":1000,"bundle":"com.spotify.client","can_next":true,"can_prev":true,"can_seek":false,"duration":200,"elapsed":50,"playing":true,"rate":1,"title":"T"}"#;

    #[test]
    fn the_position_moves_while_it_plays() {
        let mut l: Line = serde_json::from_str(LINE).unwrap();
        let s = l.song(1010.0);
        assert_eq!((s.position, s.artist.as_deref(), s.album), (60.0, Some("A"), None));
        assert!(s.can_next && !s.can_seek);
        assert_eq!(l.song(5000.0).position, 200.0);
        // A clock that was set back, and a live stream.
        assert_eq!(l.song(900.0).position, 50.0);
        l.duration = 0.0;
        assert_eq!(l.song(5000.0).position, 4050.0);
        l.playing = false;
        assert_eq!(l.song(1010.0).position, 50.0);
    }

    #[test]
    fn buttons_show_at_once() {
        let mut l: Line = serde_json::from_str(LINE).unwrap();
        l.after("pause", 1010.0);
        let s = l.song(1100.0);
        assert_eq!((s.playing, s.position), (false, 60.0));
        l.after("seek 20.5", 1100.0);
        assert_eq!(l.song(1200.0).position, 20.5);
        l.after("play", 1200.0);
        assert_eq!(l.song(1201.0).position, 21.5);
        l.after("next", 1300.0);
        assert_eq!(l.song(1201.0).position, 21.5);
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn only_real_changes_are_news() {
        let a: Line = serde_json::from_str(LINE).unwrap();
        let mut b = a.clone();
        (b.at, b.elapsed) = (1010.0, 60.2);
        assert!(!news(&Some(a.clone()), &Some(b.clone())));
        b.elapsed = 90.0;
        assert!(news(&Some(a.clone()), &Some(b.clone())));
        b.elapsed = 60.0;
        b.playing = false;
        assert!(news(&Some(a.clone()), &Some(b)));
        assert!(news(&Some(a), &None));
    }

    #[test]
    fn nothing_playing_is_no_song() {
        assert!(serde_json::from_str::<Line>("{}").is_err());
    }

    /// Starts the real library: it must load into Apple's perl, answer, and
    /// end with its input.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_library_runs_and_ends() {
        let dir = std::env::temp_dir().join(format!("palmsong-now-{}", std::process::id()));
        let (tx, rx) = std::sync::mpsc::channel();
        let n = NowPlaying::new(dir.clone(), move || {
            let _ = tx.send(());
        });
        n.follow(Some("no.such.app"));
        rx.recv_timeout(Duration::from_secs(10)).expect("an answer");
        assert_eq!(n.song(false), None);
        let h = n.helper.lock().take().unwrap();
        drop(h.tell);
        let mut child = h.child.unwrap();
        let t = Instant::now();
        while child.try_wait().unwrap().is_none() {
            assert!(t.elapsed() < Duration::from_secs(5), "still running");
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}
