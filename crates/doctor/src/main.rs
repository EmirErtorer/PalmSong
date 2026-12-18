//! `doctor`: proves the hardware paths before any UI exists.
//!
//! Runs HID enumeration, battery and firmware reads, lightbar writes, a Core
//! Audio device survey, and haptic test signals through every path.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use clap::{Parser, Subcommand, ValueEnum};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use dualsense::{HidApi, OutputState, Transport, UsbHid, VibrationMode, triggers};
use engine::testsignals::{RATE, TestSignal};

mod bt_cmd;
mod bt_limits;
mod chart_cmds;
mod listen_cmd;
mod palette_cmd;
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
    },
    /// Run a game session headless for a few seconds and print its events.
    Game {
        path: std::path::PathBuf,
        #[arg(long, default_value = "medium")]
        difficulty: String,
        #[arg(long, default_value_t = 12.0)]
        secs: f32,
    },
    /// Play a file through the full engine (music + haptics) and log stats.
    Play {
        path: std::path::PathBuf,
        #[arg(long, default_value_t = 15.0)]
        secs: f32,
        #[arg(long, default_value_t = 0.0)]
        start: f64,
        /// subwoofer, beat, hybrid or song
        #[arg(long, default_value = "subwoofer")]
        mode: String,
        /// Song mode: right or left (the hand that carries the melody)
        #[arg(long, default_value = "right")]
        melody_hand: String,
        /// Song mode: all, voice, instrument, bass or drums
        #[arg(long, default_value = "all")]
        focus: String,
        /// Song mode: add hi-hats and more bass in the melody hand
        #[arg(long)]
        rich: bool,
        /// Haptics timing offset in ms (negative = earlier, to make up for
        /// controller latency).
        #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
        offset_ms: f32,
        /// Song mode: don't build the song map first; let the engine build it
        /// in the background (as the app does) and play like Hybrid meanwhile.
        #[arg(long)]
        no_prebuild: bool,
        /// punchy, deep, rumble or clean
        #[arg(long, default_value = "punchy")]
        preset: String,
        #[arg(long, default_value_t = 0.35)]
        volume: f32,
        /// audio, rumble or off
        #[arg(long, default_value = "audio")]
        path_mode: String,
    },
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
    /// Write a song's lyrics with Whisper from its voice stem, and time it.
    /// Downloads the model first if it isn't there (asks nothing: only run
    /// it when that's fine).
    WriteLyrics {
        path: std::path::PathBuf,
        /// Whisper model: turbo (574 MB) or small (190 MB)
        #[arg(long, default_value = "turbo")]
        whisper: String,
        #[arg(long, default_value = "cpu")]
        backend: String,
    },
    /// Translate a song's lyrics (or a text / .lrc file) and time it.
    /// Downloads the models first if they aren't there (asks nothing: only
    /// run it when that's fine).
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
        /// Song mode for the renders: right or left
        #[arg(long, default_value = "right")]
        melody_hand: String,
        /// Song mode for the renders: all, voice, instrument, bass or drums
        #[arg(long, default_value = "all")]
        focus: String,
        #[arg(long)]
        rich: bool,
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

#[derive(Clone, Copy, ValueEnum, PartialEq, Eq, Debug)]
pub(crate) enum Path {
    /// Core Audio 4-channel device, haptics on channels 3/4.
    Audio,
    /// Classic rumble emulation through HID output reports.
    Rumble,
    /// Channels 1/2 of the controller device (speaker/headset): diagnostic only.
    Front,
}

