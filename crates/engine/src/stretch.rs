//! Slower playback at the same pitch, for tapping the timing of lyrics.
//!
//! WSOLA: the output is made of overlapping pieces of the input, taken closer
//! together than they're laid down. Each piece is picked, within a few
//! milliseconds, where it best continues the piece before it, so the waves
//! line up and nothing wobbles. The music and the haptic feed are cut at the
//! same places and stay together.

/// Two interleaved stereo signals of the same length, stretched as one.
pub struct Stretch {
    speed: f64,
    /// Half a piece, which is also how far apart pieces are laid (frames).
    half: usize,
    /// How far a piece may move to fit (frames).
    reach: usize,
    window: Vec<f32>,
    /// Input not used up yet: both signals, and their start (frames).
    input: [Vec<f32>; 2],
    from: usize,
    /// The second half of the last piece, faded out.
    tail: [Vec<f32>; 2],
    /// Where the last piece would have gone on.
    follow: Option<usize>,
    pieces: u64,
}

impl Stretch {
    /// `speed`: 0.75 = three quarters.
    pub fn new(rate: u32, speed: f64) -> Stretch {
        let half = rate as usize / 43;
        Stretch {
            speed,
            half,
            reach: rate as usize / 100,
            window: (0..half * 2)
                .map(|i| 0.5 - 0.5 * (std::f32::consts::PI * (i as f32 + 0.5) / half as f32).cos())
                .collect(),
            input: [Vec::new(), Vec::new()],
            from: 0,
            tail: [vec![0.0; half * 2], vec![0.0; half * 2]],
            follow: None,
            pieces: 0,
        }
    }

    /// Replace `music` and `haptic` (the next input) by the output ready now.
    pub fn process(&mut self, music: &mut Vec<f32>, haptic: &mut Vec<f32>) {
        self.input[0].append(music);
        self.input[1].append(haptic);
        while self.piece(music, haptic) {}
        // Everything before the earliest place the next piece can start is done.
        let keep = self.place().saturating_sub(self.reach).min(self.follow.unwrap_or(usize::MAX));
        let used = keep.saturating_sub(self.from).min(self.input[0].len() / 2);
        if used > 0 {
            for x in &mut self.input {
                x.drain(..(used * 2).min(x.len()));
            }
            self.from += used;
        }
    }

    /// The input has ended: the output that's left, into the empty buffers.
    pub fn finish(&mut self, music: &mut Vec<f32>, haptic: &mut Vec<f32>) {
        let end = self.from + self.input[0].len() / 2;
        let more = vec![0.0; (self.half * 3 + self.reach) * 2];
        self.input.iter_mut().for_each(|x| x.extend_from_slice(&more));
        while self.place() < end && self.piece(music, haptic) {}
    }

    /// Where the next piece belongs, so that its middle is on time.
    fn place(&self) -> usize {
        let middle = (self.pieces as f64 + 1.0) * self.half as f64 * self.speed;
        (middle - self.half as f64).max(0.0) as usize
    }

    /// Lay down one more piece, if its input is here.
    fn piece(&mut self, music: &mut Vec<f32>, haptic: &mut Vec<f32>) -> bool {
        let (half, ideal) = (self.half, self.place());
        let have = self.from + self.input[0].len().min(self.input[1].len()) / 2;
        if have < (ideal + self.reach).max(self.follow.unwrap_or(0)) + half * 2 {
            return false;
        }
        let at = self.follow.map_or(ideal, |f| self.best(ideal, f)) - self.from;
        for ((x, tail), out) in self.input.iter().zip(&mut self.tail).zip([music, haptic]) {
            let x = &x[at * 2..(at + half * 2) * 2];
            for i in 0..half * 2 {
                out.push(tail[i] + x[i] * self.window[i / 2]);
                tail[i] = x[half * 2 + i] * self.window[half + i / 2];
            }
        }
        self.follow = Some(self.from + at + half);
        self.pieces += 1;
        true
    }

