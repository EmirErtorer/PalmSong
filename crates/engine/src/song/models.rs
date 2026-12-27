//! Machine-learning models, downloaded on first use. Each file is pinned to a revision, size and
//! SHA-256, so a changed or damaged one is refused.

use std::fs;
use std::io::{self, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// One downloadable model file.
#[derive(Clone, Copy, Debug)]
pub struct ModelSpec {
    /// File name inside the models folder.
    pub file: &'static str,
    /// Pinned download URL (a fixed repository revision).
    pub url: &'static str,
    pub size: u64,
    pub sha256: &'static str,
    /// Shown to the person before the download starts.
    pub description: &'static str,
}

/// HT-Demucs v4 (drums, bass, other, vocals) as ONNX with the STFT inside, weights as fp16
/// (within 5e-5 of fp32). The export says MIT, but Demucs' author calls the weights' licence
/// unclear (some training data is research only), so it stays a choice for testing.
pub const HTDEMUCS: ModelSpec = ModelSpec {
    file: "htdemucs_fp16weights.onnx",
    url: "https://huggingface.co/StemSplitio/htdemucs-onnx/resolve/d54ed9eb60e258ea82131c6ee14578628816456a/htdemucs_fp16weights.onnx",
    size: 165_612_636,
    sha256: "d05c269d0178d2a72ad484b10b11dd370193fc923201c3b27a99f848745db70a",
    description: "Stem separation model (HT-Demucs): splits songs into voice, drums, bass and other",
};

/// Deezer's Spleeter, one network per stem, as ONNX with an open frequency axis (for the 16 kHz
/// setup). The fp32 files: the fp16 ones give NaN in parts of some songs.
/// The models are MIT by the authors' paper (JOSS 5(50) 2154, 2020), the export Apache-2.0.
const fn spleeter(file: &'static str, url: &'static str, size: u64, sha256: &'static str) -> ModelSpec {
    ModelSpec {
        file,
        url,
        size,
        sha256,
        description: "Stem separation model (Spleeter): splits songs into voice, drums, bass and other",
    }
}

pub const SPLEETER: [ModelSpec; 4] = [
    spleeter(
        "spleeter-4stems-vocals.wide.onnx",
        "https://huggingface.co/Best-Practice/spleeter-4stems-onnx/resolve/486643021f18a4d057d282fff1d11b89a30e9887/vocals.wide.onnx",
        39_318_370,
        "dc1964f146b3e3293c7c14ddb87032467218af3469a5621e9106a8b21032d8ab",
    ),
    spleeter(
        "spleeter-4stems-drums.wide.onnx",
        "https://huggingface.co/Best-Practice/spleeter-4stems-onnx/resolve/486643021f18a4d057d282fff1d11b89a30e9887/drums.wide.onnx",
        39_318_369,
        "fe76859df85b28f2d0e26c68790957994763db64dc18fd2883550c1a4dab2bac",
    ),
    spleeter(
        "spleeter-4stems-bass.wide.onnx",
        "https://huggingface.co/Best-Practice/spleeter-4stems-onnx/resolve/486643021f18a4d057d282fff1d11b89a30e9887/bass.wide.onnx",
        39_318_368,
        "d5f579b8bb9e0b1d1c758e5c903a6cc2850c0b99189b854b83978b370dbe959b",
    ),
    spleeter(
        "spleeter-4stems-other.wide.onnx",
        "https://huggingface.co/Best-Practice/spleeter-4stems-onnx/resolve/486643021f18a4d057d282fff1d11b89a30e9887/other.wide.onnx",
        39_318_369,
        "e097cb54e54989fa530cb290a75897888393aa7f41eab8203e357ce6400dd90e",
    ),
];

/// Which model splits songs for Song mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Model {
    /// Free to use and fast; separates less cleanly.
    #[default]
    #[serde(rename = "spleeter")]
    Spleeter,
    /// Cleaner, but its weights are only cleared for research.
    #[serde(rename = "htdemucs")]
    HtDemucs,
}

impl Model {
    pub const ALL: [Model; 2] = [Model::Spleeter, Model::HtDemucs];

