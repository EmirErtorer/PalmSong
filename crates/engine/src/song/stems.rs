//! Stem separation into drums, bass, other and vocals, with Spleeter (see `spleeter`) or
//! HT-Demucs, in ONNX Runtime.
//!
//! HT-Demucs takes 7.8 s windows of 44.1 kHz stereo, overlapping by a quarter and blended with
//! linear fades, as Demucs' `apply_model` does. Like its command line, the song is normalised by
//! the mean and deviation of its mono mix and the stems scaled back.

use std::path::Path;

use anyhow::{Context, Result, bail};
use ort::session::Session;
use ort::session::builder::GraphOptimizationLevel;
use ort::value::Tensor;

use super::models::Model;

pub const RATE: u32 = 44_100;
/// Samples per model window (7.8 s).
pub const WINDOW: usize = 343_980;
pub const OVERLAP: usize = WINDOW / 4;
pub const STEM_NAMES: [&str; 4] = ["drums", "bass", "other", "vocals"];

/// Planar stereo audio: `[left, right]`, equal lengths.
pub type Planar = [Vec<f32>; 2];

/// The four stems at 44.1 kHz, in `STEM_NAMES` order.
pub struct Stems {
    pub stems: [Planar; 4],
}

impl Stems {
    pub fn len(&self) -> usize {
        self.stems[0][0].len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Mono mix of one stem.
    pub fn mono(&self, stem: usize) -> Vec<f32> {
        let [l, r] = &self.stems[stem];
        l.iter().zip(r).map(|(a, b)| 0.5 * (a + b)).collect()
    }
}

/// Which hardware runs the model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    /// CPU only (always works).
    Cpu,
    /// Core ML (GPU/Neural Engine) where it supports the graph, CPU elsewhere.
    CoreMl,
}

/// ONNX Runtime allows one environment per process, so it's made once and
/// shared by every separator (one per song map build).
pub(crate) fn environment() -> Result<ort::environment::Environment> {
    static ENV: std::sync::Mutex<Option<ort::environment::Environment>> = std::sync::Mutex::new(None);
    let mut env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(e) = env.as_ref() {
        return Ok(e.clone());
    }
    let e = ort::init().with_name("palmsong").build()?;
    *env = Some(e.clone());
    Ok(e)
}

/// A session to set up. Its threads stay behind everything else on Windows, where they don't take
/// that from the thread that starts them.
pub(crate) fn builder(env: &ort::environment::Environment) -> Result<ort::session::builder::SessionBuilder> {
    let b = Session::builder(env)?;
    #[cfg(windows)]
    let b = b.with_thread_manager(EasyThreads).map_err(|e| anyhow::anyhow!("{e}"))?;
    Ok(b)
}

#[cfg(windows)]
struct EasyThreads;

#[cfg(windows)]
impl ort::environment::ThreadManager for EasyThreads {
    type Thread = std::thread::JoinHandle<()>;

    fn create(&self, work: impl FnOnce() + Send + 'static) -> ort::Result<Self::Thread> {
        Ok(std::thread::spawn(move || {
            crate::work::go_easy();
            work();
        }))
    }

    fn join(thread: Self::Thread) -> ort::Result<()> {
        let _ = thread.join();
        Ok(())
    }
}

/// A separation stopped on request (the song isn't wanted any more).
#[derive(Debug)]
pub struct Cancelled;

impl std::fmt::Display for Cancelled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("cancelled")
    }
}

impl std::error::Error for Cancelled {}

enum Nets {
    Demucs(Box<Session>),
    Spleeter(Box<[Session; 4]>),
}

pub struct Separator {
    nets: Nets,
    pub model: Model,
    pub backend: Backend,
    /// When set and raised, separation stops before the next window with
    /// a `Cancelled` error (the app switched to another song).
    pub cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
}

impl Separator {
    /// Load a model from the models folder. Core ML is tried first when asked for; if it can't
    /// take the model, the CPU is used and `backend` says so.
    pub fn load(dir: &Path, model: Model, backend: Backend) -> Result<Separator> {
        Self::load_with(dir, model, backend, crate::work::threads())
    }

    /// Like `load`, for work in the background: half the cores, which is a
    /// quarter slower but leaves the Mac free for everything else.
    pub fn load_background(dir: &Path, model: Model, backend: Backend) -> Result<Separator> {
        Self::load_with(dir, model, backend, crate::work::few_threads())
    }

