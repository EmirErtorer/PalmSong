//! Settings and how music feels.

use engine::feel::FeelParams;
use tauri::{AppHandle, State};

use crate::commands::window::show_in_dock;
use crate::settings::Settings;
use crate::state::AppState;
use crate::{covers, settings, updates};

#[tauri::command]
pub fn set_params(app: AppHandle, st: State<'_, AppState>, params: FeelParams, feel_of: Option<String>) {
    st.change(&app, |s| s.take_params(params, &feel_of));
}

#[tauri::command]
pub fn set_settings(app: AppHandle, st: State<'_, AppState>, settings: Settings) {
    let hide = settings.hide_dock;
    if st.settings.lock().hide_dock != hide {
        show_in_dock(&app, !hide);
    }
    let shrink = settings.shrink_covers;
    let was = st.settings.lock().shrink_covers;
    let early = st.settings.lock().early_versions != settings.early_versions;
    st.change(&app, |s| *s = settings.keeping_output(s));
    if shrink != was {
        covers::start(app.clone());
    }
    if early {
        updates::another_channel(&app);
    }
}

/// Keep the feel of the song playing for itself, its genre or all songs.
#[tauri::command]
pub fn feel_for(app: AppHandle, st: State<'_, AppState>, what: settings::FeelFor, genre: Option<String>) {
    if let Some(t) = st.engine.status().track {
        st.change(&app, |s| s.feel_for(what, &t, genre.as_deref()));
    }
}
