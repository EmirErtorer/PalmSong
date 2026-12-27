//! Writing lyrics on the graphics card, on Windows and Linux. A program beside the app does it
//! (`palmsong-gpu`), so a crashing driver, or none at all, can't take the app down. What's written
//! by then is kept, and the processor goes on from there.
//!
//! Which of the two writes is tried out once for each lyrics model, while the processor writes a
//! song (`Tryout`): a card built into the processor can be slower than the processor itself.
//!
//! The Mac's graphics chip needs none of this: the app uses it by itself.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, RecvTimeoutError, TryRecvError};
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
/// Fewer words than this say too little about whether a card gets them right.
const ENOUGH_WORDS: usize = 8;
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
    /// The song was over before a card was ready: tried once more.
    unfinished: bool,
    /// How each card did, in words, for finding out why one isn't used.
    #[serde(default)]
    notes: Vec<String>,
}

impl Trial {
    fn holds(&self, cards: &[Card]) -> bool {
        !self.unfinished && self.cards == cards && self.version == env!("CARGO_PKG_VERSION") && now().saturating_sub(self.when) < TRY_AGAIN
    }
    fn card(&self) -> Option<&Card> {
        self.best.as_ref().filter(|_| self.fails < GIVE_UP)
    }
}

/// What the user wants lyrics written on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RunOn {
    /// The faster one.
    #[default]
    Auto,
    /// The graphics card, also when it's slower.
    Card,
    Processor,
}

