//! The model downloads: for Song mode, for writing lyrics and for translating.

use engine::song::models::Model;
use engine::song::whisper::LyricsModel;
use engine::translate::Kind as TranslateKind;
use parking_lot::Mutex;
use serde::Serialize;
use tauri::{AppHandle, Emitter, State};

use crate::state::AppState;

/// How a download is going.
#[derive(Serialize, Clone)]
pub struct Download {
    installed: bool,
    downloading: bool,
    progress: f32,
    error: Option<String>,
}

impl Download {
    const IDLE: Download = Download { installed: false, downloading: false, progress: 0.0, error: None };
    const STARTING: Download = Download { downloading: true, ..Download::IDLE };
}

/// One of the models to choose from, and its download.
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ModelStatus<M> {
    model: M,
    size_mb: f32,
    #[serde(flatten)]
    download: Download,
}

/// A language to translate to or from, and its download.
#[derive(Serialize, Clone)]
pub struct TranslationDownload {
    kind: TranslateKind,
    lang: String,
    #[serde(flatten)]
    download: Download,
}

trait Downloading: Serialize + Clone + Send + 'static {
    fn download(&mut self) -> &mut Download;
}

impl<M: Serialize + Clone + Send + 'static> Downloading for ModelStatus<M> {
    fn download(&mut self) -> &mut Download {
        &mut self.download
    }
}

impl Downloading for TranslationDownload {
    fn download(&mut self) -> &mut Download {
        &mut self.download
    }
}

/// The latest download of each kind, `None` before the first.
type Latest<S> = Mutex<Option<S>>;

static SONG: Latest<ModelStatus<Model>> = Mutex::new(None);
static LYRICS: Latest<ModelStatus<LyricsModel>> = Mutex::new(None);
static TRANSLATION: Latest<TranslationDownload> = Mutex::new(None);

fn running<S: Downloading>(latest: &Latest<S>) -> bool {
    latest.lock().as_mut().is_some_and(|s| s.download().downloading)
}

pub fn any_running() -> bool {
    running(&SONG) || running(&LYRICS) || running(&TRANSLATION)
}

/// Download (and verify) in the background, telling the windows with `event`.
/// `fetch` gets a place to say how far it is, `after` runs once it worked.
fn start<S: Downloading>(
    app: AppHandle,
    event: &'static str,
    latest: &'static Latest<S>,
    status: S,
    fetch: impl FnOnce(&mut dyn FnMut(u64, u64)) -> anyhow::Result<()> + Send + 'static,
    after: impl FnOnce() + Send + 'static,
) {
    {
        let mut now = latest.lock();
        if now.as_mut().is_some_and(|s| s.download().downloading) {
            return;
        }
        *now = Some(status);
    }
    std::thread::spawn(move || {
        let change = |f: &dyn Fn(&mut Download)| {
            let mut now = latest.lock();
            if let Some(s) = now.as_mut() {
                f(s.download());
                let _ = app.emit(event, s.clone());
            }
        };
        change(&|_| {});
        let mut last = 0.0f32;
        let res = fetch(&mut |got, total| {
            let p = got as f32 / total.max(1) as f32;
            if p - last > 0.01 || got == total {
                last = p;
                change(&|d| d.progress = p);
            }
        });
        change(&|d| {
            *d = match &res {
                Ok(()) => Download { installed: true, progress: 1.0, ..Download::IDLE },
                Err(e) => Download { progress: d.progress, error: Some(e.to_string()), ..Download::IDLE },
            }
        });
        if res.is_ok() {
            after();
        }
    });
}

/// This model's status: the latest download when that's the one.
fn status_of<M: Copy + PartialEq>(
    latest: &Latest<ModelStatus<M>>,
    model: M,
    size: u64,
    installed: bool,
) -> ModelStatus<M> {
    let mut download = match &*latest.lock() {
        Some(s) if s.model == model || s.download.downloading => s.download.clone(),
        _ => Download::IDLE,
    };
    download.installed = installed;
    ModelStatus { model, size_mb: size as f32 / 1e6, download }
}

#[tauri::command]
pub fn model_status(st: State<'_, AppState>) -> ModelStatus<Model> {
    let model = st.engine.separation();
    status_of(&SONG, model, model.size(), model.installed(&st.engine.models_dir))
}

/// Download the Song mode model (`model-progress`). The current song is
/// prepared right after.
#[tauri::command]
pub fn model_download(app: AppHandle, st: State<'_, AppState>) {
    let model = st.engine.separation();
    let status = ModelStatus { model, size_mb: model.size() as f32 / 1e6, download: Download::STARTING };
    let (engine, dir) = (st.engine.clone(), st.engine.models_dir.clone());
    start(
        app,
        "model-progress",
        &SONG,
        status,
        move |progress| model.ensure(&dir, progress).map(|_| ()),
        move || engine.prepare_song(),
    );
}

#[tauri::command]
pub fn lyrics_model_status(st: State<'_, AppState>, model: LyricsModel) -> ModelStatus<LyricsModel> {
    status_of(&LYRICS, model, model.spec().size, model.installed(&st.engine.models_dir))
}

/// Download a lyrics model (`lyrics-model-progress`). Songs prepared from then
/// on get lyrics, and the one playing gets them right after.
#[tauri::command]
pub fn lyrics_model_download(app: AppHandle, st: State<'_, AppState>, model: LyricsModel) {
    let status = ModelStatus { model, size_mb: model.spec().size as f32 / 1e6, download: Download::STARTING };
    let (engine, dir) = (st.engine.clone(), st.engine.models_dir.clone());
    start(
        app,
        "lyrics-model-progress",
        &LYRICS,
        status,
        move |progress| model.ensure(&dir, progress),
        move || {
            engine.prepare_song();
            if let Some(song) = engine.current_path() {
                engine.catch_up_lyrics(&song);
            }
        },
    );
}

/// Delete a lyrics model (writing lyrics stops until it's downloaded again).
#[tauri::command(async)]
pub fn lyrics_model_delete(st: State<'_, AppState>, model: LyricsModel) -> Result<(), String> {
    let p = st.engine.models_dir.join(model.spec().file);
    if p.exists() {
        std::fs::remove_file(&p).map_err(|e| format!("Couldn't delete the model: {e}"))?;
    }
    LYRICS.lock().take_if(|s| s.model == model && !s.download.downloading);
    Ok(())
}

/// What writes lyrics with this model while the graphics card is allowed. The first time it starts
/// the helper to ask for the cards.
#[tauri::command(async)]
pub fn lyrics_written_on(st: State<'_, AppState>, model: LyricsModel) -> engine::song::card::Writes {
    let dir = &st.engine.models_dir;
    engine::song::card::writes(dir, &dir.join(model.spec().file))
}

/// Download what translating to or from `lang` needs (`translation-progress`).
/// The song playing gets its translation right after.
#[tauri::command]
pub fn translation_download(app: AppHandle, st: State<'_, AppState>, kind: TranslateKind, lang: String) {
    let status = TranslationDownload { kind, lang: lang.clone(), download: Download::STARTING };
    let (engine, dir) = (st.engine.clone(), st.engine.models_dir.clone());
    start(
        app,
        "translation-progress",
        &TRANSLATION,
        status,
        move |progress| engine::translate::ensure(&dir, kind, &lang, progress),
        move || {
            if let Some(song) = engine.current_path() {
                engine.catch_up_lyrics(&song);
            }
        },
    );
}