    fn load_with(dir: &Path, model: Model, backend: Backend, threads: usize) -> Result<Separator> {
        if !model.installed(dir) {
            bail!("the {} model isn't downloaded", model.name());
        }
        let env = environment()?;
        let open = |coreml: bool| -> Result<Nets> {
            let files = model.files();
            Ok(match model {
                Model::HtDemucs => {
                    Nets::Demucs(Box::new(Self::session(&env, &dir.join(files[0].file), coreml, threads, "mix")?))
                }
                Model::Spleeter => {
                    let s = |i: usize| Self::session(&env, &dir.join(files[i].file), coreml, threads, "x");
                    Nets::Spleeter(Box::new([s(0)?, s(1)?, s(2)?, s(3)?]))
                }
            })
        };
        if backend == Backend::CoreMl {
            match open(true) {
                Ok(nets) => {
                    return Ok(Separator { nets, model, backend, cancel: None });
                }
                Err(e) => log::warn!("Core ML can't run the separation model, using the CPU: {e}"),
            }
        }
        Ok(Separator { nets: open(false)?, model, backend: Backend::Cpu, cancel: None })
    }

    fn session(
        env: &ort::environment::Environment,
        model: &Path,
        coreml: bool,
        threads: usize,
        input: &str,
    ) -> Result<Session> {
        use ort::session::builder::AutoDevicePolicy;
        let err = |e: ort::Error<ort::session::builder::SessionBuilder>| anyhow::anyhow!("{e}");
        let mut b = builder(env)?
            .with_optimization_level(GraphOptimizationLevel::All)
            .map_err(err)?
            .with_intra_threads(threads)
            .map_err(err)?
            .with_no_environment_execution_providers()
            .map_err(err)?
            .with_auto_device(AutoDevicePolicy::PreferCPU)
            .map_err(err)?;
        #[cfg(not(target_os = "macos"))]
        anyhow::ensure!(!coreml, "Core ML is only on the Mac");
        #[cfg(target_os = "macos")]
        if coreml {
            use ort::ep::coreml::{ComputeUnits, CoreML, ModelFormat};
            let chip = CoreML::default()
                .with_model_format(ModelFormat::MLProgram)
                .with_compute_units(ComputeUnits::CPUAndGPU);
            // Core ML only takes the whole of a Spleeter network when its input has a fixed size.
            b = b
                .with_dimension_override("num_splits", 1)
                .map_err(err)?
                .with_dimension_override("bins", super::spleeter::NET_BINS as i64)
                .map_err(err)?
                .with_execution_providers([chip.build()])
                .map_err(err)?;
        }
        let session = b.commit_from_file(model).with_context(|| format!("loading {}", model.display()))?;
        let names: Vec<&str> = session.inputs().iter().map(|i| i.name()).collect();
        if names != [input] {
            bail!("unexpected model inputs {names:?}");
        }
        Ok(session)
    }

    pub fn cancelled(&self) -> bool {
        self.cancel.as_ref().is_some_and(|c| c.load(std::sync::atomic::Ordering::Relaxed))
    }

    /// Run HT-Demucs on one window (`WINDOW` samples per channel, planar).
    fn run_window(session: &mut Session, l: &[f32], r: &[f32]) -> Result<Vec<f32>> {
        let mut data = Vec::with_capacity(2 * WINDOW);
        data.extend_from_slice(l);
        data.extend_from_slice(r);
        let input = Tensor::from_array(([1usize, 2, WINDOW], data))?;
        let outputs = session.run(ort::inputs!["mix" => input])?;
        let (shape, out) = outputs["stems"].try_extract_tensor::<f32>()?;
        let dims: Vec<i64> = shape.iter().copied().collect();
        if dims != [1, 4, 2, WINDOW as i64] {
            bail!("unexpected model output shape {dims:?}");
        }
        Ok(out.to_vec())
    }

    /// Separate a whole song (planar stereo at 44.1 kHz), keeping every
    /// stem in memory. `progress` gets 0..1.
    pub fn separate(&mut self, mix: &Planar, progress: impl FnMut(f32)) -> Result<Stems> {
        let total = mix[0].len();
        let mut stems: [Planar; 4] = std::array::from_fn(|_| [Vec::with_capacity(total), Vec::with_capacity(total)]);
        self.separate_streaming(
            mix,
            |block| {
                for f in block {
                    for (s, stem) in stems.iter_mut().enumerate() {
                        stem[0].push(f[2 * s]);
                        stem[1].push(f[2 * s + 1]);
                    }
                }
            },
            progress,
        )?;
        Ok(Stems { stems })
    }

    /// Separate a whole song and hand finished frames of `[drums L, R, bass L, R, other L, R,
    /// vocals L, R]` to `sink` in order. Memory stays at one window. `progress` gets 0..1.
    pub fn separate_streaming(
        &mut self,
        mix: &Planar,
        sink: impl FnMut(&[[f32; 8]]),
        progress: impl FnMut(f32),
    ) -> Result<()> {
        let cancel = self.cancel.clone();
        let cancelled = || cancel.as_ref().is_some_and(|c| c.load(std::sync::atomic::Ordering::Relaxed));
        match &mut self.nets {
            Nets::Spleeter(nets) => super::spleeter::separate_streaming(nets, mix, cancelled, sink, progress),
            Nets::Demucs(session) => Self::demucs_streaming(session, mix, cancelled, sink, progress),
        }
    }

