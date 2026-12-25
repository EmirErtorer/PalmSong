//! `doctor`: proves the hardware paths before any UI exists.
//!
//! Runs HID enumeration, battery and firmware reads, lightbar writes, a Core
//! Audio device survey, and haptic test signals through every path.

use anyhow::Result;
use clap::{Parser, Subcommand};
use controller::{Path, TriggerArg, audio_devices, blink, haptics, input, lightbar, motion, report, trigger};
use play_cmds::{PlayArgs, SongOpts, analyze, file_info, play};

mod bt_cmd;
mod bt_limits;
mod chart_cmds;
mod controller;
mod listen_cmd;
mod lyrics_cmds;
mod palette_cmd;
mod play_cmds;
mod song_cmds;
mod song_render;

#[derive(Parser)]
#[command(about = "Controller hardware checks")]
struct Cli {
    /// Stem separation model for Song mode: spleeter or htdemucs.
    #[arg(long, global = true, default_value = "spleeter")]
    model: String,
    #[command(subcommand)]
    cmd: Option<Cmd>,
}

#[derive(Subcommand)]
enum Cmd {
    /// Everything read-only: HID devices, controller status, audio devices.
    Report,
    /// Set the lightbar colour.
    Led { r: u8, g: u8, b: u8 },
    /// Checks for playing along with any sound on the Mac.
    Listen {
        #[command(subcommand)]
        action: listen_cmd::ListenCmd,
    },
    /// Cycle red, green, blue and the player LEDs (visible proof of HID writes).
    Blink,
    /// List Core Audio output devices with channel counts and rates.
    Audio,
    /// Play a haptic test signal.
    Haptics {
        /// left-pulse, right-pulse, sweep, beat-120, bass-loop or all
        #[arg(default_value = "all")]
        signal: String,
        #[arg(long, value_enum, default_value_t = Path::Audio)]
        path: Path,
        /// Output gain 0..1
        #[arg(long, default_value_t = 1.0)]
        gain: f32,
        /// Turn on the firmware haptic low-pass filter.
        #[arg(long)]
        lowpass: bool,
    },
    /// Set an adaptive trigger effect on both triggers.
    Trigger {
        #[arg(value_enum)]
        effect: TriggerArg,
        #[arg(default_value_t = 6)]
        strength: u8,
    },
    /// Print what the app draws of a prepared song (JSON).
    Picture { path: std::path::PathBuf },
    /// Decode an audio file and print what the engine sees.
    File { path: std::path::PathBuf },
    /// Run the pre-playback analysis on a file and print the summary.
    Analyze { paths: Vec<std::path::PathBuf> },
    /// Print what the Play along charts of songs are made of (prepared songs only).
    Chart {
        paths: Vec<std::path::PathBuf>,
        /// Draw the first song's charts over its stems instead.
        #[arg(long)]
        svg: Option<std::path::PathBuf>,
        #[arg(long, default_value_t = 60.0)]
        from: f64,
        #[arg(long, default_value_t = 14.0)]
        secs: f64,
        /// Only this part: drums, band, instruments or voice.
        #[arg(long, value_parser = chart_cmds::parts)]
        part: Option<engine::chart::Parts>,
    },
    /// Write a stretch of a prepared song as a WAV with a click on every Play along note, to hear
    /// whether the notes are in the song. Each button has its own click: L2 low, → and □ in the
    /// middle, R2 a burst of noise.
    Clicks {
        path: std::path::PathBuf,
        #[arg(long)]
        out: std::path::PathBuf,
        /// drums, band, instruments or voice
        #[arg(long, default_value = "drums", value_parser = chart_cmds::parts)]
        part: engine::chart::Parts,
        /// easy, medium, hard or expert
        #[arg(long, default_value = "hard", value_parser = chart_cmds::difficulty)]
        difficulty: engine::chart::Difficulty,
        #[arg(long, default_value_t = 60.0)]
        from: f64,
        /// Seconds to write (0 = to the end).
        #[arg(long, default_value_t = 40.0)]
        secs: f64,
    },
    /// Run a game session headless for a few seconds and print its events.
    Game {
        path: std::path::PathBuf,
        #[arg(long, default_value = "medium", value_parser = chart_cmds::difficulty)]
        difficulty: engine::chart::Difficulty,
        /// drums, band, instruments or voice
        #[arg(long, default_value = "drums", value_parser = chart_cmds::parts)]
        part: engine::chart::Parts,
        #[arg(long, default_value_t = 12.0)]
        secs: f32,
    },
    /// Play a file through the full engine (music + haptics) and log stats.
    Play(PlayArgs),
    /// Stem separation model: status, fetch (download and verify) or verify.
    Model {
        #[arg(default_value = "status")]
        action: String,
    },
    /// Split a file into drums, bass, other and vocals and write them as WAVs.
    Stems {
        path: std::path::PathBuf,
        #[arg(long, default_value = "stems-out")]
        out: std::path::PathBuf,
        #[arg(long, default_value_t = 0.0)]
        start: f64,
        /// Seconds to separate (0 = the whole file).
        #[arg(long, default_value_t = 0.0)]
        secs: f64,
        /// cpu (default) or coreml
        #[arg(long, default_value = "cpu")]
        backend: String,
    },
    /// Who sings which phrase: separates each song, makes its voice print
    /// and groups the sung phrases into voices (duets) or leaves them one.
    Voices {
        #[arg(num_args = 1..)]
        songs: Vec<std::path::PathBuf>,
        #[arg(long, default_value = "cpu")]
        backend: String,
    },
    /// The sound captions of every song in a cache folder (the app's by
    /// default), with how long finding them took: a check over many songs.
    Captions {
        /// Cache folder holding the analyses and song maps.
        dir: Option<std::path::PathBuf>,
        /// Print every caption, not only the totals.
        #[arg(long)]
        all: bool,
        /// Only these songs (audio files), each with its captions.
        #[arg(long, num_args = 1..)]
        songs: Vec<std::path::PathBuf>,
    },
    /// A song's lyrics with the times PalmSong gives them (plain lyrics are
    /// lined up with the singing, so the song map is built or loaded).
    Lyrics {
        path: std::path::PathBuf,
        #[arg(long, default_value = "cpu")]
        backend: String,
        /// Use this text or .lrc file instead of the song's own lyrics.
        #[arg(long)]
        text: Option<std::path::PathBuf>,
        /// Use the lyrics PalmSong wrote for it (from the song cache).
        #[arg(long)]
        written: bool,
    },
    /// Write a song's lyrics with Whisper from its voice stem, and time it. Downloads the model
    /// first if it's missing, without asking.
    WriteLyrics {
        path: std::path::PathBuf,
        /// Whisper model: turbo (574 MB) or small (190 MB)
        #[arg(long, default_value = "turbo")]
        whisper: String,
        #[arg(long, default_value = "cpu")]
        backend: String,
        /// Write on the processor, also when there's a graphics card
        #[arg(long)]
        processor: bool,
        /// Write on the graphics card, also when it's slower
        #[arg(long)]
        card: bool,
    },
    /// Translate a song's lyrics (or a text / .lrc file) and time it. Downloads the models first
    /// if they're missing, without asking.
    Translate {
        path: std::path::PathBuf,
        /// Language code, for example es, tr, en
        #[arg(long)]
        to: String,
        /// Also download the model for songs sung in this language (direct
        /// to English), for example tr
        #[arg(long)]
        from: Option<String>,
    },
    /// What a haptic photo is drawn from, as JSON: the melody notes, the
    /// bass swell, drum hits, stem activity and drops.
    PhotoData {
        path: std::path::PathBuf,
        #[arg(long)]
        out: std::path::PathBuf,
        #[arg(long, default_value = "cpu")]
        backend: String,
    },
    /// Build (or load) the song map: melody, drum hits, bass stem, activity.
    Song {
        path: std::path::PathBuf,
        #[arg(long, default_value = "cpu")]
        backend: String,
        /// Ignore the cache and build again.
        #[arg(long)]
        rebuild: bool,
        /// Text plot of the melody from this time (s).
        #[arg(long, default_value_t = 30.0)]
        plot_from: f64,
        /// Seconds to plot (0 = no plot).
        #[arg(long, default_value_t = 12.0)]
        plot_secs: f64,
        /// Write notes, plots and haptic renders to this folder.
        #[arg(long)]
        export: Option<std::path::PathBuf>,
        /// How the renders feel.
        #[command(flatten)]
        song: SongOpts,
    },
    /// The tactile palette: list, play <name|group|all>, render <folder>, or
    /// test name|same|pitch (interactive, needs the controller).
    Palette {
        #[arg(default_value = "list")]
        action: String,
        /// Sensation, group, folder or test kind, depending on the action.
        arg: Option<String>,
        #[arg(long, default_value_t = 12)]
        trials: usize,
        #[arg(long, default_value_t = 1.0)]
        gain: f32,
    },
    /// Track the melody of an audio file (a vocal stem) and write it as CSV.
    Melody {
        path: std::path::PathBuf,
        #[arg(long, default_value = "melody.csv")]
        out: std::path::PathBuf,
    },
    /// Print the motion sensors (calibrated gyro in deg/s, accelerometer
    /// in g) ten times a second.
    Motion {
        #[arg(long, default_value_t = 5.0)]
        secs: f32,
    },
    /// Vibration over Bluetooth: check (measure), feel, or plan (no controller).
    Bt {
        #[command(subcommand)]
        action: bt_cmd::BtCmd,
    },
    /// Print input reports (buttons, triggers, battery) for a few seconds.
    Input {
        #[arg(long, default_value_t = 5.0)]
        secs: f32,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    song_cmds::choose_model(&cli.model)?;
    match cli.cmd.unwrap_or(Cmd::Report) {
        Cmd::Report => report(),
        Cmd::Led { r, g, b } => lightbar(r, g, b),
        Cmd::Blink => blink(),
        Cmd::Listen { action } => listen_cmd::run(action),
        Cmd::Audio => audio_devices(true).map(|_| ()),
        Cmd::Haptics { signal, path, gain, lowpass } => haptics(&signal, path, gain, lowpass),
        Cmd::Trigger { effect, strength } => trigger(effect, strength),
        Cmd::Bt { action } => bt_cmd::run(action),
        Cmd::Input { secs } => input(secs),
        Cmd::Motion { secs } => motion(secs),
        Cmd::Model { action } => song_cmds::model(&action),
        Cmd::Palette { action, arg, trials, gain } => palette_cmd::run(&action, arg.as_deref(), trials, gain),
        Cmd::Melody { path, out } => song_cmds::melody_cmd(&path, &out),
        Cmd::Stems { path, out, start, secs, backend } => song_cmds::stems_cmd(&path, &out, start, secs, &backend),
        Cmd::WriteLyrics { path, whisper, backend, processor, card } => {
            use engine::song::card::RunOn;
            let on = if processor { RunOn::Processor } else if card { RunOn::Card } else { RunOn::Auto };
            lyrics_cmds::write_lyrics_cmd(&path, &whisper, &backend, on)
        },
        Cmd::Translate { path, to, from } => lyrics_cmds::translate_cmd(&path, &to, from.as_deref()),
        Cmd::PhotoData { path, out, backend } => song_cmds::photo_data_cmd(&path, &out, &backend),
        Cmd::Voices { songs, backend } => lyrics_cmds::voices_cmd(&songs, &backend),
        Cmd::Captions { dir, all, songs } => lyrics_cmds::captions_cmd(dir, all, &songs),
        Cmd::Lyrics { path, backend, text, written } => {
            lyrics_cmds::lyrics_cmd(&path, &backend, text.as_deref(), written)
        }
        Cmd::Song { path, backend, rebuild, plot_from, plot_secs, export, song } => {
            let mut sp = engine::feel::SongParams::default();
            song.apply(&mut sp);
            song_cmds::song_cmd(&path, &backend, rebuild, plot_from, plot_secs, export.as_deref(), sp)
        }
        Cmd::File { path } => file_info(&path),
        Cmd::Play(args) => play(&args),
        Cmd::Picture { path } => chart_cmds::score(&path),
        Cmd::Chart { paths, svg, from, secs, part } => chart_cmds::chart(&paths, svg.as_deref(), from, secs, part),
        Cmd::Clicks { path, out, part, difficulty, from, secs } => {
            chart_cmds::clicks(&path, &out, part, difficulty, from, secs)
        },
        Cmd::Game { path, difficulty, part, secs } => chart_cmds::game(&path, difficulty, part, secs),
        Cmd::Analyze { paths } => {
            for p in paths {
                analyze(&p)?;
            }
            Ok(())
        }
    }
}
