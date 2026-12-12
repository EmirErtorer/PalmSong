//! Hearing what other apps play: a Core Audio process tap (macOS 14.2+).
//!
//! A tap is a read-only copy of the sound some processes send to the
//! speakers. It's read through a private aggregate device, which only this
//! process can see and which disappears with it. macOS asks the user for
//! permission the first time; without it the tap delivers silence, and there
//! is no way to ask which of the two it is.
//!
//! The tap sits on the output device itself. That delivers the sound about
//! 12 ms *before* it's heard (measured with `doctor listen timing`). A tap on
//! all devices at once, which is simpler, delivers it about 30 ms after.

use std::ffi::{CStr, c_void};
use std::path::{Path, PathBuf};
use std::ptr::NonNull;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AnyThread, ClassType};
use objc2_core_audio::*;
use objc2_core_audio_types::{
    AudioBufferList, AudioStreamBasicDescription, AudioTimeStamp, AudioTimeStampFlags,
};
use objc2_core_foundation::CFDictionary;
use objc2_foundation::{NSArray, NSBundle, NSDictionary, NSNumber, NSString};

use crate::clock::ticks_to_ns;

/// What to listen to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// Every app except this one.
    Everything,
    /// Only these Core Audio process objects.
    Only(Vec<AudioObjectID>),
}

/// Whether this Mac can do it at all.
pub fn supported() -> bool {
    static OK: OnceLock<bool> = OnceLock::new();
    *OK.get_or_init(|| {
        let mut buf = [0u8; 32];
        let mut len = buf.len();
        // SAFETY: reads a short string into a buffer of the given length.
        let r = unsafe {
            libc::sysctlbyname(
                c"kern.osproductversion".as_ptr(),
                buf.as_mut_ptr().cast(),
                &mut len,
                std::ptr::null_mut(),
                0,
            )
        };
        let v = CStr::from_bytes_until_nul(&buf)
            .ok()
            .and_then(|s| s.to_str().ok());
        r == 0 && v.is_some_and(new_enough)
    })
}

fn new_enough(version: &str) -> bool {
    let mut n = version.split('.').map(|p| p.parse::<u32>().unwrap_or(0));
    (n.next().unwrap_or(0), n.next().unwrap_or(0)) >= (14, 2)
}

fn address(selector: u32, scope: u32) -> AudioObjectPropertyAddress {
    AudioObjectPropertyAddress {
        mSelector: selector,
        mScope: scope,
        mElement: kAudioObjectPropertyElementMain,
    }
}

fn check(what: &str, status: i32) -> anyhow::Result<()> {
    anyhow::ensure!(status == 0, "{what} failed (Core Audio error {status})");
    Ok(())
}

/// Read a property of a fixed size. `T` must be valid for any bytes.
fn get<T: Copy + Default>(id: AudioObjectID, selector: u32, scope: u32) -> Option<T> {
    let a = address(selector, scope);
    let mut v = T::default();
    let mut size = size_of::<T>() as u32;
    // SAFETY: the buffer and its size match.
    let r = unsafe {
        AudioObjectGetPropertyData(
            id,
            NonNull::from(&a),
            0,
            std::ptr::null(),
            NonNull::from(&mut size),
            NonNull::from(&mut v).cast(),
        )
    };
    (r == 0 && size as usize == size_of::<T>()).then_some(v)
}

fn get_ids(id: AudioObjectID, selector: u32) -> Vec<AudioObjectID> {
    let a = address(selector, kAudioObjectPropertyScopeGlobal);
    let mut size = 0u32;
    // SAFETY: plain size query.
    let r = unsafe {
        AudioObjectGetPropertyDataSize(
            id,
            NonNull::from(&a),
            0,
            std::ptr::null(),
            NonNull::from(&mut size),
        )
    };
    if r != 0 || size == 0 {
        return Vec::new();
    }
    let mut v = vec![0 as AudioObjectID; size as usize / size_of::<AudioObjectID>()];
    // SAFETY: the buffer is `size` bytes long.
    let r = unsafe {
        AudioObjectGetPropertyData(
            id,
            NonNull::from(&a),
            0,
            std::ptr::null(),
            NonNull::from(&mut size),
            NonNull::new_unchecked(v.as_mut_ptr()).cast(),
        )
    };
    v.truncate(if r == 0 {
        size as usize / size_of::<AudioObjectID>()
    } else {
        0
    });
    v
}

