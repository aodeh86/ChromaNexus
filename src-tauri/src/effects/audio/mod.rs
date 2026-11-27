//! Sound reactive lighting: live levels from the PC's sound output.
//!
//! Privacy: the capture thread runs only while a Reactive effect is alive. It turns sound into a
//! few numbers (level, peak, 16 bands, beats) in a shared slot and drops the samples at once.
//! Nothing is recorded, stored or sent anywhere.
//!
//! Shape: a reactive effect owns a [`Feed`]. The first frame it renders acquires a [`Lease`] on
//! the global [`Hub`]; the first lease starts the capture thread, the last one stops it and the
//! device is released. Replacing an effect with another reactive one keeps the thread running.

pub mod analysis;
pub mod capture;
pub mod reactive;
mod scenes;
pub mod source;

use std::sync::atomic::{AtomicU32, AtomicU8, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

pub use scenes::scenes;

use analysis::{Features, BANDS};
use capture::SourceFactory;

/// Shown in the UI wherever a Reactive scene is offered.
pub const PRIVACY_NOTE: &str =
    "Listens to your PC's sound output only while a Reactive scene is on. Nothing is recorded.";

/// State of the audio feed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Status {
    /// No reactive effect is running; the device is not open.
    Off = 0,
    /// Capture thread started, device not open yet.
    Starting = 1,
    /// Receiving audio (it may be silent).
    Active = 2,
    /// No usable output device; retrying.
    NoDevice = 3,
}

impl Status {
    fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Starting,
            2 => Self::Active,
            3 => Self::NoDevice,
            _ => Self::Off,
        }
    }

    /// Stable word for the UI.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Starting => "starting",
            Self::Active => "active",
            Self::NoDevice => "no_device",
        }
    }

    /// One line the UI can show next to a reactive scene.
    pub fn note(self) -> &'static str {
        match self {
            Self::Off => "Audio is off until a Reactive scene runs.",
            Self::Starting => "Connecting to your PC's sound output...",
            Self::Active => "Listening to your PC's sound output.",
            Self::NoDevice => {
                "No sound output device found. Showing a static glow until one is available."
            }
        }
    }
}

/// A copy of the latest published values.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Levels {
    pub status: Status,
    pub level: f32,
    pub peak: f32,
    pub rms: f32,
    pub bass: f32,
    pub bands: [f32; BANDS],
    /// Increments on every beat.
    pub beat_seq: u32,
    pub beat_strength: f32,
    /// Increments on every sharp high-mid crack (a gunshot).
    pub crack_seq: u32,
    pub crack_strength: f32,
    /// Increments on every loud deep-bass onset (an explosion).
    pub boom_seq: u32,
    pub boom_strength: f32,
    /// Dominant pitch in 80-400 Hz, 0 when there is no clear tone.
    pub pitch: f32,
}

impl Default for Levels {
    fn default() -> Self {
        Self {
            status: Status::Off,
            level: 0.0,
            peak: 0.0,
            rms: 0.0,
            bass: 0.0,
            bands: [0.0; BANDS],
            beat_seq: 0,
            beat_strength: 0.0,
            crack_seq: 0,
            crack_strength: 0.0,
            boom_seq: 0,
            boom_strength: 0.0,
            pitch: 0.0,
        }
    }
}

/// Slots 0..=7 hold the scalars (level, peak, rms, bass, beat, crack, boom, pitch); the bands
/// follow.
const BAND0: usize = 8;
const N_VALS: usize = BAND0 + BANDS;

/// Latest-value slot: one writer (capture thread), any number of readers, no locks. A reader may
/// see a mix of two adjacent frames; for lights that does not matter.
pub struct Shared {
    vals: [AtomicU32; N_VALS],
    beat_seq: AtomicU32,
    crack_seq: AtomicU32,
    boom_seq: AtomicU32,
    status: AtomicU8,
    /// Bumped when a capture thread starts or stops; stale threads stop publishing.
    gen: AtomicU32,
}