    pub fn files(self) -> &'static [ModelSpec] {
        match self {
            Model::Spleeter => &SPLEETER,
            Model::HtDemucs => std::slice::from_ref(&HTDEMUCS),
        }
    }

    /// Download size of all its files, in bytes.
    pub fn size(self) -> u64 {
        self.files().iter().map(|f| f.size).sum()
    }

    pub fn name(self) -> &'static str {
        match self {
            Model::Spleeter => "Spleeter",
            Model::HtDemucs => "HT-Demucs",
        }
    }

    /// The separation's share of a song's preparation time.
    pub fn split_share(self) -> f32 {
        match self {
            Model::Spleeter => 0.8,
            Model::HtDemucs => 0.95,
        }
    }

    /// Added to a song's cache key, so each model keeps its own song maps.
    /// HT-Demucs came first and keeps the plain key.
    pub fn key_suffix(self) -> &'static str {
        match self {
            Model::Spleeter => "-spleeter",
            Model::HtDemucs => "",
        }
    }

    /// Whether every file of the model is present with the right size.
    pub fn installed(self, dir: &Path) -> bool {
        self.files().iter().all(|f| installed(dir, f).is_some())
    }

    /// Download and verify whatever is missing. `progress` is over all the files.
    pub fn ensure(self, dir: &Path, progress: impl FnMut(Far)) -> anyhow::Result<()> {
        ensure_all(dir, self.files().iter(), progress)
    }
}

/// Download and verify whatever is missing of several files, with `progress` over all of them.
pub fn ensure_all<'a>(
    dir: &Path,
    files: impl Iterator<Item = &'a ModelSpec> + Clone,
    mut progress: impl FnMut(Far),
) -> anyhow::Result<()> {
    let total = files.clone().map(|f| f.size).sum();
    let mut before = 0;
    for f in files {
        ensure(dir, f, |far| progress(Far { got: before + far.got, total, ..far }))?;
        before += f.size;
        progress(Far { got: before, total, lost: false });
    }
    Ok(())
}

/// Where models live: the app's data folder (the one Tauri gives the app),
/// shared by the app and `doctor`.
pub fn default_dir() -> PathBuf {
    data_dir().join("dev.emir.palmsong/models")
}

/// The system's folder for app data.
fn data_dir() -> PathBuf {
    let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    let home = var("HOME").or_else(|| var("USERPROFILE")).unwrap_or_else(std::env::temp_dir);
    if cfg!(target_os = "macos") {
        home.join("Library/Application Support")
    } else if cfg!(windows) {
        var("APPDATA").unwrap_or_else(|| home.join("AppData/Roaming"))
    } else {
        var("XDG_DATA_HOME").unwrap_or_else(|| home.join(".local/share"))
    }
}

/// Path of a model if it's present with the right size (the hash is checked
/// once, when the file is downloaded or first verified).
pub fn installed(dir: &Path, spec: &ModelSpec) -> Option<PathBuf> {
    let p = dir.join(spec.file);
    let ok = fs::metadata(&p).map(|m| m.len() == spec.size).unwrap_or(false);
    ok.then_some(p)
}

/// SHA-256 of a file as lowercase hex.
pub fn sha256_file(path: &Path) -> io::Result<String> {
    let mut f = fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex(&h.finalize()))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// How far a download is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Far {
    pub got: u64,
    pub total: u64,
    /// The connection was lost, and it's about to try again.
    pub lost: bool,
}

/// The connection was lost and didn't come back. What's downloaded stays for the next time.
#[derive(Debug)]
pub struct Lost;

impl std::fmt::Display for Lost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the connection was lost")
    }
}

impl std::error::Error for Lost {}

/// Waits before each new try. They start over whenever something arrived.
const WAITS: [Duration; 5] = {
    const fn s(n: u64) -> Duration {
        Duration::from_secs(n)
    }
    [s(1), s(2), s(4), s(8), s(15)]
};
/// This long without a byte counts as a lost connection.
const SILENCE: Duration = Duration::from_secs(30);

/// The file a download goes to until it's complete.
fn part_of(dir: &Path, spec: &ModelSpec) -> PathBuf {
    dir.join(format!("{}.part", spec.file))
}

/// Bytes a model file takes up, also when only a part of it is there.
pub fn on_disk(dir: &Path, spec: &ModelSpec) -> u64 {
    [dir.join(spec.file), part_of(dir, spec)].iter().filter_map(|p| fs::metadata(p).ok()).map(|m| m.len()).sum()
}

/// Deletes a model file, and what an unfinished download left of it.
pub fn remove(dir: &Path, spec: &ModelSpec) -> io::Result<()> {
    for p in [dir.join(spec.file), part_of(dir, spec)] {
        if let Err(e) = fs::remove_file(p)
            && e.kind() != io::ErrorKind::NotFound
        {
            return Err(e);
        }
    }
    Ok(())
}

