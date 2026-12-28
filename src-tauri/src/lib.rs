//! Tauri shell: owns the engine, exposes commands, streams meters and status
//! to the windows, and runs the menu-bar extra.

mod background;
mod backup;
mod commands;
mod covers;
#[cfg(debug_assertions)]
mod devbridge;
mod facts;
mod feed;
mod game;
mod keep;
mod library;
mod looks;
mod media;
mod menus;
mod nowplaying;
mod playlists;
mod remote;
mod report;
mod resume;
mod settings;
mod state;
mod storage;
mod thumbs;
mod touchpad;
mod unfinished;
mod tray;
mod updates;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::time::Duration;

use engine::Engine;
use parking_lot::Mutex;
use tauri::{Emitter, Manager, WindowEvent};

use background::{follow_output, spawn_caretaker, spawn_doer, spawn_emitter, spawn_library_watch};
use commands::window::show_in_dock;
use library::Library;
use nowplaying::NowPlaying;
use playlists::Playlists;
use resume::Resume;
use settings::SettingsStore;
use state::{AppState, leave, status_payload};

/// Makes the windows once their pages can ask for the state: on Windows a page may ask while the
/// app still starts. The main window has its colours before it's shown, since the title bar of a
/// window that isn't in front isn't repainted when its theme changes.
#[cfg(windows)]
fn open_windows(app: &tauri::App, choice: settings::Theme) -> tauri::Result<()> {
    use tauri::{Theme, WebviewWindowBuilder};
    for w in &app.config().app.windows {
        let window = WebviewWindowBuilder::from_config(app.handle(), w)?;
        // On a small screen the player would open under the taskbar.
        let window = if w.label == "main" { window.prevent_overflow().center() } else { window };
        window.build()?;
    }
    let Some(w) = app.get_webview_window("main") else { return Ok(()) };
    let theme = match choice {
        settings::Theme::System => None,
        settings::Theme::Light => Some(Theme::Light),
        settings::Theme::Dark => Some(Theme::Dark),
    };
    w.set_theme(theme)?;
    let dark = theme.unwrap_or(w.theme()?) == Theme::Dark;
    // Under a page that's frosted already, a colour would hide what's behind the window.
    if !commands::window::FROSTED.load(Ordering::Relaxed) {
        w.set_background_color(Some(commands::window::ground(dark)))?;
    }
    w.show()
}

/// Ends PalmSong before the libraries' own cleaning up. Whisper's aborts while lyrics are being
/// written, and macOS then says that PalmSong crashed. What was asked for last runs first.
#[cfg(target_os = "macos")]
fn skip_cleanup() {
    unsafe extern "C" {
        fn atexit(f: extern "C" fn()) -> i32;
        fn _exit(code: i32) -> !;
    }
    extern "C" fn end() {
        // SAFETY: only ends the process. Everything is saved by now.
        unsafe { _exit(0) }
    }
    // SAFETY: `end` lives as long as the program.
    unsafe { atexit(end) };
}

/// The AppImage's own start script picks light or dark for the title bar, whatever the app's
/// Appearance says. Without its pick the title bar follows the app. True if there was one.
#[cfg(target_os = "linux")]
fn free_title_bar() -> bool {
    let picked = std::env::var_os("APPIMAGE").is_some() && std::env::var_os("GTK_THEME").is_some_and(|t| t.to_string_lossy().starts_with("Adwaita:"));
    if picked {
        // SAFETY: the first thing the program does, so no other thread reads the variables.
        unsafe { std::env::remove_var("GTK_THEME") };
    }
    picked
}

