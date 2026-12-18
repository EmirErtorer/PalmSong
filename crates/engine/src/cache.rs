//! On-disk cache of analysis results, keyed by a hash of the file contents
//! (so renamed or moved files keep their analysis, and edited files don't).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::analysis::{ANALYSIS_VERSION, Analysis, analyze_file};
use crate::decode::DecodeError;

pub struct AnalysisCache {
    dir: PathBuf,
}

/// BLAKE3 of the file contents, first 128 bits as hex.
pub fn file_key(path: &Path) -> io::Result<String> {
    let mut h = blake3::Hasher::new();
    h.update_reader(fs::File::open(path)?)?;
    Ok(h.finalize().to_hex()[..32].to_string())
}

impl AnalysisCache {
    pub fn new(dir: impl Into<PathBuf>) -> AnalysisCache {
        AnalysisCache { dir: dir.into() }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn path_for(&self, key: &str) -> PathBuf {
        self.dir.join(format!("{key}.v{ANALYSIS_VERSION}.bin"))
    }

    pub fn load(&self, key: &str) -> Option<Analysis> {
        let bytes = fs::read(self.path_for(key)).ok()?;
        let a: Analysis = postcard::from_bytes(&bytes).ok()?;
        (a.version == ANALYSIS_VERSION).then_some(a)
    }

    pub fn store(&self, key: &str, a: &Analysis) -> io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        let bytes = postcard::to_stdvec(a).map_err(io::Error::other)?;
        // Write then rename so a crash never leaves a half-written entry.
        let tmp = self.path_for(&format!("{key}.tmp"));
        fs::write(&tmp, bytes)?;
        fs::rename(tmp, self.path_for(key))
    }

    /// Cached analysis for `path`, computing and storing it if needed.
    /// Returns (key, analysis, was_cached).
    pub fn get_or_analyze(
        &self,
        path: &Path,
        progress: impl FnMut(f32),
    ) -> Result<(String, Analysis, bool), DecodeError> {
        self.get_or_analyze_as(file_key(path)?, path, progress)
    }

    /// The same for a file whose key is known, so that it isn't read for it again.
    pub fn get_or_analyze_as(
        &self,
        key: String,
        path: &Path,
        progress: impl FnMut(f32),
    ) -> Result<(String, Analysis, bool), DecodeError> {
        if let Some(a) = self.load(&key) {
            return Ok((key, a, true));
        }
        let a = analyze_file(path, progress)?;
        if let Err(e) = self.store(&key, &a) {
            log::warn!("could not cache analysis: {e}");
        }
        Ok((key, a, false))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_version_check() {
        let dir = std::env::temp_dir().join(format!("mh-cache-test-{}", std::process::id()));
        let cache = AnalysisCache::new(&dir);
        let a = crate::analysis::Analyzer::new().finish();
        cache.store("abc", &a).unwrap();
        assert_eq!(cache.load("abc"), Some(a));
        assert!(cache.load("missing").is_none());
        fs::remove_dir_all(dir).ok();
    }
}
