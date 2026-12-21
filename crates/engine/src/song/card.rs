//! Writing lyrics on the graphics card, on Windows and Linux. A program beside the app does it
//! (`palmsong-gpu`), so a crashing driver, or none at all, can't take the app down. What's written
//! by then is kept, and the processor goes on from there.
//!
//! Which of the two writes is tried out once with a stretch of a real song, for each lyrics model:
//! a card built into the processor can be slower than the processor itself.
//!
//! The Mac's graphics chip needs none of this: the app uses it by itself.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, RecvTimeoutError};
use serde::{Deserialize, Serialize};

use super::stems::Cancelled;
use super::whisper::{Draft, Writer};
use crate::lyrics::Line;

/// The app uses the graphics chip itself.
const OWN: bool = cfg!(target_os = "macos");
/// It has to be this much faster than the processor, as it also takes the song's data there and
/// back, and starts up for each song.
const WORTH_IT: f64 = 0.8;
/// Tried again after this long, as a new driver can change everything.
const TRY_AGAIN: u64 = 30 * 24 * 3600;
/// Failing this often in a row, it's left alone until then.
const GIVE_UP: u32 = 3;
/// The first start can take long: the driver prepares the card's programs.
const STARTING: Duration = Duration::from_secs(120);
/// No stretch of a song takes this long on a card that's worth it.
const STUCK: Duration = Duration::from_secs(180);

/// A graphics card, by its place in the list whisper.cpp makes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Card {
    pub index: i32,
    pub name: String,
}

/// What came out of trying a lyrics model on the cards and the processor.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Trial {
    /// The cards there were, and the version of PalmSong: with others, it's tried again.
    cards: Vec<Card>,
    version: String,
    /// When, in seconds since 1970.
    when: u64,
    /// The card to use; None: the processor is faster, or no card got the words right.
    best: Option<Card>,
    /// How many times as fast as the processor the best card was.
    speed: f64,
    /// How often in a row the card has failed since.
    fails: u32,
    /// How each card did, in words, for finding out why one isn't used.
    #[serde(default)]
    notes: Vec<String>,
}

impl Trial {
    fn holds(&self, cards: &[Card]) -> bool {
        self.cards == cards && self.version == env!("CARGO_PKG_VERSION") && now().saturating_sub(self.when) < TRY_AGAIN
    }
    fn card(&self) -> Option<&Card> {
        self.best.as_ref().filter(|_| self.fails < GIVE_UP)
    }
}

/// What writes the lyrics, for the settings.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum Writes {
    /// The Mac's graphics chip.
    Chip,
    /// No graphics card that can.
    NoCard,
    /// Tried out with the next song that needs lyrics.
    Untried { card: String },
    Card { card: String, speed: f64 },
    /// The processor, as the card is slower or gets the words wrong.
    Processor { card: String },
    /// The processor, as the card kept failing.
    Failed { card: String },
}

/// What would write lyrics with this model, with the graphics card allowed.
pub fn writes(models: &Path, model: &Path) -> Writes {
    if OWN {
        return Writes::Chip;
    }
    let cards = cards();
    let Some(first) = cards.first().map(|c| c.name.clone()) else { return Writes::NoCard };
    match trials(models).remove(&name_of(model)).filter(|t| t.holds(&cards)) {
        None => Writes::Untried { card: first },
        Some(t) => match (t.card(), &t.best) {
            (Some(c), _) => Writes::Card { card: c.name.clone(), speed: t.speed },
            (None, Some(c)) => Writes::Failed { card: c.name.clone() },
            (None, None) => Writes::Processor { card: first },
        },
    }
}

/// Writes what's left of a draft: on the graphics card if that's allowed and faster, else on the
/// processor. `each` is told after every stretch.
pub fn write(
    models: &Path,
    model: &Path,
    draft: &mut Draft,
    allowed: bool,
    stop: &AtomicBool,
    mut each: impl FnMut(&Draft),
) -> anyhow::Result<()> {
    if OWN && helper_for_tests().is_none() {
        return Writer::load(model, allowed.then_some(0))?.write(draft, stop, each);
    }
    let mut loaded = None;
    if allowed && let Some(card) = choose(models, model, draft, stop, &mut loaded)? {
        let done = Helper::start(&card, model, draft, false).and_then(|h| h.follow(draft, STUCK, stop, &mut each));
        match done {
            Err(e) if e.is::<Cancelled>() => return Err(e),
            done => {
                if let Err(e) = &done {
                    log::warn!("{} couldn't write lyrics, the processor goes on: {e:#}", card.name);
                }
                change_trial(models, model, |t| t.fails = if done.is_ok() { 0 } else { t.fails + 1 });
                if done.is_ok() {
                    return Ok(());
                }
            }
        }
    }
    let writer = match loaded {
        Some(w) => w,
        None => Writer::load(model, None)?,
    };
    writer.write(draft, stop, each)
}

