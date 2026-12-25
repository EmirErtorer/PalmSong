//! The icon in the menu bar (the taskbar on Windows), which opens the panel window beside it, with
//! an optional beat pulse.

use std::time::Instant;

use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};
use tauri_plugin_positioner::{Position, WindowExt};

use crate::feed::page_awake;

const TRAY_ID: &str = "main";

/// macOS colours the icon itself. Elsewhere it's pink, to be seen on dark and light bars.
macro_rules! tray_icon {
    ($name:literal) => {{
        #[cfg(target_os = "macos")]
        let bytes = include_bytes!(concat!("../icons/", $name, ".png"));
        #[cfg(not(target_os = "macos"))]
        let bytes = include_bytes!(concat!("../icons/", $name, "-colour.png"));
        Image::from_bytes(bytes).expect($name)
    }};
}

fn icon() -> Image<'static> {
    tray_icon!("tray")
}

fn icon_pulse() -> Image<'static> {
    tray_icon!("tray-pulse")
}

pub fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        page_awake(&w, true);
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
    if let Some(p) = app.get_webview_window("panel") {
        let _ = p.hide();
    }
}

fn toggle_panel(app: &AppHandle) {
    let Some(panel) = app.get_webview_window("panel") else {
        return;
    };
    if panel.is_visible().unwrap_or(false) {
        let _ = panel.hide();
    } else {
        // Under the Mac's menu bar, above a taskbar.
        let place = if cfg!(target_os = "macos") { Position::TrayBottomCenter } else { Position::TrayCenter };
        let _ = panel.move_window_constrained(place);
        page_awake(&panel, true);
        let _ = panel.show();
        let _ = panel.set_focus();
    }
}

pub fn build(app: &AppHandle) -> tauri::Result<TrayIcon> {
    let open = MenuItem::with_id(app, "open", "Open app", true, None::<&str>)?;
    let toggle = MenuItem::with_id(app, "toggle", "Play / Pause", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&open, &toggle, &sep, &quit])?;
    // A click on the icon only ever opens the menu there.
    #[cfg(target_os = "linux")]
    menu.insert(&MenuItem::with_id(app, "panel", "Small player", true, None::<&str>)?, 1)?;
    crate::menus::remember(app, &menu);
    TrayIconBuilder::with_id(TRAY_ID)
        .icon(icon())
        .icon_as_template(true)
        .tooltip("PalmSong")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, ev| match ev.id().as_ref() {
            "open" => show_main(app),
            "panel" => toggle_panel(app),
            "toggle" => {
                let app = app.clone();
                std::thread::spawn(move || {
                    if let Some(st) = app.try_state::<crate::state::AppState>() {
                        st.act("toggle");
                    }
                });
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            tauri_plugin_positioner::on_tray_event(tray.app_handle(), &event);
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                toggle_panel(tray.app_handle());
            }
        })
        .build(app)
}

/// Swaps the tray icon to its "pulse" variant briefly on each beat.
#[derive(Default)]
pub struct Pulse {
    on_since: Option<Instant>,
    armed: bool,
}

impl Pulse {
    pub fn update(&mut self, app: &AppHandle, enabled: bool, level: f32) {
        let Some(tray) = app.tray_by_id(TRAY_ID) else {
            return;
        };
        if let Some(t) = self.on_since
            && (t.elapsed().as_millis() > 90 || !enabled)
        {
            let _ = tray.set_icon(Some(icon()));
            let _ = tray.set_icon_as_template(true);
            self.on_since = None;
        }
        if !enabled {
            return;
        }
        if level < 0.25 {
            self.armed = true;
        } else if self.armed && level > 0.55 && self.on_since.is_none() {
            self.armed = false;
            let _ = tray.set_icon(Some(icon_pulse()));
            let _ = tray.set_icon_as_template(true);
            self.on_since = Some(Instant::now());
        }
    }
}