#[derive(Clone, Copy, ValueEnum, Debug)]
enum TriggerArg {
    Off,
    Feedback,
    Vibration,
    Weapon,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    song_cmds::choose_model(&cli.model)?;
    match cli.cmd.unwrap_or(Cmd::Report) {
        Cmd::Report => report(),
        Cmd::Led { r, g, b } => with_controller(|c| {
            prepare_lightbar(c)?;
            c.send(&OutputState {
                lightbar: Some((r, g, b)),
                ..Default::default()
            })?;
            println!("lightbar set to {r},{g},{b}");
            Ok(())
        }),
        Cmd::Blink => blink(),
        Cmd::Listen { action } => listen_cmd::run(action),
        Cmd::Audio => {
            audio_report()?;
            Ok(())
        }
        Cmd::Haptics {
            signal,
            path,
            gain,
            lowpass,
        } => haptics(&signal, path, gain, lowpass),
        Cmd::Trigger { effect, strength } => with_controller(|c| {
            let e = match effect {
                TriggerArg::Off => triggers::off(),
                TriggerArg::Feedback => triggers::feedback(2, strength),
                TriggerArg::Vibration => triggers::vibration(2, strength, 30),
                TriggerArg::Weapon => triggers::weapon(3, 6, strength),
            };
            c.send(&OutputState {
                left_trigger: Some(e),
                right_trigger: Some(e),
                ..Default::default()
            })?;
            println!(
                "triggers: {effect:?} (mode 0x{:02x}, params {:02x?})",
                e.mode, e.params
            );
            Ok(())
        }),
        Cmd::Bt { action } => bt_cmd::run(action),
        Cmd::Input { secs } => input(secs),
        Cmd::Motion { secs } => motion(secs),
        Cmd::Model { action } => song_cmds::model(&action),
        Cmd::Palette {
            action,
            arg,
            trials,
            gain,
        } => palette_cmd::run(&action, arg.as_deref(), trials, gain),
        Cmd::Melody { path, out } => song_cmds::melody_cmd(&path, &out),
        Cmd::Stems {
            path,
            out,
            start,
            secs,
            backend,
        } => song_cmds::stems_cmd(&path, &out, start, secs, &backend),
        Cmd::WriteLyrics { path, whisper, backend } => song_cmds::write_lyrics_cmd(&path, &whisper, &backend),
        Cmd::Translate { path, to, from } => song_cmds::translate_cmd(&path, &to, from.as_deref()),
        Cmd::PhotoData { path, out, backend } => song_cmds::photo_data_cmd(&path, &out, &backend),
        Cmd::Voices { songs, backend } => song_cmds::voices_cmd(&songs, &backend),
        Cmd::Captions { dir, all, songs } => song_cmds::captions_cmd(dir, all, &songs),
        Cmd::Lyrics { path, backend, text, written } => song_cmds::lyrics_cmd(&path, &backend, text.as_deref(), written),
        Cmd::Song {
            path,
            backend,
            rebuild,
            plot_from,
            plot_secs,
            export,
            melody_hand,
            focus,
            rich,
        } => {
            let mut sp = engine::feel::SongParams::default();
            SongOpts {
                melody_hand,
                focus,
                rich,
                offset_ms: 0.0,
            }
            .apply(&mut sp);
            song_cmds::song_cmd(&path, &backend, rebuild, plot_from, plot_secs, export.as_deref(), sp)
        }
        Cmd::File { path } => file_info(&path),
        Cmd::Play {
            path,
            secs,
            start,
            mode,
            melody_hand,
            focus,
            rich,
            no_prebuild,
            offset_ms,
            preset,
            volume,
            path_mode,
        } => {
            let song = SongOpts {
                melody_hand,
                focus,
                rich,
                offset_ms,
            };
            play(&path, secs, start, &mode, &song, !no_prebuild, &preset, volume, &path_mode)
        }
        Cmd::Chart { paths, svg, from, secs } => chart_cmds::chart(&paths, svg.as_deref(), from, secs),
        Cmd::Game {
            path,
            difficulty,
            secs,
        } => chart_cmds::game(&path, &difficulty, secs),
        Cmd::Analyze { paths } => {
            for p in paths {
                analyze(&p)?;
            }
            Ok(())
        }
    }
}

pub struct SongOpts {
    pub melody_hand: String,
    pub focus: String,
    pub rich: bool,
    pub offset_ms: f32,
}

impl SongOpts {
    pub fn apply(&self, p: &mut engine::feel::SongParams) {
        use engine::feel::{Focus, Hand};
        p.melody_hand = match self.melody_hand.as_str() {
            "left" => Hand::Left,
            "both" => Hand::Both,
            _ => Hand::Right,
        };
        p.focus = match self.focus.as_str() {
            "voice" => Focus::Voice,
            "bass" => Focus::Bass,
            "drums" => Focus::Drums,
            "instrument" => Focus::Instrument,
            _ => Focus::All,
        };
        p.rich = self.rich;
    }
}

