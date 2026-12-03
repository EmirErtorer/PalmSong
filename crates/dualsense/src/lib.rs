//! DualSense support: report layouts, trigger effects and the USB and
//! Bluetooth HID transports. Audio haptics (USB audio channels 3/4) live in the engine.

pub mod bt;
pub mod protocol;
pub mod transport;
pub mod triggers;

pub mod colour;
pub mod motion;
pub use hidapi::HidApi;
pub use colour::BodyColour;
pub use motion::MotionCalibration;
pub use protocol::{Buttons, ChargeState, InputState, OutputState, TriggerEffect, Touch, VibrationMode};
pub use transport::{ControllerInfo, Error, Link, Transport, UsbHid, enumerate};
