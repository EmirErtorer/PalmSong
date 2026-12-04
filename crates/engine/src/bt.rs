//! Sending the voice coil signal over Bluetooth with as little radio time as
//! possible.
//!
//! The signal of a song is known ahead of time, so it's sent early instead of
//! fast: big packets, and a few of them waiting in the controller. That
//! absorbs uneven delays, and the delay itself is made up for by starting
//! earlier. Long silence isn't sent at all.

use std::sync::atomic::{AtomicBool, Ordering};

use dualsense::OutputState;
use dualsense::bt::{FRAME, HAPTIC_RATE, Packets, Quantizer};

use crate::clock;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BtConfig {
    /// Frames per packet: 2 takes half the radio time of 1.
    pub frames: usize,
    /// Packets sent ahead at the start, which then wait in the controller.
    pub lead: usize,
    /// The controller's buffer length setting (16 to 127).
    pub buffer: u8,
}

impl Default for BtConfig {
    fn default() -> Self {
        BtConfig { frames: 2, lead: 4, buffer: 48 }
    }
}

impl BtConfig {
    fn block(&self) -> usize {
        self.frames * FRAME
    }

    pub fn block_ns(&self) -> i64 {
        self.block() as i64 * 1_000_000_000 / HAPTIC_RATE as i64
    }

    /// How long before a sound its first packet leaves: `stream` has to be
    /// called at least this long before the first sample's time.
    pub fn head_ns(&self) -> u64 {
        ((RUN_UP_NS / self.block_ns() + 1) * self.block_ns() + self.lead_ns()) as u64
    }

    /// How long before a sample's time its packet leaves, at most.
    pub fn lead_ns(&self) -> i64 {
        self.lead as i64 * self.block_ns()
    }
}

/// Signal rate over the controller's rate.
const STEP: usize = HAPTIC_RATE_IN as usize / HAPTIC_RATE as usize;
const HAPTIC_RATE_IN: u32 = crate::player::HAPTIC_RATE;
/// Filter length on each side, 4 ms.
const HALF: usize = 12 * STEP;

/// Low-pass filter for the step down to 3 kHz: flat to about 1 kHz, so drum
/// attacks stay sharp. (The FFT resampler used for music is a fifth down at
/// 270 Hz already when the output rate is this low.)
fn low_pass() -> Vec<f32> {
    use std::f32::consts::PI;
    let cut = 1250.0 / HAPTIC_RATE_IN as f32;
    let h: Vec<f32> = (0..=2 * HALF)
        .map(|i| {
            let x = i as f32 - HALF as f32;
            let sinc = if x == 0.0 { 2.0 * cut } else { (2.0 * PI * cut * x).sin() / (PI * x) };
            let w = i as f32 / (2 * HALF) as f32;
            sinc * (0.42 - 0.5 * (2.0 * PI * w).cos() + 0.08 * (4.0 * PI * w).cos())
        })
        .collect();
    let sum: f32 = h.iter().sum();
    h.into_iter().map(|v| v / sum).collect()
}

/// The step from 48 to 3 kHz, for a signal that arrives in pieces. What comes
/// out is `DELAY` input samples behind what went in.
pub struct Decimator {
    h: Vec<f32>,
    /// The last `2 * HALF` samples, then the new ones.
    buf: Vec<[f32; 2]>,
}

impl Decimator {
    pub const DELAY: usize = HALF;

    pub fn new() -> Decimator {
        Decimator {
            h: low_pass(),
            buf: vec![[0.0; 2]; 2 * HALF],
        }
    }

    /// `input` has to be a multiple of 16 samples long.
    pub fn push(&mut self, input: &[[f32; 2]], out: &mut Vec<[f32; 2]>) {
        debug_assert!(input.len().is_multiple_of(STEP));
        self.buf.extend_from_slice(input);
        out.extend((0..input.len() / STEP).map(|n| {
            let mut y = [0.0f32; 2];
            for (c, x) in self.h.iter().zip(&self.buf[n * STEP..]) {
                y[0] += c * x[0];
                y[1] += c * x[1];
            }
            y
        }));
        self.buf.drain(..input.len());
    }
}

impl Default for Decimator {
    fn default() -> Self {
        Self::new()
    }
}

