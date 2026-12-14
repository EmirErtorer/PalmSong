//! `doctor palette`: play the tactile palette on the controller, render it
//! to WAV files, and run small discrimination tests whose answers are saved
//! as JSON in the app's data folder.

use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use dualsense::{HidApi, OutputState, Transport, UsbHid};
use engine::palette::{self, SENSATIONS};

use crate::{AudioDev, Path, audio_devices, is_controller_audio, play_samples};

/// The controller, ready to play buffers on its voice coils.
struct Coils {
    hid: UsbHid,
    dev: AudioDev,
    on: OutputState,
    gain: f32,
    quiet: bool,
}

impl Coils {
    fn open(gain: f32) -> Result<Coils> {
        let api = HidApi::new().context("hidapi init")?;
        let mut hid = UsbHid::open_first(&api)
            .context("no controller found over USB (plug it in with a data cable)")?;
        let dev = audio_devices(false)?
            .into_iter()
            .find(|d| is_controller_audio(&d.name))
            .ok_or_else(|| anyhow!("controller audio device not found in Core Audio"))?;
        if dev.max_channels < 4 {
            bail!("device exposes {} channels; haptics need channels 3/4", dev.max_channels);
        }
        let mut on = OutputState::audio_haptics();
        on.lightbar = Some((40, 160, 90));
        hid.send(&on)?;
        Ok(Coils {
            hid,
            dev,
            on,
            gain,
            quiet: false,
        })
    }

    fn play(&mut self, name: &str, v: Vec<[f32; 2]>) -> Result<()> {
        play_samples(
            &self.dev,
            v,
            name,
            Path::Audio,
            self.gain,
            &mut self.hid,
            &self.on,
            self.quiet,
        )
    }
}

fn results_dir() -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    home.join("Library/Application Support/dev.emir.palmsong/palette-results")
}

/// Small deterministic random numbers (seeded from the clock).
struct Rng(u64);