/// The card to use, tried out first if it wasn't yet. Leaves the model loaded for the processor
/// in `loaded` if it was needed for that.
fn choose(
    models: &Path,
    model: &Path,
    draft: &Draft,
    stop: &AtomicBool,
    loaded: &mut Option<Writer>,
) -> anyhow::Result<Option<Card>> {
    let cards = cards();
    if cards.is_empty() {
        return Ok(None);
    }
    if let Some(t) = trials(models).get(&name_of(model)).filter(|t| t.holds(&cards)) {
        return Ok(t.card().cloned());
    }
    // Too little singing to tell: the processor writes it, and the next song is the trial.
    let Some(sample) = draft.sample() else { return Ok(None) };
    let writer = loaded.insert(Writer::load(model, None)?);
    let mut on_processor = sample.again();
    let t = Instant::now();
    writer.write(&mut on_processor, stop, |_| {})?;
    let processor = t.elapsed().as_secs_f64();
    let mut best: Option<(Card, f64)> = None;
    let mut notes = Vec::new();
    for card in &cards {
        let mut on_card = sample.again();
        let limit = STARTING + Duration::from_secs_f64(2.0 * processor);
        let tried = Helper::start(card, model, &on_card, true).and_then(|h| h.follow(&mut on_card, limit, stop, |_| {}));
        let took = match tried {
            Err(e) if e.is::<Cancelled>() => return Err(e),
            Err(e) => {
                notes.push(format!("{}: {e:#}", card.name));
                continue;
            }
            Ok(took) => took,
        };
        let same = alike(&on_processor.words(), &on_card.words());
        let heard = if same { "the same words".into() } else { format!("other words: {}", on_card.words().join(" ")) };
        notes.push(format!("{}: {took:.1} s, processor {processor:.1} s, {heard}", card.name));
        if same && took < WORTH_IT * processor && best.as_ref().is_none_or(|(_, b)| took < *b) {
            best = Some((card.clone(), took));
        }
    }
    let speed = best.as_ref().map_or(0.0, |(_, took)| processor / took.max(1e-3));
    let best = best.map(|(c, _)| c);
    if best.is_some() {
        // Hundreds of megabytes nobody needs now.
        *loaded = None;
    }
    if best.is_none() {
        notes.push(format!("processor: {}", on_processor.words().join(" ")));
    }
    notes.iter().for_each(|n| log::info!("trying to write lyrics on {n}"));
    let trial =
        Trial { cards, version: env!("CARGO_PKG_VERSION").into(), when: now(), best: best.clone(), speed, fails: 0, notes };
    let mut all = trials(models);
    all.insert(name_of(model), trial);
    store_trials(models, &all);
    Ok(best)
}

/// Whether two transcripts are of the same singing. They don't match word for word, but a card
/// that calculates wrong gives nonsense, or leaves lines out.
fn alike(a: &[String], b: &[String]) -> bool {
    if a.len() < 4 {
        return b.len() < 12;
    }
    let shared = a.iter().filter(|w| b.contains(w)).count();
    4 * shared >= 3 * a.len() && b.len() <= 2 * a.len()
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn name_of(model: &Path) -> String {
    model.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

/// The trials by model file, kept beside the models.
fn trials(models: &Path) -> BTreeMap<String, Trial> {
    let text = std::fs::read(models.join("graphics-card.json")).unwrap_or_default();
    serde_json::from_slice(&text).unwrap_or_default()
}

fn store_trials(models: &Path, all: &BTreeMap<String, Trial>) {
    let stored = serde_json::to_vec_pretty(all).map_err(std::io::Error::from);
    if let Err(e) = stored.and_then(|t| std::fs::write(models.join("graphics-card.json"), t)) {
        log::warn!("couldn't keep how fast the graphics card is: {e}");
    }
}

fn change_trial(models: &Path, model: &Path, change: impl FnOnce(&mut Trial)) {
    let mut all = trials(models);
    if let Some(t) = all.get_mut(&name_of(model)) {
        let before = t.clone();
        change(t);
        if *t != before {
            store_trials(models, &all);
        }
    }
}

/// Another helper than the one beside the app, in debug builds.
fn helper_for_tests() -> Option<PathBuf> {
    cfg!(debug_assertions).then(|| std::env::var_os("PALMSONG_GPU"))?.map(PathBuf::from)
}

fn helper() -> Option<PathBuf> {
    let beside = || Some(std::env::current_exe().ok()?.with_file_name(format!("palmsong-gpu{}", std::env::consts::EXE_SUFFIX)));
    helper_for_tests().or_else(beside).filter(|p| p.is_file())
}

/// Starts the helper without a window, and without Windows showing a message when it can't start
/// (without Vulkan) or crashes.
fn spawn(command: &mut Command) -> std::io::Result<Child> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::System::Diagnostics::Debug::{
            SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX, SetErrorMode,
        };
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
        // SAFETY: plain calls. The helper takes the mode over from the app when it starts.
        let before = unsafe { SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX) };
        let child = command.spawn();
        unsafe { SetErrorMode(before) };
        child
    }
    #[cfg(not(windows))]
    command.spawn()
}