#[allow(clippy::too_many_arguments)]
fn play(
    path: &std::path::Path,
    secs: f32,
    start: f64,
    mode: &str,
    song: &SongOpts,
    prebuild: bool,
    preset: &str,
    volume: f32,
    path_mode: &str,
) -> Result<()> {
    use engine::device::{DeviceCmd, HapticsPath};
    use engine::feel::{FeelMode, Preset};
    if mode == "song" && prebuild {
        // Build the song map first (cached), so Song mode is complete from
        // the first second.
        let m = song_cmds::song_map(path, "cpu", false)?;
        println!(
            "song map: voice sings {:.0}% ({} notes), {} drum hits",
            m.melody.voiced_fraction() * 100.0,
            m.melody.notes.len(),
            m.drums.len()
        );
    }
    let cache = song_cmds::cache_dir();
    let eng = engine::Engine::new(cache)?;
    let hp = match path_mode {
        "rumble" => HapticsPath::Rumble,
        "off" => HapticsPath::Off,
        _ => HapticsPath::Audio,
    };
    eng.device_cmd(DeviceCmd::SetPath(hp));
    let mut p = eng.params();
    p.mode = match mode {
        "beat" => FeelMode::Beat,
        "hybrid" => FeelMode::Hybrid,
        "song" => FeelMode::Song,
        _ => FeelMode::Subwoofer,
    };
    song.apply(&mut p.song);
    p.sub = match preset {
        "deep" => Preset::Deep,
        "rumble" => Preset::Rumble,
        "clean" => Preset::Clean,
        _ => Preset::Punchy,
    }
    .params();
    eng.set_params(p);
    eng.set_volume(volume);
    eng.set_offset_ms(song.offset_ms);
    let tracks = engine::library::scan_file(path, &std::env::temp_dir());
    println!("track: {} ({:?})", tracks[0].title, tracks[0].error);
    // Give the controller thread a moment to connect and open its stream.
    std::thread::sleep(Duration::from_millis(2500));
    eng.set_queue(tracks, Some(0));
    if start > 0.0 {
        std::thread::sleep(Duration::from_millis(300));
        eng.seek(start);
    }
    let t0 = Instant::now();
    let mut worst_sync = 0.0f32;
    while t0.elapsed().as_secs_f32() < secs {
        std::thread::sleep(Duration::from_millis(1000));
        let s = eng.status();
        let d = eng.device_status();
        let m = eng.meters();
        if t0.elapsed().as_secs_f32() > 3.0 {
            worst_sync = worst_sync.max(s.stats.sync_error_ms.abs());
        }
        println!(
            "{:5.1}s {:?} pos {:6.2}/{:.0} | underruns music {} haptic {} | sync {:+.2} ms drift {:+.0} ppm resyncs {} | ctrl {} stream {} batt {:?} | out L{:.2} R{:.2} sub {:.2} kick {:.2} voice {:.2} | AG {:+.1} dB lim {:.1} dB | {}{}",
            t0.elapsed().as_secs_f32(),
            s.state,
            s.position,
            s.duration,
            s.stats.music_underruns,
            s.stats.haptic_underruns,
            s.stats.sync_error_ms,
            s.stats.drift_ppm,
            s.stats.resyncs,
            d.connected,
            d.haptic_stream,
            d.battery,
            m.out_l,
            m.out_r,
            m.sub,
            m.kick,
            eng.player.shared.meters.voice.get(),
            m.auto_gain_db,
            m.limiter_db,
            s.analysis
                .map(|a| format!("{:.1} BPM", a.tempo))
                .unwrap_or("analysing".into()),
            match (&s.song, s.song_building) {
                (Some(_), _) => " | song map ready",
                (None, true) => " | building song map",
                _ => "",
            }
        );
    }
    let s = eng.status();
    println!(
        "summary: music underruns {}, haptic underruns {}, worst sync error after lock {:.2} ms, music device {:?} @ {} Hz, controller stream {}",
        s.stats.music_underruns,
        s.stats.haptic_underruns,
        worst_sync,
        s.stats.music_device,
        s.stats.music_rate,
        s.stats.controller_stream
    );
    eng.player.stop();
    std::thread::sleep(Duration::from_millis(300));
    Ok(())
}

