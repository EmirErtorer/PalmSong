//! Machine-learning models the song analysis needs, downloaded on first use.
//!
//! Each model is pinned to an exact file revision, size and SHA-256, so a
//! changed or damaged download is refused instead of being loaded.

use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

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
/// within 5e-5). MIT licensed export of Meta's Demucs.
pub const HTDEMUCS: ModelSpec = ModelSpec {
    file: "htdemucs_fp16weights.onnx",
    url: "https://huggingface.co/StemSplitio/htdemucs-onnx/resolve/d54ed9eb60e258ea82131c6ee14578628816456a/htdemucs_fp16weights.onnx",
    size: 165_612_636,
    sha256: "d05c269d0178d2a72ad484b10b11dd370193fc923201c3b27a99f848745db70a",
    description: "Stem separation model (HT-Demucs): splits songs into voice, drums, bass and other",
};

/// Where models live: the app's data folder, shared by the app and `doctor`.
pub fn default_dir() -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    home.join("Library/Application Support/dev.emir.palmsong/models")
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