/// A 48 kHz signal as the controller takes it: 3 kHz, 8 bits, padded to whole
/// packets.
pub fn encode(signal: &[[f32; 2]]) -> Vec<[i8; 2]> {
    let mut x = signal.to_vec();
    x.resize(signal.len().next_multiple_of(STEP) + HALF, [0.0; 2]);
    let mut low = Vec::with_capacity(x.len() / STEP);
    Decimator::new().push(&x, &mut low);
    let mut q = Quantizer::default();
    let mut out = Vec::with_capacity(low.len() + 2 * FRAME);
    for b in low[HALF / STEP..].chunks(FRAME) {
        q.block(b, &mut out);
    }
    out.resize(out.len().next_multiple_of(2 * FRAME), [0; 2]);
    out
}

/// One packet: when it leaves, in ns from the first sample's time, and which
/// block of the signal it carries.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Departure {
    pub at_ns: i64,
    pub block: i64,
}

/// Pauses up to this are sent as silence, so that the controller keeps
/// playing and the timing of the next sound doesn't depend on a fresh start.
const BRIDGE_NS: i64 = 1_000_000_000;
/// Silence sent after the last sound. The controller only plays on while more
/// comes in: with one block of silence the end of a short sound stayed inside
/// it and came out in front of the next one.
const TAIL_NS: i64 = 130_000_000;
/// Silence before the first sound. A fresh start takes the controller 20 to 60
/// ms longer than it needs once it's playing.
const RUN_UP_NS: i64 = 300_000_000;

/// When each packet leaves. Each stretch of sound starts with `lead` packets
/// at once (silent ones, so they can't be late), then one per block.
pub fn schedule(samples: &[[i8; 2]], cfg: &BtConfig) -> Vec<Departure> {
    let lead = cfg.lead.max(1) as i64;
    let tail = TAIL_NS / cfg.block_ns() + 1;
    let run_up = RUN_UP_NS / cfg.block_ns() + 1;
    let bridge = (BRIDGE_NS / cfg.block_ns()).max(lead + run_up + tail);
    let sounds: Vec<i64> = samples
        .chunks(cfg.block())
        .enumerate()
        .filter(|(_, b)| b.iter().any(|s| *s != [0, 0]))
        .map(|(i, _)| i as i64)
        .collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < sounds.len() {
        let first = sounds[i] - run_up - lead;
        while i + 1 < sounds.len() && sounds[i + 1] - sounds[i] <= bridge {
            i += 1;
        }
        for block in first..=sounds[i] + tail {
            let wait = (block - first - lead + 1).max(0);
            out.push(Departure {
                at_ns: (first + wait) * cfg.block_ns(),
                block,
            });
        }
        i += 1;
    }
    out
}

/// What happened on the way out.
#[derive(Clone, Debug, Default)]
pub struct SendLog {
    pub packets: usize,
    pub bytes: usize,
    /// How long each write took, in ns.
    pub write_ns: Vec<u64>,
    /// How late each write began, in ns.
    pub late_ns: Vec<u64>,
    /// Packets given up because their moment had passed.
    pub dropped: usize,
    /// How late macOS woke this thread, in ns, when it really slept.
    pub woke_ns: Vec<u64>,
}