/// The graphics cards that can write lyrics. Asked once: they don't change while the app runs.
fn cards() -> Vec<Card> {
    static CARDS: std::sync::OnceLock<Vec<Card>> = std::sync::OnceLock::new();
    CARDS.get_or_init(|| ask_cards().unwrap_or_default()).clone()
}

fn ask_cards() -> Option<Vec<Card>> {
    let mut command = Command::new(helper()?);
    command.arg("cards").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    let child = spawn(&mut command).inspect_err(|e| log::info!("no graphics card for lyrics: {e}")).ok()?;
    let mut helper = Helper::new(child).ok()?;
    match helper.next(Duration::from_secs(20), &AtomicBool::new(false)) {
        Ok(Said::Cards { cards }) => Some(cards),
        other => {
            log::info!("no graphics card for lyrics: {other:?}");
            helper.child.kill().ok();
            None
        }
    }
}

/// What the helper is asked to write. The voice follows it, as raw samples.
#[derive(Serialize, Deserialize)]
struct Request {
    model: PathBuf,
    card: i32,
    /// Write it twice, and say how long the second time took: the first includes starting up.
    trial: bool,
    draft: Draft,
    samples: usize,
}

/// What the helper says, one line of JSON each.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "say")]
enum Said {
    Cards { cards: Vec<Card> },
    /// Written up to here, with the lines since the last time.
    Wrote { done: usize, lang: Option<String>, lines: Vec<Line> },
    Finished { secs: f64 },
    Failed { why: String },
}

/// The running helper. Stops with this.
struct Helper {
    child: Child,
    said: Receiver<Said>,
}

impl Drop for Helper {
    fn drop(&mut self) {
        self.child.kill().ok();
        self.child.wait().ok();
    }
}

