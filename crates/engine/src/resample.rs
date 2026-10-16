//! Streaming sample-rate conversion on top of rubato's FFT resampler.
//!
//! Feed interleaved blocks of any size; get interleaved blocks at the target
//! rate back. The resampler's group delay is trimmed from the start and the
//! tail is flushed at the end, so output length is `in_frames * out / in`
//! (rounded) and the first output frame lines up with the first input frame.

use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Fft, FixedSync, Indexing, Resampler};

const CHUNK: usize = 1024;

pub struct StreamResampler {
    inner: Option<Fft<f32>>,
    channels: usize,
    rate_in: u32,
    rate_out: u32,
    fifo: Vec<f32>,
    out_buf: Vec<f32>,
    /// Output frames still to drop to cancel the resampler delay.
    to_trim: usize,
    frames_in: u64,
    frames_out: u64,
}

impl StreamResampler {
    pub fn new(rate_in: u32, rate_out: u32, channels: usize) -> StreamResampler {
        let inner = if rate_in == rate_out {
            None
        } else {
            Some(
                Fft::<f32>::new(
                    rate_in as usize,
                    rate_out as usize,
                    CHUNK,
                    channels,
                    FixedSync::Input,
                )
                .expect("valid resampler parameters"),
            )
        };
        let to_trim = inner.as_ref().map_or(0, |r| r.output_delay());
        let out_cap = inner.as_ref().map_or(0, |r| r.output_frames_max()) * channels;
        StreamResampler {
            inner,
            channels,
            rate_in,
            rate_out,
            fifo: Vec::with_capacity(CHUNK * channels * 2),
            out_buf: vec![0.0; out_cap],
            to_trim,
            frames_in: 0,
            frames_out: 0,
        }
    }

    pub fn rate_in(&self) -> u32 {
        self.rate_in
    }

    pub fn rate_out(&self) -> u32 {
        self.rate_out
    }

    pub fn is_passthrough(&self) -> bool {
        self.inner.is_none()
    }

    /// Push input, append converted output to `out`.
    pub fn process(&mut self, input: &[f32], out: &mut Vec<f32>) {
        self.frames_in += (input.len() / self.channels) as u64;
        let Some(r) = self.inner.as_mut() else {
            out.extend_from_slice(input);
            self.frames_out += (input.len() / self.channels) as u64;
            return;
        };
        self.fifo.extend_from_slice(input);
        let ch = self.channels;
        loop {
            let need = r.input_frames_next();
            if self.fifo.len() < need * ch {
                break;
            }
            let produced = run_chunk(
                r,
                &self.fifo[..need * ch],
                need,
                ch,
                &mut self.out_buf,
                None,
            );
            self.fifo.drain(..need * ch);
            emit(
                &self.out_buf[..produced * ch],
                ch,
                &mut self.to_trim,
                out,
                &mut self.frames_out,
                None,
            );
        }
    }

    /// Flush the remaining input and the resampler tail. Output stops at
    /// the exact expected length.
    pub fn finish(&mut self, out: &mut Vec<f32>) {
        let Some(r) = self.inner.as_mut() else {
            return;
        };
        let ch = self.channels;
        let expected =
            (self.frames_in as f64 * self.rate_out as f64 / self.rate_in as f64).round() as u64;
        let mut guard = 0;
        while self.frames_out < expected && guard < 64 {
            guard += 1;
            let need = r.input_frames_next();
            let have = (self.fifo.len() / ch).min(need);
            let mut chunk = vec![0.0f32; need * ch];
            chunk[..have * ch].copy_from_slice(&self.fifo[..have * ch]);
            self.fifo.drain(..have * ch);
            let produced = run_chunk(r, &chunk, need, ch, &mut self.out_buf, Some(have));
            emit(
                &self.out_buf[..produced * ch],
                ch,
                &mut self.to_trim,
                out,
                &mut self.frames_out,
                Some(expected),
            );
        }
    }

