//! Machine-learning models the song analysis needs, downloaded on first use.
//!
//! Each model file is pinned to an exact revision, size and SHA-256, so a
//! changed or damaged download is refused instead of being loaded.

use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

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

/// HT-Demucs v4 (4 stems: drums, bass, other, vocals) exported to ONNX with
/// the STFT inside the graph, weights stored as fp16 (same results as fp32 to
/// within 5e-5). The export is labelled MIT, but Demucs' author says the
/// licence of the weights isn't clear (part of the training data is for
/// research only), so it stays a choice for testing.
pub const HTDEMUCS: ModelSpec = ModelSpec {
    file: "htdemucs_fp16weights.onnx",
    url: "https://huggingface.co/StemSplitio/htdemucs-onnx/resolve/d54ed9eb60e258ea82131c6ee14578628816456a/htdemucs_fp16weights.onnx",
    size: 165_612_636,
    sha256: "d05c269d0178d2a72ad484b10b11dd370193fc923201c3b27a99f848745db70a",
    description: "Stem separation model (HT-Demucs): splits songs into voice, drums, bass and other",
};

/// Deezer's Spleeter, 4 stems, one network per stem, exported to ONNX with
/// an open frequency axis (so the 16 kHz setup can run). The fp32 files: the
/// export's fp16 ones give NaN in parts of some songs (bass, quiet acoustic
/// passages).
/// The authors' paper releases the pre-trained models under MIT (JOSS 5(50)
/// 2154, 2020); the export is Apache-2.0.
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

    /// Download and verify whatever is missing. `progress` gets (bytes so
    /// far, total) over all the files.
    pub fn ensure(self, dir: &Path, mut progress: impl FnMut(u64, u64)) -> anyhow::Result<()> {
        let total = self.size();
        let mut before = 0u64;
        for f in self.files() {
            ensure(dir, f, |got, _| progress(before + got, total))?;
            before += f.size;
            progress(before, total);
        }
        Ok(())
    }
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

/// Make sure the model is present and intact, downloading it if needed.
/// `progress` gets (bytes so far, total). Returns the model path.
pub fn ensure(
    dir: &Path,
    spec: &ModelSpec,
    mut progress: impl FnMut(u64, u64),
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
    let part = dir.join(format!("{}.part", spec.file));
    let resp = ureq::get(spec.url).call()?;
    let mut body = resp.into_body();
    let mut reader = body.as_reader();
    let mut out = fs::File::create(&part)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    let mut got = 0u64;
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n])?;
        h.update(&buf[..n]);
        got += n as u64;
        progress(got, spec.size);
    }
    out.flush()?;
    drop(out);
    let digest = hex(&h.finalize());
    if got != spec.size || digest != spec.sha256 {
        let _ = fs::remove_file(&part);
        anyhow::bail!(
            "{} download was damaged ({} of {} bytes, checksum {})",
            spec.file,
            got,
            spec.size,
            if digest == spec.sha256 { "ok" } else { "wrong" }
        );
    }
    fs::rename(&part, &path)?;
    Ok(path)
}