impl Rng {
    fn new() -> Rng {
        let t = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(1);
        Rng(t | 1)
    }

    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

fn ask(prompt: &str) -> Result<String> {
    print!("{prompt}");
    std::io::stdout().flush()?;
    let mut line = String::new();
    std::io::stdin().lock().read_line(&mut line)?;
    Ok(line.trim().to_lowercase())
}

pub fn run(action: &str, arg: Option<&str>, trials: usize, gain: f32) -> Result<()> {
    match action {
        "list" => {
            let mut group = "";
            for s in SENSATIONS {
                if s.group != group {
                    group = s.group;
                    println!("\n{group}:");
                }
                println!("  {:11} {}", s.name, s.description);
            }
            println!("\nplay one with `doctor palette play <name>` or a group with `doctor palette play <group>`");
            Ok(())
        }
        "render" => {
            let dir = PathBuf::from(arg.unwrap_or("palette-out"));
            std::fs::create_dir_all(&dir)?;
            for s in SENSATIONS {
                let v = palette::render(s.name).expect("known sensation");
                let (l, r): (Vec<f32>, Vec<f32>) = v.iter().map(|f| (f[0], f[1])).unzip();
                let p = dir.join(format!("{}-{}.wav", s.group, s.name));
                engine::wav::write_stereo(&p, 48_000, &l, &r)?;
                println!("wrote {}", p.display());
            }
            Ok(())
        }
        "play" => {
            let which = arg.unwrap_or("all");
            let list: Vec<_> = SENSATIONS
                .iter()
                .filter(|s| which == "all" || s.name == which || s.group == which)
                .collect();
            if list.is_empty() {
                bail!("no sensation or group called {which}; see `doctor palette list`");
            }
            let mut c = Coils::open(gain)?;
            for s in list {
                println!("\n{} ({}): {}", s.name, s.group, s.description);
                c.play(s.name, palette::render(s.name).expect("known"))?;
                std::thread::sleep(Duration::from_millis(700));
            }
            Ok(())
        }
        "test" => test(arg.unwrap_or("name"), trials, gain),
        _ => bail!("unknown action {action}: list, play, render or test"),
    }
}

/// Discrimination tests. Answers go to a JSON file per run.
fn test(kind: &str, trials: usize, gain: f32) -> Result<()> {
    let mut c = Coils::open(gain)?;
    let mut rng = Rng::new();
    let mut log = Vec::new();
    let mut right = 0usize;
    match kind {
        // Feel one sensation from a group and name it.
        "name" => {
            let groups = ["band", "texture", "pattern", "attack"];
            println!("\nNAMING TEST: {trials} rounds.");
            println!("Each round shows the choices first, counts down 3-2-1, then plays one sensation.");
            println!("Answer by typing its NUMBER (or its name) and pressing Enter.");
            println!("Type a to feel it again.\n");
            let learn = ask("First, feel each sensation once with its name. Press Enter to begin (or type s to skip) > ")?;
            if learn != "s" {
                for g in groups {
                    println!("\n-- {g} --");
                    for o in SENSATIONS.iter().filter(|o| o.group == g) {
                        print!("   {:8} {}   ", o.name, o.description);
                        std::io::stdout().flush()?;
                        std::thread::sleep(Duration::from_millis(900));
                        play_quiet(&mut c, palette::render(o.name).expect("known"))?;
                        println!();
                        std::thread::sleep(Duration::from_millis(500));
                    }
                }
                println!();
            }
            ask("Now the test. Press Enter when you're ready to start > ")?;
            for t in 0..trials {
                let g = groups[t % groups.len()];
                let options: Vec<_> = SENSATIONS.iter().filter(|s| s.group == g).collect();
                let s = options[rng.below(options.len())];
                println!("\n[{}/{}] {} group. The choices are:", t + 1, trials, g);
                for (i, o) in options.iter().enumerate() {
                    println!("   {}  {:8} {}", i + 1, o.name, o.description);
                }
                loop {
                    for n in (1..=3).rev() {
                        print!("{n}... ");
                        std::io::stdout().flush()?;
                        std::thread::sleep(Duration::from_millis(700));
                    }
                    println!("feel it now");
                    play_quiet(&mut c, palette::render(s.name).expect("known"))?;
                    let a = ask("   which one? type its number > ")?;
                    if a == "a" || a == "again" {
                        continue;
                    }
                    // A number picks from the list; a name works too.
                    let answer = a
                        .parse::<usize>()
                        .ok()
                        .and_then(|n| options.get(n.wrapping_sub(1)))
                        .map_or(a.clone(), |o| o.name.to_string());
                    let ok = answer == s.name;
                    right += ok as usize;
                    println!("   {}", if ok { "right!".to_string() } else { format!("it was {}", s.name) });
                    log.push(serde_json::json!({"group": g, "played": s.name, "answer": answer, "right": ok}));
                    break;
                }
            }
        }
        // Two sensations from the same group, or the same one twice.
        "same" => {
            println!("You'll feel two sensations. Type s if they felt the same, d if different.");
            let groups = ["band", "texture", "pattern", "attack"];
            for t in 0..trials {
                let g = groups[rng.below(groups.len())];
                let options: Vec<_> = SENSATIONS.iter().filter(|s| s.group == g).collect();
                let a = options[rng.below(options.len())];
                let b = if rng.below(2) == 0 { a } else { options[rng.below(options.len())] };
                c.play("A", palette::render(a.name).expect("known"))?;
                std::thread::sleep(Duration::from_millis(500));
                c.play("B", palette::render(b.name).expect("known"))?;
                let ans = ask(&format!("[{}/{}] same or different? (s/d) > ", t + 1, trials))?;
                let same = a.name == b.name;
                let ok = (ans == "s") == same;
                right += ok as usize;
                println!("  {} ({} then {})", if ok { "right" } else { "not quite" }, a.name, b.name);
                log.push(serde_json::json!({"group": g, "a": a.name, "b": b.name, "answer": ans, "right": ok}));
            }
        }
        // Two melody-voice notes: which one was higher? The step size
        // shrinks as you get them right, to find your smallest step.
        "pitch" => {
            println!("You'll feel two notes. Type 1 if the first was higher, 2 if the second was, s if they felt the same.");
            let mut ratio: f32 = 2.0; // start with an octave
            for t in 0..trials {
                let base = 70.0 + rng.below(80) as f32;
                let (f1, f2) = if rng.below(2) == 0 { (base * ratio, base) } else { (base, base * ratio) };
                c.play("1", palette_note(f1))?;
                std::thread::sleep(Duration::from_millis(400));
                c.play("2", palette_note(f2))?;
                let ans = ask(&format!(
                    "[{}/{}] which was higher? (1/2, or s if they felt the same) > ",
                    t + 1,
                    trials
                ))?;
                // Only a correct 1 or 2 counts; "same" (or anything else)
                // means the step wasn't felt.
                let ok = (ans == "1" && f1 > f2) || (ans == "2" && f2 > f1);
                right += ok as usize;
                let semis = 12.0 * ratio.log2();
                println!("  {} (step {:.1} semitones of vibration)", if ok { "right" } else { "not quite" }, semis);
                log.push(serde_json::json!({"low_hz": base, "ratio": ratio, "semitones": semis, "answer": ans, "right": ok}));
                // Two-down one-up staircase in ratio (converges near 71%).
                ratio = if ok { 1.0 + (ratio - 1.0) * 0.7 } else { 1.0 + (ratio - 1.0) * 1.4 };
                ratio = ratio.clamp(1.02, 2.0);
            }
        }
        _ => bail!("unknown test {kind}: name, same or pitch"),
    }
    println!("\n{right} of {trials} right");
    let dir = results_dir();
    std::fs::create_dir_all(&dir)?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let p = dir.join(format!("{kind}-{stamp}.json"));
    std::fs::write(&p, serde_json::to_string_pretty(&serde_json::json!({"test": kind, "gain": gain, "trials": log}))?)?;
    println!("saved {}", p.display());
    Ok(())
}

/// Play a buffer without printing the usual playback lines (they would
/// give the answer away and push the choices off screen).
fn play_quiet(c: &mut Coils, v: Vec<[f32; 2]>) -> Result<()> {
    c.quiet = true;
    let r = c.play("?", v);
    c.quiet = false;
    r
}

/// One 0.5 s melody-voice note at `f` Hz.
fn palette_note(f: f32) -> Vec<[f32; 2]> {
    let n = 24_000;
    (0..n)
        .map(|i| {
            let t = i as f32 / 48_000.0;
            let env = (t / 0.01).min(1.0) * ((0.5 - t) / 0.04).clamp(0.0, 1.0);
            let s = (std::f32::consts::TAU * f * t).sin() * env * 0.45;
            [s, s]
        })
        .collect()
}