const SYSTEM: AudioObjectID = kAudioObjectSystemObject as AudioObjectID;

/// The Core Audio object of a process, if it has used sound.
fn process_object(pid: i32) -> Option<AudioObjectID> {
    let a = address(
        kAudioHardwarePropertyTranslatePIDToProcessObject,
        kAudioObjectPropertyScopeGlobal,
    );
    let mut id: AudioObjectID = 0;
    let mut size = size_of::<AudioObjectID>() as u32;
    // SAFETY: the qualifier is one pid, the result one object id.
    let r = unsafe {
        AudioObjectGetPropertyData(
            SYSTEM,
            NonNull::from(&a),
            size_of::<i32>() as u32,
            (&raw const pid).cast(),
            NonNull::from(&mut size),
            NonNull::from(&mut id).cast(),
        )
    };
    (r == 0 && id != 0).then_some(id)
}

/// This process's own object, to listen to itself (for tests).
pub fn own_process() -> Option<AudioObjectID> {
    process_object(std::process::id() as i32)
}

/// The device the system plays to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Output {
    id: AudioObjectID,
    rate: f64,
    buffer: u32,
}

impl Output {
    pub fn current() -> Option<Output> {
        let any = kAudioObjectPropertyScopeGlobal;
        let id =
            get(SYSTEM, kAudioHardwarePropertyDefaultOutputDevice, any).filter(|id| *id != 0)?;
        Some(Output {
            id,
            rate: get(id, kAudioDevicePropertyNominalSampleRate, any)?,
            buffer: get(id, kAudioDevicePropertyBufferFrameSize, any)?,
        })
    }

    pub fn rate(&self) -> f64 {
        self.rate
    }

    fn uid(&self) -> Option<Retained<NSString>> {
        self.text(kAudioDevicePropertyDeviceUID)
    }

    /// What tells it from other outputs, also after a restart, and its name.
    pub fn who(&self) -> Option<(String, String)> {
        let name = self.text(kAudioObjectPropertyName)?;
        Some((self.uid()?.to_string(), name.to_string()))
    }

    fn text(&self, what: AudioObjectPropertySelector) -> Option<Retained<NSString>> {
        let a = address(what, kAudioObjectPropertyScopeGlobal);
        let mut s: *mut NSString = std::ptr::null_mut();
        let mut size = size_of::<*mut NSString>() as u32;
        // SAFETY: the result is one CFString, which the caller releases.
        unsafe {
            let r = AudioObjectGetPropertyData(
                self.id,
                NonNull::from(&a),
                0,
                std::ptr::null(),
                NonNull::from(&mut size),
                NonNull::from(&mut s).cast(),
            );
            if r == 0 { Retained::from_raw(s) } else { None }
        }
    }

    /// Nanoseconds from a captured sample's time until it's heard, on the
    /// same scale as the playback times of PalmSong's own music output. The
    /// capture is one safety offset ahead of the moment the device takes the
    /// buffer, and cpal puts the sound one buffer, the safety offset and the
    /// latency after that moment.
    fn heard_after_ns(&self) -> u64 {
        let out = kAudioObjectPropertyScopeOutput;
        let safety: u32 = get(self.id, kAudioDevicePropertySafetyOffset, out).unwrap_or(0);
        let latency: u32 = get(self.id, kAudioDevicePropertyLatency, out).unwrap_or(0);
        ((2 * safety + latency + self.buffer) as f64 / self.rate.max(1.0) * 1e9) as u64
    }
}

/// Gets every buffer on Core Audio's real-time thread: interleaved stereo,
/// and the host time (ns) at which its first frame is heard.
pub type OnSound = Box<dyn FnMut(&[f32], u64) + Send>;

struct Callback {
    f: OnSound,
    heard_after_ns: u64,
    stereo: Vec<f32>,
}

/// A running tap. Dropping it stops listening (and unmutes).
pub struct Tap {
    tap: AudioObjectID,
    device: AudioObjectID,
    proc_id: AudioDeviceIOProcID,
    callback: *mut Callback,
    pub rate: u32,
    /// The output it listens to. When that changes, start a new tap.
    pub output: Output,
    /// Set to end a film tap's thread.
    film: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
}