/// Send `samples` so that the first one leaves in time for `start_ns` (host
/// clock). Blocks until done; run it on its own thread. `lights` are sent
/// inside the packet of the given block.
#[allow(clippy::too_many_arguments)]
pub fn stream<E>(
    samples: &[[i8; 2]],
    cfg: &BtConfig,
    start_ns: u64,
    packets: &mut Packets,
    lights: &[(i64, OutputState)],
    stop: &AtomicBool,
    mut write: impl FnMut(&[u8]) -> Result<(), E>,
) -> Result<SendLog, E> {
    clock::make_thread_realtime(cfg.block_ns() as u64);
    let alarm = clock::Alarm::new();
    let silent = vec![[0i8; 2]; cfg.block()];
    let mut log = SendLog::default();
    for d in schedule(samples, cfg) {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let due = start_ns.saturating_add_signed(d.at_ns);
        let slept = clock::now_ns() < due;
        alarm.wait_until(due);
        let t0 = clock::now_ns();
        let late = t0.saturating_sub(due);
        if slept {
            log.woke_ns.push(late);
        }
        // Sending it now would only push everything after it back.
        if late as i64 > cfg.lead_ns() {
            log.dropped += 1;
            continue;
        }
        let at = d.block * cfg.block() as i64;
        let s = usize::try_from(at)
            .ok()
            .and_then(|at| samples.get(at..at + cfg.block()))
            .unwrap_or(&silent);
        let bytes = match lights.iter().find(|(b, _)| *b == d.block) {
            Some((_, state)) => {
                let r = packets.haptics_with_state(s, cfg.buffer, state);
                write(&r)?;
                r.len()
            }
            None => {
                let r = packets.haptics(s, cfg.buffer);
                write(&r)?;
                r.len()
            }
        };
        log.packets += 1;
        log.bytes += bytes;
        log.write_ns.push(clock::now_ns() - t0);
        log.late_ns.push(late);
    }
    Ok(log)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONE: [i8; 2] = [1, 1];

    /// The controller as a simple model: packets wait in a queue, playing
    /// starts with the first one, and an empty queue is a gap, also in the
    /// silent run-up: it would shift everything after it.
    fn gaps(d: &[Departure], cfg: &BtConfig, delay: impl Fn(usize) -> i64) -> usize {
        let (mut busy_until, mut last_arrival, mut last_block, mut gaps) = (i64::MIN, i64::MIN, i64::MIN, 0);
        for (i, p) in d.iter().enumerate() {
            let arrival = (p.at_ns + delay(i)).max(last_arrival);
            last_arrival = arrival;
            if p.block == last_block + 1 && arrival > busy_until {
                gaps += 1;
            }
            busy_until = busy_until.max(arrival) + cfg.block_ns();
            last_block = p.block;
        }
        gaps
    }

    #[test]
    fn packets_leave_early_and_then_steadily() {
        let cfg = BtConfig { lead: 2, ..Default::default() };
        let b = cfg.block_ns();
        let d = schedule(&[ONE; 64 * 3], &cfg);
        let t: Vec<_> = d.iter().map(|d| (d.block, d.at_ns / b)).collect();
        // 15 blocks of silence first, then every block leaves one ahead.
        assert_eq!(t[..4], [(-17, -17), (-16, -17), (-15, -16), (-14, -15)]);
        assert!(t.contains(&(0, -1)) && t.contains(&(3, 2)));
        // Enough silence behind it to push the end out.
        assert_eq!(t.last(), Some(&(9, 8)));
    }

    #[test]
    fn long_silence_takes_no_radio_time() {
        let cfg = BtConfig { lead: 2, ..Default::default() };
        assert!(schedule(&[[0; 2]; 64 * 100], &cfg).is_empty());
        let mut s = vec![[0i8; 2]; 64 * 100];
        s[64 * 10] = ONE;
        s[64 * 90] = ONE;
        let d = schedule(&s, &cfg);
        // Twice: run-up and two ahead, the sound, the tail.
        let want: Vec<i64> = (-7..=17).chain(73..=97).collect();
        assert_eq!(d.iter().map(|d| d.block).collect::<Vec<_>>(), want);
        // A short pause is sent.
        s[64 * 40] = ONE;
        s[64 * 60] = ONE;
        assert_eq!(schedule(&s, &cfg).len(), 105);
    }

    #[test]
    fn a_lead_absorbs_uneven_delays() {
        let sound = vec![ONE; 64 * 400];
        // 4 to 19 ms, changing from packet to packet.
        let uneven = |i: usize| 4_000_000 + (i as i64 * 5 % 16) * 1_000_000;
        let cfg = BtConfig { lead: 1, ..Default::default() };
        assert!(gaps(&schedule(&sound, &cfg), &cfg, uneven) > 0);
        let cfg = BtConfig { lead: 2, ..Default::default() };
        assert_eq!(gaps(&schedule(&sound, &cfg), &cfg, uneven), 0);
        // The same margin in packets of one frame takes twice as many.
        let one = BtConfig { frames: 1, lead: 3, buffer: 48 };
        assert_eq!(gaps(&schedule(&sound, &one), &one, uneven), 0);
        assert!(schedule(&sound, &one).len() > 2 * schedule(&sound, &cfg).len() - 6);
    }

    #[test]
    fn encoding_keeps_the_signal() {
        // What Song mode sends: a bass note in one hand, a melody tone in the
        // other.
        let tone = |hz: f32, a: f32, i: usize| a * (i as f32 * hz / 48_000.0 * std::f32::consts::TAU).sin();
        let x: Vec<[f32; 2]> = (0..48_000).map(|i| [tone(60.0, 0.5, i), tone(270.0, 0.1, i)]).collect();
        let y = encode(&x);
        assert_eq!(y.len(), 3008);
        for (c, hz, min_db) in [(0, 60.0, 35.0), (1, 270.0, 22.0)] {
            // Compare with the best fitting tone.
            let y: Vec<f32> = y[150..2850].iter().map(|f| f[c] as f32 / 127.0).collect();
            let w = |i: usize| i as f32 * hz / HAPTIC_RATE as f32 * std::f32::consts::TAU;
            let fit = |f: fn(f32) -> f32| 2.0 / y.len() as f32 * y.iter().enumerate().map(|(i, v)| v * f(w(i))).sum::<f32>();
            let (s, k) = (fit(f32::sin), fit(f32::cos));
            let err: f32 = y.iter().enumerate().map(|(i, v)| (v - s * w(i).sin() - k * w(i).cos()).powi(2)).sum();
            let db = 10.0 * (y.iter().map(|v| v * v).sum::<f32>() / err).log10();
            assert!(db > min_db, "hand {c}: {db} dB");
            let gain = s.hypot(k) / [0.5, 0.1][c];
            assert!((gain - 1.0).abs() < 0.02, "hand {c}: gain {gain}");
        }
    }

    #[test]
    fn in_pieces_or_at_once_is_the_same() {
        let x: Vec<[f32; 2]> = (0..9600).map(|i| [(i as f32 * 0.013).sin(), (i as f32 * 0.04).cos()]).collect();
        let (mut whole, mut parts) = (Vec::new(), Vec::new());
        Decimator::new().push(&x, &mut whole);
        let mut d = Decimator::new();
        for p in x.chunks(1024) {
            d.push(p, &mut parts);
        }
        assert_eq!(whole.len(), 600);
        assert_eq!(whole, parts);
        // And as late as it says.
        let mut one = vec![[0.0; 2]; 960];
        one[320] = [1.0; 2];
        let mut y = Vec::new();
        Decimator::new().push(&one, &mut y);
        let peak = (0..y.len()).max_by(|a, b| y[*a][0].total_cmp(&y[*b][0])).unwrap();
        assert_eq!(peak * STEP, 320 + Decimator::DELAY);
    }

    #[test]
    fn the_filter_is_flat_where_it_counts() {
        let h = low_pass();
        let gain = |hz: f32| {
            let w = |i: usize| (i as f32 - HALF as f32) * hz / 48_000.0 * std::f32::consts::TAU;
            h.iter().enumerate().map(|(i, v)| v * w(i).cos()).sum::<f32>().abs()
        };
        for hz in [30.0, 100.0, 270.0, 500.0, 900.0] {
            assert!((gain(hz) - 1.0).abs() < 0.03, "{hz} Hz: {}", gain(hz));
        }
        // Would come back as a false tone under 1 kHz.
        for hz in [2000.0, 2700.0, 5900.0] {
            assert!(gain(hz) < 0.01, "{hz} Hz: {}", gain(hz));
        }
    }

    #[test]
    fn streams_on_time_and_gives_up_on_stale_packets() {
        let cfg = BtConfig { frames: 1, lead: 2, buffer: 48 };
        let s = vec![ONE; FRAME * 12];
        let mut seen: Vec<(u64, u8)> = Vec::new();
        let start = clock::now_ns() + 400_000_000;
        let lights = [(5, OutputState { lightbar: Some((1, 2, 3)), ..Default::default() })];
        let log = stream(&s, &cfg, start, &mut Packets::default(), &lights, &AtomicBool::new(false), |r| {
            seen.push((clock::now_ns(), r[0]));
            Ok::<_, ()>(())
        })
        .unwrap();
        assert_eq!((log.packets, log.dropped), (29 + 14 + 13, 0));
        assert!(seen[0].0 >= start - cfg.head_ns());
        assert_eq!(seen.iter().filter(|s| s.1 == 0x33).count(), 1);
        // A link that stalls for 100 ms once.
        let mut n = 0;
        let start = clock::now_ns() + 400_000_000;
        let log = stream(&s, &cfg, start, &mut Packets::default(), &[], &AtomicBool::new(false), |_| {
            n += 1;
            if n == 4 {
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            Ok::<_, ()>(())
        })
        .unwrap();
        assert!(log.dropped >= 5, "{}", log.dropped);
    }
}
