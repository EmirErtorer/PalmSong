//! Gestures on the controller's touchpad. One finger moves around the app, two fingers control
//! the music. This only says what the fingers did; `background` and `src/lib/touch.ts` do it.
//!
//! All lengths are millimetres on the touchpad, so they can be tried out with a ruler.

use std::time::{Duration, Instant};

use serde::Serialize;

// ---- What to adjust after trying it on a controller ----

/// How far a finger moves before it counts as moving at all.
const DEAD: f32 = 2.0;
/// A movement slower than this (mm/s) is a resting thumb.
const REST_SPEED: f32 = 6.0;
/// A swipe sideways goes this far, at least this fast (mm/s).
const SWIPE: f32 = 13.0;
const SWIPE_SPEED: f32 = 45.0;
/// Letting go while moving this fast (mm/s) keeps the page going.
const FLICK_SPEED: f32 = 45.0;
/// A slide with two fingers this long takes the intensity from 0 to 100 %.
const LEVEL: f32 = 45.0;
/// A second finger this soon after the first makes it two fingers from the start.
const TOGETHER: Duration = Duration::from_millis(90);

/// The size of the touchpad.
const SIZE: [f32; 2] = [52.0, 23.0];
/// The touchpad's click in `MeterFrame::buttons`.
const CLICK: u32 = 1 << 13;

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(tag = "is", content = "by", rename_all = "lowercase")]
pub enum Gesture {
    /// A finger landed: what still rolls from a flick stops.
    Land,
    /// One finger slid this far (mm, down is positive).
    Scroll(f32),
    /// One finger let go while sliding this fast (mm/s).
    Flick(f32),
    /// One finger swiped left (-1) or right (1).
    Page(i8),
    Click,
    /// Two fingers swiped left (-1) or right (1).
    Song(i8),
    /// Two fingers slid: this much more intensity (0..1 is all of it).
    Level(f32),
    DoubleClick,
}

type Point = [f32; 2];

#[derive(Clone, Copy, PartialEq)]
enum Axis {
    Across,
    Down,
}

/// One gesture, from landing to letting go.
struct Slide {
    landed: Instant,
    /// The finger it follows; None: both.
    finger: Option<usize>,
    /// Where it counts from. It follows a finger that only rests.
    from: Point,
    at: Point,
    axis: Option<Axis>,
    /// When it left `from`.
    began: Instant,
    /// How far it was told already.
    told: f32,
    speed: f32,
}

#[derive(Default)]
pub struct Touchpad {
    fingers: [Option<Point>; 2],
    /// When each finger landed.
    since: [Option<Instant>; 2],
    slide: Option<Slide>,
    /// Nothing more until every finger is up.
    spent: bool,
    clicked: bool,
    /// A click that waits to see if a second finger lands.
    click: Option<Instant>,
    last: Option<Instant>,
}

impl Touchpad {
    /// `touch` and `buttons` as in `MeterFrame`. While it's not `on`, fingers do nothing, and those
    /// still down when it's back don't either.
    pub fn step(&mut self, touch: [f32; 4], buttons: u32, on: bool, now: Instant) -> Vec<Gesture> {
        let dt = self.last.map_or(0.0, |t| now.duration_since(t).as_secs_f32());
        self.last = Some(now);
        let mut out = Vec::new();
        let before = self.fingers;
        for i in 0..2 {
            let (x, y) = (touch[i * 2], touch[i * 2 + 1]);
            self.fingers[i] = (x >= 0.0).then_some([x * SIZE[0], y * SIZE[1]]);
            if self.fingers[i].is_none() {
                self.since[i] = None;
            } else if before[i].is_none() {
                self.since[i] = Some(now);
            }
        }
        let landed = (0..2).any(|i| before[i].is_none() && self.fingers[i].is_some());
        let pressed = buttons & CLICK != 0;
        let press = pressed && !self.clicked;
        self.clicked = pressed;
        if !on {
            *self = Touchpad { fingers: self.fingers, since: self.since, spent: true, clicked: pressed, last: self.last, ..Default::default() };
            return out;
        }
        if self.fingers == [None; 2] {
            if !self.spent {
                self.let_go(&mut out, now);
            }
            if self.click.take().is_some() {
                out.push(Gesture::Click);
            }
            (self.slide, self.spent) = (None, false);
            // A click can come without a finger being seen.
            if press {
                out.push(Gesture::Click);
            }
            return out;
        }
        if landed && !self.spent {
            out.push(Gesture::Land);
        }
        if press {
            // It's a click from here on, and nothing else.
            (self.slide, self.spent) = (None, true);
            if self.both_together() {
                out.push(Gesture::DoubleClick);
            } else if self.newest(now) < TOGETHER {
                self.click = Some(now);
            } else {
                out.push(Gesture::Click);
            }
            return out;
        }
        if let Some(t) = self.click {
            if self.both_together() {
                out.push(Gesture::DoubleClick);
                self.click = None;
            } else if now.duration_since(t) >= TOGETHER {
                out.push(Gesture::Click);
                self.click = None;
            }
        }
        if self.spent {
            return out;
        }
        self.follow(now);
        self.moved(&mut out, now, dt);
        out
    }

