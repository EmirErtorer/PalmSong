//! The controller's body colour. Sony doesn't report it directly, but the
//! factory serial number carries a two-character colour code at positions
//! 4..6. Newer firmware hands the serial out through the vendor "test
//! command" feature reports: send 0x80 (device 1, action 0x13 "read
//! serial"), then read 0x81 until the answer is complete. The layout and
//! codes come from community reverse-engineering (the dualsense-ts project).

use serde::Serialize;

pub const FEATURE_TEST_SEND: u8 = 0x80;
pub const FEATURE_TEST_RECV: u8 = 0x81;
pub const TEST_REPORT_LEN: usize = 64;
const DEVICE_SYSTEM: u8 = 0x01;
const ACTION_READ_SERIAL: u8 = 0x13;
const STATUS_COMPLETE: u8 = 0x02;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct BodyColour {
    /// The two characters from the serial, e.g. "00" for white.
    pub code: String,
    /// Sony's name for it, or None for a code we don't know.
    pub name: Option<&'static str>,
}

const NAMES: &[(&str, &str)] = &[
    ("00", "White"),
    ("01", "Midnight Black"),
    ("02", "Cosmic Red"),
    ("03", "Nova Pink"),
    ("04", "Galactic Purple"),
    ("05", "Starlight Blue"),
    ("06", "Grey Camouflage"),
    ("07", "Volcanic Red"),
    ("08", "Sterling Silver"),
    ("09", "Cobalt Blue"),
    ("10", "Chroma Teal"),
    ("11", "Chroma Indigo"),
    ("12", "Chroma Pearl"),
    ("30", "30th Anniversary"),
    ("Z1", "God of War Ragnarök"),
    ("Z2", "Spider-Man 2"),
    ("Z3", "Astro Bot"),
    ("Z4", "Fortnite"),
    ("Z6", "The Last of Us"),
    ("ZB", "Icon Blue"),
    ("ZE", "Genshin Impact"),
];

/// Only firmware from about 2023 on answers the serial request; older
/// controllers would just leave us polling.
pub fn firmware_has_serial(hardware: u32, firmware_version: u32) -> bool {
    (hardware & 0xffff) >= 777 && firmware_version >= 65655
}

/// The request that asks for the serial (report ID first).
pub fn serial_request() -> [u8; TEST_REPORT_LEN] {
    let mut b = [0u8; TEST_REPORT_LEN];
    b[0] = FEATURE_TEST_SEND;
    b[1] = DEVICE_SYSTEM;
    b[2] = ACTION_READ_SERIAL;
    b
}

/// The serial from a 0x81 answer, or None while it's not ready (or the
/// answer is to some other request).
pub fn parse_serial_reply(r: &[u8]) -> Option<String> {
    let r = if r.first() == Some(&FEATURE_TEST_RECV) {
        &r[1..]
    } else {
        r
    };
    if r.len() < 4 || r[0] != DEVICE_SYSTEM || r[1] != ACTION_READ_SERIAL || r[2] != STATUS_COMPLETE
    {
        return None;
    }
    let text: String = r[3..]
        .iter()
        .take(32)
        .take_while(|&&b| b != 0)
        .map(|&b| b as char)
        .collect();
    (text.len() >= 6 && text.is_ascii()).then_some(text)
}

/// The body colour from a factory serial.
pub fn colour_from_serial(serial: &str) -> Option<BodyColour> {
    let code = serial.get(4..6)?.to_string();
    let name = NAMES.iter().find(|(c, _)| *c == code).map(|(_, n)| *n);
    Some(BodyColour { code, name })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(serial: &str, status: u8) -> Vec<u8> {
        let mut r = vec![FEATURE_TEST_RECV, DEVICE_SYSTEM, ACTION_READ_SERIAL, status];
        r.extend_from_slice(serial.as_bytes());
        r.resize(TEST_REPORT_LEN, 0);
        r
    }

    #[test]
    fn reads_the_colour_from_a_reply() {
        let s = parse_serial_reply(&reply("A3BC02X1234567", STATUS_COMPLETE)).unwrap();
        assert_eq!(s, "A3BC02X1234567");
        let c = colour_from_serial(&s).unwrap();
        assert_eq!(c.code, "02");
        assert_eq!(c.name, Some("Cosmic Red"));
        // Also without the report ID in front.
        assert!(parse_serial_reply(&reply("A3BCZ2X1", STATUS_COMPLETE)[1..]).is_some());
    }

    #[test]
    fn waits_for_a_complete_answer_to_its_own_request() {
        assert_eq!(parse_serial_reply(&reply("A3BC02X1", 0x01)), None);
        let mut other = reply("A3BC02X1", STATUS_COMPLETE);
        other[2] = 0x14;
        assert_eq!(parse_serial_reply(&other), None);
        assert_eq!(parse_serial_reply(&reply("AB", STATUS_COMPLETE)), None);
    }

    #[test]
    fn unknown_codes_keep_the_code() {
        let c = colour_from_serial("A3BCQ9X1").unwrap();
        assert_eq!((c.code.as_str(), c.name), ("Q9", None));
        assert!(firmware_has_serial(777, 65655) && !firmware_has_serial(776, 70000));
    }
}
