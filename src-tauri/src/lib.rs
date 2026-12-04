//! Tauri shell: owns the engine, exposes commands, streams meters and status
//! to the windows, and runs the menu-bar extra.

#[cfg(debug_assertions)]
mod devbridge;
mod game;
mod library;
mod nowplaying;
mod settings;
mod tray;

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait};
use engine::device::{DeviceCmd, DeviceStatus, TestRoute};
use engine::feel::FeelParams;
use engine::library::Track;
use engine::listen::{ListenSettings, ListenState};
use engine::prepare::PrepareStatus;
use engine::tap::SoundApp;
use engine::testsignals::TestSignal;
use engine::{Engine, PlayerStatus};
use parking_lot::Mutex;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};

use library::Library;
use nowplaying::{NowPlaying, OtherSong};
use settings::{Settings, SettingsStore};

pub struct AppState {
    pub engine: Arc<Engine>,
    pub library: Arc<Mutex<Library>>,
    pub settings: Mutex<Settings>,
    store: SettingsStore,
    now: NowPlaying,
}

impl AppState {
    pub fn save_settings(&self, s: &Settings) {
        self.store.save(s);
        *self.settings.lock() = s.clone();
    }

    /// The song that's heard from another app, if it says what it is.
    fn other(&self) -> Option<OtherSong> {
        let heard = self.engine.status().listening?.state == ListenState::Hearing;
        self.now.song(heard)
    }

    /// Play or pause what's shown: the song from the library, or the other
    /// app's. Without one of those, stop listening.
    pub fn toggle(&self) {
        match self.other() {
            Some(s) => self.now.tell(if s.playing { "pause" } else { "play" }),
            None => self.engine.toggle(),
        }
    }

