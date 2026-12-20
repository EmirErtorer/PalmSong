//! What a window asks for itself.

use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::time::Duration;

use engine::PlayerStatus;
use engine::device::DeviceStatus;
use engine::library::Track;
use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::feed;
use crate::nowplaying::OtherSong;
use crate::settings::Settings;
use crate::state::{AppState, CmdResult, StatusPayload, status_payload};
use crate::tray;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Bootstrap {
    pub settings: Settings,
    pub library: Vec<Track>,
    pub queue: Vec<Track>,
    pub queue_index: Option<usize>,
    pub player: PlayerStatus,
    pub other: Option<OtherSong>,
    pub device: DeviceStatus,
    /// Can this macOS let PalmSong hear other apps?
    pub can_listen: bool,
}

#[tauri::command]
pub fn bootstrap(st: State<'_, AppState>) -> Bootstrap {
    let (queue, queue_index) = st.engine.queue();
    Bootstrap {
        settings: st.settings.lock().clone(),
        library: st.library.lock().tracks.clone(),
        queue,
        queue_index,
        player: st.engine.status(),
        other: st.other(),
        device: st.engine.device_status(),
        can_listen: engine::tap::supported(),
    }
}

#[tauri::command]
pub fn get_status(st: State<'_, AppState>) -> StatusPayload {
    status_payload(&st)
}

#[tauri::command]
pub fn open_main(app: AppHandle) {
    tray::show_main(&app);
}

/// Full screen on or off for the main window. On a Mac with Apple silicon it
/// turns on Game Mode, which full haptics over Bluetooth need.
#[tauri::command(async)]
pub fn full_screen(app: AppHandle, st: State<'_, AppState>, on: bool) -> CmdResult<()> {
    let w = app.get_webview_window("main").ok_or("no main window")?;
    if on {
        if st.settings.lock().hide_dock {
            // macOS has no full screen for an app that's hidden from the Dock.
            show_in_dock(&app, true);
            hide_dock_after_full_screen(app.clone(), w.clone());
            std::thread::sleep(Duration::from_millis(400));
        }
        tray::show_main(&app);
    }
    w.set_fullscreen(on).map_err(|e| e.to_string())
}

/// The Dock icon is a Mac thing; elsewhere the app is always in the taskbar.
pub fn show_in_dock(app: &AppHandle, visible: bool) {
    #[cfg(target_os = "macos")]
    let _ = app.set_dock_visibility(visible);
    #[cfg(not(target_os = "macos"))]
    let _ = (app, visible);
}

pub fn hide_dock_after_full_screen(app: AppHandle, w: tauri::WebviewWindow) {
    std::thread::spawn(move || {
        // Until it's on.
        std::thread::sleep(Duration::from_secs(3));
        while w.is_fullscreen().unwrap_or(false) {
            std::thread::sleep(Duration::from_millis(500));
        }
        let hide = app.state::<AppState>().settings.lock().hide_dock;
        show_in_dock(&app, !hide);
    });
}

/// A window's page can be seen again, or not any more.
#[tauri::command]
pub fn page_seen(window: tauri::WebviewWindow, st: State<'_, AppState>, seen: bool) {
    // Pages start awake, also the panel's, which isn't open yet.
    if seen && !window.is_visible().unwrap_or(true) {
        feed::page_awake(&window, false);
    }
    let bit = feed::bit(window.label());
    if seen {
        st.covered.fetch_and(!bit, Ordering::Relaxed);
    } else {
        st.covered.fetch_or(bit, Ordering::Relaxed);
    }
}

/// Something went wrong in a window: into the log with it.
#[tauri::command]
pub fn window_error(text: String) {
    log::error!("window: {}", text.chars().take(2000).collect::<String>());
}

/// Opens a link or settings page with the system's own handler.
pub fn open_link(link: &str) -> CmdResult<()> {
    #[cfg(target_os = "macos")]
    let mut cmd = std::process::Command::new("open");
    #[cfg(windows)]
    let mut cmd = std::process::Command::new("explorer");
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut cmd = std::process::Command::new("xdg-open");
    cmd.arg(link).spawn().map(|_| ()).map_err(|e| e.to_string())
}

/// The developer's Buy Me a Coffee page, opened in the default browser.
#[tauri::command]
pub fn open_support() -> CmdResult<()> {
    open_link("https://buymeacoffee.com/emirertorer")
}

/// Show a song's file in Finder (Explorer, the file manager).
#[tauri::command]
pub fn reveal_file(path: String) -> CmdResult<()> {
    let p = PathBuf::from(&path);
    if !p.exists() {
        return Err("The file isn't there any more".into());
    }
    #[cfg(target_os = "macos")]
    let r = std::process::Command::new("open").arg("-R").arg(&p).spawn();
    #[cfg(target_os = "windows")]
    let r = {
        use std::os::windows::process::CommandExt;
        // Explorer wants only the path in quotes, not the whole argument.
        std::process::Command::new("explorer").raw_arg(format!("/select,\"{}\"", p.display())).spawn()
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let r = std::process::Command::new("xdg-open").arg(p.parent().unwrap_or(&p)).spawn();
    r.map(|_| ()).map_err(|e| e.to_string())
}
