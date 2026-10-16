//! Adaptive trigger effect encoders, following `dualsensectl` (main.c,
//! `trigger_bitpacking_array` and the `command_trigger_*` functions).

use crate::protocol::TriggerEffect;

pub const MODE_OFF: u8 = 0x05;
pub const MODE_FEEDBACK: u8 = 0x21;
pub const MODE_WEAPON: u8 = 0x25;
pub const MODE_VIBRATION: u8 = 0x26;

pub fn off() -> TriggerEffect {
    TriggerEffect {
        mode: MODE_OFF,
        params: [0; 10],
    }
}

/// Pack ten zone strengths (0 = no force, 1..=8) the way the firmware wants:
/// a 10-bit active-zone mask followed by 3 bits of strength per zone.
fn pack_zones(mode: u8, strength: [u8; 10], frequency: u8) -> TriggerEffect {
    let mut zones: u32 = 0;
    let mut active: u16 = 0;
    for (i, &s) in strength.iter().enumerate() {
        let s = s.min(8);
        if s > 0 {
            zones |= (((s - 1) & 0x07) as u32) << (3 * i);
            active |= 1 << i;
        }
    }
    TriggerEffect {
        mode,
        params: [
            (active & 0xFF) as u8,
            (active >> 8) as u8,
            (zones & 0xFF) as u8,
            ((zones >> 8) & 0xFF) as u8,
            ((zones >> 16) & 0xFF) as u8,
            ((zones >> 24) & 0xFF) as u8,
            0,
            0,
            frequency,
            0,
        ],
    }
}

/// Constant resistance from `position` (0..=9) to the end, strength 1..=8.
pub fn feedback(position: u8, strength: u8) -> TriggerEffect {
    if strength == 0 {
        return off();
    }
    let mut s = [0u8; 10];
    for z in s.iter_mut().skip(position.min(9) as usize) {
        *z = strength.min(8);
    }
    pack_zones(MODE_FEEDBACK, s, 0)
}

/// Per-zone resistance, each 0..=8.
pub fn feedback_zones(strength: [u8; 10]) -> TriggerEffect {
    if strength.iter().all(|&s| s == 0) {
        return off();
    }
    pack_zones(MODE_FEEDBACK, strength, 0)
}

/// Trigger motor vibration from `position`, amplitude 1..=8, frequency in Hz.
pub fn vibration(position: u8, amplitude: u8, frequency: u8) -> TriggerEffect {
    if amplitude == 0 || frequency == 0 {
        return off();
    }
    let mut s = [0u8; 10];
    for z in s.iter_mut().skip(position.min(9) as usize) {
        *z = amplitude.min(8);
    }
    pack_zones(MODE_VIBRATION, s, frequency)
}

/// Gun-like click between `start` (2..=7) and `end` (start+1..=8).
pub fn weapon(start: u8, end: u8, strength: u8) -> TriggerEffect {
    let start = start.clamp(2, 7);
    let end = end.clamp(start + 1, 8);
    let zones: u16 = (1 << start) | (1 << end);
    let mut params = [0u8; 10];
    params[0] = (zones & 0xFF) as u8;
    params[1] = (zones >> 8) as u8;
    params[2] = strength.clamp(1, 8) - 1;
    TriggerEffect {
        mode: MODE_WEAPON,
        params,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn feedback_matches_dualsensectl_packing() {
        // dualsensectl "trigger right feedback 0 8": all ten zones active,
        // strength 7 (8-1) in every 3-bit slot.
        let e = feedback(0, 8);
        assert_eq!(e.mode, 0x21);
        assert_eq!(e.params[0], 0xFF);
        assert_eq!(e.params[1], 0x03);
        let zones = u32::from_le_bytes([e.params[2], e.params[3], e.params[4], e.params[5]]);
        assert_eq!(zones, 0x3FFF_FFFF);
    }

    #[test]
    fn zero_strength_is_off() {
        assert_eq!(feedback(3, 0).mode, MODE_OFF);
        assert_eq!(vibration(0, 4, 0).mode, MODE_OFF);
    }
}
