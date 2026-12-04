//! Lightbar, player LEDs and adaptive triggers, computed from the analysis
//! and the live meters. Pure functions of their inputs, so they are easy to
//! test; the device thread sends the result.

use dualsense::{TriggerEffect, triggers};
use serde::{Deserialize, Serialize};

use crate::analysis::Analysis;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum LightMode {
    Off,
    /// Colour and brightness follow the music's energy.
    Energy,
    /// A fixed colour.
    Static,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct LightSettings {
    pub mode: LightMode,
    pub flash_on_beats: bool,
    pub color: [u8; 3],
    /// 0..1
    pub brightness: f32,
    /// Player LEDs act as a level meter.
    pub led_meter: bool,
}

impl Default for LightSettings {
    fn default() -> Self {
        LightSettings {
            mode: LightMode::Energy,
            // Flashing light can trigger seizures: only for who asks for it.
            flash_on_beats: false,
            color: [120, 60, 255],
            brightness: 0.9,
            led_meter: true,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum TriggerMode {
    Off,
    /// A short resistance pulse on each downbeat.
    Downbeats,
    /// Resistance builds before drops and releases on the drop.
    Tension,
    /// Both of the above.
    Both,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct TriggerSettings {
    pub mode: TriggerMode,
    /// 0..1
    pub strength: f32,
}

impl Default for TriggerSettings {
    fn default() -> Self {
        TriggerSettings {
            mode: TriggerMode::Off,
            strength: 0.6,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightFrame {
    pub color: (u8, u8, u8),
    pub player_leds: u8,
    pub left: TriggerEffect,
    pub right: TriggerEffect,
}

/// Live inputs for one frame.
#[derive(Clone, Copy, Debug, Default)]
pub struct LightInputs {
    pub playing: bool,
    pub position: f64,
    /// Haptic output level 0..1 (max of L/R envelopes).
    pub level: f32,
    pub bass: f32,
    pub kick: f32,
}

fn hsv(h: f32, s: f32, v: f32) -> (f32, f32, f32) {
    let h = (h.rem_euclid(1.0)) * 6.0;
    let c = v * s;
    let x = c * (1.0 - ((h % 2.0) - 1.0).abs());
    let m = v - c;
    let (r, g, b) = match h as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    (r + m, g + m, b + m)
}

pub struct LightEngine {
    flash: f32,
    last_beat: Option<usize>,
    last_downbeat: Option<usize>,
    pulse_until: f64,
    smooth_energy: f32,
}

impl Default for LightEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl LightEngine {
    pub fn new() -> LightEngine {
        LightEngine {
            flash: 0.0,
            last_beat: None,
            last_downbeat: None,
            pulse_until: -1.0,
            smooth_energy: 0.0,
        }
    }

    /// Compute one frame (called ~60 times a second, `dt` seconds apart).
    pub fn frame(
        &mut self,
        inp: &LightInputs,
        a: Option<&Analysis>,
        ls: &LightSettings,
        ts: &TriggerSettings,
        dt: f32,
    ) -> LightFrame {
        let t = inp.position;
        // Beat detection: from the analysis if present, else live kicks.
        let mut beat_now = false;
        let mut downbeat_now = false;
        if let Some(a) = a.filter(|_| inp.playing) {
            let bi = a.beat_index(t + 0.01);
            if bi > 0 && Some(bi) != self.last_beat && t - a.beats[bi - 1] < 0.08 {
                beat_now = true;
                self.last_beat = Some(bi);
            }
            let di = a.downbeats.partition_point(|&d| d < t + 0.01);
            if di > 0 && Some(di) != self.last_downbeat && t - a.downbeats[di - 1] < 0.08 {
                downbeat_now = true;
                self.last_downbeat = Some(di);
            }
        } else if inp.playing && inp.kick > 0.6 && self.flash < 0.3 {
            beat_now = true;
        }
        if beat_now && ls.flash_on_beats {
            self.flash = if downbeat_now { 1.0 } else { 0.7 };
        }
        self.flash = (self.flash - dt / 0.14).max(0.0);

        let energy = match a {
            Some(a) if inp.playing => a.energy_at(t),
            _ => inp.level,
        };
        let k = (dt / 0.25).min(1.0);
        self.smooth_energy += (energy - self.smooth_energy) * k;
        let e = self.smooth_energy.clamp(0.0, 1.0);

        let (r, g, b) = match ls.mode {
            LightMode::Off => (0.0, 0.0, 0.0),
            LightMode::Static => {
                let v = ls.brightness * if inp.playing { 0.6 + 0.4 * e } else { 0.5 };
                (
                    ls.color[0] as f32 / 255.0 * v,
                    ls.color[1] as f32 / 255.0 * v,
                    ls.color[2] as f32 / 255.0 * v,
                )
            }
            LightMode::Energy => {
                if inp.playing {
                    // Calm = deep blue, building = violet/magenta, peak = hot red.
                    let hue = 0.66 - 0.66 * e.powf(0.8);
                    let v = ls.brightness * (0.18 + 0.82 * e);
                    hsv(hue, 0.95, v)
                } else {
                    let v = ls.brightness * 0.25;
                    hsv(0.7, 0.8, v)
                }
            }
        };
        // Flash towards white.
        let f = if ls.mode == LightMode::Off {
            0.0
        } else {
            self.flash * ls.brightness
        };
        let mix = |c: f32| ((c + (1.0 - c) * f * 0.85).clamp(0.0, 1.0) * 255.0) as u8;
        let color = (mix(r), mix(g), mix(b));

        let player_leds = if ls.led_meter && inp.playing {
            // Centre-out meter on the five LEDs. Without flashes it only
            // follows how the song builds up, or it would blink on every beat.
            let level = if ls.flash_on_beats { inp.level } else { e };
            let n = (level.clamp(0.0, 1.0) * 5.0 + 0.3) as u8;
            [0b00000, 0b00100, 0b01110, 0b01110, 0b11111, 0b11111][n.min(5) as usize]
        } else {
            0
        };

        let (left, right) = self.triggers(t, inp.playing, downbeat_now, a, ts);
        LightFrame {
            color,
            player_leds,
            left,
            right,
        }
    }

    fn triggers(
        &mut self,
        t: f64,
        playing: bool,
        downbeat_now: bool,
        a: Option<&Analysis>,
        ts: &TriggerSettings,
    ) -> (TriggerEffect, TriggerEffect) {
        let off = triggers::off();
        if !playing || ts.mode == TriggerMode::Off {
            return (off, off);
        }
        let s = ts.strength.clamp(0.0, 1.0);
        let tension = matches!(ts.mode, TriggerMode::Tension | TriggerMode::Both);
        let pulses = matches!(ts.mode, TriggerMode::Downbeats | TriggerMode::Both);
        if let Some(a) = a {
            if tension {
                // 8 s before a drop: resistance builds; 0.3 s after: a kick.
                if let Some(&d) = a.drops.iter().find(|&&d| d > t - 0.3 && d < t + 8.0) {
                    if t >= d {
                        let e = triggers::vibration(0, (3.0 + 5.0 * s) as u8, 40);
                        return (e, e);
                    }
                    let p = (1.0 - (d - t) / 8.0).clamp(0.0, 1.0) as f32;
                    let strength = (1.0 + p * 7.0 * s).round() as u8;
                    let pos = (6.0 - p * 5.0).round() as u8;
                    let e = triggers::feedback(pos, strength.max(1));
                    return (e, e);
                }
            }
            if pulses {
                if downbeat_now {
                    self.pulse_until = t + 0.09;
                }
                if t < self.pulse_until {
                    let e = triggers::feedback(1, (2.0 + 6.0 * s) as u8);
                    return (e, e);
                }
            }
        }
        (off, off)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn analysis_with(beats: Vec<f64>, drops: Vec<f64>) -> Analysis {
        let mut a = crate::analysis::Analyzer::new().finish();
        a.downbeats = beats.iter().step_by(4).copied().collect();
        a.beats = beats;
        a.drops = drops;
        a.energy = vec![0.5; 4000];
        a.env_rate = 46.875;
        a
    }

    #[test]
    fn flashes_on_beats_and_decays() {
        let a = analysis_with((0..40).map(|i| i as f64 * 0.5).collect(), vec![]);
        let mut le = LightEngine::new();
        let ls = LightSettings { flash_on_beats: true, ..Default::default() };
        let ts = TriggerSettings::default();
        let mut brightest = 0u8;
        let mut dimmest = 255u8;
        for k in 0..60 {
            let inp = LightInputs {
                playing: true,
                position: 2.0 + k as f64 / 60.0,
                ..Default::default()
            };
            let f = le.frame(&inp, Some(&a), &ls, &ts, 1.0 / 60.0);
            let sum = f.color.0.max(f.color.1).max(f.color.2);
            brightest = brightest.max(sum);
            dimmest = dimmest.min(sum);
        }
        assert!(brightest > dimmest + 60, "{brightest} vs {dimmest}");
    }

    #[test]
    fn tension_builds_before_a_drop_then_releases() {
        let a = analysis_with((0..80).map(|i| i as f64 * 0.5).collect(), vec![20.0]);
        let mut le = LightEngine::new();
        let ls = LightSettings::default();
        let ts = TriggerSettings {
            mode: TriggerMode::Tension,
            strength: 1.0,
        };
        let at = |le: &mut LightEngine, t: f64| {
            le.frame(
                &LightInputs {
                    playing: true,
                    position: t,
                    ..Default::default()
                },
                Some(&a),
                &ls,
                &ts,
                1.0 / 60.0,
            )
        };
        let early = at(&mut le, 13.0).left;
        let late = at(&mut le, 19.5).left;
        let after = at(&mut le, 20.1).left;
        let long_after = at(&mut le, 25.0).left;
        assert_eq!(early.mode, triggers::MODE_FEEDBACK);
        assert_ne!(early, late, "resistance should change as the drop nears");
        assert_eq!(after.mode, triggers::MODE_VIBRATION);
        assert_eq!(long_after.mode, triggers::MODE_OFF);
    }

    #[test]
    fn everything_off_when_stopped() {
        let mut le = LightEngine::new();
        let f = le.frame(
            &LightInputs::default(),
            None,
            &LightSettings::default(),
            &TriggerSettings {
                mode: TriggerMode::Both,
                strength: 1.0,
            },
            0.016,
        );
        assert_eq!(f.left.mode, triggers::MODE_OFF);
        assert_eq!(f.player_leds, 0);
    }
}
