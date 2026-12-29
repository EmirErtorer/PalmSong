//! Stem separation into drums, bass, other and vocals, with Spleeter (see `spleeter`) in ONNX
//! Runtime.

use std::path::Path;

use anyhow::{Context, Result, bail};
use ort::session::Session;
use ort::session::builder::GraphOptimizationLevel;

use super::models::Model;

pub const RATE: u32 = 44_100;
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

pub struct Separator {
    /// One network per stem.
    nets: Box<[Session; 4]>,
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
        let open = |coreml: bool| -> Result<Box<[Session; 4]>> {
            let files = model.files();
            let s = |i: usize| Self::session(&env, &dir.join(files[i].file), coreml, threads);
            Ok(Box::new([s(0)?, s(1)?, s(2)?, s(3)?]))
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
        if names != ["x"] {
            bail!("unexpected model inputs {names:?}");
        }
        Ok(session)
    }

    pub fn cancelled(&self) -> bool {
        self.cancel.as_ref().is_some_and(|c| c.load(std::sync::atomic::Ordering::Relaxed))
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
        super::spleeter::separate_streaming(&mut self.nets, mix, cancelled, sink, progress)
    }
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
}