    fn both_together(&self) -> bool {
        matches!(self.since, [Some(a), Some(b)] if a.max(b) - a.min(b) < TOGETHER)
    }

    /// How long the finger that landed last has been down.
    fn newest(&self, now: Instant) -> Duration {
        self.since.iter().flatten().map(|t| now.duration_since(*t)).min().unwrap_or_default()
    }

    fn position(&self, finger: Option<usize>) -> Option<Point> {
        match (finger, self.fingers) {
            (Some(i), f) => f[i],
            (None, [Some(a), Some(b)]) => Some([0.5 * (a[0] + b[0]), 0.5 * (a[1] + b[1])]),
            _ => None,
        }
    }

    /// Which finger or fingers count now.
    fn follow(&mut self, now: Instant) {
        // Once it has a direction, a gesture stays what it is.
        if self.slide.as_ref().is_some_and(|s| s.axis.is_some()) {
            return;
        }
        let finger = match self.since {
            [Some(_), Some(_)] if self.both_together() => None,
            // A finger that lands much later moves; the other one only rests.
            [Some(a), Some(b)] => Some(usize::from(b > a)),
            [Some(_), None] => Some(0),
            _ => Some(1),
        };
        // One of two fingers that lifts ends the gesture.
        if finger.is_some() && self.slide.as_ref().is_some_and(|s| s.finger.is_none()) {
            (self.slide, self.spent) = (None, true);
            return;
        }
        if self.slide.as_ref().is_none_or(|s| s.finger != finger) {
            let Some(at) = self.position(finger) else { return };
            let landed = match finger {
                Some(i) => self.since[i].unwrap_or(now),
                None => now,
            };
            self.slide = Some(Slide { landed, finger, from: at, at, axis: None, began: now, told: 0.0, speed: 0.0 });
        }
    }

    fn moved(&mut self, out: &mut Vec<Gesture>, now: Instant, dt: f32) {
        let Some(finger) = self.slide.as_ref().map(|s| s.finger) else { return };
        let Some(at) = self.position(finger) else {
            // It lifted while another finger is still down.
            self.let_go(out, now);
            let resting = finger.is_some();
            (self.slide, self.spent) = (None, !resting);
            return;
        };
        let Some(s) = self.slide.as_mut() else { return };
        if dt > 0.0 {
            let v = (at[1] - s.at[1]) / dt;
            s.speed += (v - s.speed) * (dt / 0.03).min(1.0);
        }
        s.at = at;
        // Until it's clear how many fingers there are, it waits.
        if s.finger.is_some() && now.duration_since(s.landed) < TOGETHER {
            if distance(s) < DEAD {
                s.began = now;
            }
            return;
        }
        if s.axis.is_none() {
            if distance(s) < DEAD {
                for k in 0..2 {
                    let off = at[k] - s.from[k];
                    s.from[k] += off.clamp(-REST_SPEED * dt, REST_SPEED * dt);
                }
                s.began = now;
                return;
            }
            choose_axis(s);
        }
        if s.axis == Some(Axis::Down) {
            slid(s, out);
        } else if let Some(way) = swiped(s, now) {
            out.push(if s.finger.is_some() { Gesture::Page(way) } else { Gesture::Song(way) });
            (self.slide, self.spent) = (None, true);
        }
    }

