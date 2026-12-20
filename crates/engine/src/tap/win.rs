//! Windows: process loopback capture (Windows 10 build 20348, Windows 11), of one process tree or
//! of everything but one. "Everything" leaves PalmSong out; one app is its main process and every
//! helper it started, as browsers play. Nothing is muted: "hold" isn't offered here yet.

use std::mem::ManuallyDrop;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::sync_channel;
use std::time::Duration;

use anyhow::{Context, bail};
use cpal::traits::{DeviceTrait, HostTrait};
use parking_lot::Mutex;
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::Multimedia::WAVE_FORMAT_IEEE_FLOAT;
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{
    BLOB, CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, IAgileObject, IAgileObject_Impl,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    CreateEventW, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    WaitForSingleObject,
};
use windows::Win32::System::Variant::VT_BLOB;
use windows::core::{HRESULT, HSTRING, IUnknown, Interface, PWSTR, Ref, implement, w};

use super::{ObjectId, OnSound, SoundApp, Target};

/// A captured sound's time is this much after it's heard, on the scale of PalmSong's own output
/// times. Measured with `doctor listen timing` on Windows 11 (in a virtual machine).
const STAMPED_AFTER_NS: u64 = 13_700_000;

/// COM, once per thread, in the multithreaded mode the activation needs.
fn com() {
    thread_local!(static ON: () = {
        // SAFETY: plain call; "already initialised" is fine too.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    });
    ON.with(|_| ());
}

/// Process loopback needs Windows 10 build 20348 or newer. There's no cheap
/// question for that, so it's answered by trying, in `Tap::start`.
pub fn supported() -> bool {
    true
}

/// This process, to listen to itself (for tests).
pub fn own_process() -> Option<ObjectId> {
    Some(std::process::id())
}

/// The device the system plays to.
#[derive(Clone, Debug, PartialEq)]
pub struct Output {
    id: String,
    name: String,
    rate: u32,
}

impl Output {
    pub fn current() -> Option<Output> {
        let dev = cpal::default_host().default_output_device()?;
        Some(Output {
            id: dev.id().ok()?.to_string(),
            name: dev.description().map(|d| d.name().to_string()).unwrap_or_default(),
            rate: dev.default_output_config().ok()?.sample_rate(),
        })
    }

    pub fn rate(&self) -> f64 {
        self.rate as f64
    }

    /// What tells it from other outputs, also after a restart, and its name.
    pub fn who(&self) -> Option<(String, String)> {
        Some((self.id.clone(), self.name.clone()))
    }
}

/// A running capture. Dropping it stops listening.
pub struct Tap {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    pub rate: u32,
    /// The output it listens to. When that changes, start a new tap.
    pub output: Output,
}

#[implement(IActivateAudioInterfaceCompletionHandler, IAgileObject)]
struct Activated(std::sync::mpsc::SyncSender<()>);

impl IActivateAudioInterfaceCompletionHandler_Impl for Activated_Impl {
    fn ActivateCompleted(&self, _op: Ref<IActivateAudioInterfaceAsyncOperation>) -> windows::core::Result<()> {
        let _ = self.0.send(());
        Ok(())
    }
}

impl IAgileObject_Impl for Activated_Impl {}

/// An audio client that hears `pid`'s process tree, or everything but it.
fn loopback(pid: u32, include: bool) -> anyhow::Result<IAudioClient> {
    let mut params = AUDIOCLIENT_ACTIVATION_PARAMS {
        ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
            ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                TargetProcessId: pid,
                ProcessLoopbackMode: if include {
                    PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE
                } else {
                    PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE
                },
            },
        },
    };
    // Never cleared: the blob is `params`, which isn't the variant's to free.
    let mut pv = ManuallyDrop::new(PROPVARIANT::default());
    // SAFETY: a blob variant pointing at `params`, which outlives the call.
    unsafe {
        let inner = &mut *pv.Anonymous.Anonymous;
        inner.vt = VT_BLOB;
        inner.Anonymous.blob =
            BLOB { cbSize: size_of::<AUDIOCLIENT_ACTIVATION_PARAMS>() as u32, pBlobData: (&raw mut params).cast() };
    }
    let (tx, rx) = sync_channel(1);
    let handler: IActivateAudioInterfaceCompletionHandler = Activated(tx).into();
    // SAFETY: the variant and the handler live until the result is read.
    let op = unsafe {
        ActivateAudioInterfaceAsync(VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, &IAudioClient::IID, Some(&*pv), &handler)
    }
    .context("this Windows can't hear other apps (needs Windows 11 or 10 build 20348)")?;
    rx.recv_timeout(Duration::from_secs(5)).context("Windows didn't answer")?;
    let mut hr = HRESULT(0);
    let mut client: Option<IUnknown> = None;
    // SAFETY: both outputs are valid places to write.
    unsafe { op.GetActivateResult(&mut hr, &mut client)? };
    hr.ok()?;
    Ok(client.context("no audio client")?.cast()?)
}