fn analyze(path: &std::path::Path) -> Result<()> {
    use engine::analysis::{HAT, KICK, SNARE};
    let t0 = Instant::now();
    let a = engine::analysis::analyze_file(path, |_| {})?;
    let count = |k: u8| a.onsets.iter().filter(|o| o.is(k)).count();
    println!(
        "{}\n  {:.1}s analysed in {:.0} ms | tempo {:.1} BPM | {} beats | {} onsets (kick {}, snare {}, hat {}) | bass loudness {:.3} | loudness {:.3} | drops {:?} | {} sections",
        path.file_name().unwrap_or_default().to_string_lossy(),
        a.duration,
        t0.elapsed().as_secs_f64() * 1000.0,
        a.tempo,
        a.beats.len(),
        a.onsets.len(),
        count(KICK),
        count(SNARE),
        count(HAT),
        a.bass_loudness,
        a.loudness,
        a.drops
            .iter()
            .map(|d| (d * 10.0).round() / 10.0)
            .collect::<Vec<_>>(),
        a.sections.len()
    );
    Ok(())
}

fn file_info(path: &std::path::Path) -> Result<()> {
    let t0 = Instant::now();
    let mut d = engine::decode::FileDecoder::open(path)?;
    println!("{:#?}", d.info);
    println!("{:#?}", d.tags);
    println!("downmix music {:?}", d.downmix.music);
    println!("downmix haptic {:?}", d.downmix.haptic);
    if let Some(c) = &d.cover {
        println!("cover: {} ({} bytes)", c.mime, c.data.len());
    }
    for c in &d.chapters {
        println!("chapter {:8.3}..{:?} {:?}", c.start, c.end, c.title);
    }
    let (mut m, mut h) = (Vec::new(), Vec::new());
    let mut frames = 0u64;
    let mut peak = 0.0f32;
    while let Some(n) = d.next_stereo(&mut m, &mut h)? {
        frames += n as u64;
        peak = m.iter().fold(peak, |p, &x| p.max(x.abs()));
    }
    println!(
        "decoded {frames} frames ({:.3}s) peak {peak:.3} in {:.0} ms, {} damaged packets skipped",
        frames as f64 / d.info.sample_rate as f64,
        t0.elapsed().as_secs_f64() * 1000.0,
        d.damaged_packets()
    );
    Ok(())
}

fn with_controller(f: impl FnOnce(&mut UsbHid) -> Result<()>) -> Result<()> {
    let api = HidApi::new().context("hidapi init")?;
    let mut c = UsbHid::open_first(&api).context("open controller")?;
    f(&mut c)
}

/// USB starts with the lightbar off; fade out the firmware default so our
/// colour takes over (Linux `dualsense_reset_leds`).
fn prepare_lightbar(c: &mut UsbHid) -> Result<()> {
    c.send(&OutputState {
        lightbar_setup_fade_out: true,
        ..Default::default()
    })?;
    std::thread::sleep(Duration::from_millis(20));
    Ok(())
}

