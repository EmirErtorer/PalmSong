//! Bluetooth: the same controller state wrapped in report 0x31, and the voice
//! coil signal in report 0x32, as 8-bit samples at 3 kHz.
//!
//! The format of 0x32 isn't documented by Sony. It was found and published by
//! Egor Vorontsov (SAxense, <https://apps.sdore.me/SAxense>); the packet that
//! carries two frames and the buffer length come from the DS5Dongle project
//! (awalol). See docs/PROTOCOL.md.
//!
//! Radio time is what's scarce. A 0x32 report is 142 bytes whether it holds
//! one frame (10.7 ms) or two (21.3 ms), so two frames per report halve the
//! number of packets.

use std::ffi::CString;

use hidapi::{HidApi, HidDevice};

use crate::protocol::{INPUT_REPORT_BT, InputState, OutputState};
use crate::transport::{self, ControllerInfo, Error, FirmwareInfo, Link, Result, Transport};

/// Samples per second and hand, as the controller plays them.
pub const HAPTIC_RATE: u32 = 3000;
/// Stereo samples in one frame (10.7 ms).
pub const FRAME: usize = 32;
/// Report 0x32 with its report ID and checksum.
pub const HAPTIC_REPORT_SIZE: usize = 142;
const HAPTIC_REPORT: u8 = 0x32;
/// Report 0x33: the next size up, with room for two frames and the state.
pub const COMBINED_REPORT_SIZE: usize = 206;
const COMBINED_REPORT: u8 = 0x33;
const STATE_REPORT: u8 = 0x31;
pub const STATE_REPORT_SIZE: usize = 78;

/// Blocks inside a report: an id, bit 7 for "a length follows", bit 6 for
/// "twice that length".
const BLOCK_STATE: u8 = 0x10 | 0x80;
const BLOCK_AUDIO_SETUP: u8 = 0x11 | 0x80;
const BLOCK_HAPTICS: u8 = 0x12 | 0x80;
const TWO_FRAMES: u8 = 0x40;
/// Audio setup: buffer lengths and the packet counter follow, microphone off.
const SETUP_FLAGS: u8 = 0b0110_0110;

const fn crc_table() -> [u32; 256] {
    let mut t = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 { (c >> 1) ^ 0xEDB8_8320 } else { c >> 1 };
            k += 1;
        }
        t[i] = c;
        i += 1;
    }
    t
}
static CRC: [u32; 256] = crc_table();

/// CRC-32 over a Bluetooth packet type byte and the report.
fn crc32(seed: u8, data: &[u8]) -> u32 {
    let step = |c: u32, b: u8| CRC[((c ^ b as u32) & 0xFF) as usize] ^ (c >> 8);
    !data.iter().fold(step(!0, seed), |c, &b| step(c, b))
}

/// Fill in the checksum of an output report (its last four bytes).
fn sign(report: &mut [u8]) {
    let (body, crc) = report.split_at_mut(report.len() - 4);
    crc.copy_from_slice(&crc32(0xA2, body).to_le_bytes());
}

/// Builds output reports, keeping the counters the controller expects.
#[derive(Default, Clone)]
pub struct Packets {
    seq: u8,
    frames: u8,
}

impl Packets {
    fn seq(&mut self) -> u8 {
        let s = self.seq << 4;
        self.seq = (self.seq + 1) & 0x0F;
        s
    }

    /// Lights, triggers and how the voice coils are driven.
    pub fn state(&mut self, state: &OutputState) -> [u8; STATE_REPORT_SIZE] {
        let mut r = [0u8; STATE_REPORT_SIZE];
        r[0] = STATE_REPORT;
        r[1] = self.seq();
        r[2] = 0x10;
        r[3..50].copy_from_slice(&state.common_block());
        sign(&mut r);
        r
    }

    fn haptics_into(&mut self, r: &mut [u8], samples: &[[i8; 2]], buffer: u8) -> usize {
        let frames = samples.len() / FRAME;
        assert!(samples.len().is_multiple_of(FRAME) && (1..=2).contains(&frames), "one or two frames");
        r[1] = self.seq();
        r[2..8].copy_from_slice(&[BLOCK_AUDIO_SETUP, 4, SETUP_FLAGS, buffer, buffer, self.frames]);
        self.frames = self.frames.wrapping_add(frames as u8);
        r[8] = BLOCK_HAPTICS | if frames == 2 { TWO_FRAMES } else { 0 };
        r[9] = (FRAME * 2) as u8;
        for (d, s) in r[10..].as_chunks_mut::<2>().0.iter_mut().zip(samples) {
            *d = s.map(|v| v as u8);
        }
        10 + samples.len() * 2
    }

