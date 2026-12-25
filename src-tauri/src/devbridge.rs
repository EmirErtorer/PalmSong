//! Test bridge (debug builds only): lets a script drive the real app. Listens on 127.0.0.1:47811:
//!
//! - `POST /eval?w=main` runs the body, a JavaScript function body (`await` and `return` work),
//!   in that window and answers its value as JSON, or `{"error": ...}`.
//! - `GET /show?w=main` and `/close?w=main` show and close it.
//! - `GET /behind?w=panel` shows it behind every other window, without focus.
//! - `GET /shot?w=main&out=/path.png` saves a screenshot of it.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use parking_lot::{Condvar, Mutex};
use tauri::{AppHandle, Manager};

pub const PORT: u16 = 47811;

/// PALMSONG_BRIDGE is another port, for a second app beside the one in use.
fn port() -> u16 {
    std::env::var("PALMSONG_BRIDGE").ok().and_then(|p| p.parse().ok()).unwrap_or(PORT)
}

/// Started with PALMSONG_BACKGROUND: stay behind the windows in use.
pub fn background() -> bool {
    std::env::var_os("PALMSONG_BACKGROUND").is_some()
}

/// Keep the main window at the back.
pub fn keep_behind(app: &AppHandle) {
    if !background() {
        return;
    }
    let Some(win) = app.get_webview_window("main") else { return };
    let _ = win.hide();
    behind(&win);
}

/// Shows a window behind everything else, and keeps its page drawing there:
/// WebKit stops animation frames in windows it thinks nobody sees.
fn behind(win: &tauri::WebviewWindow) {
    #[cfg(not(target_os = "macos"))]
    let _ = win;
    #[cfg(target_os = "macos")]
    let _ = win.with_webview(|wv| {
        let view = wv.inner() as *mut objc2::runtime::AnyObject;
        if view.is_null() {
            return;
        }
        // SAFETY: `view` is the live WKWebView and its window; each message
        // is sent only if the object answers to it.
        unsafe {
            let sel = objc2::sel!(_setWindowOcclusionDetectionEnabled:);
            let ok: bool = objc2::msg_send![&*view, respondsToSelector: sel];
            if ok {
                let _: () = objc2::msg_send![&*view, _setWindowOcclusionDetectionEnabled: false];
            }
            // macOS 14+: don't suspend or throttle the page while inactive
            // (WKInactiveSchedulingPolicyNone = 2).
            let config: *mut objc2::runtime::AnyObject = objc2::msg_send![&*view, configuration];
            let prefs: *mut objc2::runtime::AnyObject = objc2::msg_send![&*config, preferences];
            let sel = objc2::sel!(setInactiveSchedulingPolicy:);
            let has: bool = objc2::msg_send![&*prefs, respondsToSelector: sel];
            if has {
                let _: () = objc2::msg_send![&*prefs, setInactiveSchedulingPolicy: 2isize];
            }
            log::info!("keep behind: occlusion setter {ok}, scheduling policy {has}");
            // Back on screen, behind everything else, once WebKit stops
            // checking whether it's covered.
            let ns = wv.ns_window() as *mut objc2::runtime::AnyObject;
            if !ns.is_null() {
                let none = std::ptr::null::<objc2::runtime::AnyObject>();
                let _: () = objc2::msg_send![&*ns, setLevel: 0isize];
                let _: () = objc2::msg_send![&*ns, orderBack: none];
            }
        }
    });
}

/// The macOS window number (CGWindowID) of a window.
#[cfg(target_os = "macos")]
fn window_number(win: &tauri::WebviewWindow) -> Option<isize> {
    let ns = win.ns_window().ok()? as *mut objc2::runtime::AnyObject;
    if ns.is_null() {
        return None;
    }
    // SAFETY: `ns` is the live NSWindow of this webview window; reading
    // its window number has no side effects.
    let n: isize = unsafe { objc2::msg_send![&*ns, windowNumber] };
    Some(n)
}

#[cfg(not(target_os = "macos"))]
fn window_number(_win: &tauri::WebviewWindow) -> Option<isize> {
    None
}

#[derive(Default)]
struct Replies {
    map: Mutex<HashMap<u64, String>>,
    cv: Condvar,
}

fn replies() -> &'static Arc<Replies> {
    static R: OnceLock<Arc<Replies>> = OnceLock::new();
    R.get_or_init(Default::default)
}

static NEXT: AtomicU64 = AtomicU64::new(1);

/// The page reports an eval result here.
#[tauri::command]
pub fn dev_reply(id: u64, value: String) {
    let r = replies();
    r.map.lock().insert(id, value);
    r.cv.notify_all();
}

