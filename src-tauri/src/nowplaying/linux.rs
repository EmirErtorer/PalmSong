//! Linux: MPRIS, the D-Bus interface media players share.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crossbeam_channel::Receiver;
use zbus::blocking::{Connection, Proxy, fdo::DBusProxy};
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};

use super::{Line, follow, unix};

const PREFIX: &str = "org.mpris.MediaPlayer2.";
/// PalmSong itself, and the one that only repeats what another says.
const NOT_OTHERS: [&str; 2] = ["palmsong", "playerctld"];
const PATH: &str = "/org/mpris/MediaPlayer2";

/// Follows the players until the input ends. See the module above.
pub fn run(rx: &Receiver<String>, _covers: &Path, emit: &mut dyn FnMut(Option<Line>)) {
    let Ok(conn) = Connection::session() else {
        log::warn!("can't see what other apps play: no session bus");
        return;
    };
    follow(rx, emit, |app, what| {
        let p = player(&conn, app)?;
        match what {
            Some(what) => {
                act(&conn, &p, what);
                None
            }
            None => read(&conn, &p),
        }
    });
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
        .filter(|n| n.strip_prefix(PREFIX).is_some_and(|short| !NOT_OTHERS.contains(&short)))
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
    let found: Vec<_> = names.iter().map(|n| (n, status(n))).collect();
    let with = |what: &str| found.iter().find(|(_, s)| s.as_deref() == Some(what));
    with("Playing").or(with("Paused")).map(|(n, _)| (*n).clone())
}

fn act(conn: &Connection, name: &str, what: &str) {
    let Some(p) = proxy(conn, name, "org.mpris.MediaPlayer2.Player") else { return };
    let _ = match what {
        "play" => p.call_method("Play", &()),
        "pause" => p.call_method("Pause", &()),
        "next" => p.call_method("Next", &()),
        "prev" => p.call_method("Previous", &()),
        _ => match what.strip_prefix("seek ").and_then(|t| t.parse::<f64>().ok()) {
            Some(to) => {
                let to = (to * 1e6) as i64;
                match track_of(&p) {
                    Some(track) => p.call_method("SetPosition", &(track, to)),
                    // An offset from where it is now. Browsers take any as "10 seconds on".
                    None => p.call_method("Seek", &(to - p.get_property::<i64>("Position").unwrap_or(0),)),
                }
            }
            None => return,
        },
    };
}

/// The id of the song that's on, which players want when they're told to go somewhere in it.
fn track_of(p: &Proxy) -> Option<OwnedObjectPath> {
    let meta: HashMap<String, OwnedValue> = p.get_property("Metadata").ok()?;
    let id = match &**meta.get("mpris:trackid")? {
        Value::ObjectPath(id) => id.to_string(),
        // Some give it as text.
        v => text(v)?,
    };
    ObjectPath::try_from(id).ok().map(Into::into)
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
    let path = percent_encoding::percent_decode_str(url.strip_prefix("file://")?).decode_utf8().ok()?;
    let path = PathBuf::from(path.as_ref());
    path.exists().then_some(path)
}

/// The player's name as the apps menu shows it, or what it calls itself: Snap apps say things like
/// "Mozilla firefox_firefox".
fn shown_name(conn: &Connection, name: &str) -> String {
    let about = proxy(conn, name, "org.mpris.MediaPlayer2");
    let ask = |what: &str| about.as_ref()?.get_property::<String>(what).ok().filter(|s| !s.is_empty());
    ask("DesktopEntry")
        .and_then(|e| menu_name(&e))
        .or_else(|| ask("Identity"))
        .unwrap_or_else(|| name[PREFIX.len()..].to_string())
}

/// The `Name` in an app's desktop file.
fn menu_name(entry: &str) -> Option<String> {
    let dirs = std::env::var("XDG_DATA_DIRS").ok().filter(|d| !d.is_empty());
    let home = std::env::var("HOME").map(|h| format!("{h}/.local/share")).unwrap_or_default();
    dirs.as_deref()
        .unwrap_or("/usr/local/share:/usr/share")
        .split(':')
        .chain([home.as_str(), "/var/lib/snapd/desktop", "/var/lib/flatpak/exports/share"])
        .find_map(|d| std::fs::read_to_string(Path::new(d).join(format!("applications/{entry}.desktop"))).ok())?
        .lines()
        .find_map(|l| l.strip_prefix("Name=").map(|n| n.trim().to_string()))
}

fn read(conn: &Connection, name: &str) -> Option<Line> {
    let p = proxy(conn, name, "org.mpris.MediaPlayer2.Player")?;
    let meta: HashMap<String, OwnedValue> = p.get_property("Metadata").ok()?;
    let field = |k: &str| meta.get(k).and_then(|v| text(v));
    let title = field("xesam:title").filter(|t| !t.is_empty())?;
    let flag = |k: &str| p.get_property::<bool>(k).unwrap_or(false);
    Some(Line {
        app: shown_name(conn, name),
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