    fn demucs_streaming(
        session: &mut Session,
        mix: &Planar,
        cancelled: impl Fn() -> bool,
        mut sink: impl FnMut(&[[f32; 8]]),
        mut progress: impl FnMut(f32),
    ) -> Result<()> {
        let total = mix[0].len();
        if total == 0 {
            return Ok(());
        }
        // Normalise like the Demucs command line does.
        let (mean, std) = mono_stats(mix);
        let scale = 1.0 / std.max(1e-8);
        let window = fade_window();
        let stride = WINDOW - OVERLAP;
        let chunks = total.div_ceil(stride).max(1);
        // Running blend of the current window: weighted sums and weights.
        let mut acc = vec![[0.0f32; 8]; WINDOW];
        let mut weight = vec![0.0f32; WINDOW];
        let mut l = vec![0.0f32; WINDOW];
        let mut r = vec![0.0f32; WINDOW];
        let mut block: Vec<[f32; 8]> = Vec::with_capacity(stride);
        let mut emitted = 0usize;
        for c in 0..chunks {
            let start = c * stride;
            if start >= total {
                break;
            }
            let n = (start + WINDOW).min(total) - start;
            for i in 0..WINDOW {
                let (a, b) = if i < n { (mix[0][start + i], mix[1][start + i]) } else { (mean, mean) };
                l[i] = (a - mean) * scale;
                r[i] = (b - mean) * scale;
            }
            if cancelled() {
                return Err(Cancelled.into());
            }
            let out = Self::run_window(session, &l, &r)?;
            for i in 0..n {
                for (k, v) in acc[i].iter_mut().enumerate() {
                    *v += out[k * WINDOW + i] * window[i];
                }
                weight[i] += window[i];
            }
            // Samples before the next window's start are final now.
            let last = start + n >= total;
            let done = if last { n } else { stride };
            block.clear();
            for i in 0..done {
                let w = 1.0 / weight[i].max(1e-8);
                let mut f = acc[i];
                for v in f.iter_mut() {
                    *v = *v * w * std + mean * 0.25;
                }
                block.push(f);
            }
            sink(&block);
            emitted += done;
            if last {
                break;
            }
            // Slide the blend buffers by one stride.
            acc.copy_within(stride.., 0);
            weight.copy_within(stride.., 0);
            acc[WINDOW - stride..].fill([0.0; 8]);
            weight[WINDOW - stride..].fill(0.0);
            progress((c + 1) as f32 / chunks as f32);
        }
        debug_assert_eq!(emitted, total);
        progress(1.0);
        Ok(())
    }
}

/// Mean and standard deviation of the mono mix.
fn mono_stats(mix: &Planar) -> (f32, f32) {
    let n = mix[0].len().max(1) as f64;
    let mut sum = 0.0f64;
    let mut sq = 0.0f64;
    for (a, b) in mix[0].iter().zip(&mix[1]) {
        let m = 0.5 * (*a as f64 + *b as f64);
        sum += m;
        sq += m * m;
    }
    let mean = sum / n;
    let var = (sq / n - mean * mean).max(0.0);
    (mean as f32, var.sqrt() as f32)
}

/// Linear fade-in and fade-out over `OVERLAP`, flat in between. The weights
/// are kept strictly positive so the song's first and last samples are used.
fn fade_window() -> Vec<f32> {
    let mut w = vec![1.0f32; WINDOW];
    for i in 0..OVERLAP {
        let f = (i + 1) as f32 / (OVERLAP + 1) as f32;
        w[i] = f;
        w[WINDOW - 1 - i] = f;
    }
    w
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_runtime_environment_can_be_had_many_times() {
        // The app builds a song map per song in one process; ONNX Runtime
        // refuses a second environment, so it must be shared.
        assert!(environment().is_ok());
        assert!(environment().is_ok());
    }

    #[test]
    fn overlapping_fades_sum_to_a_constant() {
        // In the overlapped middle, the fade-out of one window and the fade-in
        // of the next always add up to the same total, so blending is smooth.
        let w = fade_window();
        let stride = WINDOW - OVERLAP;
        let sums: Vec<f32> = (0..OVERLAP).map(|i| w[stride + i] + w[i]).collect();
        let (lo, hi) = sums.iter().fold((f32::MAX, f32::MIN), |(lo, hi), &s| (lo.min(s), hi.max(s)));
        assert!((hi - lo) < 1e-4, "{lo}..{hi}");
    }

    #[test]
    fn mono_stats_of_a_known_signal() {
        let l: Vec<f32> = (0..1000).map(|i| if i % 2 == 0 { 1.5 } else { 0.5 }).collect();
        let (mean, std) = mono_stats(&[l.clone(), l]);
        assert!((mean - 1.0).abs() < 1e-5 && (std - 0.5).abs() < 1e-5, "{mean} {std}");
    }
}
