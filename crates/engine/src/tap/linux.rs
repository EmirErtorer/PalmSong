//! Linux: PipeWire or PulseAudio, through the command-line tools both come with, so no library
//! has to match the user's version. `pactl` lists the apps' streams; `parec` records the default
//! output's monitor (everything) or one app's stream. Nothing is muted: "hold" isn't offered
//! here.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::OnceLock;

use anyhow::{Context, bail};
use parking_lot::Mutex;

use super::{ObjectId, OnSound, SoundApp, Target};

/// Every capture runs at this rate; the sound server converts.
const RATE: u32 = 48_000;
/// Frames per read: 2.7 ms.
const BUFFER: usize = 128;
/// What PipeWire makes of the 10 ms asked for, in frames.
const BLOCK: u64 = 512;
/// How long after a block arrives here it's heard, where the server doesn't say (PulseAudio).
/// PipeWire does: see `sinks`. `doctor listen timing` measures it.
const HEARD_AFTER_NS: u64 = 20_000_000;

/// Whether `pactl` and `parec` are there.
pub fn supported() -> bool {
    static OK: OnceLock<bool> = OnceLock::new();
    *OK.get_or_init(|| {
        let runs = |c: &str| {
            Command::new(c)
                .arg("--version")
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|s| s.success())
        };
        runs("pactl") && runs("parec")
    })
}

/// This process's own playback stream, to listen to itself (for tests).
pub fn own_process() -> Option<ObjectId> {
    let me = std::process::id();
    streams().into_iter().find(|s| s.pid == Some(me)).map(|s| s.index)
}

/// The device the system plays to.
#[derive(Clone, Debug, PartialEq)]
pub struct Output {
    name: String,
    description: String,
    heard_after_ns: u64,
}

impl Output {
    pub fn current() -> Option<Output> {
        let name = pactl(&["get-default-sink"])?.trim().to_string();
        if name.is_empty() {
            return None;
        }
        // Asked every second: its description only when it's another one.
        static LAST: Mutex<Option<Output>> = Mutex::new(None);
        let mut last = LAST.lock();
        if last.as_ref().is_none_or(|o| o.name != name) {
            // Not on the list for a moment while the server starts.
            *last = Some(sinks().into_iter().find(|o| o.name == name)?);
        }
        last.clone()
    }

    pub fn rate(&self) -> f64 {
        RATE as f64
    }

    /// What tells it from other outputs, also after a restart, and its name.
    pub fn who(&self) -> Option<(String, String)> {
        Some((self.name.clone(), self.description.clone()))
    }
}

/// A running capture. Dropping it stops listening.
pub struct Tap {
    child: Child,
    reader: Option<std::thread::JoinHandle<()>>,
    pub rate: u32,
    /// The output it listens to. When that changes, start a new tap.
    pub output: Output,
}

impl Tap {
    /// Listen to `target`. Muting (`mute`) isn't supported here.
    pub fn start(target: &Target, mute: bool, mut f: OnSound) -> anyhow::Result<Tap> {
        if mute {
            bail!("holding the sound back isn't available on Linux yet");
        }
        let output = Output::current().context("there's no sound output")?;
        let mut cmd = Command::new("parec");
        cmd.args(["--raw", "--format=float32le", "--channels=2", "--latency-msec=10"])
            .arg(format!("--rate={RATE}"))
            .arg("--client-name=PalmSong")
            .arg("--stream-name=Any sound");
        match target {
            Target::Everything => {
                cmd.arg(format!("--device={}.monitor", output.name));
            }
            // One stream: parec follows a single one. The playing one, if
            // the app has several.
            Target::Only(ids) => {
                let playing = streams();
                let id = ids
                    .iter()
                    .find(|i| playing.iter().any(|s| s.index == **i && !s.corked))
                    .or(ids.first())
                    .context("that app has no sound open")?;
                cmd.arg(format!("--monitor-stream={id}"));
            }
        }
        let mut child = cmd
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .context("couldn't start parec")?;
        let mut out = child.stdout.take().context("parec has no output")?;
        let heard_after_ns = output.heard_after_ns;
        let reader = std::thread::Builder::new().name("tap".into()).spawn(move || {
            let mut bytes = vec![0u8; BUFFER * 2 * 4];
            let mut frames = vec![0f32; BUFFER * 2];
            let mut clock = ArrivalClock::default();
            while out.read_exact(&mut bytes).is_ok() {
                for (s, b) in frames.iter_mut().zip(bytes.as_chunks::<4>().0) {
                    *s = f32::from_le_bytes(*b);
                }
                f(&frames, clock.first_frame_ns(crate::clock::now_ns()) + heard_after_ns);
            }
        })?;
        Ok(Tap { child, reader: Some(reader), rate: RATE, output })
    }
}

