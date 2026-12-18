//! Keeps the songs' facts (engine::facts) up to date in the background and
//! tells the window when they change. Asked for after anything that adds to
//! them: a song analysed, prepared or given words, the library changing.

use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Duration;

use crossbeam_channel::{Sender, unbounded};
use tauri::{AppHandle, Emitter, Manager};

use crate::state::AppState;

static WAKE: OnceLock<Sender<()>> = OnceLock::new();

/// Start the worker. Refreshes once at start.
pub fn start(app: AppHandle) {
    let (tx, rx) = unbounded::<()>();
    let _ = WAKE.set(tx);
    let _ = std::thread::Builder::new().name("facts".into()).spawn(move || {
        let st = app.state::<AppState>();
        let mut first = true;
        loop {
            if !first && rx.recv().is_err() {
                return;
            }
            first = false;
            // Wait for a quiet moment, so a burst of changes is one refresh.
            while rx.recv_timeout(Duration::from_millis(1500)).is_ok() {}
            let paths: Vec<PathBuf> = st.library.lock().tracks.iter().map(|t| t.path.clone()).collect();
            let mut unique = paths;
            unique.sort();
            unique.dedup();
            let t0 = std::time::Instant::now();
            let changed = st.engine.refresh_facts(&unique);
            log::info!("facts: {} songs looked at in {:?}, changed: {changed}", unique.len(), t0.elapsed());
            if changed {
                let _ = app.emit("facts", ());
            }
        }
    });
}

/// Bring the facts up to date soon.
pub fn refresh() {
    if let Some(tx) = WAKE.get() {
        let _ = tx.send(());
    }
}
