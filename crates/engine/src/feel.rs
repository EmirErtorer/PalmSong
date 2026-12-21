//! Turns music into the signal for the two voice coils (48 kHz).
//!
//! - **Subwoofer**: an LR4 crossover, sub and upper bass apart, very low content moved up an
//!   octave into the actuators' range, transients shaped by a detector and the analysed kicks,
//!   per-song auto-gain, compression and a lookahead limiter.
//! - **Beat**: designed events from the analysis (kick thump, snare tap, hat tick), panned by the
//!   stereo image.
//! - **Hybrid**: a quiet bass bed under Beat.
//! - **Song**: from the song map. The voice is a smooth tone in the melody hand that follows the
//!   sung pitch, spread so intervals can be felt, with each syllable standing out. The bass
//!   stem goes through the Subwoofer chain into the other hand, and the song's own drums
//!   (`drum_sound`) play in both. Like Hybrid until the map is ready.

use serde::{Deserialize, Serialize};

use crate::analysis::{Analysis, HAT, KICK, Onset, SNARE};
use crate::drum_sound::DrumSound;
use crate::dsp::{Biquad, Compressor, Crossover, Envelope, Fade, Limiter, Lr4, Smoothed, soft_clip};
use crate::song::{BEAT, Melody, STEM_OTHER, SongMap};

pub const RATE: f32 = 48_000.0;

/// Body RMS the auto-gain aims for (linear, before intensity).
const AUTO_TARGET: f32 = 0.2;
/// Where the sub band is split from the upper bass.
const SUB_SPLIT_HZ: f32 = 55.0;
/// Final safety ceiling for the actuators.
const CEILING: f32 = 0.92;
/// Melody voice peak level at full voice and master, before accents: set so
/// the melody hand sits a little above the bass hand (the voice leads).
const VOICE_GAIN: f32 = 0.42;
/// How much louder the melody is right at a sung syllable of the lyrics,
/// and how fast that fades.
const SYLLABLE_ACCENT: f32 = 0.3;
const SYLLABLE_ACCENT_SECS: f32 = 0.04;
/// Around a drum hit the other layers step back: this long before it, for this long after it, and
/// then they return this fast (seconds). Touch blurs what comes just before and after a tap.
const ROOM_BEFORE: f64 = 0.01;
const ROOM_HOLD: f64 = 0.025;
const ROOM_RETURN: f32 = 0.06;
/// How far the bass steps back, against the voice and the instruments.
const ROOM_BASS: f32 = 0.5;
/// The quietest and the loudest a part of a song gets against its loud parts (dB).
const ARC_DB: (f32, f32) = (-14.0, 3.0);
/// How much of the plain tap is left when drums feel like the song's own: its sharp start.
const TAP_LEFT: f32 = 0.4;
/// A syllable held on and on fades to this share of its start, this fast (seconds).
const HELD: f32 = 0.2;
const HELD_FADE: f32 = 0.12;
/// The silence right before the next syllable (seconds), which a hand needs to tell the two apart.
/// Not before it has lasted `SYLLABLE_LEAST`, so quick ones aren't all silence.
const SYLLABLE_GAP: f64 = 0.045;
const SYLLABLE_LEAST: f32 = 0.09;
/// The push at the start of a syllable or note, with `syllables` all the way up.
const START_PUSH: f32 = 1.4;
/// Instrument layer peak level (a little under the voice).
const INSTRUMENT_GAIN: f32 = 0.36;
/// Rate of the optional rough texture of the instruments (`instrument_texture`). Off by default:
/// brass felt wrong rough in the first feel test.
const INSTRUMENT_AM_HZ: f32 = 25.0;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum FeelMode {
    #[default]
    Subwoofer,
    Beat,
    Hybrid,
    Song,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Preset {
    Punchy,
    Deep,
    Rumble,
    Clean,
}

/// Subwoofer controls, each 0..1 except crossover (Hz) and width (0..1.5).
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct SubwooferParams {
    pub intensity: f32,
    pub punch: f32,
    pub depth: f32,
    pub crossover: f32,
    pub smoothness: f32,
    pub width: f32,
    pub mono: bool,
}

impl Default for SubwooferParams {
    fn default() -> Self {
        Preset::Punchy.params()
    }
}

impl Preset {
    pub const ALL: [Preset; 4] = [Preset::Punchy, Preset::Deep, Preset::Rumble, Preset::Clean];

    pub fn params(self) -> SubwooferParams {
        let (intensity, punch, depth, crossover, smoothness, width) = match self {
            Preset::Punchy => (0.85, 0.8, 0.55, 110.0, 0.3, 1.0),
            Preset::Deep => (0.85, 0.35, 0.95, 90.0, 0.6, 0.9),
            Preset::Rumble => (0.95, 0.2, 0.8, 140.0, 0.9, 1.0),
            Preset::Clean => (0.7, 0.5, 0.3, 80.0, 0.4, 1.0),
        };
        SubwooferParams { intensity, punch, depth, crossover, smoothness, width, mono: false }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct BeatParams {
    pub kick: f32,
    pub snare: f32,
    pub hat: f32,
    pub intensity: f32,
}

impl Default for BeatParams {
    fn default() -> Self {
        BeatParams { kick: 1.0, snare: 0.7, hat: 0.35, intensity: 0.85 }
    }
}

/// Which hand carries the melody in Song mode (the other carries the
/// bass), or both hands carrying everything.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Hand {
    Left,
    #[default]
    Right,
    Both,
}

/// Song mode can play one layer alone, on both hands, to learn it.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Focus {
    #[default]
    All,
    Voice,
    Bass,
    Drums,
    Instrument,
}

/// Song mode controls. Levels are 0..1.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct SongParams {
    pub voice: f32,
    /// The other instruments (brass, strings, guitar, synths), rough
    /// textured, in the melody hand whenever nobody sings.
    pub instrument: f32,
    /// 0 = smooth (default), 1 = fully rough (pulsing at 25 Hz).
    pub instrument_texture: f32,
    pub bass: f32,
    pub drums: f32,
    /// Simple plays the drum pulse and strong accents; Rich every drum accent, hi-hats, the
    /// instruments under the voice and more bass in the melody hand.
    pub rich: bool,
    pub melody_hand: Hand,
    pub focus: Focus,
    /// How far the voice, instruments and bass step back at every drum hit, so it's felt clearly.
    pub drum_room: f32,
    /// 0 = the same two taps in every song, 1 = drums with the song's own sound.
    pub drum_sound: f32,
    /// 0 = the voice and the instruments hum on, 1 = every syllable and note is a beat of its own.
    pub syllables: f32,
    /// 0 = every part of a song is about equally strong, 1 = quiet parts feel as quiet as they
    /// sound.
    pub dynamics: f32,
    /// 0 = follow the sung pitch exactly (slides, vibrato, ornaments),
    /// 1 = jump from note to note. In between blends the two.
    pub steps: f32,
    /// Tactile frequency range the singing range is spread over (Hz).
    pub low_hz: f32,
    pub high_hz: f32,
    /// Hold a song that isn't prepared yet until its song map is ready
    /// (instead of starting it in the Hybrid stand-in).
    pub wait_until_ready: bool,
    /// And until its lyrics are ready too.
    pub wait_for_lyrics: bool,
}