/// Captured frames per callback: 2.7 ms at 48 kHz.
const BUFFER: u32 = 128;

// SAFETY: the raw pointer is only used by the IO thread while the device
// runs, and freed after it has stopped.
unsafe impl Send for Tap {}

unsafe extern "C-unwind" fn io_proc(
    _device: AudioObjectID,
    _now: NonNull<AudioTimeStamp>,
    input: NonNull<AudioBufferList>,
    input_time: NonNull<AudioTimeStamp>,
    _output: NonNull<AudioBufferList>,
    _output_time: NonNull<AudioTimeStamp>,
    user: *mut c_void,
) -> i32 {
    // SAFETY: Core Audio passes valid pointers for the length of the call,
    // and `user` is the `Callback` that `Tap` keeps alive.
    unsafe {
        let cb = &mut *user.cast::<Callback>();
        let t = input_time.as_ref();
        let ns = if t.mFlags.contains(AudioTimeStampFlags::HostTimeValid) {
            ticks_to_ns(t.mHostTime)
        } else {
            crate::clock::now_ns()
        } + cb.heard_after_ns;
        let list = input.as_ref();
        let n = list.mNumberBuffers as usize;
        let bufs = std::slice::from_raw_parts(list.mBuffers.as_ptr(), n);
        let Some(b) = bufs
            .first()
            .filter(|b| !b.mData.is_null() && b.mNumberChannels > 0)
        else {
            return 0;
        };
        let ch = b.mNumberChannels as usize;
        let data = std::slice::from_raw_parts(b.mData.cast::<f32>(), b.mDataByteSize as usize / 4);
        if ch == 2 {
            (cb.f)(data, ns);
            return 0;
        }
        // One channel, or one buffer per channel.
        let other = bufs
            .get(1)
            .filter(|o| ch == 1 && !o.mData.is_null() && o.mDataByteSize == b.mDataByteSize)
            .map(|o| std::slice::from_raw_parts(o.mData.cast::<f32>(), data.len()));
        cb.stereo.clear();
        for (i, f) in data
            .chunks_exact(ch)
            .take(cb.stereo.capacity() / 2)
            .enumerate()
        {
            let r = other.map_or(f[ch.min(2) - 1], |o| o[i]);
            cb.stereo.extend([f[0], r]);
        }
        (cb.f)(&cb.stereo, ns);
    }
    0
}

fn ns(s: &CStr) -> Retained<NSString> {
    NSString::from_str(&s.to_string_lossy())
}

fn dict(pairs: &[(&CStr, &AnyObject)]) -> Retained<NSDictionary<NSString, AnyObject>> {
    let keys: Vec<Retained<NSString>> = pairs.iter().map(|(k, _)| ns(k)).collect();
    let keys: Vec<&NSString> = keys.iter().map(|k| &**k).collect();
    let values: Vec<&AnyObject> = pairs.iter().map(|(_, v)| *v).collect();
    NSDictionary::from_slices(&keys, &values)
}