impl Default for Shared {
    fn default() -> Self {
        Self::new()
    }
}

impl Shared {
    pub fn new() -> Self {
        Self {
            vals: std::array::from_fn(|_| AtomicU32::new(0)),
            beat_seq: AtomicU32::new(0),
            crack_seq: AtomicU32::new(0),
            boom_seq: AtomicU32::new(0),
            status: AtomicU8::new(Status::Off as u8),
            gen: AtomicU32::new(0),
        }
    }

    fn put(&self, i: usize, v: f32) {
        self.vals[i].store(v.to_bits(), Ordering::Relaxed);
    }

    fn get(&self, i: usize) -> f32 {
        f32::from_bits(self.vals[i].load(Ordering::Relaxed))
    }

    pub fn status(&self) -> Status {
        Status::from_u8(self.status.load(Ordering::Relaxed))
    }

    pub fn set_status(&self, s: Status) {
        self.status.store(s as u8, Ordering::Relaxed);
    }

    /// Publish one analysis frame.
    pub fn publish(&self, f: &Features) {
        self.put(0, f.level);
        self.put(1, f.peak);
        self.put(2, f.rms);
        self.put(3, f.bass);
        self.put(7, f.pitch);
        for (i, b) in f.bands.iter().enumerate() {
            self.put(BAND0 + i, *b);
        }
        if f.beat {
            self.put(4, f.beat_strength);
            self.beat_seq.fetch_add(1, Ordering::Release);
        }
        if f.crack > 0.0 {
            self.put(5, f.crack);
            self.crack_seq.fetch_add(1, Ordering::Release);
        }
        if f.boom > 0.0 {
            self.put(6, f.boom);
            self.boom_seq.fetch_add(1, Ordering::Release);
        }
    }

    /// Back to silence (the device was released).
    pub fn reset(&self, status: Status) {
        for i in 0..N_VALS {
            self.put(i, 0.0);
        }
        self.set_status(status);
    }

    pub fn load(&self) -> Levels {
        let mut bands = [0.0; BANDS];
        for (i, b) in bands.iter_mut().enumerate() {
            *b = self.get(BAND0 + i);
        }
        Levels {
            status: self.status(),
            level: self.get(0),
            peak: self.get(1),
            rms: self.get(2),
            bass: self.get(3),
            bands,
            beat_seq: self.beat_seq.load(Ordering::Acquire),
            beat_strength: self.get(4),
            crack_seq: self.crack_seq.load(Ordering::Acquire),
            crack_strength: self.get(5),
            boom_seq: self.boom_seq.load(Ordering::Acquire),
            boom_strength: self.get(6),
            pitch: self.get(7),
        }
    }
}

struct HubState {
    leases: usize,
    stop: Option<Arc<std::sync::atomic::AtomicBool>>,
}

/// Owns the capture thread and the shared slot. One per process in production
/// ([`Hub::global`]); tests build their own with a fake source.
pub struct Hub {
    factory: SourceFactory,
    shared: Arc<Shared>,
    state: Mutex<HubState>,
    /// Capture threads currently alive (a stopped one may linger for a moment).
    alive: Arc<AtomicUsize>,
}

impl Hub {
    pub fn new(factory: SourceFactory) -> Arc<Self> {
        Arc::new(Self {
            factory,
            shared: Arc::new(Shared::new()),
            state: Mutex::new(HubState {
                leases: 0,
                stop: None,
            }),
            alive: Arc::new(AtomicUsize::new(0)),
        })
    }

