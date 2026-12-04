//! Byte layouts of the DualSense USB reports.
//!
//! Every offset here is taken from the Linux `hid-playstation.c` driver,
//! SDL's `SDL_hidapi_ps5.c` and `dualsensectl`. See docs/PROTOCOL.md for the
//! full table and the citations.

use serde::Serialize;

pub const VID_SONY: u16 = 0x054C;
pub const PID_DUALSENSE: u16 = 0x0CE6;
pub const PID_DUALSENSE_EDGE: u16 = 0x0DF2;

pub const INPUT_REPORT_USB: u8 = 0x01;
pub const INPUT_REPORT_USB_SIZE: usize = 64;
pub const INPUT_REPORT_BT: u8 = 0x31;
pub const OUTPUT_REPORT_USB: u8 = 0x02;
/// Report ID plus the 47 byte common block, the size SDL writes over USB.
pub const OUTPUT_REPORT_USB_SIZE: usize = 48;
pub const FEATURE_PAIRING_INFO: u8 = 0x09;
pub const FEATURE_FIRMWARE_INFO: u8 = 0x20;

// valid_flag0
pub const FLAG0_COMPATIBLE_VIBRATION: u8 = 1 << 0;
pub const FLAG0_HAPTICS_SELECT: u8 = 1 << 1;
pub const FLAG0_RIGHT_TRIGGER: u8 = 1 << 2;
pub const FLAG0_LEFT_TRIGGER: u8 = 1 << 3;
pub const FLAG0_HEADPHONE_VOLUME: u8 = 1 << 4;
pub const FLAG0_SPEAKER_VOLUME: u8 = 1 << 5;
pub const FLAG0_MIC_VOLUME: u8 = 1 << 6;
pub const FLAG0_AUDIO_CONTROL: u8 = 1 << 7;
// valid_flag1
pub const FLAG1_MIC_MUTE_LED: u8 = 1 << 0;
pub const FLAG1_POWER_SAVE_CONTROL: u8 = 1 << 1;
pub const FLAG1_LIGHTBAR: u8 = 1 << 2;
pub const FLAG1_RELEASE_LEDS: u8 = 1 << 3;
pub const FLAG1_PLAYER_LEDS: u8 = 1 << 4;
pub const FLAG1_HAPTIC_LOW_PASS: u8 = 1 << 5;
pub const FLAG1_VIBRATION_ATTENUATION: u8 = 1 << 6;
pub const FLAG1_AUDIO_CONTROL2: u8 = 1 << 7;
// valid_flag2
pub const FLAG2_LED_BRIGHTNESS: u8 = 1 << 0;
pub const FLAG2_LIGHTBAR_SETUP: u8 = 1 << 1;
pub const FLAG2_COMPATIBLE_VIBRATION2: u8 = 1 << 2;
// power_save_control
pub const POWER_SAVE_HAPTICS: u8 = 1 << 2;
pub const POWER_SAVE_MIC_MUTE: u8 = 1 << 4;
pub const POWER_SAVE_HAPTICS_MUTE: u8 = 1 << 7;
// lightbar_setup
pub const LIGHTBAR_SETUP_LIGHT_OUT: u8 = 1 << 1;
// audio_flags output path (bits 4..5): 0 = L/R to headphone, 3 = R to speaker
pub const AUDIO_OUTPUT_PATH_SHIFT: u8 = 4;

/// Offsets inside the 47 byte common block (add 1 for the USB report).
mod off {
    pub const VALID0: usize = 0;
    pub const VALID1: usize = 1;
    pub const MOTOR_RIGHT: usize = 2;
    pub const MOTOR_LEFT: usize = 3;
    pub const SPEAKER_VOLUME: usize = 5;
    pub const AUDIO_FLAGS: usize = 7;
    pub const MUTE_LED: usize = 8;
    pub const POWER_SAVE: usize = 9;
    pub const RIGHT_TRIGGER: usize = 10;
    pub const LEFT_TRIGGER: usize = 21;
    pub const REDUCE_MOTOR_POWER: usize = 36;
    pub const VALID2: usize = 38;
    pub const HAPTICS_FLAGS: usize = 39;
    pub const LIGHTBAR_SETUP: usize = 41;
    pub const LED_BRIGHTNESS: usize = 42;
    pub const PLAYER_LEDS: usize = 43;
    pub const RED: usize = 44;
    pub const GREEN: usize = 45;
    pub const BLUE: usize = 46;
}