impl Tap {
    /// Listen to `target`. With `mute`, those apps are silent on the
    /// speakers for as long as the tap runs, so the sound can be played
    /// again later by the caller.
    pub fn start(target: &Target, mute: bool, f: OnSound) -> anyhow::Result<Tap> {
        if let Some(path) = film::sound() {
            return film::tap(&path, f);
        }
        anyhow::ensure!(supported(), "this needs macOS 14.2 or newer");
        let output =
            Output::current().ok_or_else(|| anyhow::anyhow!("this Mac has no sound output"))?;
        let uid = output
            .uid()
            .ok_or_else(|| anyhow::anyhow!("the sound output has no name"))?;
        let ids = |v: &[AudioObjectID]| {
            let v: Vec<Retained<NSNumber>> = v.iter().map(|i| NSNumber::new_u32(*i)).collect();
            NSArray::from_retained_slice(&v)
        };
        // SAFETY: documented initialisers with process object ids, and plain
        // property setters.
        let (desc, uid) = unsafe {
            let d = CATapDescription::alloc();
            let d = match target {
                Target::Everything => {
                    let me: Vec<_> = own_process().into_iter().collect();
                    CATapDescription::initExcludingProcesses_andDeviceUID_withStream(
                        d,
                        &ids(&me),
                        &uid,
                        0,
                    )
                }
                Target::Only(v) => {
                    CATapDescription::initWithProcesses_andDeviceUID_withStream(d, &ids(v), &uid, 0)
                }
            };
            d.setName(&NSString::from_str("PalmSong"));
            d.setPrivate(true);
            d.setMuteBehavior(if mute {
                CATapMuteBehavior::MutedWhenTapped
            } else {
                CATapMuteBehavior::Unmuted
            });
            let uid = d.UUID().UUIDString();
            (d, uid)
        };
        let mut this = Tap {
            tap: 0,
            device: 0,
            proc_id: None,
            callback: std::ptr::null_mut(),
            rate: 48_000,
            output,
            film: None,
        };
        // SAFETY: `supported` made sure that the function exists.
        check("Listening to other apps", unsafe {
            AudioHardwareCreateProcessTap(Some(&desc), &mut this.tap)
        })?;

        static COUNT: AtomicU32 = AtomicU32::new(0);
        let name = format!(
            "dev.emir.palmsong.listen.{}.{}",
            std::process::id(),
            COUNT.fetch_add(1, Ordering::Relaxed)
        );
        let yes = NSNumber::new_bool(true);
        let sub = dict(&[
            (kAudioSubTapUIDKey, uid.as_super().as_super()),
            (
                kAudioSubTapDriftCompensationKey,
                yes.as_super().as_super().as_super(),
            ),
        ]);
        let taps = NSArray::from_retained_slice(&[sub]);
        let label = NSString::from_str("PalmSong listening");
        let device_uid = NSString::from_str(&name);
        let props = dict(&[
            (kAudioAggregateDeviceNameKey, label.as_super().as_super()),
            (
                kAudioAggregateDeviceUIDKey,
                device_uid.as_super().as_super(),
            ),
            (
                kAudioAggregateDeviceIsPrivateKey,
                yes.as_super().as_super().as_super(),
            ),
            (
                kAudioAggregateDeviceTapAutoStartKey,
                yes.as_super().as_super().as_super(),
            ),
            (kAudioAggregateDeviceTapListKey, taps.as_super().as_super()),
        ]);
        // SAFETY: NSDictionary and CFDictionary are the same object type.
        let cf: &CFDictionary = unsafe { &*Retained::as_ptr(&props).cast::<CFDictionary>() };
        check("Opening the captured sound", unsafe {
            AudioHardwareCreateAggregateDevice(cf, NonNull::from(&mut this.device))
        })?;

        let fmt: AudioStreamBasicDescription = get_format(this.tap)
            .ok_or_else(|| anyhow::anyhow!("the captured sound has an unknown format"))?;
        anyhow::ensure!(
            fmt.mBitsPerChannel == 32 && fmt.mSampleRate >= 8_000.0,
            "the captured sound has a format that isn't supported"
        );
        this.rate = fmt.mSampleRate.round() as u32;

        // Best effort: a bigger buffer only makes the sound arrive later.
        let a = address(
            kAudioDevicePropertyBufferFrameSize,
            kAudioObjectPropertyScopeGlobal,
        );
        // SAFETY: the value is one u32.
        unsafe {
            AudioObjectSetPropertyData(
                this.device,
                NonNull::from(&a),
                0,
                std::ptr::null(),
                size_of::<u32>() as u32,
                NonNull::from(&BUFFER).cast(),
            );
        }

        this.callback = Box::into_raw(Box::new(Callback {
            f,
            heard_after_ns: output.heard_after_ns(),
            stereo: Vec::with_capacity(16_384),
        }));
        // SAFETY: the callback outlives the IO proc (see `drop`).
        unsafe {
            check(
                "Reading the captured sound",
                AudioDeviceCreateIOProcID(
                    this.device,
                    Some(io_proc),
                    this.callback.cast(),
                    NonNull::from(&mut this.proc_id),
                ),
            )?;
            check(
                "Starting to listen",
                AudioDeviceStart(this.device, this.proc_id),
            )?;
        }
        Ok(this)
    }
}