    /// The process wide hub that listens to the default output device.
    pub fn global() -> &'static Arc<Hub> {
        static HUB: OnceLock<Arc<Hub>> = OnceLock::new();
        HUB.get_or_init(|| Hub::new(capture::system_factory()))
    }

    pub fn shared(&self) -> &Arc<Shared> {
        &self.shared
    }

    /// Number of capture threads still running.
    pub fn threads_alive(&self) -> usize {
        self.alive.load(Ordering::SeqCst)
    }

    /// Take a share of the feed; the first one starts the capture thread.
    pub fn acquire(self: &Arc<Self>) -> Lease {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.leases += 1;
        if st.leases == 1 {
            let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let gen = self.shared.gen.fetch_add(1, Ordering::SeqCst) + 1;
            self.shared.reset(Status::Starting);
            capture::spawn(
                self.factory.clone(),
                self.shared.clone(),
                stop.clone(),
                gen,
                self.alive.clone(),
            );
            st.stop = Some(stop);
        }
        Lease { hub: self.clone() }
    }

    fn release(&self) {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.leases = st.leases.saturating_sub(1);
        if st.leases == 0 {
            if let Some(stop) = st.stop.take() {
                stop.store(true, Ordering::SeqCst);
            }
            self.shared.gen.fetch_add(1, Ordering::SeqCst);
            self.shared.reset(Status::Off);
        }
    }
}

/// A claim on the feed. Dropping the last one stops the capture and releases the device.
pub struct Lease {
    hub: Arc<Hub>,
}

impl Lease {
    pub fn levels(&self) -> Levels {
        self.hub.shared.load()
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        self.hub.release();
    }
}

/// What a reactive effect reads. Live feeds acquire their lease on first use, so building an
/// effect (a catalog check, a scene preview) never opens the sound device.
pub struct Feed {
    kind: FeedKind,
}

enum FeedKind {
    Live { hub: Arc<Hub>, lease: Option<Lease> },
    Fixed(Arc<Shared>),
}

impl Feed {
    /// The real thing: the global hub (a silent stub in unit tests).
    pub fn live() -> Self {
        Self::on_hub(Hub::global().clone())
    }

    pub fn on_hub(hub: Arc<Hub>) -> Self {
        Self {
            kind: FeedKind::Live { hub, lease: None },
        }
    }

    /// A feed that only reads `shared` (tests, previews).
    pub fn fixed(shared: Arc<Shared>) -> Self {
        Self {
            kind: FeedKind::Fixed(shared),
        }
    }

    pub fn levels(&mut self) -> Levels {
        match &mut self.kind {
            FeedKind::Live { hub, lease } => lease.get_or_insert_with(|| hub.acquire()).levels(),
            FeedKind::Fixed(s) => s.load(),
        }
    }
}

/// Current state of the global feed, for the UI status note.
pub fn status() -> Status {
    Hub::global().shared().status()
}

#[cfg(test)]
mod tests {
    use super::capture::fake::{wait_for, wait_for_secs, FakeLog, FakeSource};
    use super::*;
    use std::time::Duration;

    fn hub(log: &Arc<FakeLog>, fail_opens: usize) -> Arc<Hub> {
        let log = log.clone();
        Hub::new(Arc::new(move || {
            Box::new(FakeSource::new(log.clone(), fail_opens)) as Box<dyn capture::CaptureSource>
        }))
    }

    #[test]
    fn nothing_runs_until_a_lease_is_taken() {
        let log = FakeLog::new();
        let h = hub(&log, 0);
        assert_eq!(h.threads_alive(), 0);
        assert_eq!(h.shared().status(), Status::Off);
        assert_eq!(log.opens(), 0);
    }

    #[test]
    fn first_lease_starts_and_last_lease_stops_and_releases_the_device() {
        let log = FakeLog::new();
        let h = hub(&log, 0);
        let a = h.acquire();
        let b = h.acquire();
        assert!(wait_for(|| log.opens() == 1));
        assert!(wait_for(|| h.shared().status() == Status::Active));
        // Two leases share one thread and one open device.
        assert_eq!(h.threads_alive(), 1);
        drop(a);
        std::thread::sleep(Duration::from_millis(150));
        assert_eq!(log.closes(), 0, "still held by the second lease");
        assert_eq!(h.shared().status(), Status::Active);
        drop(b);
        assert!(wait_for(|| log.closes() == 1), "device released");
        assert!(wait_for(|| h.threads_alive() == 0), "thread ended");
        assert_eq!(h.shared().status(), Status::Off);
        assert_eq!(h.shared().load().level, 0.0);
    }

