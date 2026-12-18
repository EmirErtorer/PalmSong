//! How the controller looks, for the Controller page.

use std::path::{Path, PathBuf};

use serde::Serialize;
use tauri::ipc::{InvokeBody, Request, Response};
use tauri::{AppHandle, Emitter, State, WebviewWindow};

use crate::looks::{self, Looks};
use crate::state::{AppState, CmdResult};

#[derive(Serialize)]
pub struct Kept {
    looks: Looks,
    /// Where the stickers' pictures are.
    folder: PathBuf,
}

fn data_dir(st: &AppState) -> PathBuf {
    st.library.lock().data_dir().to_path_buf()
}

#[tauri::command]
pub fn looks_get(st: State<'_, AppState>) -> Kept {
    Kept { looks: st.looks.lock().clone(), folder: looks::pictures_dir(&data_dir(&st)) }
}

/// What other windows hear of a change.
#[derive(Serialize, Clone)]
struct Changed {
    from: String,
    looks: Looks,
}

/// Saves them: all of them are sent each time.
#[tauri::command]
pub fn looks_put(app: AppHandle, window: WebviewWindow, st: State<'_, AppState>, looks: Looks) -> CmdResult<()> {
    let mut now = st.looks.lock();
    *now = looks.clone();
    let saved = looks::save(&data_dir(&st), &now);
    let _ = app.emit("looks", Changed { from: window.label().into(), looks });
    saved
}

/// The bytes of a picture someone chose or dropped, for the window to make a sticker of.
#[tauri::command(async)]
pub fn picture_read(path: String) -> CmdResult<Response> {
    looks::read_picture(Path::new(&path)).map(Response::new)
}

/// Keeps a sticker's picture (a PNG, the body of the request); returns its name.
#[tauri::command(async)]
pub fn sticker_save(st: State<'_, AppState>, request: Request<'_>) -> CmdResult<String> {
    let InvokeBody::Raw(png) = request.body() else {
        return Err("There's no picture.".into());
    };
    looks::keep_picture(&looks::pictures_dir(&data_dir(&st)), png)
}
