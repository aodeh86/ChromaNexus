//! Audio capture: WASAPI loopback of the chosen output device (see [`super::source`]), on its own thread.
//!
//! The thread exists only while the [`super::Hub`] has a lease. It reads what the PC is playing,
//! turns it into numbers with [`super::analysis`] and throws the samples away.
//! The device sits behind the [`CaptureSource`] trait so the loop is testable without hardware.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::analysis::Analyzer;
use super::{Shared, Status};

/// How long one read waits for audio before it reports silence.
pub const READ_TIMEOUT: Duration = Duration::from_millis(100);
/// Wait before looking for a device again.
const RETRY_NO_DEVICE: Duration = Duration::from_secs(2);
/// Wait before reopening after a read error (device unplugged, format change).
const RETRY_ERROR: Duration = Duration::from_millis(500);

/// A source of mono float samples.
pub trait CaptureSource: Send {
    /// Open the device. Returns its sample rate.
    fn open(&mut self) -> Result<u32, String>;
    /// Wait up to `timeout` for audio and append what arrived to `out` as mono samples.
    /// Appending nothing means the device was silent. An error means "reopen me".
    fn read(&mut self, out: &mut Vec<f32>, timeout: Duration) -> Result<(), String>;
    /// Release the device. Safe to call when not open.
    fn close(&mut self);
}

/// Builds a source. Called on the capture thread, so COM objects stay on it.
pub type SourceFactory = Arc<dyn Fn() -> Box<dyn CaptureSource> + Send + Sync>;

/// The real source: WASAPI loopback on Windows; nothing under test or elsewhere.
pub fn system_factory() -> SourceFactory {
    #[cfg(all(windows, not(test)))]
    {
        Arc::new(|| Box::new(wasapi::WasapiSource::new()) as Box<dyn CaptureSource>)
    }
    #[cfg(not(all(windows, not(test))))]
    {
        Arc::new(|| Box::new(NullSource) as Box<dyn CaptureSource>)
    }
}

/// No device. Used where there is no audio stack (and by unit tests, which must not listen).
#[allow(dead_code)]
pub struct NullSource;

impl CaptureSource for NullSource {
    fn open(&mut self) -> Result<u32, String> {
        Err("no audio device on this platform".into())
    }
    fn read(&mut self, _: &mut Vec<f32>, _: Duration) -> Result<(), String> {
        Err("no audio device".into())
    }
    fn close(&mut self) {}
}

struct AliveGuard(Arc<AtomicUsize>);

impl Drop for AliveGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Start the capture thread.
pub(super) fn spawn(
    factory: SourceFactory,
    shared: Arc<Shared>,
    stop: Arc<AtomicBool>,
    gen: u32,
    alive: Arc<AtomicUsize>,
) {
    alive.fetch_add(1, Ordering::SeqCst);
    let guard_alive = alive.clone();
    let sh = shared.clone();
    let spawned = std::thread::Builder::new()
        .name("audio-capture".into())
        .spawn(move || {
            let _guard = AliveGuard(guard_alive);
            let mut src = factory();
            run(&mut *src, &shared, &stop, gen);
        });
    if let Err(e) = spawned {
        alive.fetch_sub(1, Ordering::SeqCst);
        tracing::warn!("audio capture thread did not start: {e}");
        sh.set_status(Status::NoDevice);
    }
}