    pub fn reset(&mut self) {
        if let Some(r) = self.inner.as_mut() {
            r.reset();
            self.to_trim = r.output_delay();
        }
        self.fifo.clear();
        self.frames_in = 0;
        self.frames_out = 0;
    }
}

fn run_chunk(
    r: &mut Fft<f32>,
    input: &[f32],
    frames: usize,
    ch: usize,
    out_buf: &mut [f32],
    partial: Option<usize>,
) -> usize {
    let inp = InterleavedSlice::new(input, ch, frames).expect("input size");
    let out_frames = out_buf.len() / ch;
    let mut outp = InterleavedSlice::new_mut(out_buf, ch, out_frames).expect("output size");
    let indexing = partial.map(|p| Indexing {
        partial_len: Some(p),
        ..Default::default()
    });
    let (_, produced) = r
        .process_into_buffer(&inp, &mut outp, indexing.as_ref())
        .expect("resample chunk");
    produced
}

fn emit(
    block: &[f32],
    ch: usize,
    to_trim: &mut usize,
    out: &mut Vec<f32>,
    frames_out: &mut u64,
    limit: Option<u64>,
) {
    let frames = block.len() / ch;
    let skip = (*to_trim).min(frames);
    *to_trim -= skip;
    let mut take = frames - skip;
    if let Some(lim) = limit {
        take = take.min(lim.saturating_sub(*frames_out) as usize);
    }
    out.extend_from_slice(&block[skip * ch..(skip + take) * ch]);
    *frames_out += take as u64;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(rate: u32, f: f32, n: usize) -> Vec<f32> {
        (0..n)
            .flat_map(|i| {
                let s = (std::f32::consts::TAU * f * i as f32 / rate as f32).sin() * 0.5;
                [s, s]
            })
            .collect()
    }

    /// Frequency estimate by zero crossings on the left channel.
    fn freq(v: &[f32], rate: u32) -> f32 {
        let left: Vec<f32> = v.chunks(2).map(|f| f[0]).collect();
        let mid = &left[left.len() / 10..left.len() * 9 / 10];
        let crossings = mid.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count();
        crossings as f32 * rate as f32 / mid.len() as f32
    }

    #[test]
    fn length_and_pitch_survive_conversion() {
        for &(rin, rout) in &[
            (44_100, 48_000),
            (192_000, 48_000),
            (8_000, 48_000),
            (88_200, 44_100),
        ] {
            let n = rin as usize * 2;
            let input = sine(rin, 1000.0, n);
            let mut r = StreamResampler::new(rin, rout, 2);
            let mut out = Vec::new();
            for block in input.chunks(2 * 777) {
                r.process(block, &mut out);
            }
            r.finish(&mut out);
            let expected = (n as f64 * rout as f64 / rin as f64).round() as usize;
            assert_eq!(out.len() / 2, expected, "{rin}->{rout}");
            let f = freq(&out, rout);
            assert!((f - 1000.0).abs() < 5.0, "{rin}->{rout}: {f} Hz");
        }
    }

    #[test]
    fn delay_is_trimmed() {
        // An impulse at frame 1000 should stay near 1000 * ratio.
        let rin = 44_100;
        let mut input = vec![0.0f32; 44_100 * 2];
        input[2000] = 1.0;
        input[2001] = 1.0;
        let mut r = StreamResampler::new(rin, 48_000, 2);
        let mut out = Vec::new();
        r.process(&input, &mut out);
        r.finish(&mut out);
        let peak = out
            .chunks(2)
            .enumerate()
            .max_by(|a, b| a.1[0].abs().total_cmp(&b.1[0].abs()))
            .unwrap()
            .0;
        let want = (1000.0 * 48_000.0 / 44_100.0) as i64;
        assert!(
            (peak as i64 - want).abs() <= 2,
            "peak at {peak}, want {want}"
        );
    }
}