/// When the captured frames arrived, evenly spaced. The server hands over several blocks at once,
/// so the clock's time at each would jump back and forth by 10 ms and more.
#[derive(Default)]
struct ArrivalClock {
    frames: u64,
    /// Host time of frame 0, by the blocks that came soonest.
    start_ns: Option<i64>,
}

impl ArrivalClock {
    /// One more block has arrived: the time of its first frame.
    fn first_frame_ns(&mut self, now_ns: u64) -> u64 {
        let length = |frames: u64| (frames as i128 * 1_000_000_000 / RATE as i128) as i64;
        let before = length(self.frames);
        self.frames += BUFFER as u64;
        let start = now_ns as i64 - length(self.frames);
        self.start_ns = Some(match self.start_ns {
            // A later block only moves it by a thousandth, for sound cards that run slow. After a
            // break in the sound it starts over.
            Some(s) if start >= s && start - s < 150_000_000 => s + (start - s).min(length(BUFFER as u64) / 1000),
            _ => start,
        });
        (self.start_ns.unwrap_or(start) + before).max(0) as u64
    }
}

impl Drop for Tap {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(r) = self.reader.take() {
            let _ = r.join();
        }
    }
}

// -------------------------------------------------------------------- apps

struct Stream {
    index: ObjectId,
    corked: bool,
    pid: Option<u32>,
    name: String,
    binary: Option<String>,
}

fn pactl(args: &[&str]) -> Option<String> {
    let o = Command::new("pactl").args(args).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).into_owned())
}

fn json(args: &[&str]) -> Vec<serde_json::Value> {
    let mut a = vec!["-f", "json"];
    a.extend_from_slice(args);
    pactl(&a).and_then(|s| serde_json::from_str::<Vec<serde_json::Value>>(&s).ok()).unwrap_or_default()
}

/// Every output.
fn sinks() -> Vec<Output> {
    json(&["list", "sinks"])
        .iter()
        .filter_map(|s| {
            // The last frame of a block is heard once what PipeWire keeps ready for the sound card
            // has played, and the block itself.
            let headroom = s["properties"]["api.alsa.headroom"].as_str().and_then(|h| h.parse::<u64>().ok());
            Some(Output {
                name: s["name"].as_str()?.to_string(),
                description: s["description"].as_str().unwrap_or_default().to_string(),
                heard_after_ns: headroom.map_or(HEARD_AFTER_NS, |h| (h + BLOCK) * 1_000_000_000 / RATE as u64),
            })
        })
        .collect()
}

fn streams() -> Vec<Stream> {
    let found = json(&["list", "sink-inputs"]);
    let clients = if found.is_empty() { Vec::new() } else { json(&["list", "clients"]) };
    found.iter().filter_map(|s| parse_stream(s, &clients)).collect()
}

/// PulseAudio apps say who they are on the stream, ALSA ones only on its client.
fn parse_stream(v: &serde_json::Value, clients: &[serde_json::Value]) -> Option<Stream> {
    // Its number is text in some versions.
    let number = |v: &serde_json::Value| v.as_u64().or_else(|| v.as_str()?.parse().ok());
    let client = number(&v["client"]).and_then(|c| clients.iter().find(|x| number(&x["index"]) == Some(c)));
    let text = |k: &str| {
        let of = |v: &serde_json::Value| v["properties"][k].as_str().map(str::to_string);
        of(v).or_else(|| of(client?))
    };
    let name = text("application.name").unwrap_or_default();
    let name = name.strip_prefix("PipeWire ALSA [").and_then(|n| n.strip_suffix(']')).unwrap_or(&name);
    Some(Stream {
        index: v["index"].as_u64()? as ObjectId,
        corked: v["corked"].as_bool().unwrap_or(false),
        pid: text("application.process.id").and_then(|s| s.parse().ok()),
        name: name.to_string(),
        binary: text("application.process.binary"),
    })
}