    fn apply_settings(&self, s: &Settings) {
        let e = &self.engine;
        e.set_params(s.params);
        e.set_volume(s.volume);
        e.set_offset_ms(s.offset_ms);
        e.device_cmd(DeviceCmd::SetPath(s.haptics_path));
        e.device_cmd(DeviceCmd::SetLowPass(s.lowpass));
        e.device_cmd(DeviceCmd::SetLights(s.lights));
        e.device_cmd(DeviceCmd::SetTriggers(s.triggers));
    }
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct StatusPayload {
    player: PlayerStatus,
    /// What another app plays, while listening.
    other: Option<OtherSong>,
    device: DeviceStatus,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Bootstrap {
    settings: Settings,
    library: Vec<Track>,
    queue: Vec<Track>,
    queue_index: Option<usize>,
    player: PlayerStatus,
    other: Option<OtherSong>,
    device: DeviceStatus,
    /// Can this macOS let PalmSong hear other apps?
    can_listen: bool,
}

type CmdResult<T> = Result<T, String>;

fn status_payload(st: &AppState) -> StatusPayload {
    StatusPayload {
        player: st.engine.status(),
        other: st.other(),
        device: st.engine.device_status(),
    }
}

#[tauri::command]
fn bootstrap(st: State<'_, AppState>) -> Bootstrap {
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
fn get_status(st: State<'_, AppState>) -> StatusPayload {
    status_payload(&st)
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct ScanProgress {
    done: usize,
    total: usize,
    finished: bool,
}

/// Add files or folders. Scans in the background and emits `library`
/// (the full list) and `scan-progress` events. With `play`, the first new
/// track starts playing as soon as it is scanned.
#[tauri::command]
fn library_add(app: AppHandle, st: State<'_, AppState>, paths: Vec<String>, play: bool) {
    let lib = st.library.clone();
    let engine = st.engine.clone();
    let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    std::thread::spawn(move || {
        let mut started = !play;
        let added = library::scan_into(&lib, paths, |done, total, batch| {
            let _ = app.emit(
                "scan-progress",
                ScanProgress {
                    done,
                    total,
                    finished: done >= total,
                },
            );
            let _ = app.emit("library", lib.lock().tracks.clone());
            if !started && let Some(first) = batch.iter().find(|t| t.error.is_none()) {
                started = true;
                engine.set_queue(vec![first.clone()], Some(0));
            }
        });
        if play && !added.is_empty() {
            // Queue everything that was added, keeping the started track first.
            let (queue, idx) = engine.queue();
            if let Some(cur) = idx.and_then(|i| queue.get(i)).cloned() {
                let rest: Vec<Track> = added
                    .into_iter()
                    .filter(|t| t.id != cur.id && t.error.is_none())
                    .collect();
                engine.add_to_queue(rest);
            }
        }
        let _ = app.emit("library", lib.lock().tracks.clone());
        let (q, i) = engine.queue();
        let _ = app.emit("queue", (q, i));
    });
}

#[tauri::command]
fn library_remove(app: AppHandle, st: State<'_, AppState>, ids: Vec<String>) {
    let mut lib = st.library.lock();
    let mut gone: HashSet<PathBuf> = lib.by_ids(&ids).into_iter().map(|t| t.path).collect();
    lib.remove(&ids);
    lib.save();
    // Several songs can share one file (cue sheets).
    for t in &lib.tracks {
        gone.remove(&t.path);
    }
    st.engine.prepare_forget(&gone);
    let _ = app.emit("library", lib.tracks.clone());
}

#[tauri::command]
fn library_clear(app: AppHandle, st: State<'_, AppState>) {
    let mut lib = st.library.lock();
    st.engine.prepare_stop();
    lib.tracks.clear();
    lib.save();
    let _ = app.emit("library", Vec::<Track>::new());
}

fn emit_queue(app: &AppHandle, st: &AppState) {
    let (q, i) = st.engine.queue();
    let _ = app.emit("queue", (q, i));
}

// Commands that open a song run off the main thread. The first time macOS may
// ask about the folder it's in, and opening then waits for the answer.
#[tauri::command(async)]
fn queue_set(app: AppHandle, st: State<'_, AppState>, ids: Vec<String>, start: Option<usize>) {
    let tracks = st.library.lock().by_ids(&ids);
    st.engine.set_queue(tracks, start);
    emit_queue(&app, &st);
}

#[tauri::command]
fn queue_add(app: AppHandle, st: State<'_, AppState>, ids: Vec<String>) {
    let tracks = st.library.lock().by_ids(&ids);
    st.engine.add_to_queue(tracks);
    emit_queue(&app, &st);
}

#[tauri::command(async)]
fn queue_remove(app: AppHandle, st: State<'_, AppState>, index: usize) {
    st.engine.remove_from_queue(index);
    emit_queue(&app, &st);
}

#[tauri::command(async)]
fn play_index(st: State<'_, AppState>, index: usize) {
    st.engine.play_index(index);
}

#[tauri::command(async)]
fn transport(app: AppHandle, st: State<'_, AppState>, action: String) {
    let e = &st.engine;
    match action.as_str() {
        "toggle" => st.toggle(),
        // The song from the library, also while listening.
        "play" => e.play(),
        "pause" => e.pause(),
        "next" | "prev" if st.other().is_some() => st.now.tell(&action),
        "next" => e.next(),
        "prev" => e.prev(),
        "stop" => {
            e.stop_listening();
            e.player.stop();
        }
        _ => {}
    }
    if st.now.on() {
        let _ = app.emit("status", status_payload(&st));
    }
}

/// Apps whose sound can be picked, the ones playing first.
#[tauri::command(async)]
fn sound_apps() -> Vec<SoundApp> {
    engine::tap::pickable_apps()
}

/// Play along with what other apps play. The choice is remembered.
#[tauri::command(async)]
fn listen_start(app: AppHandle, st: State<'_, AppState>, gs: State<'_, game::GameState>, listen: ListenSettings) {
    if let Some(game) = gs.session.lock().take() {
        game.stop();
    }
    let saved = {
        let mut s = st.settings.lock();
        s.listen = listen.clone();
        st.store.save(&s);
        s.clone()
    };
    let _ = app.emit("settings", saved);
    let id = listen.app.as_deref().and_then(engine::tap::bundle_id);
    st.engine.listen(listen);
    st.now.follow(id.as_deref());
    let _ = app.emit("status", status_payload(&st));
}

#[tauri::command(async)]
fn listen_stop(app: AppHandle, st: State<'_, AppState>) {
    st.engine.stop_listening();
    st.now.stop();
    let _ = app.emit("status", status_payload(&st));
}

/// Where macOS keeps the switch that lets PalmSong hear other apps.
#[tauri::command]
fn open_listen_permission() -> CmdResult<()> {
    std::process::Command::new("open")
        .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture")
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn seek(st: State<'_, AppState>, secs: f64) {
    match st.other() {
        Some(_) => st.now.tell(&format!("seek {secs}")),
        None => st.engine.seek(secs),
    }
}

#[tauri::command]
fn set_params(app: AppHandle, st: State<'_, AppState>, params: FeelParams) {
    st.engine.set_params(params);
    let mut s = st.settings.lock();
    s.params = params;
    st.store.save(&s);
    let _ = app.emit("settings", s.clone());
}

/// The stem separation model Song mode needs: is it there, and is a
/// download running.
#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
struct ModelStatus {
    installed: bool,
    size_mb: f32,
    downloading: bool,
    progress: f32,
    error: Option<String>,
}

static MODEL: Mutex<ModelStatus> = Mutex::new(ModelStatus {
    installed: false,
    size_mb: 0.0,
    downloading: false,
    progress: 0.0,
    error: None,
});

#[tauri::command]
fn model_status(st: State<'_, AppState>) -> ModelStatus {
    use engine::song::models::{HTDEMUCS, installed};
    let mut m = MODEL.lock();
    m.installed = installed(&st.engine.models_dir, &HTDEMUCS).is_some();
    m.size_mb = HTDEMUCS.size as f32 / 1e6;
    m.clone()
}

/// Download (and verify) the model in the background, emitting
/// `model-progress` with a ModelStatus. When it's ready, Song mode starts
/// preparing the current song.
#[tauri::command]
fn model_download(app: AppHandle, st: State<'_, AppState>) {
    use engine::song::models::{HTDEMUCS, ensure};
    {
        let mut m = MODEL.lock();
        if m.downloading {
            return;
        }
        m.downloading = true;
        m.progress = 0.0;
        m.error = None;
    }
    let engine = st.engine.clone();
    std::thread::spawn(move || {
        let emit = |app: &AppHandle| {
            let _ = app.emit("model-progress", MODEL.lock().clone());
        };
        let mut last = 0.0f32;
        let res = ensure(&engine.models_dir, &HTDEMUCS, |got, total| {
            let p = got as f32 / total.max(1) as f32;
            if p - last > 0.01 || got == total {
                last = p;
                MODEL.lock().progress = p;
                emit(&app);
            }
        });
        {
            let mut m = MODEL.lock();
            m.downloading = false;
            match &res {
                Ok(_) => {
                    m.installed = true;
                    m.progress = 1.0;
                }
                Err(e) => m.error = Some(e.to_string()),
            }
        }
        emit(&app);
        if res.is_ok() {
            engine.prepare_song();
        }
    });
}

/// Try building the current song's map again (after a failure).
#[tauri::command]
fn song_retry(st: State<'_, AppState>) {
    st.engine.prepare_song();
}

#[derive(Serialize)]
struct Prepared {
    status: PrepareStatus,
    /// Files in the library that are ready for Song mode.
    ready: Vec<PathBuf>,
}

/// What's prepared for Song mode and what's being prepared.
#[tauri::command(async)]
fn prepared(st: State<'_, AppState>) -> Prepared {
    let paths: Vec<PathBuf> = st.library.lock().tracks.iter().map(|t| t.path.clone()).collect();
    Prepared {
        ready: st.engine.prepared(&paths),
        status: st.engine.prepare_status(),
    }
}

/// Prepare these songs in the background, in this order. Progress comes as
/// `engine-event`s; ready songs are skipped.
#[tauri::command(async)]
fn prepare_all(st: State<'_, AppState>, ids: Vec<String>) {
    let tracks = st.library.lock().by_ids(&ids);
    let paths = tracks.into_iter().filter(|t| t.error.is_none()).map(|t| t.path);
    st.engine.prepare_all(paths.collect());
}

#[tauri::command]
fn prepare_stop(st: State<'_, AppState>) {
    st.engine.prepare_stop();
}

#[tauri::command]
fn set_settings(app: AppHandle, st: State<'_, AppState>, settings: Settings) {
    st.apply_settings(&settings);
    let dock_changed = st.settings.lock().hide_dock != settings.hide_dock;
    if dock_changed {
        let _ = app.set_dock_visibility(!settings.hide_dock);
    }
    st.store.save(&settings);
    *st.settings.lock() = settings.clone();
    let _ = app.emit("settings", settings);
}

#[tauri::command]
fn device_test(st: State<'_, AppState>, signal: String, route: TestRoute) -> CmdResult<()> {
    let sig = TestSignal::from_name(&signal).ok_or_else(|| format!("unknown signal {signal}"))?;
    st.engine.device_cmd(DeviceCmd::PlayTest(sig, route));
    Ok(())
}

#[tauri::command]
fn device_stop_test(st: State<'_, AppState>) {
    st.engine.device_cmd(DeviceCmd::StopTest);
}

#[tauri::command]
fn device_blink(st: State<'_, AppState>) {
    st.engine.device_cmd(DeviceCmd::Blink);
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AudioDeviceInfo {
    name: String,
    max_channels: u16,
    rates: Vec<String>,
    is_default: bool,
    is_controller: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct HidInfo {
    product: Option<String>,
    product_id: String,
    link: dualsense::Link,
    interface: i32,
    path: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Diagnostics {
    hid: Vec<HidInfo>,
    audio: Vec<AudioDeviceInfo>,
    device: DeviceStatus,
    player: PlayerStatus,
    hid_error: Option<String>,
}

/// Everything `doctor report` shows, for the Diagnostics page.
/// Hardware survey for the Diagnose page. Runs off the main thread (a slow
/// Core Audio or HID call must never freeze the window), and asks the
/// device thread for the HID list instead of opening HID a second time.
#[tauri::command]
async fn diagnostics(app: AppHandle) -> Result<Diagnostics, String> {
    tauri::async_runtime::spawn_blocking(move || diagnostics_blocking(&app.state::<AppState>()))
        .await
        .map_err(|e| e.to_string())
}

fn diagnostics_blocking(st: &AppState) -> Diagnostics {
    let mut hid = Vec::new();
    let mut hid_error = None;
    let (tx, rx) = crossbeam_channel::bounded(1);
    st.engine.device_cmd(DeviceCmd::ListHid(tx));
    match rx.recv_timeout(Duration::from_secs(3)) {
        Ok(list) => {
            for c in list {
                hid.push(HidInfo {
                    product: c.product,
                    product_id: format!("0x{:04x}", c.product_id),
                    link: c.link,
                    interface: c.interface,
                    path: c.path,
                });
            }
        }
        Err(_) => hid_error = Some("the controller thread didn't answer".into()),
    }
    let host = cpal::default_host();
    let default_name = host
        .default_output_device()
        .and_then(|d| d.description().ok())
        .map(|d| d.name().to_string());
    let mut audio = Vec::new();
    if let Ok(devs) = host.output_devices() {
        for d in devs {
            let name = d
                .description()
                .map(|x| x.name().to_string())
                .unwrap_or_default();
            let mut max_channels = 0;
            let mut rates = Vec::new();
            if let Ok(cfgs) = d.supported_output_configs() {
                for c in cfgs {
                    max_channels = max_channels.max(c.channels());
                    let r = if c.min_sample_rate() == c.max_sample_rate() {
                        format!("{}", c.min_sample_rate())
                    } else {
                        format!("{}–{}", c.min_sample_rate(), c.max_sample_rate())
                    };
                    if !rates.contains(&r) {
                        rates.push(r);
                    }
                }
            }
            audio.push(AudioDeviceInfo {
                is_default: Some(&name) == default_name.as_ref(),
                is_controller: engine::player::is_controller_name(&name),
                name,
                max_channels,
                rates,
            });
        }
    }
    Diagnostics {
        hid,
        audio,
        device: st.engine.device_status(),
        player: st.engine.status(),
        hid_error,
    }
}

#[tauri::command]
fn calibration_start(st: State<'_, AppState>, bpm: f64) {
    st.engine.play_click_track(bpm);
}

#[tauri::command]
fn calibration_stop(st: State<'_, AppState>) {
    st.engine.player.stop();
}

#[tauri::command]
fn open_main(app: AppHandle) {
    tray::show_main(&app);
}

/// Full screen on or off for the main window. On a Mac with Apple silicon it
/// turns on Game Mode, which full haptics over Bluetooth need.
#[tauri::command(async)]
fn full_screen(app: AppHandle, st: State<'_, AppState>, on: bool) -> CmdResult<()> {
    let w = app.get_webview_window("main").ok_or("no main window")?;
    if on {
        if st.settings.lock().hide_dock {
            // macOS has no full screen for an app that's hidden from the Dock.
            let _ = app.set_dock_visibility(true);
            hide_dock_after_full_screen(app.clone(), w.clone());
            std::thread::sleep(Duration::from_millis(400));
        }
        tray::show_main(&app);
    }
    w.set_fullscreen(on).map_err(|e| e.to_string())
}

fn hide_dock_after_full_screen(app: AppHandle, w: tauri::WebviewWindow) {
    std::thread::spawn(move || {
        // Until it's on.
        std::thread::sleep(Duration::from_secs(3));
        while w.is_fullscreen().unwrap_or(false) {
            std::thread::sleep(Duration::from_millis(500));
        }
        let hide = app.state::<AppState>().settings.lock().hide_dock;
        let _ = app.set_dock_visibility(!hide);
    });
}

#[tauri::command]
fn quit_app(app: AppHandle) {
    app.exit(0);
}

/// Streams meters at display rate and status a few times a second.
fn spawn_emitter(app: AppHandle) {
    std::thread::Builder::new()
        .name("ui-emitter".into())
        .spawn(move || {
            let st = app.state::<AppState>();
            let events = st.engine.events();
            let mut tick = 0u64;
            let mut pulse = tray::Pulse::default();
            loop {
                std::thread::sleep(Duration::from_millis(8));
                tick += 1;
                let m = st.engine.meters();
                let _ = app.emit("meters", m);
                if tick.is_multiple_of(30) {
                    // A song from the library also ends the listening.
                    if st.now.on() && !st.engine.listening() {
                        st.now.stop();
                    }
                    let _ = app.emit("status", status_payload(&st));
                }
                while let Ok(ev) = events.try_recv() {
                    let queue_changed = matches!(ev, engine::EngineEvent::TrackChanged { .. });
                    let _ = app.emit("engine-event", ev);
                    if queue_changed {
                        emit_queue(&app, &st);
                        let _ = app.emit("status", status_payload(&st));
                    }
                }
                let enabled = st.settings.lock().tray_pulse
                    && st.engine.player.state() == engine::player::PlayState::Playing;
                pulse.update(&app, enabled, m.kick.max(m.sub * 0.8));
            }
        })
        .expect("spawn emitter");
}

pub fn run() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_positioner::init())
        .setup(|app| {
            let cache = app.path().app_cache_dir()?;
            let data = app.path().app_data_dir()?;
            let config = app.path().app_config_dir()?;
            let engine = Engine::new(cache.join("analysis"))?;
            let store = SettingsStore::new(&config);
            let settings = store.load();
            let state = AppState {
                engine,
                library: Arc::new(Mutex::new(Library::load(&data, &cache))),
                settings: Mutex::new(settings.clone()),
                store,
                now: NowPlaying::new(cache.join("now"), {
                    let app = app.handle().clone();
                    move || {
                        let _ = app.emit("status", status_payload(&app.state::<AppState>()));
                    }
                }),
            };
            state.apply_settings(&settings);
            if settings.hide_dock {
                let _ = app.handle().set_dock_visibility(false);
            }
            app.manage(state);
            let (gtx, grx) = crossbeam_channel::unbounded();
            app.manage(game::GameState {
                session: Mutex::new(None),
                tx: gtx,
                scores: Mutex::new(game::Scores::load(&data)),
            });
            game::spawn_forwarder(app.handle().clone(), grx);
            tray::build(app.handle())?;
            spawn_emitter(app.handle().clone());
            #[cfg(debug_assertions)]
            devbridge::start(app.handle().clone());
            Ok(())
        })
        .on_window_event(|window, event| match event {
            WindowEvent::CloseRequested { api, .. } if window.label() == "main" => {
                // Keep running in the menu bar.
                api.prevent_close();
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
            WindowEvent::Focused(false) if window.label() == "panel" => {
                let _ = window.hide();
            }
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![
            #[cfg(debug_assertions)]
            devbridge::dev_reply,
            bootstrap,
            get_status,
            library_add,
            library_remove,
            library_clear,
            queue_set,
            queue_add,
            queue_remove,
            play_index,
            transport,
            seek,
            sound_apps,
            listen_start,
            listen_stop,
            open_listen_permission,
            set_params,
            set_settings,
            device_test,
            device_stop_test,
            device_blink,
            diagnostics,
            calibration_start,
            calibration_stop,
            model_status,
            model_download,
            song_retry,
            prepared,
            prepare_all,
            prepare_stop,
            game::game_start,
            game::game_stop,
            game::game_pause,
            game::calib_tap_start,
            game::calib_tap_stop,
            game::game_scores,
            open_main,
            full_screen,
            quit_app,
        ])
        .build(tauri::generate_context!())
        .expect("error while building the app")
        .run(|app, event| match event {
            tauri::RunEvent::Reopen { .. } => tray::show_main(app),
            tauri::RunEvent::Exit => {
                app.state::<AppState>().now.stop();
                // A rumble level stays until the next one comes.
                let (tx, rx) = crossbeam_channel::bounded(1);
                app.state::<AppState>().engine.device_cmd(DeviceCmd::Quiet(tx));
                let _ = rx.recv_timeout(Duration::from_millis(400));
            }
            _ => {}
        });
}