/// Hold these buttons (as in `MeterFrame`) as if on a controller, with the
/// window in front.
#[tauri::command]
pub fn dev_hold(st: tauri::State<'_, crate::state::AppState>, buttons: u32) {
    use std::sync::atomic::Ordering;
    st.front.store(1, Ordering::Relaxed);
    st.engine.player.shared.meters.buttons.store(buttons, Ordering::Relaxed);
}

pub fn start(app: AppHandle) {
    let listener = match TcpListener::bind(("127.0.0.1", port())) {
        Ok(l) => l,
        Err(e) => {
            log::warn!("dev bridge not started: {e}");
            return;
        }
    };
    log::info!("dev bridge on http://127.0.0.1:{}", port());
    std::thread::Builder::new()
        .name("dev-bridge".into())
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                let app = app.clone();
                std::thread::spawn(move || {
                    if let Err(e) = handle(&app, stream) {
                        log::warn!("dev bridge: {e}");
                    }
                });
            }
        })
        .expect("spawn dev bridge");
}

fn query_param<'a>(path: &'a str, key: &str) -> Option<&'a str> {
    let q = path.split_once('?')?.1;
    q.split('&').find_map(|kv| {
        let (k, v) = kv.split_once('=')?;
        (k == key).then_some(v)
    })
}

fn respond(stream: &mut TcpStream, status: &str, body: &str) -> std::io::Result<()> {
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

fn handle(app: &AppHandle, mut stream: TcpStream) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut first = String::new();
    reader.read_line(&mut first)?;
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let path = parts.next().unwrap_or("/").to_string();
    let mut len = 0usize;
    loop {
        let mut h = String::new();
        reader.read_line(&mut h)?;
        if h.trim().is_empty() {
            break;
        }
        if let Some(v) = h.to_ascii_lowercase().strip_prefix("content-length:") {
            len = v.trim().parse().unwrap_or(0);
        }
    }
    let mut body = vec![0u8; len];
    reader.read_exact(&mut body)?;
    let body = String::from_utf8_lossy(&body).to_string();
    let label = query_param(&path, "w").unwrap_or("main").to_string();
    let Some(win) = app.get_webview_window(&label) else {
        return respond(&mut stream, "404 Not Found", r#"{"error":"no such window"}"#);
    };
    if method == "POST" && path.starts_with("/eval") {
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let script = format!(
            "(async () => {{ const send = (v) => window.__TAURI_INTERNALS__.invoke('dev_reply', {{ id: {id}, value: v }}); \
             try {{ const r = await (async () => {{ {body} \n}})(); send(JSON.stringify(r === undefined ? null : r)); }} \
             catch (e) {{ send(JSON.stringify({{ error: String(e && e.stack || e) }})); }} }})();"
        );
        if let Err(e) = win.eval(&script) {
            return respond(&mut stream, "500 Error", &format!("{{\"error\":{:?}}}", e.to_string()));
        }
        let r = replies();
        let deadline = Instant::now() + Duration::from_secs(20);
        let mut map = r.map.lock();
        loop {
            if let Some(v) = map.remove(&id) {
                drop(map);
                return respond(&mut stream, "200 OK", &v);
            }
            let now = Instant::now();
            if now >= deadline {
                drop(map);
                return respond(&mut stream, "504 Timeout", r#"{"error":"no reply within 20 s"}"#);
            }
            r.cv.wait_for(&mut map, deadline - now);
        }
    }
    if path.starts_with("/shot") {
        // Capture this window only (by its window number), even when other
        // windows cover it, so nothing else on screen ends up in the image.
        let out = query_param(&path, "out").unwrap_or("/tmp/palmsong-shot.png").to_string();
        let Some(n) = window_number(&win) else {
            return respond(&mut stream, "500 Error", r#"{"error":"no window number"}"#);
        };
        let ok = std::process::Command::new("screencapture")
            .args(["-x", "-o", &format!("-l{n}"), &out])
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        let body = format!("{{\"ok\":{ok},\"out\":{out:?},\"window\":{n}}}");
        return respond(&mut stream, "200 OK", &body);
    }
    if path.starts_with("/close") {
        // Like the red button.
        let _ = win.close();
        return respond(&mut stream, "200 OK", r#"{"ok":true}"#);
    }
    if path.starts_with("/behind") {
        behind(&win);
        return respond(&mut stream, "200 OK", r#"{"ok":true}"#);
    }
    if path.starts_with("/show") {
        let _ = win.show();
        let _ = win.set_focus();
        return respond(&mut stream, "200 OK", r#"{"ok":true}"#);
    }
    respond(&mut stream, "404 Not Found", r#"{"error":"unknown endpoint"}"#)
}
