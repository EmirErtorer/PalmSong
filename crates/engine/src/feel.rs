//! Turns music into the haptic signal for the two voice coils (48 kHz).
//!
//! Subwoofer (default): steep LR4 crossover, a sub/upper-bass split, octave
//! translation of very low content into the actuators' responsive band,
//! transient shaping driven by a detector and by the pre-analysed kicks,
//! per-song auto-gain, compression and a lookahead limiter.
//!
//! Beat: designed events from the analysis (kick thump, snare tap, hat tick),
//! panned by the stereo image. Hybrid: a quiet bass bed under Beat.

use serde::{Deserialize, Serialize};

use crate::analysis::{Analysis, HAT, KICK, SNARE};
use crate::dsp::{
    Biquad, Compressor, Crossover, Envelope, Fade, Limiter, Lr4, Smoothed, soft_clip,
};

pub const RATE: f32 = 48_000.0;

/// Body RMS the auto-gain aims for (linear, before intensity).
const AUTO_TARGET: f32 = 0.2;
/// Where the sub band is split from the upper bass.
const SUB_SPLIT_HZ: f32 = 55.0;
/// Final safety ceiling for the actuators.
const CEILING: f32 = 0.92;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum FeelMode {
    #[default]
    Subwoofer,
    Beat,
    Hybrid,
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
        SubwooferParams {
            intensity,
            punch,
            depth,
            crossover,
            smoothness,
            width,
            mono: false,
        }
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
        BeatParams {
            kick: 1.0,
            snare: 0.7,
            hat: 0.35,
            intensity: 0.85,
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
}

impl Default for FeelParams {
    fn default() -> Self {
        FeelParams {
            mode: FeelMode::Subwoofer,
            master: 0.8,
            sub: SubwooferParams::default(),
            beat: BeatParams::default(),
            hybrid_bed: 0.4,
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
    const IDLE: Voice = Voice {
        kind: VoiceKind::Kick,
        t: 0.0,
        phase: 0.0,
        amp: 0.0,
        gl: 0.0,
        gr: 0.0,
        noise: 1,
        active: false,
    };

    #[inline]
    fn tick(&mut self) -> f32 {
        let t = self.t;
        let (f, env, len) = match self.kind {
            // Deep short thump: pitch drop into the actuators' sweet spot.
            VoiceKind::Kick => (
                55.0 + 55.0 * (-t / 0.03).exp(),
                (1.0 - (-t / 0.0015).exp()) * (-t / 0.075).exp(),
                0.3,
            ),
            // Sharp tap: a bright click into a short body.
            VoiceKind::Snare => (
                if t < 0.004 { 320.0 } else { 180.0 },
                (1.0 - (-t / 0.0007).exp()) * (-t / 0.032).exp(),
                0.16,
            ),
            // Faint tick.
            VoiceKind::Hat => (
                300.0,
                (1.0 - (-t / 0.0005).exp()) * (-t / 0.008).exp(),
                0.05,
            ),
            // Crisp click: two fast cycles, very short decay.
            VoiceKind::Click => (
                if t < 0.003 { 260.0 } else { 150.0 },
                (1.0 - (-t / 0.0003).exp()) * (-t / 0.012).exp(),
                0.06,
            ),
            VoiceKind::Soft => (130.0, (1.0 - (-t / 0.001).exp()) * (-t / 0.018).exp(), 0.08),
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
}

impl Default for FeelEngine {
    fn default() -> Self {
        Self::new()
    }
}

/// Equal-power pan, unity in the centre.
fn pan_gains(pan: f32) -> (f32, f32) {
    let a = (pan.clamp(-1.0, 1.0) + 1.0) * std::f32::consts::FRAC_PI_4;
    (
        a.cos() * std::f32::consts::SQRT_2,
        a.sin() * std::f32::consts::SQRT_2,
    )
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
        }
    }

    /// Clear filter state and re-find the event pointers (after a seek).
    pub fn reset(&mut self) {
        for c in &mut self.ch {
            c.reset();
        }
        self.limiter.reset();
        self.voices = [Voice::IDLE; 24];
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
        self.auto_gain.set(g);
    }

    fn apply_params(&mut self, p: &FeelParams) {
        let s = &p.sub;
        self.intensity.set(s.intensity * p.master);
        self.punch.set(s.punch);
        self.depth.set(s.depth);
        self.smooth.set(s.smoothness);
        self.width
            .set(if s.mono { 0.0 } else { s.width.clamp(0.0, 1.5) });
        let xo = s.crossover.clamp(50.0, 200.0);
        for c in &mut self.ch {
            c.xover.set_freq(xo);
        }
        let cut = 120.0 + (1.0 - s.smoothness) * 160.0;
        if (cut - self.tone_cut).abs() > 1.0 {
            self.tone_cut = cut;
            for c in &mut self.ch {
                c.tone
                    .retune(Biquad::lowpass(RATE, cut, std::f32::consts::FRAC_1_SQRT_2));
            }
        }
        let (sub_mix, beat_mix, bed) = match p.mode {
            FeelMode::Subwoofer => (1.0, 0.0, 1.0),
            FeelMode::Beat => (0.0, p.beat.intensity * p.master, 1.0),
            FeelMode::Hybrid => (1.0, p.beat.intensity * p.master * 0.9, p.hybrid_bed),
        };
        self.sub_mix.set(sub_mix);
        self.beat_mix.set(beat_mix);
        self.bed.set(bed);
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
        let slot = self
            .voices
            .iter()
            .position(|v| !v.active)
            .unwrap_or_else(|| {
                // Steal the oldest voice.
                let mut oldest = 0;
                for (i, v) in self.voices.iter().enumerate() {
                    if v.t > self.voices[oldest].t {
                        oldest = i;
                    }
                }
                oldest
            });
        self.voices[slot] = Voice {
            kind,
            t: 0.0,
            phase: 0.0,
            amp,
            gl,
            gr,
            noise: seed | 1,
            active: true,
        };
    }

    /// Process one block. `input` is the 48 kHz haptic feed, `t0` the track
    /// time (s) of its first frame. Writes the actuator signal to `out`.
    pub fn process(
        &mut self,
        input: &[[f32; 2]],
        out: &mut [[f32; 2]],
        t0: f64,
        p: &FeelParams,
        analysis: Option<&Analysis>,
    ) {
        self.apply_params(p);
        let dt = 1.0 / RATE as f64;
        // Re-sync event pointers if time jumped (seek) or ran backwards.
        if let Some(a) = analysis
            && (t0 < self.last_time - 0.01 || t0 > self.last_time + 0.25)
        {
            self.next_onset = a.onset_index(t0);
            self.kick_idx = a.onset_index(t0 - 0.1);
        }
        let mut sub_peak = 0.0f32;
        let mut bass_peak = 0.0f32;
        let mut kick_peak = 0.0f32;
        for (i, (inp, o)) in input.iter().zip(out.iter_mut()).enumerate() {
            let t = t0 + i as f64 * dt;

            // Events crossing into this sample.
            let mut kick_env = 0.0f32;
            if let Some(a) = analysis {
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
                        self.spawn(
                            VoiceKind::Kick,
                            b.kick * (0.45 + 0.55 * on.strength),
                            on.pan * 0.6,
                            i as u32,
                        );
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
                        self.spawn(
                            VoiceKind::Hat,
                            b.hat * 0.45 * (0.4 + 0.6 * on.strength),
                            on.pan,
                            0,
                        );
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

            // ---- Subwoofer chain ----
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
            let trans = if s > 1e-5 {
                (f / s - 1.0).clamp(0.0, 2.5)
            } else {
                0.0
            };
            let sustain = 0.45 + 0.55 * smooth;
            let shape = sustain + punch * (0.9 * trans + 1.6 * kick_env);
            let ag = self.auto_gain.tick();
            for (c, b) in body.iter_mut().enumerate() {
                *b = self.ch[c].tone.process(*b * shape * ag);
            }
            let cg = self.comp.gain(body[0].abs().max(body[1].abs()));
            let intensity = self.intensity.tick();
            let game_bed = self.game_bed.tick();
            let sub_mix = self.sub_mix.tick() * self.bed.tick() * game_bed;
            let mut l = body[0] * cg * intensity * sub_mix;
            let mut r = body[1] * cg * intensity * sub_mix;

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

            let (ll, lr) = self.limiter.process(l, r);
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
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::Onset;
    use crate::testsignals::kick;

    fn run(
        engine: &mut FeelEngine,
        input: &[[f32; 2]],
        p: &FeelParams,
        a: Option<&Analysis>,
    ) -> Vec<[f32; 2]> {
        let mut out = vec![[0.0; 2]; input.len()];
        for (k, (i, o)) in input.chunks(480).zip(out.chunks_mut(480)).enumerate() {
            engine.process(i, o, k as f64 * 0.01, p, a);
        }
        out
    }

    fn open(e: &mut FeelEngine) {
        e.fade.fade_in();
        for _ in 0..4800 {
            e.fade.tick();
        }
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
        open(&mut e);
        let p = FeelParams {
            master: 1.0,
            sub: SubwooferParams {
                intensity: 1.0,
                punch: 1.0,
                depth: 1.0,
                ..Default::default()
            },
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
        open(&mut e);
        let p = FeelParams::default();
        let bass = rms(&run(&mut e, &sine(70.0, 1.0, 0.3), &p, None)[24_000..]);
        let mut e = FeelEngine::new();
        open(&mut e);
        let treble = rms(&run(&mut e, &sine(2000.0, 1.0, 0.3), &p, None)[24_000..]);
        assert!(treble < bass * 0.01, "treble {treble} vs bass {bass}");
    }

    #[test]
    fn depth_translates_deep_sub_up_an_octave() {
        // A 32 Hz tone: with depth, energy appears at 64 Hz.
        let measure = |depth: f32| {
            let mut e = FeelEngine::new();
            open(&mut e);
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
            open(&mut e);
            let mut p = FeelParams::default();
            p.sub.punch = punch;
            let out = run(&mut e, &audio, &p, None);
            // Peak during a kick vs RMS between kicks.
            let hit = out[52_000..52_000 + 4000]
                .iter()
                .fold(0.0f32, |m, f| m.max(f[0].abs()));
            let gap = rms(&out[52_000 + 7000..52_000 + 11_000]);
            hit / gap.max(1e-6)
        };
        assert!(
            ratio(1.0) > ratio(0.0) * 1.25,
            "{} vs {}",
            ratio(1.0),
            ratio(0.0)
        );
    }

    #[test]
    fn auto_gain_evens_out_quiet_and_loud_songs() {
        let level = |amp: f32| {
            let mut e = FeelEngine::new();
            open(&mut e);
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
        assert!(
            db.abs() < 3.0,
            "quiet {quiet} loud {loud}: {db:.1} dB apart"
        );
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
        open(&mut e);
        let p = FeelParams {
            mode: FeelMode::Beat,
            ..Default::default()
        };
        let silence = vec![[0.0f32; 2]; 48_000];
        let out = run(&mut e, &silence, &p, Some(&a));
        // Energy right after each event, near silence before the first one.
        let pre = rms(&out[1000..4000]);
        let hit = rms(&out[4800 + 200..4800 + 3000]);
        assert!(hit > 0.05 && pre < 1e-3, "pre {pre} hit {hit}");
    }

    #[test]
    fn mono_switch_collapses_stereo() {
        let mut e = FeelEngine::new();
        open(&mut e);
        let mut p = FeelParams::default();
        p.sub.mono = true;
        let input: Vec<[f32; 2]> = sine(70.0, 1.0, 0.3)
            .into_iter()
            .map(|f| [f[0], 0.0])
            .collect();
        let out = run(&mut e, &input, &p, None);
        let (l, r) = out[30_000..]
            .iter()
            .fold((0.0, 0.0), |(l, r), f| (l + f[0].abs(), r + f[1].abs()));
        assert!((l - r).abs() / l.max(1e-6) < 0.05);
    }

    #[test]
    fn parameter_jumps_do_not_click() {
        let mut e = FeelEngine::new();
        open(&mut e);
        let input = sine(80.0, 1.0, 0.3);
        let mut p = FeelParams::default();
        let mut out = vec![[0.0; 2]; input.len()];
        let mut max_step = 0.0f32;
        for (k, (i, o)) in input.chunks(480).zip(out.chunks_mut(480)).enumerate() {
            if k == 50 {
                p.sub = Preset::Rumble.params();
                p.master = 1.0;
            }
            e.process(i, o, k as f64 * 0.01, &p, None);
        }
        for w in out[24_000..].windows(2) {
            max_step = max_step.max((w[1][0] - w[0][0]).abs());
        }
        // An 80 Hz tone at <1.0 amplitude moves at most ~0.01 per sample;
        // allow some headroom but no jumps.
        assert!(max_step < 0.03, "{max_step}");
    }
}
