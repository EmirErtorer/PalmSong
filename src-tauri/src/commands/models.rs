//! The model downloads: for Song mode, for writing lyrics and for translating.

use engine::song::models::{self, Far, Lost, Model};
use engine::song::whisper::LyricsModel;
use engine::translate::Kind as TranslateKind;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State};

use crate::state::AppState;

/// How a download is going.
#[derive(Serialize, Clone)]
pub struct Download {
    installed: bool,
    downloading: bool,
    progress: f32,
    /// The connection was lost, and it's about to try again.
    lost: bool,
    error: Option<String>,
}

impl Download {
    const IDLE: Download = Download { installed: false, downloading: false, progress: 0.0, lost: false, error: None };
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
    fetch: impl FnOnce(&mut dyn FnMut(Far)) -> anyhow::Result<()> + Send + 'static,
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
        let mut told = (0.0f32, false);
        let res = fetch(&mut |Far { got, total, lost }| {
            let p = got as f32 / total.max(1) as f32;
            if (p - told.0).abs() > 0.01 || got == total || lost != told.1 {
                told = (p, lost);
                change(&|d| (d.progress, d.lost) = told);
            }
        });
        if let Err(e) = &res {
            log::warn!("a download failed: {e:#}");
        }
        change(&|d| {
            *d = match &res {
                Ok(()) => Download { installed: true, progress: 1.0, ..Download::IDLE },
                // The window says how far it got, and that it goes on from there.
                Err(e) if e.is::<Lost>() => {
                    Download { progress: d.progress, lost: true, error: Some(Lost.to_string()), ..Download::IDLE }
                }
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
        move |progress| model.ensure(&dir, progress),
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
    forget(&LYRICS, model)?;
    models::remove(&st.engine.models_dir, model.spec()).map_err(|e| format!("Couldn't delete the model: {e}"))
}

/// Forgets a model's last download, before it's deleted.
fn forget<M: PartialEq>(latest: &Latest<ModelStatus<M>>, model: M) -> Result<(), String> {
    let mut now = latest.lock();
    if now.as_ref().is_some_and(|s| s.model == model && s.download.downloading) {
        return Err("That model is still downloading.".into());
    }
    now.take_if(|s| s.model == model);
    Ok(())
}

/// What the models in the models folder are for.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kept {
    Spleeter,
    HtDemucs,
    Turbo,
    Small,
    Translation,
}

#[derive(Serialize)]
pub struct KeptModel {
    model: Kept,
    bytes: u64,
}

/// Every model that takes up space, also one that's only downloaded in part.
#[tauri::command(async)]
pub fn models_kept(st: State<'_, AppState>) -> Vec<KeptModel> {
    let dir = &st.engine.models_dir;
    let song = |m: Model| m.files().iter().map(|f| models::on_disk(dir, f)).sum();
    let lyrics = |m: LyricsModel| models::on_disk(dir, m.spec());
    [
        (Kept::Spleeter, song(Model::Spleeter)),
        (Kept::HtDemucs, song(Model::HtDemucs)),
        (Kept::Turbo, lyrics(LyricsModel::Turbo)),
        (Kept::Small, lyrics(LyricsModel::Small)),
        (Kept::Translation, engine::translate::on_disk(dir)),
    ]
    .into_iter()
    .filter(|(_, bytes)| *bytes > 0)
    .map(|(model, bytes)| KeptModel { model, bytes })
    .collect()
}

/// Delete a model. What it made stays.
#[tauri::command(async)]
pub fn model_delete(st: State<'_, AppState>, model: Kept) -> Result<(), String> {
    let song = |m: Model| {
        forget(&SONG, m)?;
        if m == st.engine.separation() {
            st.engine.prepare_stop();
        }
        m.files()
            .iter()
            .try_for_each(|f| models::remove(&st.engine.models_dir, f))
            .map_err(|e| format!("Couldn't delete the model: {e}"))
    };
    match model {
        Kept::Spleeter => song(Model::Spleeter),
        Kept::HtDemucs => song(Model::HtDemucs),
        Kept::Turbo => lyrics_model_delete(st, LyricsModel::Turbo),
        Kept::Small => lyrics_model_delete(st, LyricsModel::Small),
        Kept::Translation if running(&TRANSLATION) => Err("That model is still downloading.".into()),
        Kept::Translation => {
            engine::translate::remove_all(&st.engine.models_dir).map_err(|e| format!("Couldn't delete the models: {e}"))
        }
    }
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