/// The card to use when nothing has to be compared: the one that did best, else the first that
/// doesn't look like it's part of the processor.
fn pick(cards: &[Card], best: Option<&Card>) -> Option<Card> {
    let built_in = |c: &&Card| {
        let n = c.name.to_lowercase();
        n.contains("intel") && !n.contains("arc") || n.contains("radeon(tm) graphics") || n.contains("llvmpipe")
    };
    best.or_else(|| cards.iter().find(|c| !built_in(c))).or(cards.first()).cloned()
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

/// Writes what's left of a draft on what `on` says, and on the processor if a card can't. `each` is
/// told after every stretch, and whether a card is still being tried out. `waited`: someone waits
/// for these lyrics, so the processor may work at its fastest.
pub fn write(
    models: &Path,
    model: &Path,
    draft: &mut Draft,
    on: RunOn,
    waited: bool,
    stop: &AtomicBool,
    mut each: impl FnMut(&Draft, bool),
) -> anyhow::Result<()> {
    if OWN && helper_for_tests().is_none() {
        return Writer::load(model, (on != RunOn::Processor).then_some(0))?.write(draft, stop, |d| {
            each(d, false);
            Ok(true)
        });
    }
    let cards = if on == RunOn::Processor { Vec::new() } else { cards() };
    let known = trials(models).remove(&name_of(model)).filter(|t| t.holds(&cards));
    let mut card = match on {
        RunOn::Card => pick(&cards, known.as_ref().and_then(|t| t.best.as_ref())),
        _ => known.as_ref().and_then(|t| t.card().cloned()),
    };
    let trying = on == RunOn::Auto && known.is_none() && !cards.is_empty();
    if trying {
        let mut trial = Tryout::new(models, model, stop, cards);
        let writer = Writer::load(model, None)?;
        writer.write(draft, stop, |d| {
            let decided = trial.step(d)?;
            each(d, !decided);
            // The processor stops here if a card is to go on.
            Ok(trial.best.is_none() || !decided)
        })?;
        trial.song_over();
        card = trial.best.take().map(|(c, _)| c);
    }
    if trying && draft.written() {
        return Ok(());
    }
    if let Some(card) = card {
        let done = Helper::start(&card, model, draft, false)
            .and_then(|h| h.follow(draft, STUCK, stop, |d| each(d, false)));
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
    let mut writer = Writer::load(model, None)?;
    // Windows doesn't let its threads go behind everything else, so there are fewer.
    if cfg!(windows) && !waited {
        writer.threads = crate::work::few_threads();
    }
    writer.write(draft, stop, |d| {
        each(d, false);
        Ok(true)
    })
}

/// Tries the cards out while the processor writes a song, so nobody waits for it: a card gets
/// ready beside it, which can take minutes, then writes one stretch the processor has written
/// already. Only for that the processor pauses, and never longer than it took itself.
struct Tryout<'a> {
    models: &'a Path,
    model: &'a Path,
    stop: &'a AtomicBool,
    cards: Vec<Card>,
    /// How many of the cards were started.
    started: usize,
    /// A stretch, what the processor heard in it, and the seconds it took.
    sample: Option<(Draft, Vec<String>, f64)>,
    running: Option<Helper>,
    /// When the processor began its current stretch, and the stretches and lines before it.
    since: Option<(Instant, usize, usize)>,
    best: Option<(Card, f64)>,
    notes: Vec<String>,
    decided: bool,
}

impl<'a> Tryout<'a> {
    fn new(models: &'a Path, model: &'a Path, stop: &'a AtomicBool, cards: Vec<Card>) -> Tryout<'a> {
        Tryout {
            models,
            model,
            stop,
            cards,
            started: 0,
            sample: None,
            running: None,
            since: None,
            best: None,
            notes: Vec::new(),
            decided: false,
        }
    }

    /// Between two stretches of the processor. True once it's known what's faster.
    fn step(&mut self, d: &Draft) -> anyhow::Result<bool> {
        if self.sample.is_none()
            && let Some((began, done, lines)) = self.since
            && d.done == done + 1
            && let Some(last) = d.stretch(done)
        {
            let words = words_of(&d.lines[lines..]);
            if words.len() >= ENOUGH_WORDS {
                self.sample = Some((last, words, began.elapsed().as_secs_f64()));
            }
        }
        while self.sample.is_some() && !self.decided {
            if self.running.is_none() {
                let Some(card) = self.cards.get(self.started) else {
                    self.decide(false);
                    break;
                };
                let sample = &self.sample.as_ref().unwrap().0;
                self.started += 1;
                match Helper::start(card, self.model, sample, true) {
                    Ok(h) => self.running = Some(h),
                    Err(e) => self.notes.push(format!("{}: {e:#}", card.name)),
                }
                continue;
            }
            match self.running.as_mut().unwrap().said.try_recv() {
                Err(TryRecvError::Empty) => break,
                Ok(Said::Ready) => self.compare()?,
                other => {
                    self.notes.push(format!("{}: {other:?}", self.cards[self.started - 1].name));
                    self.running = None;
                }
            }
        }
        self.since = Some((Instant::now(), d.done, d.lines.len()));
        Ok(self.decided)
    }

    /// The card that's ready writes the stretch.
    fn compare(&mut self) -> anyhow::Result<()> {
        let (Some(mut helper), Some((sample, words, processor))) = (self.running.take(), &self.sample) else {
            return Ok(());
        };
        let card = &self.cards[self.started - 1];
        let to_beat = self.best.as_ref().map_or(WORTH_IT * processor, |(_, took)| *took);
        let mut on_card = sample.again();
        // A little longer, as it's told and answers through the other program.
        let limit = Duration::from_secs_f64(to_beat + 0.5);
        let took = helper.go().and_then(|_| helper.follow(&mut on_card, limit, self.stop, |_| {}));
        let heard = words_of(&on_card.lines);
        self.notes.push(match took {
            Err(e) if e.is::<Cancelled>() => return Err(e),
            Err(e) => format!("{}: {e:#} (over {to_beat:.1} s), processor {processor:.1} s", card.name),
            Ok(took) if !alike(words, &heard) => {
                format!("{}: {took:.1} s, processor {processor:.1} s, other words: {}", card.name, heard.join(" "))
            }
            Ok(took) => {
                if took < to_beat {
                    self.best = Some((card.clone(), took));
                }
                format!("{}: {took:.1} s, processor {processor:.1} s, the same words", card.name)
            }
        });
        Ok(())
    }

    /// The song ended first. A card that isn't ready by then gets one more song.
    fn song_over(&mut self) {
        if !self.decided && self.running.take().is_some() {
            let again = trials(self.models).get(&name_of(self.model)).is_some_and(|t| t.unfinished);
            self.notes.push(format!("{}: not ready before the song's end", self.cards[self.started - 1].name));
            self.decide(!again);
        }
    }

    fn decide(&mut self, unfinished: bool) {
        self.decided = true;
        if self.best.is_none()
            && let Some((_, words, _)) = &self.sample
        {
            self.notes.push(format!("processor: {}", words.join(" ")));
        }
        self.notes.iter().for_each(|n| log::info!("trying to write lyrics on {n}"));
        let processor = self.sample.as_ref().map_or(0.0, |s| s.2);
        let trial = Trial {
            cards: self.cards.clone(),
            version: env!("CARGO_PKG_VERSION").into(),
            when: now(),
            best: self.best.as_ref().map(|(c, _)| c.clone()),
            speed: self.best.as_ref().map_or(0.0, |(_, took)| processor / took.max(1e-3)),
            fails: 0,
            unfinished,
            notes: self.notes.clone(),
        };
        let mut all = trials(self.models);
        all.insert(name_of(self.model), trial);
        store_trials(self.models, &all);
    }
}

/// The words of some lines, in small letters and without punctuation.
fn words_of(lines: &[Line]) -> Vec<String> {
    let words = lines.iter().flat_map(|l| l.text.split_whitespace());
    words.map(|w| w.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect()).collect()
}

/// Whether two transcripts are of the same singing. They don't match word for word, but a card
/// that calculates wrong gives nonsense, or leaves lines out.
fn alike(a: &[String], b: &[String]) -> bool {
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
    /// Write it once to get ready, say so, and once more when told to.
    trial: bool,
    draft: Draft,
    samples: usize,
}

/// What the helper says, one line of JSON each.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "say")]
enum Said {
    Cards { cards: Vec<Card> },
    /// Ready to be told to go, in a trial.
    Ready,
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

    /// Tells a card that's ready to write its stretch.
    fn go(&mut self) -> anyhow::Result<()> {
        let to = self.child.stdin.as_mut().ok_or_else(|| anyhow::anyhow!("no way to tell the helper"))?;
        to.write_all(b"go\n")?;
        Ok(to.flush()?)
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
    let (tell, told_to_go) = crossbeam_channel::bounded(1);
    std::thread::spawn(move || {
        let mut go = String::new();
        if input.read_line(&mut go).is_ok_and(|n| n > 0) {
            tell.send(()).ok();
        }
        input.read_to_end(&mut Vec::new()).ok();
        std::process::exit(0);
    });
    crate::work::all_go_easy();
    let writer = Writer::load(&ask.model, Some(ask.card))?;
    let stop = AtomicBool::new(false);
    if ask.trial {
        writer.write(&mut ask.draft.again(), &stop, |_| Ok(true))?;
        say(&Said::Ready);
        told_to_go.recv()?;
    }
    let t = Instant::now();
    let mut told = ask.draft.lines.len();
    writer.write(&mut ask.draft, &stop, |d| {
        say(&Said::Wrote { done: d.done, lang: d.lang.clone(), lines: d.lines[told..].to_vec() });
        told = d.lines.len();
        Ok(true)
    })?;
    say(&Said::Finished { secs: t.elapsed().as_secs_f64() });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_separate_card_is_picked_unless_another_did_better() {
        let card = |index, name: &str| Card { index, name: name.into() };
        let two = [card(0, "Intel(R) UHD Graphics 620"), card(1, "NVIDIA GeForce RTX 3050 Laptop GPU")];
        assert_eq!(pick(&two, None), Some(two[1].clone()));
        assert_eq!(pick(&two[..1], None), Some(two[0].clone()));
        assert_eq!(pick(&[], None), None);
        assert_eq!(pick(&two, Some(&two[0])), Some(two[0].clone()));
    }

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
            unfinished: false,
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