fn report() -> Result<()> {
    println!("== HID ==");
    let api = HidApi::new().context("hidapi init")?;
    let list = dualsense::enumerate(&api);
    if list.is_empty() {
        println!("no DualSense found over HID (check the cable is a data cable)");
    }
    for c in &list {
        println!(
            "found {} pid=0x{:04x} link={:?} interface={} serial={:?} path={}",
            c.product.as_deref().unwrap_or("?"),
            c.product_id,
            c.link,
            c.interface,
            c.serial,
            c.path
        );
    }
    if let Some(info) = list.iter().find(|c| c.link == dualsense::Link::Usb) {
        match UsbHid::open(&api, info) {
            Ok(mut c) => {
                match c.firmware() {
                    Ok(fw) => {
                        println!(
                            "firmware: built {} {} hw=0x{:08x} fw=0x{:08x} update=0x{:04x} rumble_v2={}",
                            fw.build_date,
                            fw.build_time,
                            fw.hardware,
                            fw.firmware_version,
                            fw.update_version,
                            fw.rumble_v2()
                        );
                        match c.body_colour(&fw) {
                            Some(col) => println!("body colour: {} (code {})", col.name.unwrap_or("unknown"), col.code),
                            None => println!("body colour: not reported (older firmware?)"),
                        }
                    }
                    Err(e) => println!("firmware read failed: {e}"),
                }
                match c.mac() {
                    Ok(m) => println!("bluetooth address: {m}"),
                    Err(e) => println!("pairing info read failed: {e}"),
                }
                let mut got = false;
                let t0 = Instant::now();
                while t0.elapsed() < Duration::from_millis(500) {
                    if let Some(s) = c.read(100)? {
                        println!(
                            "battery: {}% {:?}, usb_data={}, headphones={}, mic={}",
                            s.battery_percent, s.charge, s.usb_data, s.headphones, s.mic_plugged
                        );
                        got = true;
                        break;
                    }
                }
                if !got {
                    println!(
                        "no input report within 500 ms (Input Monitoring permission may be needed)"
                    );
                }
            }
            Err(e) => println!("open failed: {e}"),
        }
    }
    println!();
    audio_report()?;
    Ok(())
}

pub(crate) struct AudioDev {
    device: cpal::Device,
    name: String,
    max_channels: u16,
}

pub(crate) fn audio_report() -> Result<Vec<AudioDev>> {
    audio_devices(true)
}

/// Core Audio output devices, optionally printed as a report.
pub(crate) fn audio_devices(print: bool) -> Result<Vec<AudioDev>> {
    if print {
        println!("== Core Audio outputs ==");
    }
    let host = cpal::default_host();
    let default_name = host
        .default_output_device()
        .and_then(|d| d.description().ok())
        .map(|d| d.name().to_string());
    let mut out = Vec::new();
    for d in host.output_devices()? {
        let name = d
            .description()
            .map(|x| x.name().to_string())
            .unwrap_or_else(|_| "?".into());
        let mut max_channels = 0;
        let mut lines = Vec::new();
        if let Ok(cfgs) = d.supported_output_configs() {
            for c in cfgs {
                max_channels = max_channels.max(c.channels());
                lines.push(format!(
                    "{}ch {}-{} Hz {:?}",
                    c.channels(),
                    c.min_sample_rate(),
                    c.max_sample_rate(),
                    c.sample_format()
                ));
            }
        }
        lines.dedup();
        let mark = if Some(&name) == default_name.as_ref() {
            " (default)"
        } else {
            ""
        };
        if print {
            println!("- {name}{mark}: max {max_channels} ch");
        }
        for l in &lines {
            if print {
                println!("    {l}");
            }
        }
        out.push(AudioDev {
            device: d,
            name,
            max_channels,
        });
    }
    Ok(out)
}

pub(crate) fn is_controller_audio(name: &str) -> bool {
    let n = name.to_lowercase();
    n.contains("dualsense") || n.contains("wireless controller")
}

fn blink() -> Result<()> {
    with_controller(|c| {
        prepare_lightbar(c)?;
        let steps: [(u8, u8, u8, u8); 4] = [
            (255, 0, 0, 0b00100),
            (0, 255, 0, 0b01010),
            (0, 0, 255, 0b10101),
            (255, 0, 255, 0b11111),
        ];
        for (r, g, b, leds) in steps {
            c.send(&OutputState {
                lightbar: Some((r, g, b)),
                player_leds: Some(leds),
                ..Default::default()
            })?;
            println!("lightbar {r},{g},{b} leds {leds:05b}");
            std::thread::sleep(Duration::from_millis(600));
        }
        Ok(())
    })
}

