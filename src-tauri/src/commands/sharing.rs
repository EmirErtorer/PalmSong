//! Pictures and texts that leave the app.

use std::path::PathBuf;

use crate::state::CmdResult;

/// Write a picture or video made in the window (the body of the request) to
/// the file chosen for it.
#[tauri::command(async)]
pub fn save_shared(request: tauri::ipc::Request<'_>) -> CmdResult<()> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err("There's nothing to save.".into());
    };
    let path = request.headers().get("path").and_then(|p| p.to_str().ok()).unwrap_or_default();
    let path = PathBuf::from(percent_encoding::percent_decode_str(path).decode_utf8_lossy().as_ref());
    if !path.extension().is_some_and(|e| ["png", "mp4", "webm"].iter().any(|k| e.eq_ignore_ascii_case(k))) {
        return Err("That isn't a picture or a video.".into());
    }
    std::fs::write(&path, bytes).map_err(|e| format!("It couldn't be saved: {e}"))
}

/// Put a PNG made in the window (the body of the request) on the clipboard.
/// On the main thread, where the Mac wants its clipboard used.
#[tauri::command]
pub fn copy_picture(request: tauri::ipc::Request<'_>) -> CmdResult<()> {
    let tauri::ipc::InvokeBody::Raw(png) = request.body() else {
        return Err("There's nothing to copy.".into());
    };
    if !png.starts_with(b"\x89PNG") {
        return Err("That isn't a picture.".into());
    }
    to_clipboard(c"public.png", png)
}

/// Put a text on the clipboard.
#[tauri::command]
pub fn copy_text(text: String) -> CmdResult<()> {
    to_clipboard(c"public.utf8-plain-text", text.as_bytes())
}

/// The Mac's web view refuses to copy, so the app does it there.
#[cfg(target_os = "macos")]
pub fn to_clipboard(kind: &std::ffi::CStr, bytes: &[u8]) -> CmdResult<()> {
    use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};
    // SAFETY: plain AppKit calls with the types they're declared with;
    // NSData copies the bytes, and the string ends in 0.
    let done: bool = unsafe {
        let data: Retained<AnyObject> =
            msg_send![class!(NSData), dataWithBytes: bytes.as_ptr().cast::<std::ffi::c_void>(), length: bytes.len()];
        let kind: Retained<AnyObject> = msg_send![class!(NSString), stringWithUTF8String: kind.as_ptr()];
        let board: Retained<AnyObject> = msg_send![class!(NSPasteboard), generalPasteboard];
        let _: isize = msg_send![&*board, clearContents];
        msg_send![&*board, setData: &*data, forType: &*kind]
    };
    if done { Ok(()) } else { Err("The clipboard didn't take it. Try again.".into()) }
}

#[cfg(not(target_os = "macos"))]
pub fn to_clipboard(_: &std::ffi::CStr, _: &[u8]) -> CmdResult<()> {
    Err("Copying is done by the window here.".into())
}