/// One adaptive trigger effect: mode byte plus ten parameter bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize)]
pub struct TriggerEffect {
    pub mode: u8,
    pub params: [u8; 10],
}

/// How the actuators are driven.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum VibrationMode {
    /// Voice coils play the USB audio channels 3 and 4.
    Audio,
    /// Classic rumble emulation: the firmware turns two motor values into
    /// vibration. `v2` is the newer curve used by firmware 2.24+.
    Rumble { left: u8, right: u8, v2: bool },
}

/// Everything we may want to put into one output report. Fields that are
/// `None` are left untouched on the controller (their valid flag stays 0).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct OutputState {
    pub vibration: Option<VibrationMode>,
    /// Keep the haptics block powered and unmuted (sent with POWER_SAVE_CONTROL).
    pub haptics_power: bool,
    /// Firmware haptic low-pass filter (smooths the voice coil signal).
    pub haptic_low_pass: Option<bool>,
    /// Haptic / trigger attenuation, 0 (full) to 7.
    pub attenuation: Option<(u8, u8)>,
    pub lightbar: Option<(u8, u8, u8)>,
    pub lightbar_setup_fade_out: bool,
    pub player_leds: Option<u8>,
    /// 0 = high, 1 = medium, 2 = low.
    pub led_brightness: Option<u8>,
    pub left_trigger: Option<TriggerEffect>,
    pub right_trigger: Option<TriggerEffect>,
    pub mute_led: Option<u8>,
    /// Route speaker output path and set speaker volume (0x3d..=0x64).
    pub speaker: Option<(u8, u8)>,
}

impl OutputState {
    /// The state that turns the voice coils over to the USB audio stream.
    pub fn audio_haptics() -> Self {
        OutputState {
            vibration: Some(VibrationMode::Audio),
            haptics_power: true,
            attenuation: Some((0, 0)),
            ..Default::default()
        }
    }

    /// Add what a newer state changes, for sending both as one message. Of two
    /// rumble levels the stronger one counts, so that a short kick between two
    /// messages isn't lost.
    pub fn merge(&mut self, newer: &OutputState) {
        use VibrationMode::Rumble;
        self.vibration = match (self.vibration, newer.vibration) {
            (Some(Rumble { left: a, right: b, .. }), Some(Rumble { left, right, v2 })) => Some(Rumble {
                left: left.max(a),
                right: right.max(b),
                v2,
            }),
            (old, new) => new.or(old),
        };
        self.haptics_power |= newer.haptics_power;
        self.lightbar_setup_fade_out |= newer.lightbar_setup_fade_out;
        self.haptic_low_pass = newer.haptic_low_pass.or(self.haptic_low_pass);
        self.attenuation = newer.attenuation.or(self.attenuation);
        self.lightbar = newer.lightbar.or(self.lightbar);
        self.player_leds = newer.player_leds.or(self.player_leds);
        self.led_brightness = newer.led_brightness.or(self.led_brightness);
        self.left_trigger = newer.left_trigger.or(self.left_trigger);
        self.right_trigger = newer.right_trigger.or(self.right_trigger);
        self.mute_led = newer.mute_led.or(self.mute_led);
        self.speaker = newer.speaker.or(self.speaker);
    }