fn motion(secs: f32) -> Result<()> {
    with_controller(|c| {
        let cal = c.motion_calibration();
        println!("calibration: {cal:?}");
        let t0 = Instant::now();
        let mut last = Instant::now() - Duration::from_secs(1);
        while t0.elapsed().as_secs_f32() < secs {
            if let Some(s) = c.read(50)?
                && last.elapsed() > Duration::from_millis(100)
            {
                last = Instant::now();
                let g = cal.gyro_dps(s.gyro);
                let a = cal.accel_g(s.accel);
                let mag = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
                println!(
                    "{:5.1}s gyro {:+7.1} {:+7.1} {:+7.1} deg/s | accel {:+5.2} {:+5.2} {:+5.2} g (|a| {:.2}) | raw g {:?} a {:?}",
                    t0.elapsed().as_secs_f32(),
                    g[0], g[1], g[2], a[0], a[1], a[2], mag, s.gyro, s.accel
                );
            }
        }
        Ok(())
    })
}

fn input(secs: f32) -> Result<()> {
    with_controller(|c| {
        let t0 = Instant::now();
        let mut n = 0u32;
        let mut last = None;
        while t0.elapsed().as_secs_f32() < secs {
            if let Some(s) = c.read(50)? {
                n += 1;
                let key = (s.buttons, s.l2 / 16, s.r2 / 16);
                if last != Some(key) {
                    println!(
                        "{:7.3}s buttons={:#06x} hat={} L2={:3} R2={:3} battery={}%",
                        t0.elapsed().as_secs_f32(),
                        s.buttons.mask(),
                        s.buttons.hat,
                        s.l2,
                        s.r2,
                        s.battery_percent
                    );
                    last = Some(key);
                }
            }
        }
        println!("{n} input reports in {secs}s ({:.0} Hz)", n as f32 / secs);
        Ok(())
    })
}

fn haptics(signal: &str, path: Path, gain: f32, lowpass: bool) -> Result<()> {
    let signals: Vec<TestSignal> = if signal == "all" {
        TestSignal::ALL.to_vec()
    } else {
        vec![TestSignal::from_name(signal).ok_or_else(|| anyhow!("unknown signal {signal}"))?]
    };
    let api = HidApi::new().context("hidapi init")?;
    let mut hid = UsbHid::open_first(&api).context("open controller over USB HID")?;
    let fw = hid.firmware().ok();
    let v2 = fw.as_ref().map(|f| f.rumble_v2()).unwrap_or(true);
    prepare_lightbar(&mut hid)?;

    match path {
        Path::Audio | Path::Front => {
            let devs = audio_report()?;
            let dev = devs
                .into_iter()
                .find(|d| is_controller_audio(&d.name))
                .ok_or_else(|| anyhow!("controller audio device not found in Core Audio"))?;
            println!(
                "\nusing audio device '{}' ({} ch max)",
                dev.name, dev.max_channels
            );
            if path == Path::Audio && dev.max_channels < 4 {
                bail!(
                    "device exposes {} channels; haptics need channels 3/4",
                    dev.max_channels
                );
            }
            let mut on = OutputState::audio_haptics();
            on.haptic_low_pass = Some(lowpass);
            on.lightbar = Some((120, 0, 255));
            hid.send(&on)?;
            println!(
                "HID: audio haptics enabled (rumble bits clear, haptics powered, lowpass={lowpass})"
            );
            for s in signals {
                play_audio(&dev, s, path, gain, &mut hid, &on)?;
            }
        }
        Path::Rumble => {
            for s in signals {
                play_rumble(&mut hid, s, gain, v2)?;
            }
            hid.send(&OutputState::audio_haptics())?;
        }
    }
    hid.send(&OutputState {
        lightbar: Some((0, 40, 120)),
        ..Default::default()
    })?;
    Ok(())
}

fn play_audio(
    dev: &AudioDev,
    signal: TestSignal,
    path: Path,
    gain: f32,
    hid: &mut UsbHid,
    on: &OutputState,
) -> Result<()> {
    play_samples(dev, signal.render(), signal.name(), path, gain, hid, on, false)
}