    /// The start near `ideal` whose sound is most like the one at `follow`.
    fn best(&self, ideal: usize, follow: usize) -> usize {
        let x = &self.input[0];
        // Every fourth frame, left and right added up, is plenty.
        let mono = |t: usize| {
            let i = (t - self.from) * 2;
            x[i] + x[i + 1]
        };
        let want: Vec<f32> = (0..self.half).step_by(4).map(|i| mono(follow + i)).collect();
        let score = |at: usize| {
            let (mut dot, mut power) = (0.0f32, 1e-6f32);
            for (k, w) in want.iter().enumerate() {
                let v = mono(at + k * 4);
                dot += w * v;
                power += v * v;
            }
            dot / power.sqrt()
        };
        let lo = ideal.saturating_sub(self.reach).max(self.from);
        let mut best = (ideal.max(lo), f32::MIN);
        for at in (lo..=ideal + self.reach).step_by(4) {
            let s = score(at);
            if s > best.1 {
                best = (at, s);
            }
        }
        for at in best.0.saturating_sub(3).max(lo)..=best.0 + 3 {
            let s = score(at);
            if s > best.1 {
                best = (at, s);
            }
        }
        best.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 44_100;

    /// The whole of `x` (both channels the same) at `speed`, fed in uneven
    /// blocks: the left channels of the music and the haptic feed.
    fn run(x: &[f32], speed: f64) -> (Vec<f32>, Vec<f32>) {
        let mut s = Stretch::new(RATE, speed);
        let (mut m, mut h) = (Vec::new(), Vec::new());
        let mut at = 0;
        let mut take = |a: &[f32], b: &[f32]| {
            m.extend(a.iter().step_by(2));
            h.extend(b.iter().step_by(2));
        };
        for n in [1152, 7, 4096, 333].into_iter().cycle() {
            let block: Vec<f32> = x[at..(at + n).min(x.len())].iter().flat_map(|v| [*v, *v]).collect();
            at += n;
            let (mut a, mut b) = (block.clone(), block.iter().map(|v| v * 0.5).collect());
            s.process(&mut a, &mut b);
            take(&a, &b);
            if at >= x.len() {
                break;
            }
        }
        let (mut a, mut b) = (Vec::new(), Vec::new());
        s.finish(&mut a, &mut b);
        take(&a, &b);
        (m, h)
    }

    #[test]
    fn slower_is_longer_at_the_same_pitch() {
        let x: Vec<f32> =
            (0..RATE * 4).map(|i| (std::f32::consts::TAU * 440.0 * i as f32 / RATE as f32).sin() * 0.5).collect();
        for speed in [0.5, 0.75, 0.9] {
            let (m, h) = run(&x, speed);
            let want = x.len() as f64 / speed;
            assert!((m.len() as f64 - want).abs() < RATE as f64 * 0.06, "{speed}: {} not {want}", m.len());
            let mid = &m[RATE as usize..RATE as usize * 3];
            let ups = mid.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count();
            assert!((878..=882).contains(&ups), "{speed}: {ups} waves in 2 s");
            // No dips or bumps where the pieces meet.
            let loud = mid.chunks(441).map(|c| c.iter().fold(0.0f32, |a, v| a.max(v.abs())));
            let (lo, hi) = loud.fold((f32::MAX, 0.0f32), |(a, b), v| (a.min(v), b.max(v)));
            assert!(lo > 0.47 && hi < 0.53, "{speed}: {lo}..{hi}");
            assert!(m.iter().zip(&h).all(|(a, b)| (a * 0.5 - b).abs() < 1e-6));
        }
    }

    #[test]
    fn hits_come_when_they_should() {
        let mut x = vec![0.0f32; RATE as usize * 4];
        for hit in 1..7 {
            let at = hit * RATE as usize / 2;
            for i in 0..2000 {
                x[at + i] = (i as f32 * 0.05).sin() * (-(i as f32) / 500.0).exp();
            }
        }
        let (m, _) = run(&x, 0.75);
        for hit in 1..7 {
            let want = hit as f64 * 0.5 / 0.75;
            let a = ((want - 0.2) * RATE as f64) as usize;
            let first = a + m[a..].iter().position(|v| v.abs() > 0.2).unwrap();
            let off = first as f64 / RATE as f64 - want;
            assert!(off.abs() < 0.02, "hit {hit}: {off:.3} s off");
        }
    }
}
