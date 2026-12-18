//! Updating PalmSong from inside the app.

use tauri::{AppHandle, State};

use crate::commands::data::Page;
use crate::commands::window::open_link;
use crate::state::{AppState, CmdResult};
use crate::updates;

/// Whether there's a newer PalmSong. `now`: ask GitHub whatever the setting.
#[tauri::command(async)]
pub fn update_look(app: AppHandle, st: State<'_, AppState>, now: bool) -> CmdResult<updates::Update> {
    if !now && !st.settings.lock().look_for_updates {
        return Ok(updates::known(&app));
    }
    updates::look(&app, now).or_else(|e| {
        log::info!("couldn't look for updates: {e}");
        if now {
            Err("GitHub couldn't be reached. Check your internet connection and try again.".into())
        } else {
            Ok(updates::known(&app))
        }
    })
}

/// The window about the newer version was shown.
#[tauri::command(async)]
pub fn update_told(app: AppHandle) -> updates::Update {
    updates::told(&app);
    updates::known(&app)
}

/// How the last update went, once, right after it.
#[tauri::command(async)]
pub fn update_arrived(app: AppHandle) -> Option<updates::Arrived> {
    updates::arrived(&app)
}

/// Download the newer version.
#[tauri::command(async)]
pub fn update_get(app: AppHandle) -> CmdResult<()> {
    updates::get(&app)
}

/// Stop downloading it, or drop it.
#[tauri::command(async)]
pub fn update_cancel(app: AppHandle) {
    updates::forget(&app);
}

/// Put the downloaded version in place and start it. `page`: what the window
/// keeps.
#[tauri::command(async)]
pub fn update_install(app: AppHandle, page: Page) -> CmdResult<()> {
    if crate::commands::models::any_running() {
        return Err("Something else is still downloading, and would have to start over. Restart when it's done.".into());
    }
    updates::install(&app, page)
}

/// The page with the newest version, in the default browser.
#[tauri::command]
pub fn open_update() -> CmdResult<()> {
    open_link(updates::PAGE)
}