/// The program on disk, so the choice survives a restart.
fn path_of(s: &Stream) -> Option<PathBuf> {
    if let Some(pid) = s.pid
        && let Ok(p) = std::fs::read_link(format!("/proc/{pid}/exe"))
    {
        return Some(lasting(&p));
    }
    s.binary.as_ref().map(PathBuf::from)
}

/// A snap's folder has the version in it: `/snap/firefox/4793/…` is also `/snap/firefox/current/…`.
fn lasting(p: &Path) -> PathBuf {
    let mut parts: Vec<_> = p.components().collect();
    if p.starts_with("/snap") && parts.len() > 4 {
        parts[3] = std::path::Component::Normal("current".as_ref());
    }
    parts.iter().collect()
}

/// Apps that have sound open, the ones playing first.
pub fn sound_apps() -> Vec<SoundApp> {
    if !supported() {
        return Vec::new();
    }
    let me = std::process::id();
    let mut apps: Vec<SoundApp> = Vec::new();
    for s in streams() {
        if s.pid == Some(me) {
            continue;
        }
        let Some(path) = path_of(&s) else { continue };
        let playing = !s.corked;
        match apps.iter_mut().find(|a| a.path == path) {
            Some(a) => {
                a.playing |= playing;
                a.objects.push(s.index);
            }
            None => apps.push(SoundApp {
                name: if s.name.is_empty() {
                    path.file_stem().unwrap_or_default().to_string_lossy().into_owned()
                } else {
                    s.name.clone()
                },
                path,
                playing,
                objects: vec![s.index],
            }),
        }
    }
    super::in_order(apps)
}

/// The ones worth offering. Linux has no list of background tools, so all.
pub fn pickable_apps() -> Vec<SoundApp> {
    sound_apps()
}

/// What media players call the app, to match its song info: the program's
/// file name, like `spotify`.
pub fn bundle_id(app: &Path) -> Option<String> {
    Some(app.file_stem()?.to_string_lossy().to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_pactl_stream() {
        let v: serde_json::Value = serde_json::from_str(
            r#"{"index":57,"corked":false,"properties":{"application.name":"Spotify","application.process.id":"4242","application.process.binary":"spotify"}}"#,
        )
        .unwrap();
        let s = parse_stream(&v, &[]).unwrap();
        assert_eq!((s.index, s.corked, s.pid, s.name.as_str()), (57, false, Some(4242), "Spotify"));
        assert_eq!(s.binary.as_deref(), Some("spotify"));
    }

    #[test]
    fn blocks_that_come_together_are_spaced_out() {
        let block = BUFFER as u64 * 1_000_000_000 / RATE as u64;
        let mut clock = ArrivalClock::default();
        // Four at a time, like PipeWire.
        let stamps: Vec<u64> = (0..400).map(|k| clock.first_frame_ns(1_000_000_000 + (k / 4 + 1) * 4 * block)).collect();
        for w in stamps[4..].windows(2) {
            let apart = w[1] - w[0];
            assert!(apart.abs_diff(block) < 50_000, "{apart} ns apart");
        }
    }

    #[test]
    fn an_alsa_app_is_known_by_its_client() {
        let read = |t: &str| serde_json::from_str::<serde_json::Value>(t).unwrap();
        let stream = read(
            r#"{"index":82,"client":"73","corked":false,"properties":{"application.name":"PipeWire ALSA [mpv]"}}"#,
        );
        let client = read(
            r#"{"index":73,"properties":{"application.process.id":"4242","application.process.binary":"mpv"}}"#,
        );
        let s = parse_stream(&stream, &[client]).unwrap();
        assert_eq!((s.pid, s.name.as_str(), s.binary.as_deref()), (Some(4242), "mpv", Some("mpv")));
    }

    #[test]
    fn a_snap_keeps_its_path_through_updates() {
        let p = lasting(Path::new("/snap/firefox/4793/usr/lib/firefox/firefox"));
        assert_eq!(p, Path::new("/snap/firefox/current/usr/lib/firefox/firefox"));
        assert_eq!(lasting(Path::new("/usr/bin/mpv")), Path::new("/usr/bin/mpv"));
    }
}
