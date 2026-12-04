//! Transport layer: USB here, Bluetooth in `bt`.

use std::ffi::CString;

use hidapi::{BusType, HidApi, HidDevice};
use serde::Serialize;

use crate::protocol::{
    self, FEATURE_FIRMWARE_INFO, FEATURE_PAIRING_INFO, InputState, OutputState, PID_DUALSENSE,
    PID_DUALSENSE_EDGE, VID_SONY,
};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("HID error: {0}")]
    Hid(#[from] hidapi::HidError),
    #[error("no controller found")]
    NotFound,
    #[error("controller is connected over Bluetooth; this needs a USB cable")]
    Bluetooth,
    #[error("short write ({0} bytes)")]
    ShortWrite(usize),
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Link {
    Usb,
    Bluetooth,
    Unknown,
}

#[derive(Clone, Debug, Serialize)]
pub struct ControllerInfo {
    pub path: String,
    pub product_id: u16,
    pub edge: bool,
    pub link: Link,
    pub serial: Option<String>,
    pub product: Option<String>,
    pub interface: i32,
}

/// Anything that can carry DualSense reports.
pub trait Transport: Send {
    fn link(&self) -> Link;
    fn send(&mut self, state: &OutputState) -> Result<()>;
    /// Read one input report, waiting at most `timeout_ms`. Returns `None` on
    /// timeout.
    fn read(&mut self, timeout_ms: i32) -> Result<Option<InputState>>;
}

/// List every DualSense hidapi can see, USB first.
pub fn enumerate(api: &HidApi) -> Vec<ControllerInfo> {
    let mut out: Vec<ControllerInfo> = api
        .device_list()
        .filter(|d| {
            d.vendor_id() == VID_SONY
                && matches!(d.product_id(), PID_DUALSENSE | PID_DUALSENSE_EDGE)
        })
        .map(|d| ControllerInfo {
            path: d.path().to_string_lossy().into_owned(),
            product_id: d.product_id(),
            edge: d.product_id() == PID_DUALSENSE_EDGE,
            link: match d.bus_type() {
                BusType::Usb => Link::Usb,
                BusType::Bluetooth => Link::Bluetooth,
                _ => Link::Unknown,
            },
            serial: d.serial_number().map(str::to_owned),
            product: d.product_string().map(str::to_owned),
            interface: d.interface_number(),
        })
        .collect();
    out.sort_by_key(|c| c.link != Link::Usb);
    out.dedup_by(|a, b| a.path == b.path);
    out
}

pub(crate) fn feature(dev: &HidDevice, id: u8, len: usize) -> Result<Vec<u8>> {
    let mut buf = vec![0u8; len];
    buf[0] = id;
    let n = dev.get_feature_report(&mut buf)?;
    buf.truncate(n);
    Ok(buf)
}

pub(crate) fn motion_calibration(dev: &HidDevice) -> crate::MotionCalibration {
    feature(dev, crate::motion::FEATURE_CALIBRATION, crate::motion::FEATURE_CALIBRATION_LEN)
        .ok()
        .and_then(|b| crate::MotionCalibration::parse(&b))
        .unwrap_or_default()
}

/// Firmware info (feature 0x20), offsets from Linux `dualsense_get_firmware_info`.
pub(crate) fn firmware(dev: &HidDevice) -> Result<FirmwareInfo> {
    let d = feature(dev, FEATURE_FIRMWARE_INFO, 64)?;
    let text = |r: std::ops::Range<usize>| {
        d.get(r)
            .map(|b| {
                String::from_utf8_lossy(b)
                    .trim_end_matches('\0')
                    .to_string()
            })
            .unwrap_or_default()
    };
    let u16_at = |i: usize| {
        d.get(i..i + 2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
            .unwrap_or(0)
    };
    Ok(FirmwareInfo {
        build_date: text(1..12),
        build_time: text(12..20),
        hardware: u16_at(24) as u32 | ((u16_at(26) as u32) << 16),
        firmware_version: u16_at(28) as u32 | ((u16_at(30) as u32) << 16),
        update_version: u16_at(44),
        raw_len: d.len(),
    })
}

/// A DualSense opened over USB HID.
pub struct UsbHid {
    dev: HidDevice,
    pub info: ControllerInfo,
}

impl UsbHid {
    pub fn open(api: &HidApi, info: &ControllerInfo) -> Result<UsbHid> {
        if info.link == Link::Bluetooth {
            return Err(Error::Bluetooth);
        }
        let path = CString::new(info.path.clone()).map_err(|_| Error::NotFound)?;
        let dev = api.open_path(&path)?;
        Ok(UsbHid {
            dev,
            info: info.clone(),
        })
    }

    /// Open the first USB controller.
    pub fn open_first(api: &HidApi) -> Result<UsbHid> {
        let list = enumerate(api);
        match list.first() {
            None => Err(Error::NotFound),
            Some(c) if c.link == Link::Bluetooth => Err(Error::Bluetooth),
            Some(c) => UsbHid::open(api, c),
        }
    }

    pub fn write_raw(&self, report: &[u8]) -> Result<()> {
        let n = self.dev.write(report)?;
        if n < report.len() {
            return Err(Error::ShortWrite(n));
        }
        Ok(())
    }

    pub fn feature(&self, id: u8, len: usize) -> Result<Vec<u8>> {
        feature(&self.dev, id, len)
    }

    /// Motion sensor calibration (feature 0x05), or typical values if the
    /// report can't be read or makes no sense.
    pub fn motion_calibration(&self) -> crate::MotionCalibration {
        motion_calibration(&self.dev)
    }

    pub fn firmware(&self) -> Result<FirmwareInfo> {
        firmware(&self.dev)
    }

    /// The body colour from the factory serial, when the firmware is new
    /// enough to hand it out. Polls the answer for up to about half a second.
    pub fn body_colour(&self, fw: &FirmwareInfo) -> Option<crate::BodyColour> {
        use crate::colour;
        if !colour::firmware_has_serial(fw.hardware, fw.firmware_version) {
            return None;
        }
        self.dev.send_feature_report(&colour::serial_request()).ok()?;
        for _ in 0..12 {
            std::thread::sleep(std::time::Duration::from_millis(40));
            let Ok(r) = self.feature(colour::FEATURE_TEST_RECV, colour::TEST_REPORT_LEN) else {
                continue;
            };
            if let Some(serial) = colour::parse_serial_reply(&r) {
                return colour::colour_from_serial(&serial);
            }
        }
        None
    }

    /// Bluetooth MAC from the pairing feature report, as a string.
    pub fn mac(&self) -> Result<String> {
        let d = self.feature(FEATURE_PAIRING_INFO, 20)?;
        if d.len() < 7 {
            return Ok(String::new());
        }
        Ok(format!(
            "{:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}",
            d[6], d[5], d[4], d[3], d[2], d[1]
        ))
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct FirmwareInfo {
    pub build_date: String,
    pub build_time: String,
    pub hardware: u32,
    pub firmware_version: u32,
    pub update_version: u16,
    pub raw_len: usize,
}

impl FirmwareInfo {
    /// SDL enables the improved rumble curve when the update version
    /// (bytes 44..46, Linux `update_version`) is 0x0224 or newer.
    pub fn rumble_v2(&self) -> bool {
        self.update_version >= 0x0224
    }
}

impl Transport for UsbHid {
    fn link(&self) -> Link {
        Link::Usb
    }

    fn send(&mut self, state: &OutputState) -> Result<()> {
        self.write_raw(&state.usb_report())
    }

    fn read(&mut self, timeout_ms: i32) -> Result<Option<InputState>> {
        let mut buf = [0u8; 78];
        let n = self.dev.read_timeout(&mut buf, timeout_ms)?;
        if n == 0 {
            return Ok(None);
        }
        Ok(InputState::parse_usb(&buf[..n]))
    }
}

pub use protocol::VibrationMode;