    /// One or two frames of the voice coil signal, left hand first. `buffer`
    /// is the controller's buffer length setting (16 to 127).
    pub fn haptics(&mut self, samples: &[[i8; 2]], buffer: u8) -> [u8; HAPTIC_REPORT_SIZE] {
        let mut r = [0u8; HAPTIC_REPORT_SIZE];
        r[0] = HAPTIC_REPORT;
        self.haptics_into(&mut r, samples, buffer);
        sign(&mut r);
        r
    }

    /// The same with new lights and triggers in one packet, instead of
    /// spending a second one on them.
    pub fn haptics_with_state(
        &mut self,
        samples: &[[i8; 2]],
        buffer: u8,
        state: &OutputState,
    ) -> [u8; COMBINED_REPORT_SIZE] {
        let mut r = [0u8; COMBINED_REPORT_SIZE];
        r[0] = COMBINED_REPORT;
        let at = self.haptics_into(&mut r, samples, buffer);
        let block = state.common_block();
        r[at] = BLOCK_STATE;
        r[at + 1] = block.len() as u8;
        r[at + 2..at + 2 + block.len()].copy_from_slice(&block);
        sign(&mut r);
        r
    }
}

/// Turns the 3 kHz signal into 8 bits. Rounding errors are pushed up in
/// frequency, away from where skin is sensitive, so soft vibrations survive.
#[derive(Default, Clone)]
pub struct Quantizer {
    err: [f32; 2],
}

impl Quantizer {
    pub fn block(&mut self, input: &[[f32; 2]], out: &mut Vec<[i8; 2]>) {
        // Under half a step there's nothing to feel: real silence, so that it
        // needn't be sent at all.
        if input.iter().flatten().all(|v| v.abs() < 0.5 / 127.0) {
            self.err = [0.0; 2];
            out.extend(std::iter::repeat_n([0i8; 2], input.len()));
            return;
        }
        for f in input {
            out.push(std::array::from_fn(|c| {
                let want = f[c] * 127.0 - self.err[c];
                let q = want.round().clamp(-127.0, 127.0);
                // Not while clipping: the error would pile up.
                self.err[c] = (q - want).clamp(-0.5, 0.5);
                q as i8
            }));
        }
    }
}

/// A DualSense opened over Bluetooth.
pub struct BtHid {
    dev: HidDevice,
    pub packets: Packets,
}

impl BtHid {
    pub fn open(api: &HidApi, info: &ControllerInfo) -> Result<BtHid> {
        let path = CString::new(info.path.clone()).map_err(|_| Error::NotFound)?;
        Ok(BtHid {
            dev: api.open_path(&path)?,
            packets: Packets::default(),
        })
    }

    pub fn write_raw(&self, report: &[u8]) -> Result<()> {
        let n = self.dev.write(report)?;
        if n < report.len() {
            return Err(Error::ShortWrite(n));
        }
        Ok(())
    }

    /// Ask for full input reports (motion, touchpad, battery). Until then the
    /// controller sends short ones with the buttons only.
    pub fn full_reports(&self) -> Result<()> {
        transport::feature(&self.dev, crate::motion::FEATURE_CALIBRATION, crate::motion::FEATURE_CALIBRATION_LEN)?;
        Ok(())
    }

    /// Reading it asks for full input reports as well.
    pub fn motion_calibration(&self) -> crate::MotionCalibration {
        transport::motion_calibration(&self.dev)
    }

    pub fn firmware(&self) -> Result<FirmwareInfo> {
        transport::firmware(&self.dev)
    }

    /// One raw input report; the length is 0 after the timeout.
    pub fn read_raw(&self, buf: &mut [u8], timeout_ms: i32) -> Result<usize> {
        Ok(self.dev.read_timeout(buf, timeout_ms)?)
    }
}

impl Transport for BtHid {
    fn link(&self) -> Link {
        Link::Bluetooth
    }

    fn send(&mut self, state: &OutputState) -> Result<()> {
        let r = self.packets.state(state);
        self.write_raw(&r)
    }

    fn read(&mut self, timeout_ms: i32) -> Result<Option<InputState>> {
        let mut buf = [0u8; 78];
        let n = self.read_raw(&mut buf, timeout_ms)?;
        Ok(parse_input(&buf[..n]))
    }
}

