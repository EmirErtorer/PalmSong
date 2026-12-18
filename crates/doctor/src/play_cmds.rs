//! Songs through the engine: what it decodes, finds and plays.

use std::time::{Duration, Instant};

use anyhow::Result;

use crate::song_cmds;

/// How Song mode plays.
#[derive(clap::Args)]
pub struct SongOpts {
    /// Song mode: right or left (the hand that carries the melody)
    #[arg(long, default_value = "right")]
    pub melody_hand: String,
    /// Song mode: all, voice, instrument, bass or drums
    #[arg(long, default_value = "all")]
    pub focus: String,
    /// Song mode: add hi-hats and more bass in the melody hand
    #[arg(long)]
    pub rich: bool,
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

/// What `play` takes.
#[derive(clap::Args)]
pub struct PlayArgs {
    pub path: std::path::PathBuf,
    #[arg(long, default_value_t = 15.0)]
    pub secs: f32,
    #[arg(long, default_value_t = 0.0)]
    pub start: f64,
    /// subwoofer, beat, hybrid or song
    #[arg(long, default_value = "subwoofer")]
    pub mode: String,
    #[command(flatten)]
    pub song: SongOpts,
    /// Haptics timing offset in ms (negative = earlier, to make up for
    /// controller latency).
    #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
    pub offset_ms: f32,
    /// Song mode: don't build the song map first; let the engine build it
    /// in the background (as the app does) and play like Hybrid meanwhile.
    #[arg(long)]
    pub no_prebuild: bool,
    /// punchy, deep, rumble or clean
    #[arg(long, default_value = "punchy")]
    pub preset: String,
    #[arg(long, default_value_t = 0.35)]
    pub volume: f32,
    /// audio, rumble or off
    #[arg(long, default_value = "audio")]
    pub path_mode: String,
}

pub fn play(a: &PlayArgs) -> Result<()> {
    use engine::device::{DeviceCmd, HapticsPath};
    use engine::feel::{FeelMode, Preset};
    if a.mode == "song" && !a.no_prebuild {
        // Build the song map first (cached), so Song mode is complete from
        // the first second.
        let m = song_cmds::song_map(&a.path, "cpu", false)?;
        println!(
            "song map: voice sings {:.0}% ({} notes), {} drum hits",
            m.melody.voiced_fraction() * 100.0,
            m.melody.notes.len(),
            m.drums.len()
        );
    }
    let cache = song_cmds::cache_dir();
    let eng = engine::Engine::new(cache)?;
    let hp = match a.path_mode.as_str() {
        "rumble" => HapticsPath::Rumble,
        "off" => HapticsPath::Off,
        _ => HapticsPath::Audio,
    };
    eng.device_cmd(DeviceCmd::SetPath(hp));
    let mut p = eng.params();
    p.mode = match a.mode.as_str() {
        "beat" => FeelMode::Beat,
        "hybrid" => FeelMode::Hybrid,
        "song" => FeelMode::Song,
        _ => FeelMode::Subwoofer,
    };
    a.song.apply(&mut p.song);
    p.sub = match a.preset.as_str() {
        "deep" => Preset::Deep,
        "rumble" => Preset::Rumble,
        "clean" => Preset::Clean,
        _ => Preset::Punchy,
    }
    .params();
    eng.set_params(p);
    eng.set_volume(a.volume);
    eng.set_offset_ms(a.offset_ms);
    let tracks = engine::library::scan_file(&a.path, &std::env::temp_dir());
    println!("track: {} ({:?})", tracks[0].title, tracks[0].error);
    // Give the controller thread a moment to connect and open its stream.
    std::thread::sleep(Duration::from_millis(2500));
    eng.set_queue(tracks, Some(0));
    if a.start > 0.0 {
        std::thread::sleep(Duration::from_millis(300));
        eng.seek(a.start);
    }
    let t0 = Instant::now();
    let mut worst_sync = 0.0f32;
    while t0.elapsed().as_secs_f32() < a.secs {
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
            s.analysis.map(|a| format!("{:.1} BPM", a.tempo)).unwrap_or("analysing".into()),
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

pub fn analyze(path: &std::path::Path) -> Result<()> {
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
        a.drops.iter().map(|d| (d * 10.0).round() / 10.0).collect::<Vec<_>>(),
        a.sections.len()
    );
    Ok(())
}

pub fn file_info(path: &std::path::Path) -> Result<()> {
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