pub fn run() {
    #[cfg(target_os = "linux")]
    let in_app_image = free_title_bar();
    report::start_logging();
    let builder = tauri::Builder::default();
    // Opening PalmSong again brings up the one that's running.
    #[cfg(not(target_os = "macos"))]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, _, _| tray::show_main(app)));
    // A debug build started with PALMSONG_BACKGROUND stays behind the
    // windows in use (for recording and tests that must not take focus).
    #[cfg(target_os = "macos")]
    let builder = builder
        .activate_ignoring_other_apps(!(cfg!(debug_assertions) && std::env::var_os("PALMSONG_BACKGROUND").is_some()));
    builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_positioner::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .register_asynchronous_uri_scheme_protocol("thumb", |ctx, request, answer| {
            thumbs::serve(ctx.app_handle(), &request, answer)
        })
        .manage(updates::Updates::default())
        .manage(menus::Menus::default())
        .setup(move |app| {
            // Only GTK's own theme is in the AppImage; others look broken there.
            #[cfg(target_os = "linux")]
            if in_app_image && let Some(settings) = gtk::Settings::default() {
                use gtk::prelude::*;
                settings.set_gtk_theme_name(Some("Adwaita"));
            }
            report::keep_log(&app.path().app_log_dir()?);
            let cache = app.path().app_cache_dir()?;
            let data = app.path().app_data_dir()?;
            let config = app.path().app_config_dir()?;
            let engine = Engine::new(storage::song_data(&data, &cache))?;
            let store = SettingsStore::new(&config);
            let settings = store.load();
            let state = AppState {
                engine,
                library: Arc::new(Mutex::new(Library::load(&data, &cache))),
                playlists: Mutex::new(Playlists::load(&data)),
                looks: Mutex::new(looks::load(&data)),
                settings: Mutex::new(settings.clone()),
                store,
                queue_sent: Default::default(),
                now: NowPlaying::new(cache.join("now"), {
                    let app = app.handle().clone();
                    move || {
                        let _ = app.emit("status", status_payload(&app.state::<AppState>()));
                    }
                }),
                resume: Resume::load(&data),
                unfinished: Mutex::new(unfinished::Unfinished::load(&data)),
                front: AtomicU8::new(0),
                covered: AtomicU8::new(0),
                touring: AtomicBool::new(false),
                pads: AtomicBool::new(false),
                scans_stopped: Default::default(),
            };
            state.apply_settings(&settings, None);
            state.resume.restore(&state.engine, &state.library.lock().tracks);
            let engine = state.engine.clone();
            std::thread::spawn(move || engine.load_restored());
            app.manage(state);
            let (gtx, grx) = crossbeam_channel::unbounded();
            app.manage(game::GameState {
                session: Mutex::new(None),
                tx: gtx,
                scores: Mutex::new(game::Scores::load(&data)),
            });
            game::spawn_forwarder(app.handle().clone(), grx);
            #[cfg(windows)]
            open_windows(app, settings.theme)?;
            if settings.hide_dock {
                show_in_dock(app.handle(), false);
            }
            #[cfg(target_os = "macos")]
            if let Some(menu) = app.menu() {
                menus::remember(app.handle(), &menu);
            }
            tray::build(app.handle())?;
            #[cfg(any(target_os = "macos", windows))]
            commands::window::watch_transparency(app.handle().clone());
            follow_output(app.handle(), &app.state::<AppState>());
            let (todo, asked) = crossbeam_channel::unbounded();
            spawn_doer(app.handle().clone(), asked);
            spawn_caretaker(app.handle().clone());
            facts::start(app.handle().clone());
            spawn_emitter(app.handle().clone(), todo);
            app.state::<AppState>().prepare_unfinished();
            spawn_library_watch(app.handle().clone());
            #[cfg(debug_assertions)]
            devbridge::start(app.handle().clone());
            #[cfg(debug_assertions)]
            devbridge::keep_behind(app.handle());
            Ok(())
        })
        .on_window_event(|window, event| match event {
            WindowEvent::CloseRequested { api, .. } if window.label() == "main" => {
                api.prevent_close();
                // On Windows and Linux closing the window ends the app, like Quit in the icon's menu.
                if cfg!(not(target_os = "macos")) {
                    window.app_handle().exit(0);
                    return;
                }
                // A Mac keeps it running in the menu bar.
                if !window.is_fullscreen().unwrap_or(false) {
                    let _ = window.hide();
                    return;
                }
                // Hiding a full-screen window leaves a black screen behind,
                // so let it shrink first.
                let _ = window.set_fullscreen(false);
                let window = window.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(900));
                    let _ = window.hide();
                });
            }
            WindowEvent::Focused(on) => {
                let panel = window.label() == "panel";
                // Back from being minimised.
                if let Some(w) = window.app_handle().get_webview_window(window.label()).filter(|_| *on) {
                    feed::page_awake(&w, true);
                }
                if let Some(st) = window.try_state::<AppState>() {
                    let bit = feed::bit(window.label());
                    if *on {
                        st.front.fetch_or(bit, Ordering::Relaxed);
                    } else {
                        st.front.fetch_and(!bit, Ordering::Relaxed);
                    }
                }
                if panel && !on {
                    let _ = window.hide();
                }
            }
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![
            #[cfg(debug_assertions)]
            devbridge::dev_reply,
            #[cfg(debug_assertions)]
            devbridge::dev_hold,
            commands::window::bootstrap,
            commands::library::song_facts,
            commands::library::song_facts_refresh,
            game::game_key,
            commands::window::get_status,
            commands::library::library_add,
            commands::library::library_remove,
            commands::library::library_merge,
            commands::playback::queue_set,
            commands::playback::queue_add,
            commands::playback::play_shuffled,
            commands::playback::set_liked,
            commands::playback::queue_remove,
            commands::playback::play_index,
            commands::playback::play_now,
            commands::playback::transport,
            commands::playback::seek,
            commands::playback::sound_apps,
            commands::playback::listen_start,
            commands::playback::listen_stop,
            commands::playback::open_listen_permission,
            commands::window::open_support,
            commands::window::open_github,
            commands::update::update_look,
            commands::update::update_told,
            commands::update::update_arrived,
            commands::update::update_get,
            commands::update::update_cancel,
            commands::update::update_install,
            commands::update::open_update,
            commands::lyrics::lyrics,
            commands::models::lyrics_model_status,
            commands::models::lyrics_model_download,
            commands::models::lyrics_model_delete,
            commands::models::models_kept,
            commands::models::model_delete,
            commands::models::lyrics_written_on,
            commands::lyrics::lyrics_state,
            commands::library::picture,
            commands::playback::queue_add_end,
            commands::playback::queue_move,
            commands::playback::queue_clear,
            commands::window::reveal_file,
            commands::library::library_rescan,
            commands::library::scan_stop,
            commands::library::covers_info,
            commands::lyrics::translation_catalog,
            commands::lyrics::translation_remove,
            commands::models::translation_download,
            commands::lyrics::translation_save,
            commands::lyrics::lyrics_save,
            commands::playback::playback_speed,
            commands::looks::looks_get,
            commands::looks::looks_put,
            commands::looks::picture_read,
            commands::looks::sticker_save,
            commands::playlists::playlists_get,
            commands::playlists::playlist_put,
            commands::playlists::playlist_delete,
            commands::playlists::playlist_cover_make,
            commands::library::details_edit,
            commands::library::details_reset,
            commands::playlists::playlist_import,
            commands::playlists::playlist_export,
            commands::sharing::save_shared,
            commands::sharing::copy_picture,
            commands::sharing::copy_text,
            commands::playlists::playlist_share,
            commands::data::storage_info,
            commands::data::storage_clear,
            commands::data::music_kept,
            commands::data::music_keep,
            commands::data::backups_kept,
            commands::data::bug_report,
            commands::window::window_error,
            commands::window::page_seen,
            commands::window::reduce_transparency,
            commands::window::open_transparency,
            #[cfg(windows)]
            commands::window::frost_window,
            menus::menu_texts,
            commands::data::backup_make,
            commands::data::backup_look,
            commands::data::backup_restore,
            commands::data::start_again,
            commands::settings::set_params,
            commands::settings::set_settings,
            commands::settings::feel_for,
            commands::device::device_test,
            commands::device::tour_play,
            commands::device::touring,
            commands::device::pads,
            commands::device::tick,
            commands::device::device_blink,
            commands::device::controller_allow,
            commands::device::diagnostics,
            commands::playback::calibration_start,
            commands::playback::calibration_stop,
            commands::models::model_status,
            commands::models::model_download,
            commands::song::song_retry,
            commands::song::prepared,
            commands::song::prepare_all,
            commands::song::prepare_stop,
            commands::song::prepare_skip,
            commands::song::unprepare,
            commands::song::lyrics_retry,
            game::game_start,
            game::game_stop,
            game::game_pause,
            game::game_scores,
            commands::window::open_main,
            commands::window::full_screen,
        ])
        .build(tauri::generate_context!())
        .expect("error while building the app")
        .run(|app, event| match event {
            #[cfg(target_os = "macos")]
            tauri::RunEvent::Reopen { .. } => tray::show_main(app),
            tauri::RunEvent::Exit => {
                leave(app);
                #[cfg(target_os = "macos")]
                skip_cleanup();
            }
            _ => {}
        });
}