/// Play a stereo buffer (48 kHz, left coil, right coil) on the controller
/// and wait until it's done.
#[allow(clippy::too_many_arguments)]
pub(crate) fn play_samples(
    dev: &AudioDev,
    samples: Vec<[f32; 2]>,
    name: &str,
    path: Path,
    gain: f32,
    hid: &mut UsbHid,
    on: &OutputState,
    quiet: bool,
) -> Result<()> {
    let samples = Arc::new(samples);
    let channels = if path == Path::Audio {
        dev.max_channels
    } else {
        2
    };
    let cfg = cpal::StreamConfig {
        channels,
        sample_rate: RATE,
        buffer_size: cpal::BufferSize::Default,
    };
    let (lc, rc) = if path == Path::Audio { (2, 3) } else { (0, 1) };
    let pos = Arc::new(AtomicUsize::new(0));
    let done = Arc::new(AtomicBool::new(false));
    let callbacks = Arc::new(AtomicUsize::new(0));
    let (s2, p2, d2, c2) = (
        samples.clone(),
        pos.clone(),
        done.clone(),
        callbacks.clone(),
    );
    let ch = channels as usize;
    let stream = dev.device.build_output_stream::<f32, _, _>(
        cfg,
        move |data: &mut [f32], _info: &cpal::OutputCallbackInfo| {
            c2.fetch_add(1, Ordering::Relaxed);
            let mut p = p2.load(Ordering::Relaxed);
            for frame in data.chunks_mut(ch) {
                frame.fill(0.0);
                if let Some(s) = s2.get(p) {
                    frame[lc] = s[0] * gain;
                    frame[rc] = s[1] * gain;
                    p += 1;
                } else {
                    d2.store(true, Ordering::Relaxed);
                }
            }
            p2.store(p, Ordering::Relaxed);
        },
        |e| eprintln!("stream error: {e}"),
        None,
    )?;
    stream.play()?;
    if !quiet {
        println!(
            "playing {} ({:.1}s) on channels {}/{}",
            name,
            samples.len() as f32 / RATE as f32,
            lc + 1,
            rc + 1
        );
    }
    let t0 = Instant::now();
    let mut last_assert = Instant::now();
    while !done.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(50));
        if last_assert.elapsed() > Duration::from_secs(1) {
            hid.send(on)?;
            last_assert = Instant::now();
        }
        if t0.elapsed() > Duration::from_secs(30) {
            bail!("playback stalled");
        }
    }
    std::thread::sleep(Duration::from_millis(150));
    drop(stream);
    if !quiet {
        println!(
            "  done: {} frames in {:.2}s, {} callbacks",
            pos.load(Ordering::Relaxed),
            t0.elapsed().as_secs_f32(),
            callbacks.load(Ordering::Relaxed)
        );
    }
    Ok(())
}

/// Envelope of the test signal sent as rumble motor values at 100 Hz.
fn play_rumble(hid: &mut UsbHid, signal: TestSignal, gain: f32, v2: bool) -> Result<()> {
    let samples = signal.render();
    let hop = (RATE / 100) as usize;
    println!(
        "rumble {} ({:.1}s) at 100 Hz, v2={v2}",
        signal.name(),
        samples.len() as f32 / RATE as f32
    );
    let t0 = Instant::now();
    for (i, block) in samples.chunks(hop).enumerate() {
        let rms =
            |c: usize| (block.iter().map(|f| f[c] * f[c]).sum::<f32>() / block.len() as f32).sqrt();
        let to_motor = |x: f32| ((x * 1.414 * gain).clamp(0.0, 1.0) * 255.0) as u8;
        hid.send(&OutputState {
            vibration: Some(VibrationMode::Rumble {
                left: to_motor(rms(0)),
                right: to_motor(rms(1)),
                v2,
            }),
            ..Default::default()
        })?;
        let due = Duration::from_millis(10 * (i as u64 + 1));
        if let Some(wait) = due.checked_sub(t0.elapsed()) {
            std::thread::sleep(wait);
        }
    }
    hid.send(&OutputState {
        vibration: Some(VibrationMode::Rumble {
            left: 0,
            right: 0,
            v2,
        }),
        ..Default::default()
    })?;
    Ok(())
}
