//! The song another app plays: its title, artist and cover, and the buttons.
//!
//! macOS knows them from the media keys and Control Center, but tells only
//! programs that come with macOS. So this runs `native/nowplaying.m` inside
//! Apple's perl and talks to it over its input and output. It only runs while
//! PalmSong listens to other apps. Without it, everything else still works.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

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
        let since = if self.playing && self.at > 0.0 {
            (now - self.at).max(0.0) * self.rate
        } else {
            0.0
        };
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
    child: Child,
    tell: ChildStdin,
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
        if h.as_mut().is_none_or(|h| !matches!(h.child.try_wait(), Ok(None))) {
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
        let mut child = h.child;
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
        let tell = child.stdin.take()?;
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
        Some(Helper { child, tell })
    }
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
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64())
}

/// In the app's Frameworks folder, or where the build put it.
fn library() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let bundled = exe
        .parent()?
        .parent()?
        .join("Frameworks/libpalmsong_nowplaying.dylib");
    let built = option_env!("PALMSONG_NOWPLAYING").filter(|_| cfg!(debug_assertions));
    [Some(bundled.as_path()), built.map(Path::new)]
        .into_iter()
        .flatten()
        .find(|p| p.exists())
        .map(Path::to_owned)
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

    #[test]
    fn nothing_playing_is_no_song() {
        assert!(serde_json::from_str::<Line>("{}").is_err());
    }

    /// Starts the real library: it must load into Apple's perl, answer, and
    /// end with its input.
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
        let mut h = n.helper.lock().take().unwrap();
        drop(h.tell);
        let t = Instant::now();
        while h.child.try_wait().unwrap().is_none() {
            assert!(t.elapsed() < Duration::from_secs(5), "still running");
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}
