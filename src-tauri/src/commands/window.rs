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

/// Is "Reduce transparency" on in macOS, or are "Transparency effects" off on Windows? Windows with
/// a see-through look stay solid then.
#[tauri::command]
pub fn reduce_transparency() -> bool {
    #[cfg(target_os = "macos")]
    {
        use objc2::{class, msg_send, runtime::AnyObject};
        // SAFETY: NSWorkspace's shared object lives as long as the app, and only answers a question.
        unsafe {
            let workspace: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
            msg_send![&*workspace, accessibilityDisplayShouldReduceTransparency]
        }
    }
    #[cfg(windows)]
    {
        let ui = windows::UI::ViewManagement::UISettings::new();
        !ui.and_then(|ui| ui.AdvancedEffectsEnabled()).unwrap_or(true)
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    false
}

/// Tells the windows when that changes (`reduce-transparency`).
#[cfg(windows)]
pub fn watch_transparency(app: AppHandle) {
    use tauri::Emitter;
    use windows::Foundation::TypedEventHandler;
    use windows::UI::ViewManagement::UISettings;
    let Ok(ui) = UISettings::new() else { return };
    let changed = TypedEventHandler::new(move |_, _| {
        let _ = app.emit("reduce-transparency", reduce_transparency());
        Ok(())
    });
    let _ = ui.AdvancedEffectsEnabledChanged(&changed);
    // It only tells for as long as this is there, so it's kept until the app quits.
    std::mem::forget(ui);
}

/// What's under the main window's page until it's drawn.
#[cfg(windows)]
pub fn ground(dark: bool) -> tauri::window::Color {
    use tauri::window::Color;
    if dark { Color(0x12, 0x0c, 0x0d, 255) } else { Color(0xf6, 0xec, 0xea, 255) }
}

/// Is the main window frosted? Its page can ask for that while the app still starts.
#[cfg(windows)]
pub static FROSTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Makes the window see-through with Windows' blur behind it, or solid again. Windows are made solid,
/// so one that was never frosted has nothing of this. True if it's the plain blur of an older Windows.
#[cfg(windows)]
#[tauri::command]
pub fn frost_window(window: tauri::WebviewWindow, on: bool, dark: bool) -> CmdResult<bool> {
    use tauri::utils::config::WindowEffectsConfig;
    use tauri::window::{Color, Effect};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Dwm::{
        DWM_BB_BLURREGION, DWM_BB_ENABLE, DWM_BLURBEHIND, DWMSBT_AUTO, DWMWA_SYSTEMBACKDROP_TYPE, DwmEnableBlurBehindWindow, DwmSetWindowAttribute,
    };
    use windows::Win32::Graphics::Gdi::{CreateRectRgn, DeleteObject, HRGN};
    let hwnd = HWND(window.hwnd().map_err(|e| e.to_string())?.0);
    // See-through where the page is: the blur asked for here has an empty region, so it shows nothing.
    // Windows takes a region only when it's switched on.
    // SAFETY: the window is open, and Windows makes its own copy of the region.
    let seen = unsafe {
        let nowhere = if on { CreateRectRgn(0, 0, -1, -1) } else { HRGN::default() };
        let see = DWM_BLURBEHIND {
            dwFlags: if on { DWM_BB_ENABLE | DWM_BB_BLURREGION } else { DWM_BB_ENABLE },
            fEnable: on.into(),
            hRgnBlur: nowhere,
            fTransitionOnMaximized: false.into(),
        };
        let seen = DwmEnableBlurBehindWindow(hwnd, &see);
        if on {
            let _ = DeleteObject(nowhere.into());
        }
        seen
    };
    if on {
        seen.map_err(|e| e.to_string())?;
    }
    let main = window.label() == "main";
    if main {
        FROSTED.store(on, Ordering::Relaxed);
    }
    // The panel starts without a colour of its own.
    let solid = main.then(|| ground(dark));
    window.set_background_color(if on { Some(Color(0, 0, 0, 0)) } else { solid }).map_err(|e| e.to_string())?;
    // Acrylic makes a window slow to move before Windows 11 22H2, the plain blur after it.
    let build = crate::updates::system_version().and_then(|v| v.rsplit('.').next()?.parse::<u32>().ok());
    let acrylic = build.is_some_and(|b| b >= 22621);
    let blur = if acrylic { Effect::Acrylic } else { Effect::Blur };
    let effects = on.then(|| WindowEffectsConfig { effects: vec![blur], ..Default::default() });
    window.set_effects(effects).map_err(|e| e.to_string())?;
    if !on {
        // The title bar is Windows' own again, not a plain black one.
        let own = DWMSBT_AUTO;
        // SAFETY: the window is open, and the value lives through the call.
        let _ = unsafe { DwmSetWindowAttribute(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, (&raw const own).cast(), size_of_val(&own) as u32) };
    }
    Ok(!acrylic)
}

/// Tells the windows when that changes (`reduce-transparency`).
#[cfg(target_os = "macos")]
pub fn watch_transparency(app: AppHandle) {
    use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};
    use tauri::Emitter;
    let changed = block2::RcBlock::new(move |_: *mut AnyObject| {
        let _ = app.emit("reduce-transparency", reduce_transparency());
    });
    // SAFETY: the notification center keeps the block, and the app watches until it quits.
    unsafe {
        let name: Retained<AnyObject> =
            msg_send![class!(NSString), stringWithUTF8String: c"NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification".as_ptr()];
        let workspace: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
        let center: *mut AnyObject = msg_send![&*workspace, notificationCenter];
        let none = std::ptr::null_mut::<AnyObject>();
        let _: *mut AnyObject =
            msg_send![&*center, addObserverForName: &*name, object: none, queue: none, usingBlock: &*changed];
    }
}

