//! The controller as a remote control, while PalmSong is in front.
//!
//! Cross plays and pauses, L1 and R1 change the song, the D-pad changes the
//! intensity (up, down) and the mode (left, right). In other apps and in the
//! game the buttons do nothing here.

use std::time::{Duration, Instant};

const HOLD: Duration = Duration::from_millis(400);
const REPEAT: Duration = Duration::from_millis(120);

/// The buttons that matter here, pressed one at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    Cross,
    Circle,
    L1,
    R1,
    Up,
    Right,
    Down,
    Left,
}

impl Press {
    pub fn name(self) -> &'static str {
        match self {
            Press::Cross => "cross",
            Press::Circle => "circle",
            Press::L1 => "l1",
            Press::R1 => "r1",
            Press::Up => "up",
            Press::Right => "right",
            Press::Down => "down",
            Press::Left => "left",
        }
    }
}

/// Turns the held buttons (see `MeterFrame::buttons`) into presses.
#[derive(Default)]
pub struct Remote {
    held: Vec<Press>,
    again: Option<(Press, Instant)>,
}

impl Remote {
    pub fn step(&mut self, buttons: u32, now: Instant) -> Option<Press> {
        let held = down(buttons);
        let new = held.iter().copied().find(|p| !self.held.contains(p));
        self.held = held;
        if let Some(p) = new {
            self.again = matches!(p, Press::Up | Press::Down).then(|| (p, now + HOLD));
            return Some(p);
        }
        let (p, at) = self.again?;
        if !self.held.contains(&p) {
            self.again = None;
            return None;
        }
        if now < at {
            return None;
        }
        self.again = Some((p, now + REPEAT));
        Some(p)
    }
}

fn down(buttons: u32) -> Vec<Press> {
    let bits = [(1, Press::Cross), (2, Press::Circle), (4, Press::L1), (5, Press::R1)];
    let mut v: Vec<Press> = bits
        .into_iter()
        .filter(|(b, _)| buttons >> b & 1 == 1)
        .map(|(_, p)| p)
        .collect();
    // Only straight directions: a thumb that rolls over shouldn't do two things.
    v.extend(match buttons >> 16 & 15 {
        0 => Some(Press::Up),
        2 => Some(Press::Right),
        4 => Some(Press::Down),
        6 => Some(Press::Left),
        _ => None,
    });
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    const REST: u32 = 8 << 16;

    #[test]
    fn one_press_is_one_press() {
        let mut r = Remote::default();
        let t = Instant::now();
        let at = |ms| t + Duration::from_millis(ms);
        assert_eq!(r.step(REST, at(0)), None);
        assert_eq!(r.step(REST | 1 << 1, at(8)), Some(Press::Cross));
        for ms in (16..2000).step_by(8) {
            assert_eq!(r.step(REST | 1 << 1, at(ms)), None);
        }
        assert_eq!(r.step(REST, at(2000)), None);
        assert_eq!(r.step(REST | 1 << 5, at(2008)), Some(Press::R1));
    }

    #[test]
    fn up_and_down_repeat_while_held() {
        let mut r = Remote::default();
        let t = Instant::now();
        r.step(REST, t);
        let presses = (1..=1000)
            .filter(|ms| r.step(4 << 16, t + Duration::from_millis(*ms)) == Some(Press::Down))
            .count();
        assert_eq!(presses, 1 + 1 + 4);
        // Sideways doesn't.
        r.step(REST, t + Duration::from_millis(1001));
        let presses = (1100..=2000)
            .filter(|ms| r.step(6 << 16, t + Duration::from_millis(*ms)) == Some(Press::Left))
            .count();
        assert_eq!(presses, 1);
    }

    #[test]
    fn no_controller_is_no_press() {
        let mut r = Remote::default();
        assert_eq!(r.step(engine::player::NONE_HELD, Instant::now()), None);
    }
}