/// Make sure the model is present and intact, downloading it if needed. A download that stopped
/// goes on from there. Returns the model path.
pub fn ensure(dir: &Path, spec: &ModelSpec, progress: impl FnMut(Far)) -> anyhow::Result<PathBuf> {
    ensure_waiting(dir, spec, &WAITS, progress)
}

fn ensure_waiting(
    dir: &Path,
    spec: &ModelSpec,
    waits: &[Duration],
    mut progress: impl FnMut(Far),
) -> anyhow::Result<PathBuf> {
    let path = dir.join(spec.file);
    if installed(dir, spec).is_some() {
        if sha256_file(&path)? == spec.sha256 {
            return Ok(path);
        }
        log::warn!("{} failed its checksum, downloading it again", spec.file);
        fs::remove_file(&path)?;
    }
    fs::create_dir_all(dir)?;
    let mut part = Part::open(&part_of(dir, spec), spec.size)?;
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_connect(Some(SILENCE))
        .timeout_recv_response(Some(SILENCE))
        .timeout_per_read(Some(SILENCE))
        .build()
        .into();
    let mut tries = 0;
    let mut damaged = false;
    loop {
        let before = part.got;
        let mut say = |got, lost| progress(Far { got, total: spec.size, lost });
        say(part.got, false);
        let end = if part.got < spec.size { part.fetch(&agent, spec, |got| say(got, false))? } else { End::Done };
        if part.got > before {
            tries = 0;
        }
        match end {
            End::Done if part.sha256() == spec.sha256 => break,
            // Once from the start: what an earlier try left may have been the damaged bit.
            End::Done if damaged => {
                fs::remove_file(&part.path)?;
                anyhow::bail!("{} download was damaged", spec.file);
            }
            End::Done => {
                log::warn!("{} arrived damaged, downloading it again", spec.file);
                damaged = true;
                part.empty()?;
            }
            End::Lost(why) => {
                log::warn!("{} stopped at {} of {} bytes: {why}", spec.file, part.got, spec.size);
                let Some(wait) = waits.get(tries) else { return Err(Lost.into()) };
                tries += 1;
                say(part.got, true);
                std::thread::sleep(*wait);
            }
        }
    }
    let Part { path: from, file, .. } = part;
    drop(file);
    fs::rename(&from, &path)?;
    Ok(path)
}

enum End {
    Done,
    Lost(String),
}

/// A file as far as it's downloaded.
struct Part {
    path: PathBuf,
    file: fs::File,
    hash: Sha256,
    got: u64,
}

impl Part {
    /// What an earlier download left, or an empty one.
    fn open(path: &Path, size: u64) -> io::Result<Part> {
        let mut file = fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(path)?;
        let mut hash = Sha256::new();
        let mut got = 0;
        if file.metadata()?.len() <= size {
            let mut buf = vec![0u8; 1 << 20];
            loop {
                let n = file.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                hash.update(&buf[..n]);
                got += n as u64;
            }
        }
        let mut part = Part { path: path.into(), file, hash, got };
        if got == 0 {
            part.empty()?;
        }
        Ok(part)
    }

    fn empty(&mut self) -> io::Result<()> {
        self.file.set_len(0)?;
        self.file.seek(io::SeekFrom::Start(0))?;
        (self.hash, self.got) = (Sha256::new(), 0);
        Ok(())
    }

    fn sha256(&self) -> String {
        hex(&self.hash.clone().finalize())
    }