    #[test]
    fn restart_after_stop_opens_again() {
        let log = FakeLog::new();
        let h = hub(&log, 0);
        let first = h.acquire();
        assert!(wait_for(|| log.opens() == 1));
        drop(first);
        assert!(wait_for(|| log.closes() == 1 && h.threads_alive() == 0));
        let l = h.acquire();
        assert!(wait_for(|| log.opens() == 2));
        drop(l);
        assert!(wait_for(|| log.closes() == 2));
    }

    #[test]
    fn analysis_reaches_the_shared_slot() {
        let log = FakeLog::new();
        let h = hub(&log, 0);
        let l = h.acquire();
        assert!(wait_for(|| l.levels().level > 0.3));
        let lv = l.levels();
        assert!(lv.bands.iter().any(|b| *b > 0.5));
        assert!(wait_for(|| l.levels().beat_seq > 0), "beats are published");
    }

    #[test]
    fn missing_device_reports_status_and_recovers() {
        let log = FakeLog::new();
        let h = hub(&log, 1);
        let l = h.acquire();
        assert!(wait_for(|| h.shared().status() == Status::NoDevice));
        assert_eq!(l.levels().level, 0.0);
        // The retry delay is 2 s; the device then appears.
        assert!(wait_for_secs(5, || h.shared().status() == Status::Active));
    }

    #[test]
    fn read_error_reopens_the_device() {
        let log = FakeLog::new();
        log.fail_next_read();
        let h = hub(&log, 0);
        let l = h.acquire();
        assert!(wait_for_secs(5, || log.opens() >= 2));
        assert!(log.closes() >= 1);
        assert!(wait_for(|| h.shared().status() == Status::Active));
        drop(l);
    }

    #[test]
    fn feed_opens_the_device_only_when_read() {
        let log = FakeLog::new();
        let h = hub(&log, 0);
        let mut feed = Feed::on_hub(h.clone());
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(log.opens(), 0, "building a feed opens nothing");
        let _ = feed.levels();
        assert!(wait_for(|| log.opens() == 1));
        drop(feed);
        assert!(wait_for(|| log.closes() == 1));
    }

    #[test]
    fn fixed_feed_reads_the_slot() {
        let s = Arc::new(Shared::new());
        let mut f = Feed::fixed(s.clone());
        assert_eq!(f.levels().level, 0.0);
        s.publish(&Features {
            level: 0.5,
            beat: true,
            beat_strength: 0.8,
            ..Features::default()
        });
        let l = f.levels();
        assert_eq!((l.level, l.beat_seq, l.beat_strength), (0.5, 1, 0.8));
    }

    #[test]
    fn game_cues_reach_readers_and_reset_with_the_feed() {
        let s = Shared::new();
        s.publish(&Features {
            crack: 0.7,
            pitch: 220.0,
            ..Features::default()
        });
        s.publish(&Features {
            boom: 0.9,
            pitch: 0.0,
            ..Features::default()
        });
        s.publish(&Features {
            crack: 0.4,
            pitch: 180.0,
            ..Features::default()
        });
        let l = s.load();
        assert_eq!((l.crack_seq, l.crack_strength), (2, 0.4));
        assert_eq!((l.boom_seq, l.boom_strength), (1, 0.9));
        assert_eq!(l.pitch, 180.0);
        // The bands still sit in their own slots.
        assert!(l.bands.iter().all(|b| *b == 0.0));
        s.reset(Status::Off);
        let l = s.load();
        assert_eq!(
            (l.crack_strength, l.boom_strength, l.pitch),
            (0.0, 0.0, 0.0)
        );
    }
}