impl Tap {
    /// Listen to `target`. Muting (`mute`) isn't supported here yet.
    pub fn start(target: &Target, mute: bool, mut f: OnSound) -> anyhow::Result<Tap> {
        if mute {
            bail!("holding the sound back isn't available on Windows yet");
        }
        let output = Output::current().context("there's no sound output")?;
        let (pid, include) = match target {
            Target::Everything => (std::process::id(), false),
            Target::Only(ids) => (*ids.first().context("that app has no sound open")?, true),
        };
        let rate = output.rate;
        let stop = Arc::new(AtomicBool::new(false));
        let st = stop.clone();
        let (ready_tx, ready_rx) = sync_channel::<anyhow::Result<()>>(1);
        let thread = std::thread::Builder::new().name("tap".into()).spawn(move || {
            com();
            crate::clock::make_thread_realtime(3_000_000);
            let started = (|| -> anyhow::Result<(IAudioClient, IAudioCaptureClient, HANDLE)> {
                let client = loopback(pid, include)?;
                let format = WAVEFORMATEX {
                    wFormatTag: WAVE_FORMAT_IEEE_FLOAT as u16,
                    nChannels: 2,
                    nSamplesPerSec: rate,
                    nAvgBytesPerSec: rate * 8,
                    nBlockAlign: 8,
                    wBitsPerSample: 32,
                    cbSize: 0,
                };
                // SAFETY: the format outlives the call; the event is ours.
                unsafe {
                    client.Initialize(
                        AUDCLNT_SHAREMODE_SHARED,
                        AUDCLNT_STREAMFLAGS_LOOPBACK
                            | AUDCLNT_STREAMFLAGS_EVENTCALLBACK
                            | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
                        200_000,
                        0,
                        &format,
                        None,
                    )?;
                    let event = CreateEventW(None, false, false, None)?;
                    client.SetEventHandle(event)?;
                    let capture: IAudioCaptureClient = client.GetService()?;
                    client.Start()?;
                    Ok((client, capture, event))
                }
            })();
            let (client, capture, event) = match started {
                Ok(s) => {
                    let _ = ready_tx.send(Ok(()));
                    s
                }
                Err(e) => {
                    let _ = ready_tx.send(Err(e));
                    return;
                }
            };
            let mut silence = Vec::new();
            while !st.load(Ordering::Acquire) {
                // SAFETY: the event lives until this loop ends.
                if unsafe { WaitForSingleObject(event, 100) } != WAIT_OBJECT_0 {
                    continue;
                }
                // SAFETY: every buffer is released before the next is taken,
                // and its data is only read in between.
                unsafe {
                    while capture.GetNextPacketSize().unwrap_or(0) > 0 {
                        let (mut data, mut frames, mut flags, mut qpc) = (std::ptr::null_mut(), 0u32, 0u32, 0u64);
                        if capture.GetBuffer(&mut data, &mut frames, &mut flags, None, Some(&mut qpc)).is_err() {
                            break;
                        }
                        let n = frames as usize * 2;
                        // QPC positions come in 100 ns units, on the same
                        // counter as the host clock.
                        let at = (qpc * 100).saturating_sub(STAMPED_AFTER_NS);
                        if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                            silence.resize(n, 0.0);
                            f(&silence, at);
                        } else {
                            f(std::slice::from_raw_parts(data.cast::<f32>(), n), at);
                        }
                        let _ = capture.ReleaseBuffer(frames);
                    }
                }
            }
            // SAFETY: stops the client and closes the event made above.
            unsafe {
                let _ = client.Stop();
                let _ = CloseHandle(event);
            }
        })?;
        match ready_rx.recv() {
            Ok(Ok(())) => Ok(Tap { stop, thread: Some(thread), rate, output }),
            Ok(Err(e)) => Err(e),
            Err(_) => bail!("the capture stopped while starting"),
        }
    }
}

impl Drop for Tap {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

// -------------------------------------------------------------------- apps

/// The program file of a process.
fn exe_of(pid: u32) -> Option<PathBuf> {
    // SAFETY: the handle is closed below; the buffer has the length given.
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
        let _ = CloseHandle(h);
        ok.then(|| PathBuf::from(String::from_utf16_lossy(&buf[..len as usize])))
    }
}