    /// The fingers lifted: the end of a gesture, or all of a very quick one.
    fn let_go(&mut self, out: &mut Vec<Gesture>, now: Instant) {
        let Some(s) = self.slide.as_mut() else { return };
        if s.axis.is_none() {
            if distance(s) < DEAD {
                return;
            }
            choose_axis(s);
        }
        if s.axis == Some(Axis::Across) {
            if let Some(way) = swiped(s, now) {
                out.push(if s.finger.is_some() { Gesture::Page(way) } else { Gesture::Song(way) });
            }
            return;
        }
        slid(s, out);
        if s.finger.is_some() && s.speed.abs() >= FLICK_SPEED {
            out.push(Gesture::Flick(s.speed));
        }
    }
}

fn distance(s: &Slide) -> f32 {
    (s.at[0] - s.from[0]).hypot(s.at[1] - s.from[1])
}

fn choose_axis(s: &mut Slide) {
    let [x, y] = [0, 1].map(|k| (s.at[k] - s.from[k]).abs());
    s.axis = Some(if x > y { Axis::Across } else { Axis::Down });
}

/// Says how far it slid since it last did.
fn slid(s: &mut Slide, out: &mut Vec<Gesture>) {
    let off = s.at[1] - s.from[1];
    let by = off - s.told;
    if s.finger.is_some() {
        if by != 0.0 {
            s.told = off;
            out.push(Gesture::Scroll(by));
        }
        return;
    }
    // In steps of 1 %. Up is stronger.
    let steps = (-by / LEVEL * 100.0).trunc();
    if steps != 0.0 {
        s.told -= steps / 100.0 * LEVEL;
        out.push(Gesture::Level(steps / 100.0));
    }
}

