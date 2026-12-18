//! Linux: PipeWire or PulseAudio, through their standard command-line tools.
//!
//! `pactl` lists the apps' playback streams and `parec` records either the
//! default output's monitor (everything) or one app's stream. Both come
//! with PipeWire (pipewire-pulse) and PulseAudio, so no library has to
//! match the user's version. Nothing is muted: "hold" isn't offered here.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::OnceLock;

use anyhow::{Context, bail};

use super::{ObjectId, OnSound, SoundApp, Target};

/// Every capture runs at this rate; the sound server converts.
const RATE: u32 = 48_000;
/// Frames per read: 2.7 ms.
const BUFFER: usize = 128;
/// From the monitor to the speakers: the server's own output latency. A
/// first guess, to be measured with `doctor listen timing`.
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
}

impl Output {
    pub fn current() -> Option<Output> {
        let name = pactl(&["get-default-sink"])?.trim().to_string();
        if name.is_empty() {
            return None;
        }
        let description = sinks().into_iter().find(|(n, _)| *n == name).map_or_else(|| name.clone(), |(_, d)| d);
        Some(Output { name, description })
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
        let reader = std::thread::Builder::new().name("tap".into()).spawn(move || {
            let mut bytes = vec![0u8; BUFFER * 2 * 4];
            let mut frames = vec![0f32; BUFFER * 2];
            while out.read_exact(&mut bytes).is_ok() {
                for (s, b) in frames.iter_mut().zip(bytes.as_chunks::<4>().0) {
                    *s = f32::from_le_bytes(*b);
                }
                // The read ends as the last frame arrives; the first came
                // one buffer earlier.
                let first = crate::clock::now_ns().saturating_sub(BUFFER as u64 * 1_000_000_000 / RATE as u64);
                f(&frames, first + HEARD_AFTER_NS);
            }
        })?;
        Ok(Tap { child, reader: Some(reader), rate: RATE, output })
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

/// (name, description) of every output.
fn sinks() -> Vec<(String, String)> {
    json(&["list", "sinks"])
        .iter()
        .filter_map(|s| {
            Some((s["name"].as_str()?.to_string(), s["description"].as_str().unwrap_or_default().to_string()))
        })
        .collect()
}

fn streams() -> Vec<Stream> {
    json(&["list", "sink-inputs"]).iter().filter_map(parse_stream).collect()
}

fn parse_stream(v: &serde_json::Value) -> Option<Stream> {
    let p = &v["properties"];
    let text = |k: &str| p[k].as_str().map(str::to_string);
    Some(Stream {
        index: v["index"].as_u64()? as ObjectId,
        corked: v["corked"].as_bool().unwrap_or(false),
        pid: text("application.process.id").and_then(|s| s.parse().ok()),
        name: text("application.name").unwrap_or_default(),
        binary: text("application.process.binary"),
    })
}

/// The program on disk, so the choice survives a restart.
fn path_of(s: &Stream) -> Option<PathBuf> {
    if let Some(pid) = s.pid
        && let Ok(p) = std::fs::read_link(format!("/proc/{pid}/exe"))
    {
        return Some(p);
    }
    s.binary.as_ref().map(PathBuf::from)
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
    for a in &mut apps {
        a.objects.sort_unstable();
    }
    apps.sort_by_key(|a| (!a.playing, a.name.to_lowercase()));
    apps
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
        let s = parse_stream(&v).unwrap();
        assert_eq!((s.index, s.corked, s.pid, s.name.as_str()), (57, false, Some(4242), "Spotify"));
        assert_eq!(s.binary.as_deref(), Some("spotify"));
    }
}
