//! Asks GitHub whether there's a newer PalmSong, once a day at most. Nothing
//! about the computer or the music is sent, and nothing is installed: the
//! download page is opened when asked for.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

const LATEST: &str = "https://api.github.com/repos/EmirErtorer/PalmSong/releases/latest";
/// Where the newest version is downloaded.
pub const PAGE: &str = "https://github.com/EmirErtorer/PalmSong/releases/latest";
const DAY: u64 = 86_400;
/// An answer is small; more than this isn't one.
const LONGEST: u64 = 1_000_000;

/// One question at a time.
static ASKING: Mutex<()> = Mutex::new(());

/// What GitHub said last.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Answer {
    /// When, in seconds since 1970.
    at: u64,
    /// The newest version; None: nothing has been released.
    newest: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Update {
    /// The version that's running.
    version: &'static str,
    /// The newest one, when it's newer than this.
    newer: Option<String>,
    /// When GitHub last answered (s since 1970).
    checked_at: Option<u64>,
}

/// "v1.2.3" as numbers. None for anything else, so a tag that isn't a plain
/// version is never offered.
fn numbers(tag: &str) -> Option<[u32; 3]> {
    let mut out = [0; 3];
    let parts: Vec<&str> = tag.trim().trim_start_matches(['v', 'V']).split('.').collect();
    if parts.len() > 3 {
        return None;
    }
    for (o, p) in out.iter_mut().zip(&parts) {
        *o = p.parse().ok()?;
    }
    Some(out)
}

fn report(a: Option<&Answer>) -> Update {
    let version = env!("CARGO_PKG_VERSION");
    let newer = a.and_then(|a| numbers(a.newest.as_deref()?)).filter(|n| Some(*n) > numbers(version));
    Update {
        version,
        newer: newer.map(|[a, b, c]| format!("{a}.{b}.{c}")),
        checked_at: a.map(|a| a.at),
    }
}

/// Whether a day has passed. A clock that was set back counts as passed.
fn due(a: Option<&Answer>, now: u64) -> bool {
    a.is_none_or(|a| now < a.at || now - a.at >= DAY)
}

fn ask() -> anyhow::Result<Option<String>> {
    #[derive(Deserialize)]
    struct Release {
        tag_name: String,
    }
    let agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(15))).user_agent("PalmSong").build().new_agent();
    match agent.get(LATEST).header("Accept", "application/vnd.github+json").call() {
        Ok(mut r) => {
            let text = r.body_mut().with_config().limit(LONGEST).read_to_string()?;
            Ok(Some(serde_json::from_str::<Release>(&text)?.tag_name))
        }
        // Nothing released.
        Err(ureq::Error::StatusCode(404)) => Ok(None),
        Err(e) => Err(e.into()),
    }
}

fn file(data: &Path) -> PathBuf {
    data.join("update.json")
}

fn last(data: &Path) -> Option<Answer> {
    serde_json::from_slice(&std::fs::read(file(data)).ok()?).ok()
}

/// What's known without asking anyone.
pub fn known(data: &Path) -> Update {
    report(last(data).as_ref())
}

/// Asks GitHub if a day has passed since it last answered, or anyway with `now`.
pub fn look(data: &Path, now: bool) -> anyhow::Result<Update> {
    let _one = ASKING.lock();
    let at = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let before = last(data);
    if !now && !due(before.as_ref(), at) {
        return Ok(report(before.as_ref()));
    }
    let a = Answer { at, newest: ask()? };
    std::fs::write(file(data), serde_json::to_vec(&a)?)?;
    log::info!("newest version: {}", a.newest.as_deref().unwrap_or("none released"));
    Ok(report(Some(&a)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn newer(tag: &str) -> Option<String> {
        report(Some(&Answer { at: 1, newest: Some(tag.into()) })).newer
    }

    #[test]
    fn only_a_newer_version_is_offered() {
        let [a, b, c] = numbers(env!("CARGO_PKG_VERSION")).unwrap();
        assert_eq!(newer(&format!("v{a}.{b}.{c}")), None);
        assert_eq!(newer("v0.0.9"), None);
        assert_eq!(newer(&format!("v{}", a + 1)), Some(format!("{}.0.0", a + 1)));
        // Numbers, not letters: 10 is more than 9.
        assert_eq!(newer(&format!("{a}.{}.0", b + 10)), Some(format!("{a}.{}.0", b + 10)));
        for odd in ["", "nightly", "v9.0.0-beta", "9.9.9.9", "v9.x"] {
            assert_eq!(newer(odd), None, "{odd}");
        }
        assert_eq!(report(None).newer, None);
    }

    #[test]
    fn asks_once_a_day() {
        let a = Answer { at: 1_000_000, newest: None };
        assert!(due(None, 5));
        assert!(!due(Some(&a), 1_000_000 + DAY - 1));
        assert!(due(Some(&a), 1_000_000 + DAY));
        assert!(due(Some(&a), 999_999));
    }

    /// Asks the real GitHub: `cargo test -p palmsong asks_github -- --ignored`.
    #[test]
    #[ignore]
    fn asks_github() {
        let dir = std::env::temp_dir().join(format!("palmsong-update-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let first = look(&dir, false).unwrap();
        assert!(first.checked_at.is_some());
        assert_eq!(known(&dir), first);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