    /// Build the 47 byte common block.
    pub fn common_block(&self) -> [u8; 47] {
        let mut c = [0u8; 47];
        match self.vibration {
            Some(VibrationMode::Audio) => {
                // Leaving the rumble bits clear hands the actuators back to
                // the audio stream (SDL: "Leaving emulated rumble bits off
                // will restore audio haptics").
            }
            Some(VibrationMode::Rumble { left, right, v2 }) => {
                c[off::VALID0] |= FLAG0_HAPTICS_SELECT;
                if v2 {
                    c[off::VALID2] |= FLAG2_COMPATIBLE_VIBRATION2;
                } else {
                    c[off::VALID0] |= FLAG0_COMPATIBLE_VIBRATION;
                }
                c[off::MOTOR_LEFT] = left;
                c[off::MOTOR_RIGHT] = right;
            }
            None => {}
        }
        if self.haptics_power {
            c[off::VALID1] |= FLAG1_POWER_SAVE_CONTROL;
            // All power-save bits clear: touch, motion, haptics, audio on;
            // haptics and speaker not muted.
            c[off::POWER_SAVE] = 0;
        }
        if let Some(lp) = self.haptic_low_pass {
            c[off::VALID1] |= FLAG1_HAPTIC_LOW_PASS;
            c[off::HAPTICS_FLAGS] = lp as u8;
        }
        if let Some((haptic, trigger)) = self.attenuation {
            c[off::VALID1] |= FLAG1_VIBRATION_ATTENUATION;
            c[off::REDUCE_MOTOR_POWER] = (haptic & 0x07) | ((trigger & 0x07) << 4);
        }
        if let Some((r, g, b)) = self.lightbar {
            c[off::VALID1] |= FLAG1_LIGHTBAR;
            c[off::RED] = r;
            c[off::GREEN] = g;
            c[off::BLUE] = b;
        }
        if self.lightbar_setup_fade_out {
            c[off::VALID2] |= FLAG2_LIGHTBAR_SETUP;
            c[off::LIGHTBAR_SETUP] = LIGHTBAR_SETUP_LIGHT_OUT;
        }
        if let Some(leds) = self.player_leds {
            c[off::VALID1] |= FLAG1_PLAYER_LEDS;
            c[off::PLAYER_LEDS] = leds & 0x1F;
        }
        if let Some(b) = self.led_brightness {
            c[off::VALID2] |= FLAG2_LED_BRIGHTNESS;
            c[off::LED_BRIGHTNESS] = b.min(2);
        }
        if let Some(t) = self.right_trigger {
            c[off::VALID0] |= FLAG0_RIGHT_TRIGGER;
            c[off::RIGHT_TRIGGER] = t.mode;
            c[off::RIGHT_TRIGGER + 1..off::RIGHT_TRIGGER + 11].copy_from_slice(&t.params);
        }
        if let Some(t) = self.left_trigger {
            c[off::VALID0] |= FLAG0_LEFT_TRIGGER;
            c[off::LEFT_TRIGGER] = t.mode;
            c[off::LEFT_TRIGGER + 1..off::LEFT_TRIGGER + 11].copy_from_slice(&t.params);
        }
        if let Some(m) = self.mute_led {
            c[off::VALID1] |= FLAG1_MIC_MUTE_LED;
            c[off::MUTE_LED] = m;
        }
        if let Some((path, volume)) = self.speaker {
            c[off::VALID0] |= FLAG0_AUDIO_CONTROL | FLAG0_SPEAKER_VOLUME;
            c[off::AUDIO_FLAGS] = (path & 0x03) << AUDIO_OUTPUT_PATH_SHIFT;
            c[off::SPEAKER_VOLUME] = volume;
        }
        c
    }

