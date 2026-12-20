//! What the windows are told while PalmSong runs: the meters and the status. Only a window
//! someone can see gets them all the time, and only when something changed.

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use engine::player::PlayState;
use engine::{MeterFrame, PlayerStatus};
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};

use crate::state::{AppState, StatusPayload};

/// Between two meter frames.
const METERS: Duration = Duration::from_millis(15);
/// Between two looks at which windows can be seen.
const LOOK: Duration = Duration::from_millis(240);
/// Between two positions of a song: in a window that can be seen, and in one that only counts
/// plays and runs the sleep timer.
const SEEN: Duration = Duration::from_millis(240);
const UNSEEN: Duration = Duration::from_millis(500);

/// A window's bit in `AppState::front` and `AppState::covered`.
pub fn bit(label: &str) -> u8 {
    if label == "panel" { 2 } else { 1 }
}

/// Windows doesn't tell a page that its window is hidden or minimised, and it would go on drawing.
/// Wake it before its window is shown.
pub fn page_awake(w: &WebviewWindow, awake: bool) {
    #[cfg(windows)]
    {
        let page: &tauri::Webview = w.as_ref();
        let _ = if awake { page.show() } else { page.hide() };
    }
    #[cfg(not(windows))]
    let _ = (w, awake);
}

struct Window {
    label: &'static str,
    /// Its window is open, and not minimised.
    open: Option<bool>,
    seen: bool,
    meters: Option<MeterFrame>,
    status: String,
    told: Instant,
}

pub struct Feed {
    windows: [Window; 2],
    looked: Option<Instant>,
    metered: Instant,
}

impl Feed {
    pub fn new() -> Feed {
        let window = |label| Window {
            label,
            open: None,
            seen: false,
            meters: None,
            status: String::new(),
            told: Instant::now(),
        };
        Feed { windows: [window("main"), window("panel")], looked: None, metered: Instant::now() }
    }

    pub fn seen(&self) -> bool {
        self.windows.iter().any(|w| w.seen)
    }

    /// Notice which windows can be seen. One that just came back is told everything again.
    pub fn look(&mut self, app: &AppHandle, st: &AppState) {
        if self.looked.is_some_and(|t| t.elapsed() < LOOK) {
            return;
        }
        self.looked = Some(Instant::now());
        let covered = st.covered.load(Ordering::Relaxed);
        for w in &mut self.windows {
            let Some(window) = app.get_webview_window(w.label) else { continue };
            let open = window.is_visible().unwrap_or(false) && !window.is_minimized().unwrap_or(false);
            if w.open.replace(open) != Some(open) {
                page_awake(&window, open);
            }
            let seen = open && covered & bit(w.label) == 0;
            if seen && !w.seen {
                w.meters = None;
                w.status.clear();
            }
            w.seen = seen;
        }
    }

    pub fn meters(&mut self, app: &AppHandle, m: &MeterFrame) {
        if self.metered.elapsed() < METERS {
            return;
        }
        self.metered = Instant::now();
        for w in self.windows.iter_mut().filter(|w| w.seen) {
            if w.meters.as_ref().is_none_or(|old| old.differs(m)) {
                let _ = app.emit_to(w.label, "meters", m);
                w.meters = Some(*m);
            }
        }
    }

    pub fn status(&mut self, app: &AppHandle, now: &StatusPayload) {
        let moving = moving(&now.player) || now.other.as_ref().is_some_and(|o| o.playing);
        let key = steady(now, moving);
        for w in &mut self.windows {
            // The hidden panel has nothing to do with it.
            if !w.seen && w.label == "panel" {
                continue;
            }
            let gap = if w.seen { SEEN } else { UNSEEN };
            if w.status != key || (moving && w.told.elapsed() >= gap) {
                let _ = app.emit_to(w.label, "status", now);
                w.status.clone_from(&key);
                w.told = Instant::now();
            }
        }
    }
}

fn moving(p: &PlayerStatus) -> bool {
    p.state == PlayState::Playing
}

/// The status without what always changes: the counters, and the position while a song plays.
fn steady(s: &StatusPayload, moving: bool) -> String {
    let mut s = s.clone();
    let stats = &mut s.player.stats;
    (stats.music_callbacks, stats.haptic_callbacks) = (0, 0);
    (stats.sync_error_ms, stats.drift_ppm) = (0.0, 0.0);
    s.device.reports_per_sec = 0.0;
    if moving {
        s.player.position = 0.0;
        if let Some(o) = &mut s.other {
            o.position = 0.0;
        }
    }
    serde_json::to_string(&s).unwrap_or_default()
}