/// A window's page can be seen again, or not any more.
#[tauri::command]
pub fn page_seen(window: tauri::Window, st: State<'_, AppState>, seen: bool) {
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

/// PalmSong's page on GitHub, to give it a star.
#[tauri::command]
pub fn open_github() -> CmdResult<()> {
    open_link("https://github.com/EmirErtorer/PalmSong")
}

/// The page of the system's settings with "Reduce transparency" or "Transparency effects".
#[tauri::command]
pub fn open_transparency() -> CmdResult<()> {
    #[cfg(windows)]
    let page = "ms-settings:colors";
    #[cfg(not(windows))]
    let page = "x-apple.systempreferences:com.apple.preference.universalaccess?Seeing_Display";
    open_link(page)
}

/// Opens the file manager with the file selected, which most Linux desktops can do.
#[cfg(target_os = "linux")]
fn show_in_file_manager(app: &AppHandle, file: &std::path::Path) -> bool {
    use gtk::prelude::*;
    use gtk::{gdk, gio};
    // Proof that a click asked for it, or the desktop leaves the folder behind our window.
    let (tx, rx) = std::sync::mpsc::channel();
    let _ = app.run_on_main_thread(move || {
        let proof = || {
            let files = gio::AppInfo::create_from_commandline("xdg-open", None, gio::AppInfoCreateFlags::NONE).ok()?;
            gdk::Display::default()?.app_launch_context()?.startup_notify_id(&files, &[])
        };
        let _ = tx.send(proof());
    });
    let proof = rx.recv_timeout(Duration::from_secs(1)).ok().flatten().unwrap_or_default();
    let show = || {
        zbus::blocking::Connection::session()?.call_method(
            Some("org.freedesktop.FileManager1"),
            "/org/freedesktop/FileManager1",
            Some("org.freedesktop.FileManager1"),
            "ShowItems",
            &([crate::media::file_url(&file.to_string_lossy())].as_slice(), proof.as_str()),
        )
    };
    show().is_ok()
}

/// Show a song's file in Finder (Explorer, the file manager).
#[tauri::command(async)]
pub fn reveal_file(app: AppHandle, path: String) -> CmdResult<()> {
    let p = PathBuf::from(&path);
    if !p.exists() {
        return Err("The file isn't there any more".into());
    }
    #[cfg(not(target_os = "linux"))]
    let _ = app;
    #[cfg(target_os = "macos")]
    let r = std::process::Command::new("open").arg("-R").arg(&p).spawn();
    #[cfg(target_os = "windows")]
    let r = {
        use std::os::windows::process::CommandExt;
        // Explorer wants only the path in quotes, not the whole argument.
        std::process::Command::new("explorer").raw_arg(format!("/select,\"{}\"", p.display())).spawn()
    };
    #[cfg(target_os = "linux")]
    let r = {
        if show_in_file_manager(&app, &p) {
            return Ok(());
        }
        std::process::Command::new("xdg-open").arg(p.parent().unwrap_or(&p)).spawn()
    };
    r.map(|_| ()).map_err(|e| e.to_string())
}