fn get_format(tap: AudioObjectID) -> Option<AudioStreamBasicDescription> {
    let a = address(kAudioTapPropertyFormat, kAudioObjectPropertyScopeGlobal);
    // SAFETY: all-zero is a valid description; the size matches.
    unsafe {
        let mut f: AudioStreamBasicDescription = std::mem::zeroed();
        let mut size = size_of::<AudioStreamBasicDescription>() as u32;
        let r = AudioObjectGetPropertyData(
            tap,
            NonNull::from(&a),
            0,
            std::ptr::null(),
            NonNull::from(&mut size),
            NonNull::from(&mut f).cast(),
        );
        (r == 0).then_some(f)
    }
}

impl Drop for Tap {
    fn drop(&mut self) {
        if let Some(stop) = &self.film {
            stop.store(true, Ordering::Release);
        }
        // SAFETY: undoes `start` in reverse order. After the IO proc is
        // destroyed, the callback is no longer used.
        unsafe {
            if self.proc_id.is_some() {
                AudioDeviceStop(self.device, self.proc_id);
                AudioDeviceDestroyIOProcID(self.device, self.proc_id);
            }
            if self.device != 0 {
                AudioHardwareDestroyAggregateDevice(self.device);
            }
            if self.tap != 0 {
                AudioHardwareDestroyProcessTap(self.tap);
            }
            if !self.callback.is_null() {
                drop(Box::from_raw(self.callback));
            }
        }
    }
}

// -------------------------------------------------------------------- film

/// For recording the README clips: a debug build started with
/// PALMSONG_FILM_SOUND=<file.f32> hears that file (raw 32-bit float stereo
/// at the output's rate) instead of the Mac, from one made-up "Music" app.
mod film {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;
    use std::time::{Duration, Instant};

    pub fn sound() -> Option<PathBuf> {
        #[cfg(debug_assertions)]
        return std::env::var_os("PALMSONG_FILM_SOUND").map(PathBuf::from);
        #[cfg(not(debug_assertions))]
        None
    }

    pub fn apps() -> Vec<SoundApp> {
        vec![SoundApp {
            name: "Music".into(),
            path: "/System/Applications/Music.app".into(),
            playing: true,
            objects: Vec::new(),
        }]
    }

    pub fn tap(path: &Path, mut f: OnSound) -> anyhow::Result<Tap> {
        let output =
            Output::current().ok_or_else(|| anyhow::anyhow!("this Mac has no sound output"))?;
        let rate = output.rate().round() as u32;
        let bytes = std::fs::read(path)?;
        let sound: Vec<f32> = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect();
        let stop = Arc::new(AtomicBool::new(false));
        let st = stop.clone();
        std::thread::spawn(move || {
            let chunk = BUFFER as usize * 2;
            let start = Instant::now();
            for (i, part) in sound.chunks(chunk).enumerate() {
                if st.load(Ordering::Acquire) {
                    return;
                }
                let due = start + Duration::from_secs_f64((i * BUFFER as usize) as f64 / rate as f64);
                std::thread::sleep(due.saturating_duration_since(Instant::now()));
                f(part, crate::clock::now_ns());
            }
        });
        Ok(Tap {
            tap: 0,
            device: 0,
            proc_id: None,
            callback: std::ptr::null_mut(),
            rate,
            output,
            film: Some(stop),
        })
    }
}

// -------------------------------------------------------------------- apps

/// An app that uses sound. Browsers play from helper processes, which count
/// as the browser.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct SoundApp {
    pub name: String,
    /// Where the app is on disk; the choice is remembered by it.
    pub path: PathBuf,
    /// Is it playing something now?
    pub playing: bool,
    #[serde(skip)]
    pub objects: Vec<AudioObjectID>,
}

/// The outermost `.app` a program is in.
fn app_of(exe: &Path) -> Option<PathBuf> {
    exe.ancestors()
        .filter(|p| p.extension().is_some_and(|e| e == "app"))
        .last()
        .map(Path::to_path_buf)
}

fn exe_of(pid: i32) -> Option<PathBuf> {
    let mut buf = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: the buffer has the length given.
    let n = unsafe { libc::proc_pidpath(pid, buf.as_mut_ptr().cast(), buf.len() as u32) };
    (n > 0).then(|| PathBuf::from(String::from_utf8_lossy(&buf[..n as usize]).into_owned()))
}

