//! Linux: MPRIS, the D-Bus interface media players share.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crossbeam_channel::{Receiver, RecvTimeoutError};
use zbus::blocking::{Connection, Proxy, fdo::DBusProxy};
use zbus::zvariant::{OwnedValue, Value};

use super::{Line, news, unix};

const PREFIX: &str = "org.mpris.MediaPlayer2.";
const PATH: &str = "/org/mpris/MediaPlayer2";

/// Follows the players until the input ends. See the module above.
pub fn run(rx: &Receiver<String>, _covers: &Path, emit: &mut dyn FnMut(Option<Line>)) {
    let Ok(conn) = Connection::session() else {
        log::warn!("can't see what other apps play: no session bus");
        return;
    };
    let mut app = String::new();
    let mut last: Option<Line> = None;
    let mut fresh = true;
    loop {
        match rx.recv_timeout(Duration::from_millis(500)) {
            Ok(cmd) => match cmd.strip_prefix("app") {
                Some(a) => {
                    app = a.trim().to_lowercase();
                    fresh = true;
                }
                None => {
                    if let Some(p) = player(&conn, &app) {
                        act(&conn, &p, cmd.trim());
                    }
                }
            },
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        let line = player(&conn, &app).and_then(|p| read(&conn, &p));
        if fresh || news(&last, &line) {
            emit(line.clone());
            last = line;
            fresh = false;
        }
    }
}

fn proxy<'a>(conn: &'a Connection, name: &'a str, interface: &'a str) -> Option<Proxy<'a>> {
    Proxy::new(conn, name, PATH, interface).ok()
}

/// The followed app's player (its bus name or desktop entry is the
/// program's name, like `spotify`), or the one that plays.
fn player(conn: &Connection, app: &str) -> Option<String> {
    let names: Vec<String> = DBusProxy::new(conn)
        .ok()?
        .list_names()
        .ok()?
        .into_iter()
        .map(|n| n.to_string())
        .filter(|n| n.starts_with(PREFIX))
        .collect();
    if !app.is_empty() {
        return names.into_iter().find(|n| {
            let short = n[PREFIX.len()..].split('.').next().unwrap_or_default().to_lowercase();
            let entry = proxy(conn, n, "org.mpris.MediaPlayer2")
                .and_then(|p| p.get_property::<String>("DesktopEntry").ok())
                .unwrap_or_default()
                .to_lowercase();
            short == app || entry == app
        });
    }
    let status = |n: &String| {
        proxy(conn, n, "org.mpris.MediaPlayer2.Player").and_then(|p| p.get_property::<String>("PlaybackStatus").ok())
    };
    names.iter().find(|n| status(n).as_deref() == Some("Playing")).or(names.first()).cloned()
}

fn act(conn: &Connection, name: &str, what: &str) {
    let Some(p) = proxy(conn, name, "org.mpris.MediaPlayer2.Player") else { return };
    let _ = match what {
        "play" => p.call_method("Play", &()),
        "pause" => p.call_method("Pause", &()),
        "next" => p.call_method("Next", &()),
        "prev" => p.call_method("Previous", &()),
        _ => match what.strip_prefix("seek ").and_then(|t| t.parse::<f64>().ok()) {
            // Seek moves by an offset from where it is now.
            Some(to) => {
                let at = p.get_property::<i64>("Position").unwrap_or(0);
                p.call_method("Seek", &((to * 1e6) as i64 - at,))
            }
            None => return,
        },
    };
}

fn text(v: &Value) -> Option<String> {
    match v {
        Value::Str(s) => Some(s.to_string()),
        Value::Value(inner) => text(inner),
        Value::Array(a) => {
            let parts: Vec<String> = a.iter().filter_map(text).collect();
            (!parts.is_empty()).then(|| parts.join(", "))
        }
        _ => None,
    }
}

fn number(v: &Value) -> Option<f64> {
    match v {
        Value::I64(n) => Some(*n as f64),
        Value::U64(n) => Some(*n as f64),
        Value::I32(n) => Some(*n as f64),
        Value::U32(n) => Some(*n as f64),
        Value::F64(n) => Some(*n),
        Value::Value(inner) => number(inner),
        _ => None,
    }
}

/// A local cover file from `mpris:artUrl`.
fn local_cover(url: &str) -> Option<PathBuf> {
    let path = PathBuf::from(url.strip_prefix("file://")?);
    path.exists().then_some(path)
}

fn read(conn: &Connection, name: &str) -> Option<Line> {
    let p = proxy(conn, name, "org.mpris.MediaPlayer2.Player")?;
    let meta: HashMap<String, OwnedValue> = p.get_property("Metadata").ok()?;
    let field = |k: &str| meta.get(k).and_then(|v| text(v));
    let title = field("xesam:title").filter(|t| !t.is_empty())?;
    let flag = |k: &str| p.get_property::<bool>(k).unwrap_or(false);
    let app = proxy(conn, name, "org.mpris.MediaPlayer2")
        .and_then(|i| i.get_property::<String>("Identity").ok())
        .unwrap_or_else(|| name[PREFIX.len()..].to_string());
    Some(Line {
        app,
        title,
        artist: field("xesam:artist").unwrap_or_default(),
        album: field("xesam:album").unwrap_or_default(),
        // Microseconds.
        duration: meta.get("mpris:length").and_then(|v| number(v)).unwrap_or(0.0) / 1e6,
        elapsed: p.get_property::<i64>("Position").unwrap_or(0) as f64 / 1e6,
        at: unix(),
        rate: p.get_property::<f64>("Rate").unwrap_or(1.0),
        playing: p.get_property::<String>("PlaybackStatus").ok().as_deref() == Some("Playing"),
        can_next: flag("CanGoNext"),
        can_prev: flag("CanGoPrevious"),
        can_seek: flag("CanSeek"),
        cover: field("mpris:artUrl").and_then(|u| local_cover(&u)),
    })
}
