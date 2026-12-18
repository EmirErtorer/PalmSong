//! Small copies of covers for lists and grids, as the `thumb` protocol: `thumb://localhost/` and
//! then `<side>/<cover's path>`, or `backdrop/` for what lies behind the lyrics. Each is made once, when a page first shows it, and kept in
//! `small` beside the covers.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use parking_lot::{Condvar, Mutex};
use tauri::http::{Request, Response, StatusCode, header};
use tauri::{AppHandle, Manager, UriSchemeResponder};

use crate::covers;
use crate::state::AppState;

struct Job {
    cover: PathBuf,
    what: What,
    answer: UriSchemeResponder,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum What {
    /// At most this many pixels across.
    Small(u32),
    Backdrop,
}

#[derive(Default)]
struct Jobs {
    waiting: Mutex<Vec<Job>>,
    bell: Condvar,
}

/// Answers a page that wants a small cover.
pub fn serve(app: &AppHandle, request: &Request<Vec<u8>>, answer: UriSchemeResponder) {
    let Some((what, cover)) = asked(request.uri().path()).filter(|(_, c)| ours(app, c)) else {
        return answer.respond(empty());
    };
    let jobs = workers();
    jobs.waiting.lock().push(Job { cover, what, answer });
    jobs.bell.notify_one();
}

fn asked(path: &str) -> Option<(What, PathBuf)> {
    let path = percent_encoding::percent_decode_str(path.strip_prefix('/')?).decode_utf8().ok()?;
    let (what, cover) = path.split_once('/')?;
    let what = match what {
        "backdrop" => What::Backdrop,
        side => What::Small(side.parse().ok().filter(|s| (32..=1000).contains(s))?),
    };
    Some((what, PathBuf::from(cover)))
}

/// Only covers: nothing else on the computer can be read this way.
fn ours(app: &AppHandle, cover: &Path) -> bool {
    let st = app.state::<AppState>();
    let covers = st.library.lock().cover_dir.clone();
    cover.parent().is_some_and(|d| d == covers || d == covers::chosen_dir(&st))
}

/// A few threads make them, the last one asked for first: that's what's on screen.
fn workers() -> &'static Jobs {
    static JOBS: OnceLock<Jobs> = OnceLock::new();
    static STARTED: OnceLock<()> = OnceLock::new();
    let jobs = JOBS.get_or_init(Jobs::default);
    STARTED.get_or_init(|| {
        for _ in 0..engine::work::few_threads() {
            let _ = std::thread::Builder::new().name("thumbs".into()).spawn(move || {
                loop {
                    let job = {
                        let mut waiting = jobs.waiting.lock();
                        loop {
                            if let Some(j) = waiting.pop() {
                                break j;
                            }
                            jobs.bell.wait(&mut waiting);
                        }
                    };
                    job.answer.respond(picture(&job.cover, job.what));
                }
            });
        }
    });
    jobs
}

fn picture(cover: &Path, what: What) -> Response<Vec<u8>> {
    let data = match what {
        What::Small(side) => engine::covers::small(cover, side),
        What::Backdrop => engine::covers::backdrop(cover),
    };
    let Some(data) = data else { return empty() };
    let kind = if data.starts_with(b"\x89PNG") { "image/png" } else { "image/jpeg" };
    Response::builder()
        .header(header::CONTENT_TYPE, kind)
        // A cover's name comes from what's in it, so it never changes.
        .header(header::CACHE_CONTROL, "max-age=31536000, immutable")
        .body(data)
        .unwrap_or_else(|_| empty())
}

fn empty() -> Response<Vec<u8>> {
    let mut r = Response::new(Vec::new());
    *r.status_mut() = StatusCode::NOT_FOUND;
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_is_asked() {
        assert_eq!(asked("/120/%2Fa%2Fb%20c.jpg"), Some((What::Small(120), PathBuf::from("/a/b c.jpg"))));
        assert_eq!(asked("/120%2F%2Fa%2Fb.jpg"), Some((What::Small(120), PathBuf::from("/a/b.jpg"))));
        assert_eq!(asked("/backdrop/%2Fa.jpg"), Some((What::Backdrop, PathBuf::from("/a.jpg"))));
        assert_eq!(asked("/9000/%2Fa.jpg"), None);
        assert_eq!(asked("/%2Fa.jpg"), None);
    }
}