impl Helper {
    fn new(mut child: Child) -> anyhow::Result<Helper> {
        let out = child.stdout.take().ok_or_else(|| anyhow::anyhow!("no way to hear the helper"))?;
        let (tell, said) = crossbeam_channel::unbounded();
        std::thread::spawn(move || {
            // Drivers may print there too: only what's understood counts.
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                if let Ok(s) = serde_json::from_str(&line)
                    && tell.send(s).is_err()
                {
                    break;
                }
            }
        });
        Ok(Helper { child, said })
    }

    fn start(card: &Card, model: &Path, draft: &Draft, trial: bool) -> anyhow::Result<Helper> {
        let program = helper().ok_or_else(|| anyhow::anyhow!("palmsong-gpu is missing"))?;
        let mut command = Command::new(program);
        command.arg("write").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        let mut helper = Helper::new(spawn(&mut command)?)?;
        let request =
            Request { model: model.into(), card: card.index, trial, draft: draft.again(), samples: draft.voice.len() };
        let mut bytes = serde_json::to_vec(&request)?;
        bytes.push(b'\n');
        bytes.extend(draft.voice.iter().flat_map(|s| s.to_le_bytes()));
        // Left open: the helper stops by itself when it closes, with the app.
        let to = helper.child.stdin.as_mut().ok_or_else(|| anyhow::anyhow!("no way to tell the helper"))?;
        to.write_all(&bytes)?;
        to.flush()?;
        Ok(helper)
    }

    /// The next thing it says, within `limit`.
    fn next(&mut self, limit: Duration, stop: &AtomicBool) -> anyhow::Result<Said> {
        let t = Instant::now();
        loop {
            if stop.load(Ordering::Relaxed) {
                anyhow::bail!(Cancelled);
            }
            match self.said.recv_timeout(Duration::from_millis(100)) {
                Ok(Said::Failed { why }) => anyhow::bail!(why),
                Ok(said) => return Ok(said),
                Err(RecvTimeoutError::Disconnected) => anyhow::bail!("it stopped ({:?})", self.child.wait()),
                Err(RecvTimeoutError::Timeout) if t.elapsed() > limit => anyhow::bail!("it takes too long"),
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
    }

    /// Adds what it writes to the draft until it's finished, and gives the seconds it took.
    fn follow(
        mut self,
        draft: &mut Draft,
        limit: Duration,
        stop: &AtomicBool,
        mut each: impl FnMut(&Draft),
    ) -> anyhow::Result<f64> {
        loop {
            match self.next(limit, stop)? {
                Said::Wrote { done, lang, lines } => {
                    draft.done = done;
                    draft.lang = lang;
                    draft.lines.extend(lines);
                    each(draft);
                }
                Said::Finished { secs } => return Ok(secs),
                other => anyhow::bail!("unexpected: {other:?}"),
            }
        }
    }
}

/// The helper's side: does what its arguments and input ask, and tells its output.
pub fn serve() {
    let what = std::env::args().nth(1).unwrap_or_default();
    let done = match what.as_str() {
        "cards" => {
            say(&Said::Cards { cards: list() });
            Ok(())
        }
        "write" => write_here(),
        _ => Err(anyhow::anyhow!("this program belongs to PalmSong, which starts it by itself")),
    };
    if let Err(e) = done {
        say(&Said::Failed { why: format!("{e:#}") });
    }
}

fn say(what: &Said) {
    let mut out = std::io::stdout().lock();
    if let Ok(text) = serde_json::to_string(what) {
        // On a line of its own, whatever a driver printed before.
        writeln!(out, "\n{text}").and_then(|_| out.flush()).ok();
    }
}

#[cfg(feature = "vulkan")]
fn list() -> Vec<Card> {
    whisper_rs::vulkan::list_devices().into_iter().map(|d| Card { index: d.id, name: d.name }).collect()
}

/// Without Vulkan there's only the Mac's own, for trying the helper out there.
#[cfg(not(feature = "vulkan"))]
fn list() -> Vec<Card> {
    if OWN { vec![Card { index: 0, name: "Apple graphics".into() }] } else { Vec::new() }
}

fn write_here() -> anyhow::Result<()> {
    let mut input = BufReader::new(std::io::stdin());
    let mut line = String::new();
    input.read_line(&mut line)?;
    let mut ask: Request = serde_json::from_str(&line)?;
    let mut bytes = vec![0u8; 4 * ask.samples];
    input.read_exact(&mut bytes)?;
    ask.draft.voice = bytes.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
    // The app closes the input when it quits, also when it crashes.
    std::thread::spawn(move || {
        input.read_to_end(&mut Vec::new()).ok();
        std::process::exit(0);
    });
    crate::work::go_easy();
    let writer = Writer::load(&ask.model, Some(ask.card))?;
    let stop = AtomicBool::new(false);
    if ask.trial {
        writer.write(&mut ask.draft.again(), &stop, |_| {})?;
    }
    let t = Instant::now();
    let mut told = ask.draft.lines.len();
    writer.write(&mut ask.draft, &stop, |d| {
        say(&Said::Wrote { done: d.done, lang: d.lang.clone(), lines: d.lines[told..].to_vec() });
        told = d.lines.len();
    })?;
    say(&Said::Finished { secs: t.elapsed().as_secs_f64() });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(t: &str) -> Vec<String> {
        t.split(' ').map(str::to_string).collect()
    }

    #[test]
    fn nonsense_is_told_from_the_same_song() {
        let heard = words("last night i dreamt of san pedro");
        assert!(alike(&heard, &words("last night i dreamed of san pedro")));
        assert!(!alike(&heard, &[]));
        assert!(!alike(&heard, &words("the the the the the the the")));
        assert!(!alike(&heard, &"last night i dreamt of san pedro ".repeat(4).split(' ').map(str::to_string).collect::<Vec<_>>()));
    }

    #[test]
    fn a_trial_holds_until_something_changes() {
        let cards = vec![Card { index: 0, name: "A".into() }];
        let mut t = Trial {
            cards: cards.clone(),
            version: env!("CARGO_PKG_VERSION").into(),
            when: now(),
            best: Some(cards[0].clone()),
            speed: 5.0,
            fails: 0,
            notes: Vec::new(),
        };
        assert!(t.holds(&cards) && !t.holds(&[]));
        assert_eq!(t.card(), Some(&cards[0]));
        t.fails = GIVE_UP;
        assert_eq!(t.card(), None);
        t.when -= TRY_AGAIN;
        assert!(!t.holds(&cards));
    }
}