    /// Downloads what's missing, until it's all there or the connection is lost.
    fn fetch(&mut self, agent: &ureq::Agent, spec: &ModelSpec, mut progress: impl FnMut(u64)) -> anyhow::Result<End> {
        let mut ask = agent.get(spec.url);
        if self.got > 0 {
            ask = ask.header("Range", format!("bytes={}-", self.got));
        }
        let resp = match ask.call() {
            Ok(r) => r,
            // Too many at once, or trouble on the server's side: that passes.
            Err(ureq::Error::StatusCode(code)) if code == 408 || code == 429 || code >= 500 => {
                return Ok(End::Lost(format!("the server said {code}")));
            }
            Err(e @ ureq::Error::StatusCode(_)) => return Err(e.into()),
            Err(e) => return Ok(End::Lost(e.to_string())),
        };
        // Without 206 the server sends the whole file again.
        if self.got > 0 && resp.status() != 206 {
            self.empty()?;
        }
        let mut body = resp.into_body();
        let mut reader = body.as_reader();
        let mut buf = vec![0u8; 1 << 16];
        while self.got < spec.size {
            let n = match reader.read(&mut buf) {
                Ok(0) => return Ok(End::Lost("the server stopped sending".into())),
                Ok(n) => n.min((spec.size - self.got) as usize),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Ok(End::Lost(e.to_string())),
            };
            self.file.write_all(&buf[..n])?;
            self.hash.update(&buf[..n]);
            self.got += n as u64;
            progress(self.got);
        }
        Ok(End::Done)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    /// A server that sends at most `at_once` bytes per request, then hangs up. It notes where each
    /// request wanted to start.
    fn server(data: &'static [u8], at_once: usize, ranges: bool) -> (&'static str, crossbeam_channel::Receiver<usize>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/m", l.local_addr().unwrap());
        let (tx, rx) = crossbeam_channel::unbounded();
        std::thread::spawn(move || {
            for s in l.incoming() {
                let mut s = s.unwrap();
                let mut b = [0u8; 4096];
                let n = s.read(&mut b).unwrap();
                let ask = String::from_utf8_lossy(&b[..n]).to_lowercase();
                let from = ask.split_once("range: bytes=").map_or(0, |(_, r)| r[..r.find('-').unwrap()].parse().unwrap());
                let _ = tx.send(from);
                let (from, code) = if ranges && from > 0 { (from, "206 Partial Content") } else { (0, "200 OK") };
                let left = &data[from..];
                write!(s, "HTTP/1.1 {code}\r\nContent-Length: {}\r\n\r\n", left.len()).unwrap();
                s.write_all(&left[..left.len().min(at_once)]).unwrap();
            }
        });
        (Box::leak(url.into_boxed_str()), rx)
    }

    fn data() -> &'static [u8] {
        Vec::leak((0..300_000u32).map(|i| (i * 7 + i / 251) as u8).collect())
    }

    fn spec(url: &'static str, data: &[u8]) -> ModelSpec {
        let sha256 = Box::leak(hex(&Sha256::digest(data)).into_boxed_str());
        ModelSpec { file: "m.bin", url, size: data.len() as u64, sha256, description: "" }
    }

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("palmsong-models-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        d
    }

    const NO_WAIT: [Duration; 2] = [Duration::ZERO; 2];

    #[test]
    fn a_lost_connection_goes_on_where_it_stopped() {
        let (data, dir) = (data(), folder("goes-on"));
        let (url, asked) = server(data, 100_000, true);
        let mut lost = 0;
        let p = ensure_waiting(&dir, &spec(url, data), &NO_WAIT, |f| lost += f.lost as u32).unwrap();
        assert_eq!(fs::read(p).unwrap(), data);
        assert_eq!((asked.try_iter().collect::<Vec<_>>(), lost), (vec![0, 100_000, 200_000], 2));
        assert!(!dir.join("m.bin.part").exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn giving_up_keeps_what_arrived() {
        let (data, dir) = (data(), folder("gives-up"));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("m.bin.part"), &data[..120_000]).unwrap();
        let (dead, _) = server(data, 0, true);
        let e = ensure_waiting(&dir, &spec(dead, data), &NO_WAIT, |_| {}).unwrap_err();
        assert!(e.is::<Lost>());
        assert_eq!(on_disk(&dir, &spec(dead, data)), 120_000);
        let (url, asked) = server(data, usize::MAX, true);
        ensure_waiting(&dir, &spec(url, data), &NO_WAIT, |_| {}).unwrap();
        assert_eq!(asked.try_iter().collect::<Vec<_>>(), [120_000]);
        remove(&dir, &spec(url, data)).unwrap();
        assert_eq!(on_disk(&dir, &spec(url, data)), 0);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn damage_and_servers_without_ranges_start_over() {
        let (data, dir) = (data(), folder("starts-over"));
        for (left, ranges) in [(vec![9u8; 120_000], true), (data[..120_000].to_vec(), false), (vec![1; 400_000], true)] {
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("m.bin.part"), left).unwrap();
            let (url, _) = server(data, usize::MAX, ranges);
            let p = ensure_waiting(&dir, &spec(url, data), &NO_WAIT, |_| {}).unwrap();
            assert_eq!(fs::read(p).unwrap(), data);
            fs::remove_dir_all(&dir).unwrap();
        }
    }
}