/// Which way it was swiped, if it went far and fast enough.
fn swiped(s: &Slide, now: Instant) -> Option<i8> {
    let x = s.at[0] - s.from[0];
    let secs = now.duration_since(s.began).as_secs_f32().max(0.001);
    (x.abs() >= SWIPE && x.abs() / secs >= SWIPE_SPEED).then_some(if x > 0.0 { 1 } else { -1 })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Plays fingers on the touchpad, 125 times a second.
    struct Hand {
        pad: Touchpad,
        at: Instant,
        fingers: [Option<Point>; 2],
        click: bool,
        on: bool,
        felt: Vec<Gesture>,
    }

    impl Hand {
        fn new() -> Hand {
            Hand { pad: Touchpad::default(), at: Instant::now(), fingers: [None; 2], click: false, on: true, felt: Vec::new() }
        }

        /// Holds for `ms`, while the fingers in `who` move by `by` (mm).
        fn slide(&mut self, who: &[usize], by: Point, ms: u64) -> &mut Hand {
            let steps = (ms / 8).max(1);
            for _ in 0..steps {
                for &i in who {
                    let p = self.fingers[i].as_mut().expect("the finger is down");
                    p[0] += by[0] / steps as f32;
                    p[1] += by[1] / steps as f32;
                }
                self.at += Duration::from_millis(8);
                let t = |i: usize, k: usize| self.fingers[i].map_or(-1.0, |p| p[k] / SIZE[k]);
                let buttons = 8 << 16 | if self.click { CLICK } else { 0 };
                self.felt.extend(self.pad.step([t(0, 0), t(0, 1), t(1, 0), t(1, 1)], buttons, self.on, self.at));
            }
            self
        }

        fn hold(&mut self, ms: u64) -> &mut Hand {
            self.slide(&[], [0.0; 2], ms)
        }

        fn put(&mut self, finger: usize, at: Point) -> &mut Hand {
            self.fingers[finger] = Some(at);
            self.hold(8)
        }

        fn lift(&mut self) -> &mut Hand {
            self.fingers = [None; 2];
            self.hold(8)
        }

        /// What happened, without the landings.
        fn did(&mut self) -> Vec<Gesture> {
            std::mem::take(&mut self.felt).into_iter().filter(|g| *g != Gesture::Land).collect()
        }

        fn scrolled(&mut self) -> f32 {
            self.did()
                .iter()
                .map(|g| match g {
                    Gesture::Scroll(y) => *y,
                    Gesture::Flick(_) => 0.0,
                    g => panic!("{g:?} isn't scrolling"),
                })
                .sum()
        }
    }

    const MID: Point = [20.0, 10.0];
    const BESIDE: Point = [34.0, 10.0];

    #[test]
    fn one_finger_scrolls_as_far_as_it_slides() {
        let mut h = Hand::new();
        let y = h.put(0, MID).slide(&[0], [0.0, 10.0], 400).hold(200).lift().scrolled();
        assert!((y - 10.0).abs() < 0.1, "{y}");
        let y = h.put(0, MID).slide(&[0], [1.0, -8.0], 400).hold(200).lift().scrolled();
        assert!((y + 8.0).abs() < 0.1, "{y}");
    }

    #[test]
    fn a_flick_goes_on_and_a_stop_does_not() {
        let flick = |g: &[Gesture]| g.iter().find_map(|g| if let Gesture::Flick(v) = g { Some(*v) } else { None });
        let mut h = Hand::new();
        let v = flick(&h.put(0, MID).slide(&[0], [0.0, 9.0], 120).lift().did());
        assert!(v.is_some_and(|v| v > 50.0 && v < 90.0), "{v:?}");
        // Shorter than the wait for a second finger.
        let g = h.put(0, MID).slide(&[0], [0.0, -8.0], 56).lift().did();
        assert!(flick(&g).is_some_and(|v| v < -50.0), "{g:?}");
        assert!(g.iter().any(|g| matches!(g, Gesture::Scroll(y) if *y < -7.0)), "{g:?}");
        assert_eq!(flick(&h.put(0, MID).slide(&[0], [0.0, 9.0], 120).hold(150).lift().did()), None);
    }

    #[test]
    fn one_swipe_is_one_page_or_one_song() {
        let mut h = Hand::new();
        assert_eq!(h.put(0, MID).slide(&[0], [25.0, 2.0], 200).lift().did(), [Gesture::Page(1)]);
        assert_eq!(h.put(0, MID).slide(&[0], [-18.0, 2.0], 64).lift().did(), [Gesture::Page(-1)]);
        assert_eq!(h.put(0, MID).put(1, BESIDE).slide(&[0, 1], [-20.0, 1.0], 160).lift().did(), [Gesture::Song(-1)]);
        // Back again in the same touch is not another one.
        h.put(0, MID).put(1, BESIDE).slide(&[0, 1], [16.0, 0.0], 160).slide(&[0, 1], [-30.0, 0.0], 200);
        assert_eq!(h.lift().did(), [Gesture::Song(1)]);
    }

    #[test]
    fn a_short_or_slow_movement_sideways_does_nothing() {
        let mut h = Hand::new();
        assert_eq!(h.put(0, MID).slide(&[0], [8.0, 0.0], 100).lift().did(), []);
        assert_eq!(h.put(0, [5.0, 10.0]).slide(&[0], [30.0, 0.0], 1500).lift().did(), []);
        assert_eq!(h.put(0, MID).put(1, BESIDE).slide(&[0, 1], [8.0, 0.0], 100).lift().did(), []);
    }

    #[test]
    fn a_resting_thumb_does_nothing() {
        let mut h = Hand::new();
        h.put(0, MID).hold(3000);
        for k in 0..40 {
            h.slide(&[0], [if k % 2 == 0 { 0.8 } else { -0.8 }, 0.5 - (k % 2) as f32], 60);
        }
        // It also drifts slowly.
        h.slide(&[0], [4.0, 5.0], 3000);
        assert_eq!(h.lift().did(), []);
        assert_eq!(h.put(0, MID).lift().did(), [], "nor does a light touch");
    }

    #[test]
    fn a_finger_beside_a_resting_thumb_is_one_finger() {
        let mut h = Hand::new();
        let y = h.put(0, MID).hold(800).put(1, BESIDE).slide(&[1], [0.0, 7.0], 300).hold(100).lift().scrolled();
        assert!((y - 7.0).abs() < 0.1, "{y}");
    }

    #[test]
    fn the_direction_stays() {
        let mut h = Hand::new();
        let y = h.put(0, MID).slide(&[0], [0.0, 5.0], 150).slide(&[0], [25.0, 0.0], 150).hold(100).lift().scrolled();
        assert!((y - 5.0).abs() < 0.1, "{y}");
        let g = h.put(0, MID).slide(&[0], [5.0, 0.0], 120).slide(&[0], [0.0, 10.0], 100).lift().did();
        assert_eq!(g, []);
    }

    #[test]
    fn a_second_finger_just_after_the_first_counts_from_the_start() {
        let mut h = Hand::new();
        h.put(0, MID).slide(&[0], [4.0, 0.0], 48).put(1, BESIDE).slide(&[0, 1], [16.0, 0.0], 120);
        assert_eq!(h.lift().did(), [Gesture::Song(1)]);
    }

    #[test]
    fn two_fingers_set_the_intensity_smoothly() {
        let mut h = Hand::new();
        let g = h.put(0, [20.0, 18.0]).put(1, [34.0, 18.0]).slide(&[0, 1], [0.0, -9.0], 500).hold(50).lift().did();
        let sum: f32 = g.iter().map(|g| if let Gesture::Level(x) = g { *x } else { panic!("{g:?}") }).sum();
        assert!((sum - 0.2).abs() < 0.04, "{sum}");
        assert!(g.len() >= 10, "in small steps: {}", g.len());
    }

    #[test]
    fn lifting_one_of_two_fingers_does_not_start_to_scroll() {
        let mut h = Hand::new();
        h.put(0, MID).put(1, BESIDE).hold(200);
        h.fingers[1] = None;
        assert_eq!(h.slide(&[0], [0.0, 10.0], 200).lift().did(), []);
    }

    #[test]
    fn a_click_is_only_a_click() {
        let mut h = Hand::new();
        h.put(0, MID).hold(200);
        h.click = true;
        h.slide(&[0], [3.0, 8.0], 100);
        h.click = false;
        assert_eq!(h.slide(&[0], [20.0, 0.0], 100).lift().did(), [Gesture::Click]);
        // The next touch is a new one.
        assert_eq!(h.put(0, MID).slide(&[0], [20.0, 0.0], 150).lift().did(), [Gesture::Page(1)]);
    }

    #[test]
    fn two_fingers_click_together() {
        let mut h = Hand::new();
        h.put(0, MID).put(1, BESIDE).hold(100);
        h.click = true;
        h.hold(80);
        h.click = false;
        assert_eq!(h.lift().did(), [Gesture::DoubleClick]);
        // The second finger lands when the first has already pressed.
        h.put(0, MID).click = true;
        h.hold(24).put(1, BESIDE).hold(80).click = false;
        assert_eq!(h.lift().did(), [Gesture::DoubleClick]);
        // Landing and pressing at once, with one finger.
        h.put(0, MID).click = true;
        h.hold(160).click = false;
        assert_eq!(h.lift().did(), [Gesture::Click]);
        // A resting thumb doesn't make it two.
        h.put(0, MID).hold(700).put(1, BESIDE).hold(200).click = true;
        h.hold(50).click = false;
        assert_eq!(h.lift().did(), [Gesture::Click]);
    }

    #[test]
    fn fingers_do_nothing_while_it_is_off() {
        let mut h = Hand::new();
        h.on = false;
        h.put(0, MID).slide(&[0], [0.0, 8.0], 100).on = true;
        assert_eq!(h.slide(&[0], [20.0, 0.0], 100).lift().did(), [], "nor those still down when it's on again");
        assert_eq!(h.put(0, MID).slide(&[0], [20.0, 0.0], 100).lift().did(), [Gesture::Page(1)]);
    }

    #[test]
    fn landing_stops_what_still_rolls() {
        let mut h = Hand::new();
        h.put(0, MID);
        assert_eq!(h.felt, [Gesture::Land]);
    }
}