/// The process macOS holds responsible for another one: Safari for the
/// WebKit process that plays a page's sound. Not a public function, so do
/// without if it's gone.
fn responsible(pid: i32) -> i32 {
    type F = unsafe extern "C" fn(i32) -> i32;
    static SYM: OnceLock<Option<F>> = OnceLock::new();
    let f = SYM.get_or_init(|| {
        // SAFETY: looks up a name; the signature is the known one.
        unsafe {
            let p = libc::dlsym(
                libc::RTLD_DEFAULT,
                c"responsibility_get_pid_responsible_for_pid".as_ptr(),
            );
            (!p.is_null()).then(|| std::mem::transmute::<*mut c_void, F>(p))
        }
    });
    // SAFETY: takes any pid.
    f.map_or(pid, |f| unsafe { f(pid) })
}

/// Apps that have sound open, the ones playing first.
pub fn sound_apps() -> Vec<SoundApp> {
    if film::sound().is_some() {
        return film::apps();
    }
    if !supported() {
        return Vec::new();
    }
    let me = std::process::id() as i32;
    let mut apps: Vec<SoundApp> = Vec::new();
    for id in get_ids(SYSTEM, kAudioHardwarePropertyProcessObjectList) {
        let scope = kAudioObjectPropertyScopeGlobal;
        let Some(pid) = get::<i32>(id, kAudioProcessPropertyPID, scope).filter(|p| *p != me) else {
            continue;
        };
        let app = exe_of(responsible(pid))
            .and_then(|e| app_of(&e))
            .or_else(|| exe_of(pid).and_then(|e| app_of(&e)));
        let Some(path) = app else { continue };
        let playing = get::<u32>(id, kAudioProcessPropertyIsRunningOutput, scope) == Some(1);
        match apps.iter_mut().find(|a| a.path == path) {
            Some(a) => {
                a.playing |= playing;
                a.objects.push(id);
            }
            None => apps.push(SoundApp {
                name: path
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                path,
                playing,
                objects: vec![id],
            }),
        }
    }
    for a in &mut apps {
        a.objects.sort_unstable();
    }
    apps.sort_by_key(|a| (!a.playing, a.name.to_lowercase()));
    apps
}

/// The ones worth offering: without the parts of macOS and the menu-bar tools
/// that keep sound open for a beep, unless they're playing.
pub fn pickable_apps() -> Vec<SoundApp> {
    let mut apps = sound_apps();
    apps.retain(|a| a.playing || !in_background(&a.path));
    apps
}

/// The app's identifier, like `com.spotify.client`.
pub fn bundle_id(app: &Path) -> Option<String> {
    let b = NSBundle::bundleWithPath(&NSString::from_str(&app.to_string_lossy()))?;
    Some(b.bundleIdentifier()?.to_string())
}

/// Does this app have no icon in the Dock?
fn in_background(app: &Path) -> bool {
    let Some(b) = NSBundle::bundleWithPath(&NSString::from_str(&app.to_string_lossy())) else {
        return false;
    };
    ["LSUIElement", "LSBackgroundOnly"].into_iter().any(|key| {
        let Some(v) = b.objectForInfoDictionaryKey(&NSString::from_str(key)) else {
            return false;
        };
        // Written as a boolean, a number or a word.
        v.downcast_ref::<NSNumber>().is_some_and(|n| n.boolValue())
            || v.downcast_ref::<NSString>()
                .is_some_and(|s| matches!(s.to_string().as_str(), "1" | "YES" | "true"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn needs_macos_14_2() {
        for (v, ok) in [
            ("13.4", false),
            ("14.1.2", false),
            ("14.2", true),
            ("15.0", true),
            ("26.5.2", true),
            ("", false),
        ] {
            assert_eq!(new_enough(v), ok, "{v}");
        }
    }

    #[test]
    fn helpers_count_as_their_app() {
        let app = |p: &str| app_of(Path::new(p));
        assert_eq!(
            app(
                "/Applications/Google Chrome.app/Contents/Frameworks/X.framework/Helpers/Google Chrome Helper.app/Contents/MacOS/Google Chrome Helper"
            ),
            Some("/Applications/Google Chrome.app".into())
        );
        assert_eq!(
            app("/Applications/Spotify.app/Contents/MacOS/Spotify"),
            Some("/Applications/Spotify.app".into())
        );
        assert_eq!(app("/usr/sbin/coreaudiod"), None);
    }
}
