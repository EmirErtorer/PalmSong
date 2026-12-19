//! The controller while PalmSong is in front and no game is on. Square plays and pauses, L1 and R1
//! change the song, and Create with the D-pad changes the intensity (up, down) and the mode (left,
//! right). Everything else goes to the main window, which moves a highlight with it (`lib/pad.ts`).

use std::time::{Duration, Instant};

const HOLD: Duration = Duration::from_millis(400);
const REPEAT: Duration = Duration::from_millis(120);
/// How far a stick or a trigger goes to count as pressed, and as let go.
const PUSHED: (f32, f32) = (0.6, 0.4);
const CREATE: u32 = 1 << 8;

/// The buttons that matter here, pressed one at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    Square,
    Cross,
    Circle,
    Triangle,
    L1,
    R1,
    L2,
    R2,
    Options,
    Up,
    Right,
    Down,
    Left,
}

impl Press {
    pub fn name(self) -> &'static str {
        match self {
            Press::Square => "square",
            Press::Cross => "cross",
            Press::Circle => "circle",
            Press::Triangle => "triangle",
            Press::L1 => "l1",
            Press::R1 => "r1",
            Press::L2 => "l2",
            Press::R2 => "r2",
            Press::Options => "options",
            Press::Up => "up",
            Press::Right => "right",
            Press::Down => "down",
            Press::Left => "left",
        }
    }

    pub fn is_direction(self) -> bool {
        matches!(self, Press::Up | Press::Right | Press::Down | Press::Left)
    }

    /// Whether it does its own thing wherever the highlight is.
    pub fn is_remote(self, create: bool) -> bool {
        matches!(self, Press::Square | Press::L1 | Press::R1) || (create && self.is_direction())
    }
}

/// What's held (see `MeterFrame`).
#[derive(Clone, Copy)]
pub struct Pad {
    pub buttons: u32,
    /// The left stick, up and right positive.
    pub stick: [f32; 2],
    pub triggers: [f32; 2],
}

impl Pad {
    pub fn create(&self) -> bool {
        self.buttons & CREATE != 0
    }
}

/// Turns what's held into presses.
#[derive(Default)]
pub struct Remote {
    held: Vec<Press>,
    again: Option<(Press, Instant)>,
}

impl Remote {
    pub fn step(&mut self, pad: Pad, now: Instant) -> Option<Press> {
        let held = down(pad, &self.held);
        let new = held.iter().copied().find(|p| !self.held.contains(p));
        self.held = held;
        if let Some(p) = new {
            self.again = p.is_direction().then(|| (p, now + HOLD));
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

fn down(pad: Pad, before: &[Press]) -> Vec<Press> {
    let bits = [
        (0, Press::Square),
        (1, Press::Cross),
        (2, Press::Circle),
        (3, Press::Triangle),
        (4, Press::L1),
        (5, Press::R1),
        (9, Press::Options),
    ];
    let mut v: Vec<Press> = bits.into_iter().filter(|(b, _)| pad.buttons >> b & 1 == 1).map(|(_, p)| p).collect();
    let pushed = |x: f32, p: Press| x > if before.contains(&p) { PUSHED.1 } else { PUSHED.0 };
    v.extend([(0, Press::L2), (1, Press::R2)].into_iter().filter(|&(i, p)| pushed(pad.triggers[i], p)).map(|(_, p)| p));
    // Only straight directions: a thumb that rolls over shouldn't do two things.
    let [x, y] = pad.stick;
    let stick = if x.abs() > y.abs() {
        if x > 0.0 { (x, Press::Right) } else { (-x, Press::Left) }
    } else if y > 0.0 {
        (y, Press::Up)
    } else {
        (-y, Press::Down)
    };
    v.extend(match pad.buttons >> 16 & 15 {
        0 => Some(Press::Up),
        2 => Some(Press::Right),
        4 => Some(Press::Down),
        6 => Some(Press::Left),
        _ => pushed(stick.0, stick.1).then_some(stick.1),
    });
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    const REST: u32 = 8 << 16;

    fn held(buttons: u32) -> Pad {
        Pad { buttons, stick: [0.0; 2], triggers: [0.0; 2] }
    }

    #[test]
    fn one_press_is_one_press() {
        let mut r = Remote::default();
        let t = Instant::now();
        let at = |ms| t + Duration::from_millis(ms);
        assert_eq!(r.step(held(REST), at(0)), None);
        assert_eq!(r.step(held(REST | 1 << 1), at(8)), Some(Press::Cross));
        for ms in (16..2000).step_by(8) {
            assert_eq!(r.step(held(REST | 1 << 1), at(ms)), None);
        }
        assert_eq!(r.step(held(REST), at(2000)), None);
        assert_eq!(r.step(held(REST | 1 << 5), at(2008)), Some(Press::R1));
    }

    #[test]
    fn directions_repeat_while_held() {
        for (hat, p) in [(4, Press::Down), (6, Press::Left)] {
            let mut r = Remote::default();
            let t = Instant::now();
            r.step(held(REST), t);
            let presses =
                (1..=1000).filter(|ms| r.step(held(hat << 16), t + Duration::from_millis(*ms)) == Some(p)).count();
            assert_eq!(presses, 1 + 1 + 4);
        }
    }

    #[test]
    fn the_stick_and_the_triggers_are_pressed_once() {
        let mut r = Remote::default();
        let t = Instant::now();
        let mut step = |x: f32, l2: f32| r.step(Pad { buttons: REST, stick: [x, 0.1], triggers: [l2, 0.0] }, t);
        assert_eq!(step(0.5, 0.5), None, "not far enough");
        assert_eq!(step(0.7, 0.0), Some(Press::Right));
        // A thumb that trembles at the edge isn't a second press.
        assert_eq!(step(0.5, 0.0), None);
        assert_eq!(step(0.7, 0.0), None);
        assert_eq!(step(0.0, 0.9), Some(Press::L2));
        assert_eq!(step(0.0, 0.5), None);
        assert_eq!(step(0.0, 0.9), None);
    }

    #[test]
    fn no_controller_is_no_press() {
        let mut r = Remote::default();
        assert_eq!(r.step(held(engine::player::NONE_HELD), Instant::now()), None);
    }
}
