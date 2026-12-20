//! Linux: borrows the controller's sound card from the desktop's sound server.
//!
//! The server treats it as a mono speaker and keeps it open, so the haptic channels are out of
//! reach, and it often makes it the default output: music would come out of the controller. A card
//! is handed over with the `org.freedesktop.ReserveDevice1` protocol, which PipeWire and PulseAudio
//! both know. While it's borrowed, the server plays on the next output, and it takes the card back
//! when the name is released or PalmSong ends.

use zbus::blocking::{Connection, Proxy};
use zbus::dbus_interface;
use zbus::fdo::RequestNameFlags;

use crate::player::is_controller_name;

/// Above any sound server's (PipeWire has -20, PulseAudio 0), below "never let go".
const PRIORITY: i32 = 10;

struct Reservation {
    card: String,
}

#[dbus_interface(name = "org.freedesktop.ReserveDevice1")]
impl Reservation {
    /// Someone else wants the card: not while the controller is in use here.
    fn request_release(&self, _priority: i32) -> bool {
        false
    }

    #[dbus_interface(property)]
    fn priority(&self) -> i32 {
        PRIORITY
    }

    #[dbus_interface(property)]
    fn application_name(&self) -> &str {
        "PalmSong"
    }

    #[dbus_interface(property)]
    fn application_device_name(&self) -> &str {
        &self.card
    }
}

/// The controller's card, until this is dropped.
pub struct Borrowed {
    // The name goes with its connection. `None` if the server kept the card.
    _bus: Option<Connection>,
}

/// The number of the controller's sound card.
fn controller_card(cards: &str) -> Option<u32> {
    cards.lines().filter(|l| is_controller_name(l)).find_map(|l| l.split_whitespace().next()?.parse().ok())
}

/// Takes the controller's card over from the sound server. `None` if there's no card yet.
pub fn controller() -> Option<Borrowed> {
    let card = controller_card(&std::fs::read_to_string("/proc/asound/cards").ok()?)?;
    let name = format!("org.freedesktop.ReserveDevice1.Audio{card}");
    let path = format!("/org/freedesktop/ReserveDevice1/Audio{card}");
    let bus = take(&name, &path, card);
    match &bus {
        Ok(_) => log::info!("borrowed the controller's sound card ({card})"),
        // It may still be free to open.
        Err(e) => log::warn!("couldn't borrow the controller's sound card ({card}): {e}"),
    }
    Some(Borrowed { _bus: bus.ok() })
}

fn take(name: &str, path: &str, card: u32) -> zbus::Result<Connection> {
    let bus = Connection::session()?;
    bus.object_server().at(path, Reservation { card: format!("hw:{card}") })?;
    let ask = |flags| bus.request_name_with_flags(name, flags);
    match ask(RequestNameFlags::DoNotQueue.into()) {
        Err(zbus::Error::NameTaken) => {}
        other => return other.map(|_| bus),
    }
    let owner = Proxy::new(&bus, name, path, "org.freedesktop.ReserveDevice1")?;
    if !owner.call::<_, _, bool>("RequestRelease", &(PRIORITY,))? {
        return Err(zbus::Error::Failure("its owner keeps it".into()));
    }
    ask(RequestNameFlags::DoNotQueue | RequestNameFlags::ReplaceExisting)?;
    Ok(bus)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_controllers_card() {
        let cards = " 0 [Intel          ]: HDA-Intel - HDA Intel\n                      HDA Intel at 0xc0000 irq 31\n \
                     2 [Controller     ]: USB-Audio - DualSense Wireless Controller\n                      Sony DualSense Wireless Controller at usb-0000:00:02.0-2\n";
        assert_eq!(controller_card(cards), Some(2));
        assert_eq!(controller_card(" 0 [Intel          ]: HDA-Intel - HDA Intel\n"), None);
    }
}