/// What a program calls itself ("Microsoft Edge"), or its file's name ("msedge").
fn name_of(exe: &Path) -> String {
    static KNOWN: Mutex<Vec<(PathBuf, String)>> = Mutex::new(Vec::new());
    let mut known = KNOWN.lock();
    if let Some((_, name)) = known.iter().find(|(p, _)| p == exe) {
        return name.clone();
    }
    let name = description(exe).unwrap_or_else(|| exe.file_stem().unwrap_or_default().to_string_lossy().into_owned());
    known.push((exe.to_path_buf(), name.clone()));
    name
}

/// The description in a program file's version information, in the first language it has.
fn description(exe: &Path) -> Option<String> {
    let file = HSTRING::from(exe);
    let (mut at, mut len) = (std::ptr::null_mut(), 0u32);
    // SAFETY: the block is as long as Windows asked for, and both answers point into it: the
    // first language and code page (two u16), then text of `len` characters.
    unsafe {
        let size = GetFileVersionInfoSizeW(&file, None);
        let mut block = vec![0u8; size as usize];
        GetFileVersionInfoW(&file, None, size, block.as_mut_ptr().cast()).ok()?;
        let block = block.as_ptr().cast();
        if !VerQueryValueW(block, w!("\\VarFileInfo\\Translation"), &mut at, &mut len).as_bool() || len < 4 {
            return None;
        }
        let [language, page] = at.cast::<[u16; 2]>().read_unaligned();
        let key = HSTRING::from(format!("\\StringFileInfo\\{language:04x}{page:04x}\\FileDescription"));
        if !VerQueryValueW(block, &key, &mut at, &mut len).as_bool() || len == 0 {
            return None;
        }
        let text = String::from_utf16_lossy(std::slice::from_raw_parts(at.cast::<u16>(), len as usize));
        let text = text.trim_end_matches('\0').trim();
        (!text.is_empty()).then(|| text.to_string())
    }
}

/// Every process and its parent.
fn parents() -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    // SAFETY: the snapshot is closed below; the entry has its size set.
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return out;
        };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(snap, &mut e).is_ok();
        while more {
            out.push((e.th32ProcessID, e.th32ParentProcessID));
            more = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    out
}

/// The outermost process of the same program: a browser's main process for
/// the helper that plays a tab's sound.
fn root(pid: u32, exe: &Path, family: &[(u32, u32)]) -> u32 {
    let mut at = pid;
    for _ in 0..16 {
        let Some(&(_, parent)) = family.iter().find(|(p, _)| *p == at) else {
            break;
        };
        if parent == 0 || exe_of(parent).as_deref() != Some(exe) {
            break;
        }
        at = parent;
    }
    at
}

/// Apps that have sound open on the default output, the ones playing first.
pub fn sound_apps() -> Vec<SoundApp> {
    com();
    let me = std::process::id();
    let family = parents();
    let mut apps: Vec<SoundApp> = Vec::new();
    let sessions = || -> windows::core::Result<Vec<(u32, bool)>> {
        // SAFETY: plain COM calls on objects made here.
        unsafe {
            let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let dev = en.GetDefaultAudioEndpoint(eRender, eConsole)?;
            let mgr: IAudioSessionManager2 = dev.Activate(CLSCTX_ALL, None)?;
            let list = mgr.GetSessionEnumerator()?;
            let mut out = Vec::new();
            for i in 0..list.GetCount()? {
                let c = list.GetSession(i)?;
                let Ok(c2) = c.cast::<IAudioSessionControl2>() else { continue };
                let pid = c2.GetProcessId().unwrap_or(0);
                out.push((pid, c.GetState()? == AudioSessionStateActive));
            }
            Ok(out)
        }
    };
    for (pid, playing) in sessions().unwrap_or_default() {
        // 0 is the system's own sounds.
        if pid == 0 || pid == me {
            continue;
        }
        let Some(path) = exe_of(pid) else { continue };
        let top = root(pid, &path, &family);
        match apps.iter_mut().find(|a| a.path == path) {
            Some(a) => a.playing |= playing,
            None => apps.push(SoundApp {
                name: name_of(&path),
                path,
                playing,
                objects: vec![top],
            }),
        }
    }
    super::in_order(apps)
}

/// The ones worth offering. Windows' own sounds are already left out.
pub fn pickable_apps() -> Vec<SoundApp> {
    sound_apps()
}

/// What Windows' media controls call the app, to match its song info: the
/// program's file name, like `Spotify.exe`.
pub fn bundle_id(app: &Path) -> Option<String> {
    Some(app.file_name()?.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::name_of;

    #[test]
    fn programs_are_called_what_they_call_themselves() {
        assert_eq!(name_of(Path::new(r"C:\Windows\explorer.exe")), "Windows Explorer");
        assert_eq!(name_of(Path::new(r"C:\not\there\player.exe")), "player");
    }
}