fn sleep_unless_stopped(stop: &AtomicBool, total: Duration) {
    let end = Instant::now() + total;
    while !stop.load(Ordering::SeqCst) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The capture loop: open, pump, and reopen on errors, until `stop`.
pub(super) fn run(src: &mut dyn CaptureSource, shared: &Shared, stop: &AtomicBool, gen: u32) {
    let live = || shared.gen.load(Ordering::SeqCst) == gen && !stop.load(Ordering::SeqCst);
    let mut told = false;
    while !stop.load(Ordering::SeqCst) {
        match src.open() {
            Ok(rate) => {
                told = false;
                if live() {
                    shared.reset(Status::Active);
                }
                let result = pump(src, rate, shared, stop, gen);
                src.close();
                if let Err(e) = result {
                    tracing::debug!("audio capture stopped, reopening: {e}");
                    if live() {
                        shared.reset(Status::Starting);
                    }
                    sleep_unless_stopped(stop, RETRY_ERROR);
                }
            }
            Err(e) => {
                if !told {
                    tracing::info!("no audio output to listen to: {e}");
                    told = true;
                }
                if live() {
                    shared.reset(Status::NoDevice);
                }
                sleep_unless_stopped(stop, RETRY_NO_DEVICE);
            }
        }
    }
    src.close();
}

/// Read, analyze and publish until stopped (`Ok`) or the device fails (`Err`).
fn pump(
    src: &mut dyn CaptureSource,
    rate: u32,
    shared: &Shared,
    stop: &AtomicBool,
    gen: u32,
) -> Result<(), String> {
    let mut analyzer = Analyzer::new(rate);
    let mut buf: Vec<f32> = Vec::with_capacity(8192);
    let mut last = Instant::now();
    while !stop.load(Ordering::SeqCst) {
        buf.clear();
        src.read(&mut buf, READ_TIMEOUT)?;
        let now = Instant::now();
        let elapsed = now.saturating_duration_since(last);
        last = now;
        let publish = |f: &super::analysis::Features| {
            if shared.gen.load(Ordering::SeqCst) == gen {
                shared.publish(f);
            }
        };
        if buf.is_empty() {
            // Nothing is playing: time still passes, so the lights decay and settle.
            let n = (elapsed.as_secs_f32().min(0.25) * rate as f32) as usize;
            analyzer.push_silence(n, publish);
        } else {
            analyzer.push(&buf, publish);
        }
    }
    Ok(())
}

#[cfg(windows)]
#[allow(dead_code)]
pub(crate) mod wasapi {
    use std::ptr;
    use std::time::{Duration, Instant};

    use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::Media::Audio::{
        eConsole, eRender, IAudioCaptureClient, IAudioClient, IMMDevice, IMMDeviceEnumerator,
        MMDeviceEnumerator, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
        AUDCLNT_STREAMFLAGS_LOOPBACK, DEVICE_STATE_ACTIVE, WAVEFORMATEX, WAVEFORMATEXTENSIBLE,
    };
    use windows::Win32::System::Com::StructuredStorage::{
        PropVariantClear, PropVariantToStringAlloc,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
        COINIT_MULTITHREADED, STGM_READ,
    };
    use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

    use super::super::source::{self, Endpoint};
    use super::CaptureSource;

    const AUDCLNT_BUFFERFLAGS_SILENT: u32 = 0x2;
    const TAG_PCM: u16 = 1;
    const TAG_FLOAT: u16 = 3;
    const TAG_EXTENSIBLE: u16 = 0xFFFE;
    /// How often to check that the output we listen to is still the one the choice resolves to.
    const DEVICE_CHECK: Duration = Duration::from_secs(2);

    #[derive(Clone, Copy)]
    enum Sample {
        F32,
        I16,
    }

    struct Open {
        enumerator: IMMDeviceEnumerator,
        client: IAudioClient,
        capture: IAudioCaptureClient,
        event: HANDLE,
        channels: usize,
        sample: Sample,
        device_id: String,
        checked: Instant,
        /// Selection change count this device was resolved at.
        seen_changes: u32,
    }

    /// Loopback capture of the chosen render endpoint (see [`source`]), shared mode, event driven.
    pub struct WasapiSource {
        com: bool,
        open: Option<Open>,
    }

    // Only ever used on the capture thread that created it (the factory runs there).
    unsafe impl Send for WasapiSource {}

    impl Default for WasapiSource {
        fn default() -> Self {
            Self::new()
        }
    }

    impl WasapiSource {
        pub fn new() -> Self {
            Self {
                com: false,
                open: None,
            }
        }

        /// The endpoint the current selection resolves to, with its id.
        fn resolve_device(en: &IMMDeviceEnumerator) -> Result<(IMMDevice, String), String> {
            let want = Self::resolved_id(en)?;
            unsafe {
                let dev = en
                    .GetDevice(&windows::core::HSTRING::from(want.as_str()))
                    .map_err(|e| format!("output device: {e}"))?;
                Ok((dev, want))
            }
        }

        fn resolved_id(en: &IMMDeviceEnumerator) -> Result<String, String> {
            let (eps, default_id) = list_with(en)?;
            source::resolve(&eps, default_id.as_deref(), &source::selection())
                .ok_or_else(|| "no output device".to_string())
        }

        fn do_open(&mut self) -> Result<(u32, Open), String> {
            unsafe {
                if !self.com {
                    CoInitializeEx(None, COINIT_MULTITHREADED)
                        .ok()
                        .map_err(|e| format!("COM init failed: {e}"))?;
                    self.com = true;
                }
                let enumerator: IMMDeviceEnumerator =
                    CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                        .map_err(|e| format!("device enumerator: {e}"))?;
                let seen_changes = source::change_count();
                let (dev, device_id) = Self::resolve_device(&enumerator)?;
                let client: IAudioClient = dev
                    .Activate(CLSCTX_ALL, None)
                    .map_err(|e| format!("activate: {e}"))?;
                let fmt = client.GetMixFormat().map_err(|e| e.to_string())?;
                let parsed = parse_format(fmt);
                let init = parsed.and_then(|p| {
                    client
                        .Initialize(
                            AUDCLNT_SHAREMODE_SHARED,
                            AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
                            2_000_000,
                            0,
                            fmt,
                            None,
                        )
                        .map(|()| p)
                        .map_err(|e| format!("initialize loopback: {e}"))
                });
                CoTaskMemFree(Some(fmt as *const _));
                let (rate, channels, sample) = init?;
                let event = CreateEventW(None, false, false, None).map_err(|e| e.to_string())?;
                let started = (|| -> windows::core::Result<IAudioCaptureClient> {
                    client.SetEventHandle(event)?;
                    let capture: IAudioCaptureClient = client.GetService()?;
                    client.Start()?;
                    Ok(capture)
                })();
                let capture = match started {
                    Ok(c) => c,
                    Err(e) => {
                        let _ = CloseHandle(event);
                        return Err(format!("start capture: {e}"));
                    }
                };
                Ok((
                    rate,
                    Open {
                        enumerator,
                        client,
                        capture,
                        event,
                        channels,
                        sample,
                        device_id,
                        checked: Instant::now(),
                        seen_changes,
                    },
                ))
            }
        }
    }

    /// Active render endpoints and the id of the Windows default.
    fn list_with(en: &IMMDeviceEnumerator) -> Result<(Vec<Endpoint>, Option<String>), String> {
        unsafe {
            let default_id = en
                .GetDefaultAudioEndpoint(eRender, eConsole)
                .ok()
                .and_then(|d| device_id(&d));
            let coll = en
                .EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)
                .map_err(|e| format!("list outputs: {e}"))?;
            let n = coll.GetCount().map_err(|e| e.to_string())?;
            let mut out = Vec::new();
            for i in 0..n {
                let Ok(dev) = coll.Item(i) else { continue };
                let Some(id) = device_id(&dev) else { continue };
                let name = friendly_name(&dev).unwrap_or_else(|| id.clone());
                out.push(Endpoint { id, name });
            }
            Ok((out, default_id))
        }
    }

    fn device_id(dev: &IMMDevice) -> Option<String> {
        unsafe {
            let id = dev.GetId().ok()?;
            let s = id.to_string().ok();
            CoTaskMemFree(Some(id.0 as *const _));
            s
        }
    }

    fn friendly_name(dev: &IMMDevice) -> Option<String> {
        unsafe {
            let store = dev.OpenPropertyStore(STGM_READ).ok()?;
            let mut pv = store.GetValue(&PKEY_Device_FriendlyName).ok()?;
            let name = PropVariantToStringAlloc(&pv).ok().and_then(|p| {
                let s = p.to_string().ok();
                CoTaskMemFree(Some(p.0 as *const _));
                s
            });
            let _ = PropVariantClear(&mut pv);
            name
        }
    }

    /// For the picker: lists the outputs on a short-lived COM apartment of the calling thread.
    pub fn list_endpoints() -> Result<(Vec<Endpoint>, Option<String>), String> {
        unsafe {
            // A different apartment model already on this thread (RPC_E_CHANGED_MODE) works
            // as is and needs no matching uninit.
            let inited = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
            let r = (|| {
                let en: IMMDeviceEnumerator =
                    CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                        .map_err(|e| format!("device enumerator: {e}"))?;
                list_with(&en)
            })();
            if inited {
                CoUninitialize();
            }
            r
        }
    }

    /// Sample rate, channels and sample type of the mix format; error for formats we do not read.
    unsafe fn parse_format(f: *const WAVEFORMATEX) -> Result<(u32, usize, Sample), String> {
        let tag = ptr::addr_of!((*f).wFormatTag).read_unaligned();
        let bits = ptr::addr_of!((*f).wBitsPerSample).read_unaligned();
        let channels = ptr::addr_of!((*f).nChannels).read_unaligned() as usize;
        let rate = ptr::addr_of!((*f).nSamplesPerSec).read_unaligned();
        let kind = match tag {
            TAG_EXTENSIBLE => {
                let ext = f as *const WAVEFORMATEXTENSIBLE;
                // The first field of the sub format GUID is the underlying format tag.
                match ptr::addr_of!((*ext).SubFormat).read_unaligned().data1 {
                    t if t == u32::from(TAG_FLOAT) => TAG_FLOAT,
                    t if t == u32::from(TAG_PCM) => TAG_PCM,
                    t => return Err(format!("unsupported sub format {t}")),
                }
            }
            t => t,
        };
        let sample = match (kind, bits) {
            (TAG_FLOAT, 32) => Sample::F32,
            (TAG_PCM, 16) => Sample::I16,
            _ => return Err(format!("unsupported format tag {kind} / {bits} bit")),
        };
        if channels == 0 || rate == 0 {
            return Err("empty audio format".into());
        }
        Ok((rate, channels, sample))
    }

    impl CaptureSource for WasapiSource {
        fn open(&mut self) -> Result<u32, String> {
            self.close();
            let (rate, open) = self.do_open()?;
            self.open = Some(open);
            Ok(rate)
        }

        fn read(&mut self, out: &mut Vec<f32>, timeout: Duration) -> Result<(), String> {
            let Some(o) = self.open.as_mut() else {
                return Err("not open".into());
            };
            unsafe {
                WaitForSingleObject(o.event, timeout.as_millis().min(1_000) as u32);
                // Follow the choice: reopen when it now resolves to a different endpoint. A
                // changed selection is noticed at once, a changed default or device list
                // at the next periodic check.
                let changed = source::change_count() != o.seen_changes;
                if changed || o.checked.elapsed() >= DEVICE_CHECK {
                    o.checked = Instant::now();
                    o.seen_changes = source::change_count();
                    if let Ok(id) = WasapiSource::resolved_id(&o.enumerator) {
                        if id != o.device_id {
                            return Err("selected output device changed".into());
                        }
                    }
                }
                loop {
                    let packet = o
                        .capture
                        .GetNextPacketSize()
                        .map_err(|e| format!("packet size: {e}"))?;
                    if packet == 0 {
                        break;
                    }
                    let mut data: *mut u8 = ptr::null_mut();
                    let mut frames = 0u32;
                    let mut flags = 0u32;
                    o.capture
                        .GetBuffer(&mut data, &mut frames, &mut flags, None, None)
                        .map_err(|e| format!("get buffer: {e}"))?;
                    let n = frames as usize;
                    if flags & AUDCLNT_BUFFERFLAGS_SILENT != 0 || data.is_null() {
                        out.resize(out.len() + n, 0.0);
                    } else {
                        mix_down(data, n, o.channels, o.sample, out);
                    }
                    o.capture
                        .ReleaseBuffer(frames)
                        .map_err(|e| format!("release buffer: {e}"))?;
                }
            }
            Ok(())
        }

        fn close(&mut self) {
            if let Some(o) = self.open.take() {
                unsafe {
                    let _ = o.client.Stop();
                    let _ = CloseHandle(o.event);
                }
                // Dropping the interfaces releases the endpoint.
            }
            if self.com {
                // Balance this thread's CoInitializeEx; the next open initializes again.
                unsafe { CoUninitialize() };
                self.com = false;
            }
        }
    }

    impl Drop for WasapiSource {
        fn drop(&mut self) {
            self.close();
        }
    }

    /// Average the channels of `frames` interleaved frames into `out`.
    unsafe fn mix_down(data: *const u8, frames: usize, ch: usize, s: Sample, out: &mut Vec<f32>) {
        out.reserve(frames);
        match s {
            Sample::F32 => {
                let p = data as *const f32;
                for i in 0..frames {
                    let mut sum = 0.0;
                    for c in 0..ch {
                        sum += p.add(i * ch + c).read_unaligned();
                    }
                    out.push(sum / ch as f32);
                }
            }
            Sample::I16 => {
                let p = data as *const i16;
                for i in 0..frames {
                    let mut sum = 0.0;
                    for c in 0..ch {
                        sum += f32::from(p.add(i * ch + c).read_unaligned()) / 32_768.0;
                    }
                    out.push(sum / ch as f32);
                }
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// Reads the real default output for 2 s and prints levels. Needs an audio device;
        /// run with `cargo test live_loopback -- --ignored --nocapture`. Read only: it never
        /// stores or plays anything.
        #[test]
        #[ignore = "needs a sound output device"]
        fn live_loopback_captures_two_seconds() {
            use crate::effects::audio::analysis::Analyzer;
            use crate::effects::audio::capture::CaptureSource;

            let mut src = WasapiSource::new();
            let rate = match src.open() {
                Ok(r) => r,
                Err(e) => {
                    println!("no loopback device: {e}");
                    return;
                }
            };
            println!("loopback open at {rate} Hz");
            let mut an = Analyzer::new(rate);
            let start = Instant::now();
            let cpu0 = process_cpu_secs();
            let (mut samples, mut frames, mut beats) = (0usize, 0usize, 0usize);
            let (mut max_level, mut max_peak) = (0.0f32, 0.0f32);
            let mut last = None;
            let mut buf = Vec::new();
            let mut wall = Instant::now();
            while start.elapsed() < Duration::from_secs(2) {
                buf.clear();
                src.read(&mut buf, Duration::from_millis(100))
                    .expect("read");
                let now = Instant::now();
                let dt = now.duration_since(wall);
                wall = now;
                samples += buf.len();
                let mut on_frame = |f: &crate::effects::audio::analysis::Features| {
                    frames += 1;
                    beats += usize::from(f.beat);
                    max_level = max_level.max(f.level);
                    max_peak = max_peak.max(f.peak);
                    last = Some(*f);
                };
                if buf.is_empty() {
                    an.push_silence(
                        (dt.as_secs_f32().min(0.25) * rate as f32) as usize,
                        &mut on_frame,
                    );
                } else {
                    an.push(&buf, &mut on_frame);
                }
            }
            let cpu = process_cpu_secs() - cpu0;
            src.close();
            println!(
                "2 s: {samples} samples, {frames} frames, {beats} beats, max level {max_level:.2}, max peak {max_peak:.2}"
            );
            if let Some(f) = last {
                let bars: String = f
                    .bands
                    .iter()
                    .map(|b| ['_', '.', ':', '-', '=', '+', '*', '#'][((b * 7.0) as usize).min(7)])
                    .collect();
                println!("last bands [{bars}] rms {:.3}", f.rms);
            }
            println!(
                "process CPU during capture: {cpu:.4} s over 2 s = {:.2} % of one core",
                cpu / 2.0 * 100.0
            );
            assert!(frames > 0 || samples == 0);
        }

        fn process_cpu_secs() -> f64 {
            use windows::Win32::Foundation::FILETIME;
            use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
            let (mut c, mut e, mut k, mut u) = (
                FILETIME::default(),
                FILETIME::default(),
                FILETIME::default(),
                FILETIME::default(),
            );
            unsafe {
                let _ = GetProcessTimes(GetCurrentProcess(), &mut c, &mut e, &mut k, &mut u);
            }
            let t = |f: FILETIME| {
                ((u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime)) as f64 / 1e7
            };
            t(k) + t(u)
        }
    }
}

/// A scripted source for the lifecycle tests: a 100 Hz bass tone with a kick twice a second.
#[cfg(test)]
pub(crate) mod fake {
    use std::f32::consts::PI;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use super::CaptureSource;

    pub struct FakeLog {
        opens: AtomicUsize,
        closes: AtomicUsize,
        fail_read: AtomicBool,
    }

    impl FakeLog {
        pub fn new() -> Arc<Self> {
            Arc::new(Self {
                opens: AtomicUsize::new(0),
                closes: AtomicUsize::new(0),
                fail_read: AtomicBool::new(false),
            })
        }
        pub fn opens(&self) -> usize {
            self.opens.load(Ordering::SeqCst)
        }
        pub fn closes(&self) -> usize {
            self.closes.load(Ordering::SeqCst)
        }
        pub fn fail_next_read(&self) {
            self.fail_read.store(true, Ordering::SeqCst);
        }
    }

    pub struct FakeSource {
        log: Arc<FakeLog>,
        fail_opens: usize,
        is_open: bool,
        n: usize,
    }

    impl FakeSource {
        pub fn new(log: Arc<FakeLog>, fail_opens: usize) -> Self {
            Self {
                log,
                fail_opens,
                is_open: false,
                n: 0,
            }
        }
    }

    const RATE: u32 = 48_000;

    impl CaptureSource for FakeSource {
        fn open(&mut self) -> Result<u32, String> {
            if self.fail_opens > 0 {
                self.fail_opens -= 1;
                return Err("no device".into());
            }
            self.is_open = true;
            self.log.opens.fetch_add(1, Ordering::SeqCst);
            Ok(RATE)
        }

        fn read(&mut self, out: &mut Vec<f32>, _timeout: Duration) -> Result<(), String> {
            std::thread::sleep(Duration::from_millis(5));
            if self.log.fail_read.swap(false, Ordering::SeqCst) {
                return Err("device invalidated".into());
            }
            for _ in 0..480 {
                let t = self.n as f32 / RATE as f32;
                let into_beat = self.n % 24_000;
                let kick = if into_beat < 2_400 {
                    0.8 * (-(into_beat as f32) / 600.0).exp() * (2.0 * PI * 60.0 * t).sin()
                } else {
                    0.0
                };
                out.push(0.25 * (2.0 * PI * 100.0 * t).sin() + kick);
                self.n += 1;
            }
            Ok(())
        }

        fn close(&mut self) {
            if self.is_open {
                self.is_open = false;
                self.log.closes.fetch_add(1, Ordering::SeqCst);
            }
        }
    }

    pub fn wait_for_secs(secs: u64, mut cond: impl FnMut() -> bool) -> bool {
        let end = Instant::now() + Duration::from_secs(secs);
        while Instant::now() < end {
            if cond() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        cond()
    }

    pub fn wait_for(cond: impl FnMut() -> bool) -> bool {
        wait_for_secs(3, cond)
    }
}