/// Full Bluetooth input report: like USB's, one byte further in.
pub fn parse_input(data: &[u8]) -> Option<InputState> {
    (data.len() >= 2 && data[0] == INPUT_REPORT_BT)
        .then(|| InputState::parse_common(&data[2..]))
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checksum_matches_the_published_values() {
        // The standard check value, with its first byte as the packet type.
        assert_eq!(crc32(b'1', b"23456789"), 0xCBF4_3926);
        // SAxense starts from this state instead of hashing 0xA2 each time.
        assert_eq!(!crc32(0xA2, &[]), !0xEADA_2D49);
    }

    #[test]
    fn two_frames_just_fit() {
        let samples: Vec<[i8; 2]> = (0..64).map(|i| [i as i8, -(i as i8)]).collect();
        let mut p = Packets::default();
        let r = p.haptics(&samples, 48);
        assert_eq!(&r[..10], &[0x32, 0x00, 0x91, 4, 0x66, 48, 48, 0, 0xD2, 64]);
        assert_eq!((r[10], r[11]), (0, 0));
        assert_eq!((r[136] as i8, r[137] as i8), (63, -63));
        assert_eq!(r[138..], crc32(0xA2, &r[..138]).to_le_bytes());
        // Counters: the report's by one, the frames' by two.
        let r = p.haptics(&samples[..32], 48);
        assert_eq!((r[1], r[7], r[8]), (0x10, 2, 0x92));
        assert!(r[74..138].iter().all(|&b| b == 0));
        let r = p.haptics(&samples, 48);
        assert_eq!((r[1], r[7]), (0x20, 3));
    }

    #[test]
    fn state_rides_along() {
        let s = OutputState { lightbar: Some((1, 2, 3)), ..OutputState::audio_haptics() };
        let mut p = Packets::default();
        let r = p.haptics_with_state(&[[5, 6]; 64], 48, &s);
        assert_eq!((r[0], r[138], r[139]), (0x33, 0x90, 47));
        assert_eq!(r[140..187], s.common_block());
        assert_eq!(r[202..], crc32(0xA2, &r[..202]).to_le_bytes());
        let r = p.state(&s);
        assert_eq!((r[0], r[1], r[2]), (0x31, 0x10, 0x10));
        assert_eq!(r[3..50], s.common_block());
    }

    #[test]
    fn soft_tones_survive_8_bits() {
        // An 80 Hz tone one step high: plain rounding makes a square of it.
        let tone: Vec<[f32; 2]> = (0..3000)
            .map(|i| [(i as f32 * 80.0 / 3000.0 * std::f32::consts::TAU).sin() / 127.0; 2])
            .collect();
        let low_error = |q: &[[i8; 2]]| {
            // What skin feels: the error below about 250 Hz.
            let (mut lp, mut lp2, mut e) = (0.0f32, 0.0f32, 0.0f32);
            for (a, b) in tone.iter().zip(q) {
                lp += 0.4 * (b[0] as f32 - a[0] * 127.0 - lp);
                lp2 += 0.4 * (lp - lp2);
                e += lp2 * lp2;
            }
            (e / tone.len() as f32).sqrt()
        };
        let mut shaped = Vec::new();
        Quantizer::default().block(&tone, &mut shaped);
        let plain: Vec<[i8; 2]> = tone.iter().map(|f| f.map(|v| (v * 127.0).round() as i8)).collect();
        assert!(low_error(&shaped) < 0.75 * low_error(&plain), "{} {}", low_error(&shaped), low_error(&plain));
        let mut loud = Vec::new();
        Quantizer::default().block(&[[2.0, -2.0]; 8], &mut loud);
        assert_eq!(loud, [[127, -127]; 8]);
        let mut silent = Vec::new();
        Quantizer { err: [0.4; 2] }.block(&[[0.001, 0.0]; 64], &mut silent);
        assert_eq!(silent, [[0, 0]; 64]);
    }

    #[test]
    fn input_is_usb_input_one_byte_later() {
        let mut usb = [0u8; 64];
        usb[0] = 1;
        usb[1..].iter_mut().enumerate().for_each(|(i, b)| *b = i as u8);
        let mut bt = [0u8; 78];
        bt[0] = 0x31;
        bt[2..65].copy_from_slice(&usb[1..]);
        assert_eq!(parse_input(&bt), InputState::parse_usb(&usb));
        assert!(parse_input(&bt).is_some());
        assert_eq!(parse_input(&[1, 2, 3]), None);
    }
}