impl Default for SongParams {
    fn default() -> Self {
        SongParams {
            voice: 0.5,
            instrument: 0.4,
            instrument_texture: 0.0,
            bass: 1.0,
            drums: 1.0,
            rich: false,
            melody_hand: Hand::Right,
            focus: Focus::All,
            drum_room: 0.7,
            drum_sound: 0.7,
            syllables: 0.0,
            dynamics: 0.7,
            steps: 0.0,
            low_hz: 70.0,
            high_hz: 280.0,
            wait_until_ready: true,
            wait_for_lyrics: true,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct FeelParams {
    pub mode: FeelMode,
    /// Global master intensity 0..1.
    pub master: f32,
    pub sub: SubwooferParams,
    pub beat: BeatParams,
    /// Level of the bass bed under Beat events in Hybrid.
    pub hybrid_bed: f32,
    #[serde(default)]
    pub song: SongParams,
}

impl Default for FeelParams {
    fn default() -> Self {
        FeelParams {
            mode: FeelMode::Subwoofer,
            master: 0.8,
            sub: SubwooferParams::default(),
            beat: BeatParams::default(),
            hybrid_bed: 0.4,
            song: SongParams::default(),
        }
    }
}

/// What the meters and visualiser show, per block.
#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct FeelMeters {
    pub out_l: f32,
    pub out_r: f32,
    pub sub: f32,
    pub bass: f32,
    pub kick: f32,
    pub limiter_db: f32,
    pub auto_gain_db: f32,
    /// Song mode: level of the melody voice 0..1.
    pub voice: f32,
    /// Song mode: level of the instrument layer 0..1.
    pub instrument: f32,
    /// Song mode: level of the drum taps 0..1.
    pub drums: f32,
}

#[derive(Clone, Copy, Default)]
struct Channel {
    hp: Biquad,
    xover: Crossover,
    sub_lp: Lr4,
    sub_hp: Lr4,
    oct_hp: Biquad,
    oct_lp: Biquad,
    tone: Biquad,
}

impl Channel {
    fn new(crossover: f32) -> Channel {
        Channel {
            hp: Biquad::highpass(RATE, 18.0, std::f32::consts::FRAC_1_SQRT_2),
            xover: Crossover::new(RATE, crossover),
            sub_lp: Lr4::lowpass(RATE, SUB_SPLIT_HZ),
            sub_hp: Lr4::highpass(RATE, SUB_SPLIT_HZ),
            oct_hp: Biquad::highpass(RATE, 45.0, std::f32::consts::FRAC_1_SQRT_2),
            oct_lp: Biquad::lowpass(RATE, 140.0, std::f32::consts::FRAC_1_SQRT_2),
            tone: Biquad::lowpass(RATE, 220.0, std::f32::consts::FRAC_1_SQRT_2),
        }
    }

    fn reset(&mut self) {
        self.hp.reset();
        self.xover.reset();
        self.sub_lp.reset();
        self.sub_hp.reset();
        self.oct_hp.reset();
        self.oct_lp.reset();
        self.tone.reset();
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum VoiceKind {
    Kick,
    Snare,
    Hat,
    Click,
    Soft,
    /// Song mode drum hit: a short, sharp tap with a little pitch drop.
    Tap,
}

/// Feedback effects fired by game mode, played on top of everything.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum FxKind {
    /// Crisp click (a Perfect hit).
    Click,
    /// Softer tap (a Good hit).
    Soft,
}

#[derive(Clone, Copy)]
struct Voice {
    kind: VoiceKind,
    t: f32,
    phase: f32,
    amp: f32,
    gl: f32,
    gr: f32,
    noise: u32,
    active: bool,
}

impl Voice {
    const IDLE: Voice =
        Voice { kind: VoiceKind::Kick, t: 0.0, phase: 0.0, amp: 0.0, gl: 0.0, gr: 0.0, noise: 1, active: false };

    #[inline]
    fn tick(&mut self) -> f32 {
        let t = self.t;
        let (f, env, len) = match self.kind {
            // Deep short thump: pitch drop into the actuators' sweet spot.
            VoiceKind::Kick => (55.0 + 55.0 * (-t / 0.03).exp(), (1.0 - (-t / 0.0015).exp()) * (-t / 0.075).exp(), 0.3),
            // Sharp tap: a bright click into a short body.
            VoiceKind::Snare => {
                (if t < 0.004 { 320.0 } else { 180.0 }, (1.0 - (-t / 0.0007).exp()) * (-t / 0.032).exp(), 0.16)
            }
            // Faint tick.
            VoiceKind::Hat => (300.0, (1.0 - (-t / 0.0005).exp()) * (-t / 0.008).exp(), 0.05),
            // Crisp click: two fast cycles, very short decay.
            VoiceKind::Click => {
                (if t < 0.003 { 260.0 } else { 150.0 }, (1.0 - (-t / 0.0003).exp()) * (-t / 0.012).exp(), 0.06)
            }
            VoiceKind::Soft => (130.0, (1.0 - (-t / 0.001).exp()) * (-t / 0.018).exp(), 0.08),
            VoiceKind::Tap => (95.0 + 85.0 * (-t / 0.006).exp(), (1.0 - (-t / 0.0006).exp()) * (-t / 0.02).exp(), 0.09),
        };
        self.phase += std::f32::consts::TAU * f / RATE;
        if self.phase > std::f32::consts::TAU {
            self.phase -= std::f32::consts::TAU;
        }
        let mut s = self.phase.sin();
        if self.kind == VoiceKind::Snare {
            self.noise = self.noise.wrapping_mul(1664525).wrapping_add(1013904223);
            let n = (self.noise >> 9) as f32 / (1u32 << 23) as f32 * 2.0 - 1.0;
            s = s * 0.75 + n * 0.25;
        }
        self.t += 1.0 / RATE;
        if self.t > len {
            self.active = false;
        }
        s * env * self.amp
    }
}

/// The melody voice of Song mode: a sine whose pitch follows the song
/// map's melody, mapped from the singing range onto a tactile range.
struct MelodyVoice {
    phase: f32,
    /// Current frequency, log2(Hz), glides towards the target.
    log_f: f32,
    gate: f32,
    accent: f32,
    note_idx: usize,
    cur_note: usize,
    /// Singing range mapped onto the tactile range (MIDI).
    range: (f32, f32),
    glide: f32,
    gate_up: f32,
    gate_down: f32,
    accent_decay: f32,
    /// Seconds since the last syllable or note started, and how strong it still is.
    since: f32,
    held: Smoothed,
    /// When the next syllable of the lyrics starts.
    next_syllable: f64,
    last_t: f64,
}

impl MelodyVoice {
    fn new() -> MelodyVoice {
        MelodyVoice {
            phase: 0.0,
            log_f: 7.0,
            gate: 0.0,
            accent: 0.0,
            note_idx: 0,
            cur_note: usize::MAX,
            range: (55.0, 72.0),
            glide: crate::dsp::coef(RATE, 0.012),
            gate_up: crate::dsp::coef(RATE, 0.008),
            gate_down: crate::dsp::coef(RATE, 0.06),
            accent_decay: (-1.0 / (0.03 * RATE)).exp(),
            since: 0.0,
            held: Smoothed::new(RATE, 1.0, 0.003),
            next_syllable: f64::MAX,
            last_t: -1.0,
        }
    }

    /// Fit the mapping to a song's singing range. At least 8 semitones: a narrow melody is spread
    /// out, but a drone doesn't swing across the whole range.
    fn set_range(&mut self, low: f32, high: f32) {
        let (mut lo, mut hi) = if high > low && low > 0.0 { (low - 1.0, high + 1.0) } else { (55.0, 72.0) };
        if hi - lo < 8.0 {
            let c = 0.5 * (lo + hi);
            lo = c - 4.0;
            hi = c + 4.0;
        }
        self.range = (lo, hi);
    }

    /// Tactile frequency (Hz) for a MIDI pitch.
    fn freq_for(&self, midi: f32, sp: &SongParams) -> f32 {
        let (lo, hi) = self.range;
        let x = ((midi - lo) / (hi - lo)).clamp(-0.1, 1.1);
        let (a, b) = (sp.low_hz.clamp(30.0, 500.0), sp.high_hz.clamp(40.0, 600.0));
        a * (b / a).powf(x)
    }

    /// A syllable or note starts. The lyrics and the melody may both say so, a little apart.
    fn strike(&mut self) {
        if self.since > 0.06 {
            self.since = 0.0;
        }
    }

    /// One sample of the line `mel`, at unit level. `hold` (0..1) keeps the last pitch sounding
    /// at that level when there's no note: the instrument layer does that through chords the
    /// tracker can't follow, the voice passes 0.
    fn tick(&mut self, t: f64, mel: &Melody, sp: &SongParams, hold: f32) -> f32 {
        // Re-find the note after a seek.
        if t < self.last_t - 0.01 || t > self.last_t + 0.25 {
            self.note_idx = mel.note_index(t);
            self.cur_note =
                if mel.notes.get(self.note_idx).is_some_and(|n| n.start <= t) { self.note_idx } else { usize::MAX };
        }
        self.last_t = t;
        while mel.notes.get(self.note_idx).is_some_and(|n| n.end <= t) {
            self.note_idx += 1;
        }
        let note = mel.notes.get(self.note_idx).filter(|n| n.start <= t);
        if let Some(n) = note
            && self.cur_note != self.note_idx
        {
            self.cur_note = self.note_idx;
            if n.attack {
                self.accent = START_PUSH * sp.syllables.clamp(0.0, 1.0);
                self.strike();
            }
        }
        // Only notes sound: voiced frames outside one are blips the tracker threw away. Inside
        // one the pitch may bend by 2 semitones at most, so a tracking glitch can't jolt the
        // hand.
        let steps = sp.steps.clamp(0.0, 1.0);
        let midi = match note {
            Some(n) => {
                let raw = mel.midi_at(t);
                if raw > 0.0 { n.midi * steps + raw.clamp(n.midi - 2.0, n.midi + 2.0) * (1.0 - steps) } else { n.midi }
            }
            None => 0.0,
        };
        let pitched = midi > 0.0;
        // Hysteresis on the held level (on above 0.2, off under 0.1), so a
        // stem hovering near the threshold doesn't stutter on and off.
        let holding = hold > if self.gate > 0.5 { 0.1 } else { 0.2 };
        let voiced = pitched || holding;
        if pitched {
            let target = self.freq_for(midi, sp).log2();
            self.log_f = target + self.glide * (self.log_f - target);
        }
        let g = if voiced { 1.0 } else { 0.0 };
        let c = if g > self.gate { self.gate_up } else { self.gate_down };
        self.gate = g + c * (self.gate - g);
        self.accent *= self.accent_decay;
        self.since += 1.0 / RATE;
        let fade = if pitched { 1.0 - (-self.since / HELD_FADE).exp() } else { 0.0 };
        let apart = sp.syllables.clamp(0.0, 1.0);
        let mut held = 1.0 - apart * (1.0 - HELD) * fade;
        if pitched && self.since > SYLLABLE_LEAST {
            let note = mel.notes.get(self.note_idx + 1).filter(|n| n.attack).map_or(f64::MAX, |n| n.start);
            if note.min(self.next_syllable) - t < SYLLABLE_GAP {
                held *= 1.0 - (1.4 * apart).min(1.0);
            }
        }
        self.held.set(held);
        let held = self.held.tick();
        if self.gate < 1e-4 {
            return 0.0;
        }
        // Quiet singing is still felt; loud singing more, the more `dynamics` there is.
        let lv = (if pitched { mel.level_at(t) } else { hold }).clamp(0.0, 1.0);
        let even = 0.45 + 0.55 * lv.sqrt();
        let level = even + (lv - even) * sp.dynamics.clamp(0.0, 1.0);
        let f = self.log_f.exp2();
        self.phase += std::f32::consts::TAU * f / RATE;
        if self.phase > std::f32::consts::TAU {
            self.phase -= std::f32::consts::TAU;
        }
        self.phase.sin() * self.gate * level * held * (1.0 + 0.7 * self.accent)
    }
}

/// How far the other layers step back for the drum hits, 0..1.
struct DrumRoom {
    next: usize,
    /// The hit it's for: how far, and until when.
    depth: f32,
    until: f64,
    value: f32,
    go: f32,
    back: f32,
}

impl DrumRoom {
    fn new() -> DrumRoom {
        let (go, back) = (crate::dsp::coef(RATE, 0.004), crate::dsp::coef(RATE, ROOM_RETURN));
        DrumRoom { next: 0, depth: 0.0, until: -1.0, value: 0.0, go, back }
    }

    fn jump(&mut self, sm: &SongMap, t: f64) {
        self.next = sm.drum_index(t);
        self.until = -1.0;
    }

    fn tick(&mut self, t: f64, sm: &SongMap, amount: f32, rich: bool) -> f32 {
        while let Some(on) = sm.drums.get(self.next).filter(|o| o.time <= t + ROOM_BEFORE) {
            self.next += 1;
            if is_felt(on, rich) {
                self.depth = 0.6 + 0.4 * on.strength;
                self.until = on.time + ROOM_HOLD;
            }
        }
        let target = if t < self.until { self.depth * amount } else { 0.0 };
        let c = if target > self.value { self.go } else { self.back };
        self.value = target + c * (self.value - target);
        self.value
    }
}

/// Whether Song mode plays this drum hit. Simple keeps the pulse and the strong accents (so a
/// "da-DUM" double stays a double); Rich every accent, and the hi-hats.
fn is_felt(on: &Onset, rich: bool) -> bool {
    if !rich && on.kinds & BEAT == 0 && on.strength < 0.7 {
        return false;
    }
    on.is(KICK) || on.is(SNARE) || (on.is(HAT) && rich)
}

/// Whether the song map has a drum hit within `w` seconds of `t`.
fn drum_hit_near(sm: &SongMap, t: f64, w: f64) -> bool {
    sm.drums.get(sm.drum_index(t - w)).is_some_and(|o| o.time <= t + w)
}

/// The tactile frequency (Hz) Song mode uses for a sung MIDI pitch in this
/// song (for plots and the Stage view).
pub fn melody_freq(song: &SongMap, sp: &SongParams, midi: f32) -> f32 {
    let mut v = MelodyVoice::new();
    v.set_range(song.melody.low, song.melody.high);
    v.freq_for(midi, sp)
}

pub struct FeelEngine {
    ch: [Channel; 2],
    fast: Envelope,
    slow: Envelope,
    sub_env: Envelope,
    bass_env: Envelope,
    out_env: [Envelope; 2],
    comp: Compressor,
    limiter: Limiter,
    auto_gain: Smoothed,
    intensity: Smoothed,
    punch: Smoothed,
    depth: Smoothed,
    smooth: Smoothed,
    width: Smoothed,
    bed: Smoothed,
    beat_mix: Smoothed,
    sub_mix: Smoothed,
    tone_cut: f32,
    pub fade: Fade,
    voices: [Voice; 24],
    fx_voices: [Voice; 8],
    game_bed: Smoothed,
    next_onset: usize,
    kick_idx: usize,
    last_time: f64,
    meters: FeelMeters,
    // ---- Song mode ----
    melody: MelodyVoice,
    drum_voices: [Voice; 12],
    drum_sound: DrumSound,
    next_drum: usize,
    room: DrumRoom,
    /// How strong this part of the song is.
    arc: Smoothed,
    /// Next sung syllable from the lyrics, and the accent it left.
    next_syl: usize,
    syl_accent: f32,
    limiter_r: Limiter,
    /// Auto-gain target for the full mix, and the bass stem's loudness.
    mix_gain: f32,
    song_bass: f32,
    song_ptr: usize,
    /// 0 = Subwoofer chain fed by the mix, 1 = fed by the bass stem.
    bass_src: Smoothed,
    bass_l: Smoothed,
    bass_r: Smoothed,
    voice_l: Smoothed,
    voice_r: Smoothed,
    drums_l: Smoothed,
    drums_r: Smoothed,
    hats: bool,
    voice_env: Envelope,
    // ---- Song mode: the instrument layer ----
    instrument: MelodyVoice,
    inst_am: f32,
    /// The other stem's activity, smoothed fast and slow (a blast is the
    /// fast one jumping above the slow one).
    inst_fast: f32,
    inst_slow: f32,
    inst_level: f32,
    last_inst_accent: f64,
    inst_mel: Smoothed,
    inst_bass: Smoothed,
    inst_duck: bool,
    inst_env: Envelope,
    drum_env: Envelope,
}

impl Default for FeelEngine {
    fn default() -> Self {
        Self::new()
    }
}

/// Equal-power pan, unity in the centre.
fn pan_gains(pan: f32) -> (f32, f32) {
    let a = (pan.clamp(-1.0, 1.0) + 1.0) * std::f32::consts::FRAC_PI_4;
    (a.cos() * std::f32::consts::SQRT_2, a.sin() * std::f32::consts::SQRT_2)
}

/// Kick boost envelope: 3 ms rise, 35 ms decay, starting 2 ms early.
#[inline]
fn kick_shape(dt: f64) -> f32 {
    let dt = dt + 0.002;
    if dt < 0.0 {
        0.0
    } else if dt < 0.003 {
        (dt / 0.003) as f32
    } else {
        (-(dt - 0.003) / 0.035).exp() as f32
    }
}

impl FeelEngine {
    pub fn new() -> FeelEngine {
        let p = SubwooferParams::default();
        let mut comp = Compressor::new(RATE, -14.0, 3.0, 0.004, 0.12);
        comp.makeup_db = 3.0;
        FeelEngine {
            ch: [Channel::new(p.crossover), Channel::new(p.crossover)],
            fast: Envelope::new(RATE, 0.0005, 0.015),
            slow: Envelope::new(RATE, 0.025, 0.18),
            sub_env: Envelope::new(RATE, 0.005, 0.12),
            bass_env: Envelope::new(RATE, 0.005, 0.12),
            out_env: [Envelope::new(RATE, 0.002, 0.15); 2],
            comp,
            limiter: Limiter::new(RATE, CEILING, 0.0015, 0.06),
            auto_gain: Smoothed::new(RATE, 1.0, 0.8),
            intensity: Smoothed::new(RATE, p.intensity, 0.03),
            punch: Smoothed::new(RATE, p.punch, 0.03),
            depth: Smoothed::new(RATE, p.depth, 0.03),
            smooth: Smoothed::new(RATE, p.smoothness, 0.03),
            width: Smoothed::new(RATE, p.width, 0.03),
            bed: Smoothed::new(RATE, 1.0, 0.05),
            beat_mix: Smoothed::new(RATE, 0.0, 0.05),
            sub_mix: Smoothed::new(RATE, 1.0, 0.05),
            tone_cut: 220.0,
            fade: Fade::new(RATE, 0.025),
            voices: [Voice::IDLE; 24],
            fx_voices: [Voice::IDLE; 8],
            game_bed: Smoothed::new(RATE, 1.0, 0.04),
            next_onset: 0,
            kick_idx: 0,
            last_time: -1.0,
            meters: FeelMeters::default(),
            melody: MelodyVoice::new(),
            drum_voices: [Voice::IDLE; 12],
            drum_sound: DrumSound::new(),
            next_drum: 0,
            room: DrumRoom::new(),
            arc: Smoothed::new(RATE, 1.0, 0.1),
            next_syl: 0,
            syl_accent: 0.0,
            limiter_r: Limiter::new(RATE, CEILING, 0.0015, 0.06),
            mix_gain: 1.0,
            song_bass: 0.0,
            song_ptr: 0,
            bass_src: Smoothed::new(RATE, 0.0, 0.05),
            bass_l: Smoothed::new(RATE, 1.0, 0.05),
            bass_r: Smoothed::new(RATE, 1.0, 0.05),
            voice_l: Smoothed::new(RATE, 0.0, 0.05),
            voice_r: Smoothed::new(RATE, 0.0, 0.05),
            drums_l: Smoothed::new(RATE, 0.0, 0.05),
            drums_r: Smoothed::new(RATE, 0.0, 0.05),
            hats: false,
            voice_env: Envelope::new(RATE, 0.005, 0.12),
            instrument: MelodyVoice::new(),
            inst_am: 0.0,
            inst_fast: 0.0,
            inst_slow: 0.0,
            inst_level: 0.0,
            last_inst_accent: -1.0,
            inst_mel: Smoothed::new(RATE, 0.0, 0.05),
            inst_bass: Smoothed::new(RATE, 0.0, 0.05),
            inst_duck: true,
            inst_env: Envelope::new(RATE, 0.005, 0.12),
            drum_env: Envelope::new(RATE, 0.001, 0.08),
        }
    }

    /// Clear filter state and re-find the event pointers (after a seek).
    pub fn reset(&mut self) {
        for c in &mut self.ch {
            c.reset();
        }
        self.limiter.reset();
        self.limiter_r.reset();
        self.voices = [Voice::IDLE; 24];
        self.drum_voices = [Voice::IDLE; 12];
        self.melody.last_t = -1.0;
        self.instrument.last_t = -1.0;
        self.last_time = -1.0;
    }

    pub fn meters(&self) -> FeelMeters {
        self.meters
    }

    /// Point auto-gain at a new song's bass loudness (glides over ~1 s).
    pub fn set_analysis_gain(&mut self, a: Option<&Analysis>) {
        let g = match a {
            Some(a) if a.bass_loudness > 1e-4 => (AUTO_TARGET / a.bass_loudness).clamp(0.25, 8.0),
            _ => 1.0,
        };
        self.mix_gain = g;
    }

    /// The same for live sound, whose loudness is only known so far.
    pub fn set_loudness(&mut self, bass: f32) {
        self.mix_gain = if bass > 1e-4 { (AUTO_TARGET / bass).clamp(0.25, 8.0) } else { 1.0 };
    }

    /// The first `n` hits were dropped from the (live) analysis.
    pub fn forget_onsets(&mut self, n: usize) {
        self.next_onset = self.next_onset.saturating_sub(n);
        self.kick_idx = self.kick_idx.saturating_sub(n);
    }

    /// Take in a new song map (or none): the bass stem's loudness for its
    /// auto-gain, and the singing range for the melody voice.
    fn set_song(&mut self, song: Option<&SongMap>) {
        let ptr = song.map_or(0, |s| s as *const SongMap as usize);
        if ptr == self.song_ptr {
            return;
        }
        self.song_ptr = ptr;
        if let Some(s) = song {
            self.song_bass = s.bass_loudness;
            self.drum_sound = DrumSound::new();
            self.melody.set_range(s.melody.low, s.melody.high);
            self.melody.last_t = -1.0;
            self.instrument.set_range(s.instrument.low, s.instrument.high);
            self.instrument.last_t = -1.0;
            self.next_drum = 0;
            self.room.jump(s, 0.0);
            self.next_syl = 0;
            self.last_time = -1.0;
        }
    }

    fn apply_params(&mut self, p: &FeelParams, song_on: bool) {
        let s = &p.sub;
        self.intensity.set(s.intensity * p.master);
        // In Song mode the drums layer owns every hit, so the bass isn't shaped: drum sound
        // leaking into its stem would become extra pulses.
        self.punch.set(if song_on { 0.0 } else { s.punch });
        self.depth.set(s.depth);
        self.smooth.set(s.smoothness);
        self.width.set(if s.mono { 0.0 } else { s.width.clamp(0.0, 1.5) });
        let xo = s.crossover.clamp(50.0, 200.0);
        for c in &mut self.ch {
            c.xover.set_freq(xo);
        }
        let cut = 120.0 + (1.0 - s.smoothness) * 160.0;
        if (cut - self.tone_cut).abs() > 1.0 {
            self.tone_cut = cut;
            for c in &mut self.ch {
                c.tone.retune(Biquad::lowpass(RATE, cut, std::f32::consts::FRAC_1_SQRT_2));
            }
        }
        let (sub_mix, beat_mix, bed) = match p.mode {
            FeelMode::Subwoofer => (1.0, 0.0, 1.0),
            FeelMode::Beat => (0.0, p.beat.intensity * p.master, 1.0),
            FeelMode::Hybrid => (1.0, p.beat.intensity * p.master * 0.9, p.hybrid_bed),
            // Without a song map yet, Song plays like Hybrid.
            FeelMode::Song if !song_on => (1.0, p.beat.intensity * p.master * 0.9, p.hybrid_bed),
            FeelMode::Song => (1.0, 0.0, 1.0),
        };
        self.sub_mix.set(sub_mix);
        self.beat_mix.set(beat_mix);
        self.bed.set(bed);
        self.auto_gain.set(if song_on { self.song_gain() } else { self.mix_gain });

        // Song mode routing: per hand gains for bass, voice and drums.
        let sp = &p.song;
        let (mut bl, mut br, mut vl, mut vr, mut dl, mut dr) = (1.0, 1.0, 0.0, 0.0, 0.0, 0.0);
        let (mut im, mut ib) = (0.0, 0.0);
        self.inst_duck = true;
        if song_on {
            let m = p.master;
            let spill = if sp.rich { 0.35 } else { 0.2 };
            let (bass, voice, drums) = (sp.bass * m, sp.voice * m, sp.drums * m);
            let inst = sp.instrument * m;
            // (melody hand, bass hand) levels for each layer.
            let (b_mel, b_bass, v_mel, v_bass, d) = match sp.focus {
                Focus::All => (bass * spill, bass, voice, 0.0, drums),
                Focus::Voice => (0.0, 0.0, voice, voice, 0.0),
                Focus::Bass => (bass, bass, 0.0, 0.0, 0.0),
                Focus::Drums => (0.0, 0.0, 0.0, 0.0, drums.max(0.5 * m)),
                Focus::Instrument => (0.0, 0.0, 0.0, 0.0, 0.0),
            };
            // Instruments: melody hand when nobody sings (ducked under the
            // voice), and in Rich a little in the bass hand while singing.
            (im, ib) = match sp.focus {
                Focus::All => (inst, if sp.rich { inst * 0.4 } else { 0.0 }),
                Focus::Instrument => (inst.max(0.5 * m), inst.max(0.5 * m)),
                _ => (0.0, 0.0),
            };
            self.inst_duck = sp.focus != Focus::Instrument;
            // The Subwoofer chain already applies Intensity x master to the
            // bass, so its hand gains are relative (bass / master).
            let rel = |x: f32| if m > 1e-6 { x / m } else { 0.0 };
            (bl, br) = match sp.melody_hand {
                Hand::Right => (rel(b_bass), rel(b_mel)),
                Hand::Left => (rel(b_mel), rel(b_bass)),
                Hand::Both => (rel(b_bass.max(b_mel)), rel(b_bass.max(b_mel))),
            };
            (vl, vr) = match sp.melody_hand {
                Hand::Right => (v_bass, v_mel),
                Hand::Left => (v_mel, v_bass),
                Hand::Both => (v_mel.max(v_bass), v_mel.max(v_bass)),
            };
            (dl, dr) = (d, d);
        }
        self.bass_src.set(if song_on { 1.0 } else { 0.0 });
        self.bass_l.set(bl);
        self.bass_r.set(br);
        self.voice_l.set(vl);
        self.voice_r.set(vr);
        self.drums_l.set(dl);
        self.drums_r.set(dr);
        self.inst_mel.set(im);
        self.inst_bass.set(ib);
        self.hats = sp.rich;
    }

    /// One sample of the instrument layer, before routing: the other stem's lead line, held
    /// through chords by the stem's loudness, with a push on every blast.
    fn instrument_tick(&mut self, t: f64, sm: &SongMap, sp: &SongParams) -> f32 {
        let act = sm.activity_at(STEM_OTHER, t);
        // The level follows the stem smoothly (30 ms up, 150 ms down), so
        // drum hits leaking into the other stem can't flicker it into pulses.
        let c = if act > self.inst_level { 0.03 } else { 0.15 };
        self.inst_level += (act - self.inst_level) / (c * RATE);
        // A blast is a clear jump (30 ms against 300 ms), at least 250 ms after the last one and
        // not at a drum hit, where it's most likely leaked drum sound.
        self.inst_fast += (act - self.inst_fast) / (0.03 * RATE);
        self.inst_slow += (act - self.inst_slow) / (0.3 * RATE);
        if self.inst_fast - self.inst_slow > 0.3 && t - self.last_inst_accent > 0.25 && !drum_hit_near(sm, t, 0.06) {
            self.instrument.accent = 1.0;
            self.last_inst_accent = t;
        }
        let x = self.instrument.tick(t, &sm.instrument, sp, self.inst_level);
        self.inst_am += std::f32::consts::TAU * INSTRUMENT_AM_HZ / RATE;
        if self.inst_am > std::f32::consts::TAU {
            self.inst_am -= std::f32::consts::TAU;
        }
        let depth = sp.instrument_texture.clamp(0.0, 1.0);
        let texture = 1.0 - depth * 0.5 * (1.0 - self.inst_am.cos());
        x * texture * INSTRUMENT_GAIN
    }

    /// Auto-gain for the bass stem. Its reference never drops below half the mix's own bass, so
    /// the faint stem of a song with almost no bass isn't pushed up.
    fn song_gain(&self) -> f32 {
        let mix_bass = AUTO_TARGET / self.mix_gain.max(1e-6);
        let reference = self.song_bass.max(0.5 * mix_bass);
        if reference > 1e-4 { (AUTO_TARGET / reference).clamp(0.25, 8.0) } else { 1.0 }
    }

    fn spawn_drum(&mut self, on: &Onset, seed: u32) {
        if !is_felt(on, self.hats) {
            return;
        }
        let strength = 0.5 + 0.5 * on.strength;
        if on.is(KICK) {
            self.drum_sound.kick(strength);
        }
        if on.is(SNARE) {
            self.drum_sound.snare(strength);
        }
        let (kind, amp) = if on.is(KICK) {
            (VoiceKind::Tap, 1.0)
        } else if on.is(SNARE) {
            (VoiceKind::Click, 0.8)
        } else {
            (VoiceKind::Hat, 0.5)
        };
        let slot = self.drum_voices.iter().position(|v| !v.active).unwrap_or(0);
        self.drum_voices[slot] = Voice {
            kind,
            t: 0.0,
            phase: 0.0,
            amp: amp * strength,
            gl: 1.0,
            gr: 1.0,
            noise: seed | 1,
            active: true,
        };
    }

    /// Start at full level instead of fading in.
    pub(crate) fn open(&mut self) {
        self.fade.fade_in();
        for _ in 0..4800 {
            self.fade.tick();
        }
    }

    /// Fire a feedback effect (game hits). Plays in every mode.
    pub fn trigger_fx(&mut self, kind: FxKind, amp: f32, pan: f32) {
        let (gl, gr) = pan_gains(pan);
        let slot = self.fx_voices.iter().position(|v| !v.active).unwrap_or(0);
        self.fx_voices[slot] = Voice {
            kind: match kind {
                FxKind::Click => VoiceKind::Click,
                FxKind::Soft => VoiceKind::Soft,
            },
            t: 0.0,
            phase: 0.0,
            amp,
            gl,
            gr,
            noise: 1,
            active: true,
        };
    }

    /// Scale the music-driven haptics (game mode: combo fills the bed out,
    /// a miss drops it for a beat). 1.0 = normal.
    pub fn set_game_bed(&mut self, gain: f32) {
        self.game_bed.set(gain.clamp(0.0, 1.5));
    }

    fn spawn(&mut self, kind: VoiceKind, amp: f32, pan: f32, seed: u32) {
        let (gl, gr) = pan_gains(pan);
        let slot = self.voices.iter().position(|v| !v.active).unwrap_or_else(|| {
            // Steal the oldest voice.
            let mut oldest = 0;
            for (i, v) in self.voices.iter().enumerate() {
                if v.t > self.voices[oldest].t {
                    oldest = i;
                }
            }
            oldest
        });
        self.voices[slot] = Voice { kind, t: 0.0, phase: 0.0, amp, gl, gr, noise: seed | 1, active: true };
    }

    /// Process one block: `input` is the 48 kHz haptic feed, `t0` the track time (s) of its first
    /// frame, `out` the actuator signal, `song` the song map once ready.
    pub fn process(
        &mut self,
        input: &[[f32; 2]],
        out: &mut [[f32; 2]],
        t0: f64,
        p: &FeelParams,
        analysis: Option<&Analysis>,
        song: Option<&SongMap>,
    ) {
        self.set_song(song);
        // `map` keeps feeding the fades after leaving Song mode; `song` is
        // the map only while Song mode is on.
        let map = song;
        let song = song.filter(|_| p.mode == FeelMode::Song);
        let song_on = song.is_some();
        self.apply_params(p, song_on);
        let dt = 1.0 / RATE as f64;
        // Re-sync event pointers if time jumped (seek) or ran backwards.
        let jumped = t0 < self.last_time - 0.01 || t0 > self.last_time + 0.25;
        if let Some(a) = analysis
            && jumped
        {
            self.next_onset = a.onset_index(t0);
            self.kick_idx = a.onset_index(t0 - 0.1);
        }
        if let Some(s) = song
            && jumped
        {
            self.next_drum = s.drum_index(t0);
            self.room.jump(s, t0);
        }
        let part = song.map_or(0.0, |s| s.loudness_at(t0)).clamp(ARC_DB.0, ARC_DB.1);
        self.arc.set(crate::dsp::db_to_gain(part * p.song.dynamics.clamp(0.0, 1.0)));
        // Faint drums get less room, and drums that aren't played none.
        let heard = if self.drums_l.target > 0.0 { (2.0 * p.song.drums).min(1.0) } else { 0.0 };
        let room = p.song.drum_room.clamp(0.0, 1.0) * heard;
        if let Some(s) = map
            && jumped
        {
            self.next_syl = s.syllables.partition_point(|&x| x < t0);
        }
        // A sung syllable's accent fades in about 40 ms.
        let syl_fade = (-(dt as f32) / SYLLABLE_ACCENT_SECS).exp();
        let mut voice_peak = 0.0f32;
        let mut inst_peak = 0.0f32;
        let mut drum_peak = 0.0f32;
        let mut sub_peak = 0.0f32;
        let mut bass_peak = 0.0f32;
        let mut kick_peak = 0.0f32;
        for (i, (inp, o)) in input.iter().zip(out.iter_mut()).enumerate() {
            let t = t0 + i as f64 * dt;

            // How much is left of the voice and the instruments, and of the bass.
            let arc = self.arc.tick();
            let away = song.map_or(0.0, |sm| self.room.tick(t, sm, room, self.hats));
            let tune = (1.0 - away) * arc;
            let low = (1.0 - ROOM_BASS * away) * arc;

            // Song mode: drum hits from the drum stem.
            if let Some(sm) = song {
                while let Some(on) = sm.drums.get(self.next_drum) {
                    if on.time > t {
                        break;
                    }
                    self.next_drum += 1;
                    if t - on.time <= 0.05 {
                        let on = *on;
                        self.spawn_drum(&on, (t * 1e4) as u32);
                    }
                }
            }

            // Events crossing into this sample.
            let mut kick_env = 0.0f32;
            if let Some(a) = analysis.filter(|_| !song_on) {
                while let Some(on) = a.onsets.get(self.next_onset) {
                    if on.time > t {
                        break;
                    }
                    self.next_onset += 1;
                    if t - on.time > 0.05 {
                        continue;
                    }
                    let b = p.beat;
                    if on.is(KICK) {
                        self.spawn(VoiceKind::Kick, b.kick * (0.45 + 0.55 * on.strength), on.pan * 0.6, i as u32);
                    }
                    if on.is(SNARE) {
                        self.spawn(
                            VoiceKind::Snare,
                            b.snare * 0.6 * (0.4 + 0.6 * on.strength),
                            on.pan * 0.8,
                            (t * 1e4) as u32,
                        );
                    }
                    if on.is(HAT) {
                        self.spawn(VoiceKind::Hat, b.hat * 0.45 * (0.4 + 0.6 * on.strength), on.pan, 0);
                    }
                }
                // Kick boost from the analysis, active slightly before the hit.
                while let Some(on) = a.onsets.get(self.kick_idx) {
                    if on.time < t - 0.15 {
                        self.kick_idx += 1;
                    } else {
                        break;
                    }
                }
                let mut j = self.kick_idx;
                while let Some(on) = a.onsets.get(j) {
                    if on.time > t + 0.003 {
                        break;
                    }
                    if on.is(KICK) {
                        kick_env = kick_env.max(on.strength * kick_shape(t - on.time));
                    }
                    j += 1;
                }
            }

            let own_drums = if song_on { self.drum_sound.tick(0.5 * (inp[0] + inp[1])) } else { 0.0 };

            // ---- Subwoofer chain ----
            // Song mode feeds it the bass stem (mono) instead of the mix.
            let bsrc = self.bass_src.tick();
            let inp = if bsrc > 1e-4 {
                let b = map.map_or(0.0, |s| s.bass_at(t));
                [inp[0] * (1.0 - bsrc) + b * bsrc, inp[1] * (1.0 - bsrc) + b * bsrc]
            } else {
                *inp
            };
            let width = self.width.tick();
            let mid = 0.5 * (inp[0] + inp[1]);
            let side = 0.5 * (inp[0] - inp[1]) * width;
            let src = [mid + side, mid - side];
            let depth = self.depth.tick();
            let punch = self.punch.tick();
            let smooth = self.smooth.tick();
            let sub_w = 0.35 + 1.15 * depth;
            let oct_w = 2.2 * depth;
            let mut body = [0.0f32; 2];
            let mut sub_mono = 0.0;
            let mut upper_mono = 0.0;
            for c in 0..2 {
                let ch = &mut self.ch[c];
                let x = ch.hp.process(src[c]);
                let (low, _) = ch.xover.split(x);
                let sub = ch.sub_lp.process(low);
                let upper = ch.sub_hp.process(low);
                // Full-wave rectification doubles the frequency: 30-45 Hz
                // content reappears at 60-90 Hz, where the coils respond.
                let oct = ch.oct_lp.process(ch.oct_hp.process(sub.abs()));
                body[c] = upper + sub * sub_w + oct * oct_w;
                sub_mono += 0.5 * sub;
                upper_mono += 0.5 * upper;
            }
            let det = 0.5 * (body[0].abs() + body[1].abs());
            let f = self.fast.process(det);
            let s = self.slow.process(det);
            let trans = if s > 1e-5 { (f / s - 1.0).clamp(0.0, 2.5) } else { 0.0 };
            let sustain = 0.45 + 0.55 * smooth;
            let shape = sustain + punch * (0.9 * trans + 1.6 * kick_env);
            let ag = self.auto_gain.tick();
            for (c, b) in body.iter_mut().enumerate() {
                *b = self.ch[c].tone.process(*b * shape * ag);
            }
            let cg = self.comp.gain(body[0].abs().max(body[1].abs()));
            let intensity = self.intensity.tick();
            let game_bed = self.game_bed.tick();
            let sub_mix = self.sub_mix.tick() * self.bed.tick() * game_bed * low;
            let mut l = body[0] * cg * intensity * sub_mix * self.bass_l.tick();
            let mut r = body[1] * cg * intensity * sub_mix * self.bass_r.tick();

            // ---- Song mode: melody voice and drum taps ----
            let (vl, vr) = (self.voice_l.tick(), self.voice_r.tick());
            let (im, ib) = (self.inst_mel.tick(), self.inst_bass.tick());
            // The voice is tracked whenever either layer plays: the
            // instruments need to know when someone sings.
            if let Some(sm) = map.filter(|_| vl.max(vr).max(im).max(ib) > 1e-4) {
                // Each sung syllable of the lyrics gives the melody a small push.
                while sm.syllables.get(self.next_syl).is_some_and(|&x| x <= t) {
                    self.next_syl += 1;
                    self.syl_accent = START_PUSH * p.song.syllables.clamp(0.0, 1.0);
                    self.melody.strike();
                }
                self.melody.next_syllable = sm.syllables.get(self.next_syl).copied().unwrap_or(f64::MAX);
                self.syl_accent *= syl_fade;
                let v = self.melody.tick(t, &sm.melody, &p.song, 0.0)
                    * VOICE_GAIN
                    * (1.0 + SYLLABLE_ACCENT * self.syl_accent)
                    * tune;
                l += v * vl * game_bed.min(1.0);
                r += v * vr * game_bed.min(1.0);
                voice_peak = voice_peak.max(self.voice_env.process(v * vl.max(vr)));
            }
            if let Some(sm) = map.filter(|_| im.max(ib) > 1e-4) {
                let x = self.instrument_tick(t, sm, &p.song) * tune;
                // While the voice sings, the instruments step back.
                let vg = if self.inst_duck { self.melody.gate } else { 0.0 };
                let to_mel = x * im * (1.0 - 0.75 * vg);
                let to_bass = x * ib * if self.inst_duck { vg } else { 1.0 };
                let (xl, xr) = match p.song.melody_hand {
                    Hand::Right => (to_bass, to_mel),
                    Hand::Left => (to_mel, to_bass),
                    Hand::Both => {
                        let x = if to_mel.abs() >= to_bass.abs() { to_mel } else { to_bass };
                        (x, x)
                    }
                };
                l += xl * game_bed.min(1.0);
                r += xr * game_bed.min(1.0);
                inst_peak = inst_peak.max(self.inst_env.process(to_mel.abs().max(to_bass.abs())));
            }
            let (dl, dr) = (self.drums_l.tick(), self.drums_r.tick());
            if dl.max(dr) > 1e-4 {
                let mut d = 0.0;
                for v in self.drum_voices.iter_mut().filter(|v| v.active) {
                    d += v.tick();
                }
                let own = p.song.drum_sound.clamp(0.0, 1.0);
                d = (d * (1.0 - own * (1.0 - TAP_LEFT)) + own_drums * own) * arc;
                l += d * dl * game_bed.min(1.0);
                r += d * dr * game_bed.min(1.0);
                drum_peak = drum_peak.max(self.drum_env.process((d * dl.max(dr)).abs()));
            } else {
                for v in self.drum_voices.iter_mut() {
                    v.active = false;
                }
            }

            // ---- Beat voices ----
            let beat_mix = self.beat_mix.tick();
            if beat_mix > 1e-4 {
                let (mut bl, mut br) = (0.0, 0.0);
                for v in self.voices.iter_mut().filter(|v| v.active) {
                    let s = v.tick();
                    bl += s * v.gl;
                    br += s * v.gr;
                }
                l += bl * beat_mix * game_bed.min(1.0);
                r += br * beat_mix * game_bed.min(1.0);
            } else {
                for v in self.voices.iter_mut() {
                    v.active = false;
                }
            }
            for v in self.fx_voices.iter_mut().filter(|v| v.active) {
                let s = v.tick();
                l += s * v.gl;
                r += s * v.gr;
            }

            // Each hand is limited on its own, so a loud bass line never ducks the melody. In
            // every mode, as switching mid-stream would click.
            let ll = self.limiter.process(l, l).0;
            let lr = self.limiter_r.process(r, r).0;
            let g = self.fade.tick();
            o[0] = soft_clip(ll * g, CEILING, 0.98);
            o[1] = soft_clip(lr * g, CEILING, 0.98);

            sub_peak = sub_peak.max(self.sub_env.process(sub_mono * sub_w * ag));
            bass_peak = bass_peak.max(self.bass_env.process(upper_mono * ag));
            kick_peak = kick_peak.max(kick_env.max(trans / 2.5 * punch));
            self.out_env[0].process(o[0]);
            self.out_env[1].process(o[1]);
        }
        self.last_time = t0 + input.len() as f64 * dt;
        self.meters = FeelMeters {
            out_l: self.out_env[0].value,
            out_r: self.out_env[1].value,
            sub: sub_peak.min(1.0),
            bass: bass_peak.min(1.0),
            kick: kick_peak.min(1.0),
            limiter_db: crate::dsp::gain_to_db(self.limiter.gain()),
            auto_gain_db: crate::dsp::gain_to_db(self.auto_gain.value),
            voice: voice_peak.min(1.0),
            instrument: inst_peak.min(1.0),
            drums: drum_peak.min(1.0),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::Onset;
    use crate::testsignals::kick;

    fn run(engine: &mut FeelEngine, input: &[[f32; 2]], p: &FeelParams, a: Option<&Analysis>) -> Vec<[f32; 2]> {
        let mut out = vec![[0.0; 2]; input.len()];
        for (k, (i, o)) in input.chunks(480).zip(out.chunks_mut(480)).enumerate() {
            engine.process(i, o, k as f64 * 0.01, p, a, None);
        }
        out
    }

    fn sine(f: f32, secs: f32, amp: f32) -> Vec<[f32; 2]> {
        (0..(secs * RATE) as usize)
            .map(|i| {
                let s = (std::f32::consts::TAU * f * i as f32 / RATE).sin() * amp;
                [s, s]
            })
            .collect()
    }

    fn rms(v: &[[f32; 2]]) -> f32 {
        (v.iter().map(|f| f[0] * f[0]).sum::<f32>() / v.len() as f32).sqrt()
    }

    #[test]
    fn output_never_exceeds_ceiling() {
        let mut e = FeelEngine::new();
        e.open();
        let p = FeelParams {
            master: 1.0,
            sub: SubwooferParams { intensity: 1.0, punch: 1.0, depth: 1.0, ..Default::default() },
            ..Default::default()
        };
        let loud = sine(40.0, 2.0, 4.0);
        let out = run(&mut e, &loud, &p, None);
        let peak = out.iter().flatten().fold(0.0f32, |m, &x| m.max(x.abs()));
        assert!(peak <= 0.98, "{peak}");
    }

    #[test]
    fn highs_are_removed() {
        let mut e = FeelEngine::new();
        e.open();
        let p = FeelParams::default();
        let bass = rms(&run(&mut e, &sine(70.0, 1.0, 0.3), &p, None)[24_000..]);
        let mut e = FeelEngine::new();
        e.open();
        let treble = rms(&run(&mut e, &sine(2000.0, 1.0, 0.3), &p, None)[24_000..]);
        assert!(treble < bass * 0.01, "treble {treble} vs bass {bass}");
    }

    #[test]
    fn depth_translates_deep_sub_up_an_octave() {
        // A 32 Hz tone: with depth, energy appears at 64 Hz.
        let measure = |depth: f32| {
            let mut e = FeelEngine::new();
            e.open();
            let mut p = FeelParams::default();
            p.sub.depth = depth;
            p.sub.punch = 0.0;
            let out = run(&mut e, &sine(32.0, 2.0, 0.3), &p, None);
            let x: Vec<f32> = out[48_000..].iter().map(|f| f[0]).collect();
            let g = |f: f32| {
                let w = std::f32::consts::TAU * f / RATE;
                let (mut re, mut im) = (0.0, 0.0);
                for (i, v) in x.iter().enumerate() {
                    re += v * (w * i as f32).cos();
                    im += v * (w * i as f32).sin();
                }
                (re * re + im * im).sqrt() / x.len() as f32
            };
            g(64.0)
        };
        assert!(measure(1.0) > measure(0.0) * 4.0 + 1e-4);
    }

    #[test]
    fn punch_makes_kicks_hit_harder_than_the_body() {
        let mut audio = vec![[0.0f32; 2]; 96_000];
        for k in 0..8 {
            kick(&mut audio, 4000 + k * 12_000, 0.7, 0.0);
        }
        // Add a sustained bass under the kicks.
        for (i, f) in audio.iter_mut().enumerate() {
            let s = (std::f32::consts::TAU * 60.0 * i as f32 / RATE).sin() * 0.15;
            f[0] += s;
            f[1] += s;
        }
        let ratio = |punch: f32| {
            let mut e = FeelEngine::new();
            e.open();
            let mut p = FeelParams::default();
            p.sub.punch = punch;
            let out = run(&mut e, &audio, &p, None);
            // Peak during a kick vs RMS between kicks.
            let hit = out[52_000..52_000 + 4000].iter().fold(0.0f32, |m, f| m.max(f[0].abs()));
            let gap = rms(&out[52_000 + 7000..52_000 + 11_000]);
            hit / gap.max(1e-6)
        };
        assert!(ratio(1.0) > ratio(0.0) * 1.25, "{} vs {}", ratio(1.0), ratio(0.0));
    }

    #[test]
    fn auto_gain_evens_out_quiet_and_loud_songs() {
        let level = |amp: f32| {
            let mut e = FeelEngine::new();
            e.open();
            let input = sine(60.0, 3.0, amp);
            let mut an = crate::analysis::Analyzer::new();
            let flat: Vec<f32> = input.iter().flatten().copied().collect();
            an.push(&flat);
            let a = an.finish();
            e.set_analysis_gain(Some(&a));
            // Let the gain glide in, then measure.
            let p = FeelParams::default();
            let out = run(&mut e, &input, &p, Some(&a));
            rms(&out[96_000..])
        };
        let quiet = level(0.05);
        let loud = level(0.5);
        let db = 20.0 * (loud / quiet).log10();
        assert!(db.abs() < 3.0, "quiet {quiet} loud {loud}: {db:.1} dB apart");
    }

    #[test]
    fn beat_mode_renders_events_from_analysis() {
        let mut a = crate::analysis::Analyzer::new().finish();
        a.onsets = (0..4)
            .map(|k| Onset {
                time: 0.1 + k as f64 * 0.25,
                strength: 1.0,
                kinds: KICK,
                low: 1.0,
                mid: 0.0,
                high: 0.0,
                pan: 0.0,
            })
            .collect();
        let mut e = FeelEngine::new();
        e.open();
        let p = FeelParams { mode: FeelMode::Beat, ..Default::default() };
        let silence = vec![[0.0f32; 2]; 48_000];
        let out = run(&mut e, &silence, &p, Some(&a));
        // Energy right after each event, near silence before the first one.
        let pre = rms(&out[1000..4000]);
        let hit = rms(&out[4800 + 200..4800 + 3000]);
        assert!(hit > 0.05 && pre < 1e-3, "pre {pre} hit {hit}");
    }

    /// A song map with a melody (MIDI notes over time), an optional bass
    /// stem sine and optional drum hits.
    fn song_map(notes: &[(f64, f64, f32)], bass_hz: f32, drums: &[f64], secs: f64) -> SongMap {
        use crate::song::{BASS_RATE, Melody, Note, SONG_VERSION};
        let frames = (secs * 100.0) as usize;
        let mut midi = vec![0.0f32; frames];
        let mut level = vec![0.0f32; frames];
        let mut ns = Vec::new();
        for &(a, b, m) in notes {
            for f in (a * 100.0) as usize..((b * 100.0) as usize).min(frames) {
                midi[f] = m;
                level[f] = 1.0;
            }
            ns.push(Note { start: a, end: b, midi: m, level: 1.0, attack: true });
        }
        let lo = notes.iter().map(|n| n.2).fold(f32::MAX, f32::min);
        let hi = notes.iter().map(|n| n.2).fold(f32::MIN, f32::max);
        let n_bass = (secs * BASS_RATE as f64) as usize;
        let bass: Vec<i16> = (0..n_bass)
            .map(|i| {
                if bass_hz > 0.0 {
                    ((std::f32::consts::TAU * bass_hz * i as f32 / BASS_RATE as f32).sin() * 32767.0) as i16
                } else {
                    0
                }
            })
            .collect();
        SongMap {
            version: SONG_VERSION,
            duration: secs,
            melody: Melody {
                midi,
                level,
                notes: ns,
                low: if notes.is_empty() { 0.0 } else { lo },
                high: if notes.is_empty() { 0.0 } else { hi },
            },
            instrument: Melody::default(),
            bass,
            bass_scale: 0.3,
            bass_loudness: 0.2,
            drums: drums
                .iter()
                .map(|&t| Onset { time: t, strength: 1.0, kinds: KICK | BEAT, low: 1.0, mid: 0.0, high: 0.0, pan: 0.0 })
                .collect(),
            activity: Default::default(),
            stem_loudness: [0.0; 4],
            build_secs: 0.0,
            syllables: Vec::new(),
            loudness: Vec::new(),
        }
    }

    fn run_song(p: &FeelParams, song: &SongMap, secs: f64) -> Vec<[f32; 2]> {
        let mut e = FeelEngine::new();
        e.open();
        let n = (secs * RATE as f64) as usize;
        let input = vec![[0.0f32; 2]; n];
        let mut out = vec![[0.0; 2]; n];
        for (k, (i, o)) in input.chunks(480).zip(out.chunks_mut(480)).enumerate() {
            e.process(i, o, k as f64 * 0.01, p, None, Some(song));
        }
        out
    }

    fn song_params() -> FeelParams {
        // Every layer up and steady, so each can be measured.
        let song = SongParams {
            voice: 1.0,
            instrument: 0.7,
            bass: 0.8,
            drums: 0.6,
            drum_sound: 0.0,
            syllables: 0.0,
            ..Default::default()
        };
        FeelParams { mode: FeelMode::Song, song, ..Default::default() }
    }

    fn rms_ch(v: &[[f32; 2]], ch: usize) -> f32 {
        (v.iter().map(|f| f[ch] * f[ch]).sum::<f32>() / v.len().max(1) as f32).sqrt()
    }

    /// Frequency by counting upward zero crossings.
    fn freq_of(v: &[[f32; 2]], ch: usize) -> f32 {
        let ups = v.windows(2).filter(|w| w[0][ch] <= 0.0 && w[1][ch] > 0.0).count();
        ups as f32 / (v.len() as f32 / RATE)
    }

    #[test]
    fn sung_syllables_push_the_melody_hand() {
        let plain = song_map(&[(0.2, 1.8, 60.0)], 0.0, &[], 2.0);
        let mut sung = plain.clone();
        sung.syllables = vec![1.0];
        let at = |song: &SongMap| {
            let mut p = song_params();
            p.song.syllables = 0.7;
            let out = run_song(&p, song, 2.0);
            rms_ch(&out[(1.0 * RATE as f64) as usize..(1.03 * RATE as f64) as usize], 1)
        };
        let (a, b) = (at(&plain), at(&sung));
        assert!(b > a * 1.08, "without {a} with {b}");
        // And it's gone again shortly after.
        let later = |song: &SongMap| {
            let out = run_song(&song_params(), song, 2.0);
            rms_ch(&out[(1.3 * RATE as f64) as usize..(1.4 * RATE as f64) as usize], 1)
        };
        assert!((later(&sung) / later(&plain) - 1.0).abs() < 0.02);
    }

    #[test]
    fn song_voice_goes_to_the_melody_hand() {
        let song = song_map(&[(0.2, 1.8, 60.0)], 0.0, &[], 2.0);
        let out = run_song(&song_params(), &song, 2.0);
        let seg = &out[24_000..72_000];
        let (l, r) = (rms_ch(seg, 0), rms_ch(seg, 1));
        assert!(r > 0.1 && l < r * 0.01, "left {l} right {r}");
        // And to the left hand when asked.
        let mut p = song_params();
        p.song.melody_hand = Hand::Left;
        let out = run_song(&p, &song, 2.0);
        let seg = &out[24_000..72_000];
        assert!(rms_ch(seg, 0) > 0.1 && rms_ch(seg, 1) < rms_ch(seg, 0) * 0.01);
    }

    #[test]
    fn both_hands_carry_the_voice_and_the_bass() {
        let song = song_map(&[(0.2, 1.8, 60.0)], 0.0, &[], 2.0);
        let mut p = song_params();
        p.song.melody_hand = Hand::Both;
        let out = run_song(&p, &song, 2.0);
        let seg = &out[24_000..72_000];
        let (l, r) = (rms_ch(seg, 0), rms_ch(seg, 1));
        assert!(l > 0.1 && (l - r).abs() < l * 0.05, "left {l} right {r}");
    }

    #[test]
    fn song_voice_frequency_follows_the_melody() {
        // A low note then a high one: the felt frequency must rise, and the
        // range ends map to the tactile range ends.
        let song = song_map(&[(0.1, 1.0, 55.0), (1.0, 2.0, 67.0)], 0.0, &[], 2.1);
        let out = run_song(&song_params(), &song, 2.1);
        let low = freq_of(&out[19_200..43_200], 1);
        let high = freq_of(&out[67_200..91_200], 1);
        let sp = SongParams::default();
        let mut mv = MelodyVoice::new();
        mv.set_range(55.0, 67.0);
        let (fl, fh) = (mv.freq_for(55.0, &sp), mv.freq_for(67.0, &sp));
        assert!((low - fl).abs() < 4.0, "low {low} vs {fl}");
        assert!((high - fh).abs() < 6.0, "high {high} vs {fh}");
        assert!(fh > fl * 2.5, "an octave should feel like more than an octave here: {fl} -> {fh}");
    }

    #[test]
    fn song_bass_goes_to_the_other_hand() {
        let song = song_map(&[], 60.0, &[], 2.0);
        let out = run_song(&song_params(), &song, 2.0);
        let seg = &out[48_000..96_000];
        let (l, r) = (rms_ch(seg, 0), rms_ch(seg, 1));
        assert!(l > 0.05, "bass hand {l}");
        assert!(r < l * 0.4 && r > l * 0.05, "melody hand spill {r} vs {l}");
    }

    #[test]
    fn song_drums_tap_both_hands_and_focus_isolates_layers() {
        let song = song_map(&[(0.1, 1.9, 60.0)], 60.0, &[0.5, 1.0, 1.5], 2.0);
        let mut p = song_params();
        p.song.focus = Focus::Drums;
        let out = run_song(&p, &song, 2.0);
        // Taps right after each hit, silence between them (no bass, no voice).
        let hit = rms_ch(&out[48_000 + 50..48_000 + 1500], 0);
        let gap = rms_ch(&out[48_000 + 9000..48_000 + 20_000], 0);
        assert!(hit > 0.05 && gap < 1e-3, "hit {hit} gap {gap}");
        assert!((rms_ch(&out[48_000 + 50..48_000 + 1500], 1) - hit).abs() < 1e-3);
        // Voice focus: the voice on both hands, nothing else.
        p.song.focus = Focus::Voice;
        let out = run_song(&p, &song, 2.0);
        let seg = &out[30_000..80_000];
        assert!((rms_ch(seg, 0) - rms_ch(seg, 1)).abs() < 0.01 && rms_ch(seg, 0) > 0.1);
        assert!((freq_of(seg, 0) - freq_of(seg, 1)).abs() < 1.0);
    }

    #[test]
    fn song_mode_without_a_song_map_plays_like_hybrid() {
        let mut e = FeelEngine::new();
        e.open();
        let input = sine(70.0, 1.0, 0.3);
        let out = run(&mut e, &input, &song_params(), None);
        assert!(rms(&out[24_000..]) > 0.02);
    }

    #[test]
    fn hands_are_limited_separately_in_song_mode() {
        // A very loud bass must not turn the melody hand down.
        let song = song_map(&[(0.1, 1.9, 60.0)], 0.0, &[], 2.0);
        let quiet = rms_ch(&run_song(&song_params(), &song, 2.0)[30_000..80_000], 1);
        let mut loud_song = song_map(&[(0.1, 1.9, 60.0)], 60.0, &[], 2.0);
        loud_song.bass_scale = 3.0;
        let mut p = song_params();
        p.song.bass = 1.0;
        p.song.focus = Focus::All;
        let out = run_song(&p, &loud_song, 2.0);
        let peak = out.iter().flatten().fold(0.0f32, |m, &x| m.max(x.abs()));
        assert!(peak <= 0.98, "{peak}");
        let with_bass = rms_ch(&out[30_000..80_000], 1);
        // The melody hand carries the voice plus a little bass spill; the
        // voice part must not have been ducked.
        assert!(with_bass >= quiet * 0.95, "voice {quiet} -> {with_bass}");
    }

    /// Song map where the other stem plays (activity 1.0) from 0.2 s to
    /// 1.8 s, with an optional instrument note and optional vocal notes.
    fn instrument_map(inst_note: Option<f32>, vocal: &[(f64, f64, f32)]) -> SongMap {
        use crate::song::Note;
        let mut m = song_map(vocal, 0.0, &[], 2.0);
        let mut act = vec![0u8; 200];
        act[20..180].fill(255);
        m.activity[STEM_OTHER] = act;
        if let Some(n) = inst_note {
            let mut midi = vec![0.0f32; 200];
            midi[20..180].fill(n);
            m.instrument = Melody {
                midi,
                level: vec![1.0; 200],
                notes: vec![Note { start: 0.2, end: 1.8, midi: n, level: 1.0, attack: true }],
                low: n - 4.0,
                high: n + 4.0,
            };
        }
        m
    }

    #[test]
    fn instruments_fill_the_melody_hand_when_nobody_sings() {
        let m = instrument_map(Some(60.0), &[]);
        let out = run_song(&song_params(), &m, 2.0);
        let seg = &out[30_000..80_000];
        let (l, r) = (rms_ch(seg, 0), rms_ch(seg, 1));
        assert!(r > 0.08 && l < r * 0.05, "left {l} right {r}");
        // Smooth by default; with the rough texture on, the envelope pulses
        // at 25 Hz (40 ms period).
        let mut p = song_params();
        p.song.instrument_texture = 1.0;
        let out = run_song(&p, &m, 2.0);
        let seg = &out[30_000..80_000];
        let env: Vec<f32> = seg.chunks(96).map(|c| c.iter().map(|f| f[1].abs()).fold(0.0, f32::max)).collect();
        let (lo, hi) = env.iter().fold((f32::MAX, 0.0f32), |(a, b), &x| (a.min(x), b.max(x)));
        assert!(lo < hi * 0.6, "texture too flat: {lo}..{hi}");
    }

    #[test]
    fn chords_without_a_pitch_are_still_felt() {
        let mut m = instrument_map(None, &[]);
        m.duration = 2.6;
        m.activity[STEM_OTHER].resize(260, 0);
        let out = run_song(&song_params(), &m, 2.6);
        assert!(rms_ch(&out[30_000..80_000], 1) > 0.05);
        assert!(rms_ch(&out[120_000..124_800], 1) < 0.01, "silent after the instruments stop");
    }

    #[test]
    fn instruments_step_back_while_the_voice_sings() {
        let alone = instrument_map(Some(60.0), &[]);
        let with_voice = instrument_map(Some(60.0), &[(0.1, 1.9, 64.0)]);
        let mut p = song_params();
        p.song.voice = 0.0; // measure only what the instruments add
        let a = rms_ch(&run_song(&p, &alone, 2.0)[30_000..80_000], 1);
        let b = rms_ch(&run_song(&p, &with_voice, 2.0)[30_000..80_000], 1);
        assert!(b < a * 0.4, "alone {a} under the voice {b}");
    }

    #[test]
    fn simple_drums_play_only_the_pulse() {
        let mut m = song_map(&[], 0.0, &[0.5, 1.0, 1.5], 2.0);
        m.drums[1].kinds = KICK; // a weak accent that isn't on the pulse
        m.drums[1].strength = 0.5;
        let mut p = song_params();
        p.song.focus = Focus::Drums;
        let out = run_song(&p, &m, 2.0);
        let at = |t: f64| rms_ch(&out[(t * 48_000.0) as usize + 50..(t * 48_000.0) as usize + 1500], 0);
        assert!(at(0.5) > 0.05 && at(1.5) > 0.05 && at(1.0) < 1e-3);
        p.song.rich = true;
        let out = run_song(&p, &m, 2.0);
        assert!(rms_ch(&out[48_050..49_500], 0) > 0.05, "Rich plays the off-pulse accent");
    }

    #[test]
    fn the_voice_steps_back_for_a_drum_hit_and_returns() {
        let m = song_map(&[(0.1, 1.9, 60.0)], 0.0, &[1.0], 2.0);
        // The drums' own sound is left out: the same song, but with the hit's tap taken off.
        let voice = |room: f32| {
            let mut p = song_params();
            p.song.drum_room = room;
            let with = run_song(&p, &m, 2.0);
            p.song.voice = 0.0;
            let tap = run_song(&p, &m, 2.0);
            let only: Vec<[f32; 2]> = with.iter().zip(&tap).map(|(a, b)| [a[0] - b[0], a[1] - b[1]]).collect();
            (rms_ch(&only[48_000..49_200], 1), rms_ch(&only[67_200..72_000], 1))
        };
        let (even, even_after) = voice(0.0);
        let (hit, after) = voice(1.0);
        assert!(hit < even * 0.45, "at the hit {hit}, without room {even}");
        assert!((after - even_after).abs() < even_after * 0.1, "back again: {after} against {even_after}");
    }

    #[test]
    fn a_held_syllable_fades_and_the_next_one_stands_out() {
        let m = song_map(&[(0.1, 0.9, 60.0), (0.9, 1.8, 60.0)], 0.0, &[], 2.0);
        let mut p = song_params();
        p.song.syllables = 1.0;
        let out = run_song(&p, &m, 2.0);
        let (held, next) = (rms_ch(&out[38_000..42_000], 1), rms_ch(&out[43_500..46_500], 1));
        assert!(next > held * 2.5, "held {held} next {next}");
        assert!(held > 0.03, "a long note never disappears: {held}");
    }

    /// Sung without a break, five syllables a second: the slider goes from one hum to pulses.
    #[test]
    fn the_syllables_slider_takes_them_apart() {
        let mut m = song_map(&[(0.0, 4.0, 60.0)], 0.0, &[], 4.0);
        m.syllables = (1..20).map(|i| i as f64 * 0.2).collect();
        // How much louder a syllable starts than it's right before (dB).
        let step = |syllables: f32| {
            let mut p = song_params();
            p.song.syllables = syllables;
            let out = run_song(&p, &m, 4.0);
            let part = |from: f64, to: f64| {
                let at = |s: f64| ((2.0 + s) * RATE as f64) as usize;
                rms_ch(&out[at(from)..at(to)], 1).max(1e-4)
            };
            20.0 * (part(0.005, 0.035) / part(-0.03, -0.005)).log10()
        };
        let steps = [0.0, 0.35, 0.7, 1.0].map(step);
        println!("{steps:.1?} dB");
        assert!(steps[0].abs() < 1.5 && steps.windows(2).all(|w| w[1] > w[0] + 3.0), "{steps:?}");
    }

    #[test]
    fn quiet_parts_are_quieter_with_dynamics() {
        let mut m = song_map(&[(0.0, 4.0, 60.0)], 60.0, &[], 4.0);
        m.loudness = (0..40).map(|i| if i < 20 { -12.0 } else { 0.0 }).collect();
        let ratio = |dynamics: f32, hand: usize| {
            let mut p = song_params();
            p.song.dynamics = dynamics;
            let out = run_song(&p, &m, 4.0);
            rms_ch(&out[40_000..80_000], hand) / rms_ch(&out[130_000..180_000], hand)
        };
        for hand in 0..2 {
            assert!((ratio(0.0, hand) - 1.0).abs() < 0.05);
            assert!((0.2..0.35).contains(&ratio(1.0, hand)), "{}", ratio(1.0, hand));
        }
    }

    #[test]
    fn leaving_song_mode_fades_instead_of_clicking() {
        let song = song_map(&[(0.0, 3.0, 60.0)], 60.0, &[], 3.0);
        let mut e = FeelEngine::new();
        e.open();
        let mut p = song_params();
        let input = vec![[0.0f32; 2]; 480];
        let mut out = vec![[0.0f32; 2]; 480];
        let mut all = Vec::new();
        for k in 0..200 {
            if k == 100 {
                p.mode = FeelMode::Subwoofer;
            }
            e.process(&input, &mut out, k as f64 * 0.01, &p, None, Some(&song));
            all.extend_from_slice(&out);
        }
        // The melody hand (right) must not jump at the switch.
        let max_step = all[47_000..50_000].windows(2).map(|w| (w[1][1] - w[0][1]).abs()).fold(0.0f32, f32::max);
        assert!(max_step < 0.06, "{max_step}");
    }

    #[test]
    fn a_song_without_bass_is_not_pushed_to_full_strength() {
        let mut e = FeelEngine::new();
        // The mix's bass is at the target level (gain 1); the bass stem is
        // nearly silent: the stem may be raised at most 2x.
        e.mix_gain = 1.0;
        e.song_bass = 0.001;
        assert!((e.song_gain() - 2.0).abs() < 1e-4, "{}", e.song_gain());
        // A real bass stem gets its own normal auto-gain.
        e.song_bass = 0.4;
        assert!((e.song_gain() - 0.5).abs() < 1e-4);
    }

    #[test]
    fn old_settings_without_song_params_still_load() {
        let json = r#"{"mode":"subwoofer","master":0.8,"sub":{"intensity":0.85,"punch":0.8,"depth":0.55,"crossover":110.0,"smoothness":0.3,"width":1.0,"mono":false},"beat":{"kick":1.0,"snare":0.7,"hat":0.35,"intensity":0.85},"hybrid_bed":0.4}"#;
        let p: FeelParams = serde_json::from_str(json).unwrap();
        assert_eq!(p.song, SongParams::default());
        let p: FeelParams = serde_json::from_str(&json.replace("subwoofer", "song")).unwrap();
        assert_eq!(p.mode, FeelMode::Song);
    }

    #[test]
    fn mono_switch_collapses_stereo() {
        let mut e = FeelEngine::new();
        e.open();
        let mut p = FeelParams::default();
        p.sub.mono = true;
        let input: Vec<[f32; 2]> = sine(70.0, 1.0, 0.3).into_iter().map(|f| [f[0], 0.0]).collect();
        let out = run(&mut e, &input, &p, None);
        let (l, r) = out[30_000..].iter().fold((0.0, 0.0), |(l, r), f| (l + f[0].abs(), r + f[1].abs()));
        assert!((l - r).abs() / l.max(1e-6) < 0.05);
    }

    #[test]
    fn parameter_jumps_do_not_click() {
        let mut e = FeelEngine::new();
        e.open();
        let input = sine(80.0, 1.0, 0.3);
        let mut p = FeelParams::default();
        let mut out = vec![[0.0; 2]; input.len()];
        let mut max_step = 0.0f32;
        for (k, (i, o)) in input.chunks(480).zip(out.chunks_mut(480)).enumerate() {
            if k == 50 {
                p.sub = Preset::Rumble.params();
                p.master = 1.0;
            }
            e.process(i, o, k as f64 * 0.01, &p, None, None);
        }
        for w in out[24_000..].windows(2) {
            max_step = max_step.max((w[1][0] - w[0][0]).abs());
        }
        // An 80 Hz tone at <1.0 amplitude moves at most ~0.01 per sample;
        // allow some headroom but no jumps.
        assert!(max_step < 0.03, "{max_step}");
    }
}