    /// Full USB output report (report ID 0x02 + common block).
    pub fn usb_report(&self) -> [u8; OUTPUT_REPORT_USB_SIZE] {
        let mut r = [0u8; OUTPUT_REPORT_USB_SIZE];
        r[0] = OUTPUT_REPORT_USB;
        r[1..48].copy_from_slice(&self.common_block());
        r
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Buttons {
    pub square: bool,
    pub cross: bool,
    pub circle: bool,
    pub triangle: bool,
    pub l1: bool,
    pub r1: bool,
    pub l2: bool,
    pub r2: bool,
    pub create: bool,
    pub options: bool,
    pub l3: bool,
    pub r3: bool,
    pub ps: bool,
    pub touchpad: bool,
    pub mute: bool,
    /// D-pad hat, 0 = up, clockwise to 7, 8 = released.
    pub hat: u8,
}

impl Buttons {
    /// Bitmask used by the game judge: one bit per lane button.
    pub fn mask(&self) -> u32 {
        let bits = [
            self.square,
            self.cross,
            self.circle,
            self.triangle,
            self.l1,
            self.r1,
            self.l2,
            self.r2,
            self.create,
            self.options,
            self.l3,
            self.r3,
            self.ps,
            self.touchpad,
            self.mute,
        ];
        bits.iter()
            .enumerate()
            .fold(0, |m, (i, &b)| if b { m | (1 << i) } else { m })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum ChargeState {
    Discharging,
    Charging,
    Full,
    Error(u8),
}

/// One finger on the touchpad. Positions run 0..1919 across (left to
/// right) and 0..1079 down (far edge to near edge).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Touch {
    pub down: bool,
    pub x: u16,
    pub y: u16,
}

pub const TOUCHPAD_W: u16 = 1920;
pub const TOUCHPAD_H: u16 = 1080;

impl Touch {
    /// A touch point at `p` (4 bytes): contact (bit 7 set = lifted), then
    /// 12-bit x and y packed little-endian.
    fn parse(p: &[u8]) -> Touch {
        Touch {
            down: p[0] & 0x80 == 0,
            x: u16::from(p[1]) | (u16::from(p[2] & 0x0F) << 8),
            y: u16::from(p[2] >> 4) | (u16::from(p[3]) << 4),
        }
    }
}

/// Parsed USB input report 0x01.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct InputState {
    pub left_stick: (u8, u8),
    pub right_stick: (u8, u8),
    pub l2: u8,
    pub r2: u8,
    pub seq: u8,
    pub buttons: Buttons,
    pub sensor_timestamp: u32,
    /// Raw gyro (pitch, yaw, roll) and accelerometer (x, y, z) counts; see
    /// `MotionCalibration` to turn them into deg/s and g.
    pub gyro: [i16; 3],
    pub accel: [i16; 3],
    /// Up to two fingers on the touchpad.
    pub touch: [Touch; 2],
    /// Battery level in percent (the controller reports tenths).
    pub battery_percent: u8,
    pub charge: ChargeState,
    pub headphones: bool,
    pub mic_plugged: bool,
    pub usb_data: bool,
}

fn i16_at(d: &[u8], i: usize) -> i16 {
    i16::from_le_bytes([d[i], d[i + 1]])
}

impl InputState {
    /// Parse a USB input report. `data` includes the report ID byte.
    pub fn parse_usb(data: &[u8]) -> Option<InputState> {
        if data.len() < INPUT_REPORT_USB_SIZE || data[0] != INPUT_REPORT_USB {
            return None;
        }
        Self::parse_common(&data[1..])
    }

    /// The part that USB and Bluetooth share.
    pub(crate) fn parse_common(d: &[u8]) -> Option<InputState> {
        if d.len() < INPUT_REPORT_USB_SIZE - 1 {
            return None;
        }
        let b0 = d[7];
        let b1 = d[8];
        let b2 = d[9];
        let buttons = Buttons {
            hat: b0 & 0x0F,
            square: b0 & 0x10 != 0,
            cross: b0 & 0x20 != 0,
            circle: b0 & 0x40 != 0,
            triangle: b0 & 0x80 != 0,
            l1: b1 & 0x01 != 0,
            r1: b1 & 0x02 != 0,
            l2: b1 & 0x04 != 0,
            r2: b1 & 0x08 != 0,
            create: b1 & 0x10 != 0,
            options: b1 & 0x20 != 0,
            l3: b1 & 0x40 != 0,
            r3: b1 & 0x80 != 0,
            ps: b2 & 0x01 != 0,
            touchpad: b2 & 0x02 != 0,
            mute: b2 & 0x04 != 0,
        };
        let status0 = d[52];
        let status1 = d[53];
        let level = status0 & 0x0F;
        let charge = match status0 >> 4 {
            0x0 => ChargeState::Discharging,
            0x1 => ChargeState::Charging,
            0x2 => ChargeState::Full,
            other => ChargeState::Error(other),
        };
        let battery_percent = match charge {
            ChargeState::Full => 100,
            _ => (level as u16 * 10 + 5).min(100) as u8,
        };
        Some(InputState {
            left_stick: (d[0], d[1]),
            right_stick: (d[2], d[3]),
            l2: d[4],
            r2: d[5],
            seq: d[6],
            buttons,
            sensor_timestamp: u32::from_le_bytes([d[27], d[28], d[29], d[30]]),
            gyro: [i16_at(d, 15), i16_at(d, 17), i16_at(d, 19)],
            accel: [i16_at(d, 21), i16_at(d, 23), i16_at(d, 25)],
            touch: [Touch::parse(&d[32..36]), Touch::parse(&d[36..40])],
            battery_percent,
            charge,
            headphones: status1 & 0x01 != 0,
            mic_plugged: status1 & 0x02 != 0,
            usb_data: status1 & 0x08 != 0,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merging_keeps_the_newest_and_the_strongest() {
        let rumble = |left, right| OutputState {
            vibration: Some(VibrationMode::Rumble { left, right, v2: true }),
            ..Default::default()
        };
        let mut s = rumble(200, 10);
        s.lightbar = Some((1, 1, 1));
        s.player_leds = Some(3);
        s.merge(&OutputState { lightbar: Some((2, 2, 2)), ..rumble(50, 30) });
        assert_eq!(s.vibration, rumble(200, 30).vibration);
        assert_eq!((s.lightbar, s.player_leds), (Some((2, 2, 2)), Some(3)));
        // Handing the coils back ends the rumble.
        s.merge(&OutputState::audio_haptics());
        assert_eq!(s.vibration, Some(VibrationMode::Audio));
        assert!(s.haptics_power);
        s.merge(&rumble(0, 0));
        assert_eq!(s.vibration, rumble(0, 0).vibration);
    }

    #[test]
    fn audio_haptics_report_has_no_rumble_bits() {
        let r = OutputState::audio_haptics().usb_report();
        assert_eq!(r[0], 0x02);
        assert_eq!(
            r[1] & (FLAG0_COMPATIBLE_VIBRATION | FLAG0_HAPTICS_SELECT),
            0
        );
        assert_eq!(r[1 + 38] & FLAG2_COMPATIBLE_VIBRATION2, 0);
        assert_ne!(r[2] & FLAG1_POWER_SAVE_CONTROL, 0);
        assert_eq!(r[1 + 9], 0, "power save bits all clear");
    }

    #[test]
    fn lightbar_lands_on_sdl_offsets() {
        let s = OutputState {
            lightbar: Some((1, 2, 3)),
            ..Default::default()
        };
        let r = s.usb_report();
        // SDL DS5EffectsState_t: ucLedRed at 44 within the block.
        assert_eq!(&r[45..48], &[1, 2, 3]);
        assert_eq!(r[2], FLAG1_LIGHTBAR);
    }

    #[test]
    fn rumble_v2_sets_haptics_select_and_flag2() {
        let s = OutputState {
            vibration: Some(VibrationMode::Rumble {
                left: 200,
                right: 100,
                v2: true,
            }),
            ..Default::default()
        };
        let r = s.usb_report();
        assert_eq!(r[1], FLAG0_HAPTICS_SELECT);
        assert_eq!(r[1 + 38], FLAG2_COMPATIBLE_VIBRATION2);
        assert_eq!(r[1 + 3], 200);
        assert_eq!(r[1 + 2], 100);
    }

    #[test]
    fn parse_battery_and_buttons() {
        let mut d = [0u8; 64];
        d[0] = 0x01;
        d[1 + 7] = 0x20 | 0x08; // cross, hat released
        d[1 + 8] = 0x0C; // L2 and R2 digital
        d[1 + 52] = 0x17; // charging, level 7
        d[1 + 53] = 0x08;
        let s = InputState::parse_usb(&d).unwrap();
        assert!(s.buttons.cross);
        assert_eq!(s.buttons.hat, 8);
        assert!(s.buttons.l2 && s.buttons.r2);
        assert_eq!(s.battery_percent, 75);
        assert_eq!(s.charge, ChargeState::Charging);
        assert!(s.usb_data);
    }

    #[test]
    fn parse_touch_points() {
        let mut d = [0u8; 64];
        d[0] = 0x01;
        // Finger one down at (1234, 567); finger two lifted.
        d[1 + 32..1 + 36].copy_from_slice(&[0x05, 0xD2, 0x74, 0x23]);
        d[1 + 36] = 0x86;
        let s = InputState::parse_usb(&d).unwrap();
        assert_eq!(s.touch[0], Touch { down: true, x: 1234, y: 567 });
        assert!(!s.touch[1].down);
    }
}
