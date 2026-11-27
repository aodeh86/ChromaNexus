//! Engine actor: the single owner of lighting state.
//!
//! Commands arrive as [`EngineMsg`] over an mpsc channel with a oneshot reply. Backend
//! events arrive on a second channel. Every loop turn the actor applies all queued messages
//! to its state first, then writes to the backends once: so a burst of writes to one target
//! collapses into the latest value (latest-wins), and writes identical to the last one sent
//! are skipped. There are no timers while idle; the only timer is the 250 ms
//! `devices://changed` debounce, armed on demand.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::{mpsc, oneshot, Mutex};
use tokio::time::{timeout, Instant};

use crate::backend::{Backend, BackendError, BackendEvent};
use crate::conflicts::{self, Conflict, ConflictSettings};
use crate::error::{ApiError, ApiResult};
use crate::model::*;
use crate::storage::prefs::{self, DevicePrefs};
use crate::storage::zones::{self, ZoneSizes};
use crate::storage::{now_rfc3339, profiles};

mod fx;
pub mod registry;
pub mod render;

const DEBOUNCE: Duration = Duration::from_millis(250);
const WRITE_TIMEOUT: Duration = Duration::from_secs(3);
const LOCK_TIMEOUT: Duration = Duration::from_secs(2);
const RESCAN_TIMEOUT: Duration = Duration::from_secs(8);
const RESIZE_TIMEOUT: Duration = Duration::from_secs(8);

pub type Reply<T> = oneshot::Sender<ApiResult<T>>;

/// Events the engine publishes to the outside world (mapped to Tauri events by the shell).
#[derive(Debug, Clone, PartialEq)]
pub enum EngineEvent {
    DevicesChanged(Vec<Device>),
    BackendStatus(BackendStatusEvent),
    Availability(AvailabilityEvent),
    StateChanged(StateChangedEvent),
    ProfileApplied(ProfileAppliedEvent),
    /// The active software effect changed (`None`: no effect running).
    EffectChanged(Option<EffectRef>),
}

pub trait Emitter: Send + Sync + 'static {
    fn emit(&self, event: EngineEvent);
}

/// Discards events.
pub struct NullEmitter;

impl Emitter for NullEmitter {
    fn emit(&self, _event: EngineEvent) {}
}

impl Emitter for mpsc::UnboundedSender<EngineEvent> {
    fn emit(&self, event: EngineEvent) {
        let _ = self.send(event);
    }
}

pub enum EngineMsg {
    ListDevices(Reply<Vec<Device>>),
    Rescan(Reply<()>),
    BackendStatus(Reply<Vec<(String, BackendStatus)>>),
    SetColor {
        target: Target,
        color: Color,
        reply: Reply<()>,
    },
    SetLedColors {
        device: DeviceId,
        zone: Option<u32>,
        colors: Vec<Color>,
        reply: Reply<()>,
    },
    SetBrightness {
        target: Target,
        value: u8,
        reply: Reply<()>,
    },
    SetMode {
        device: DeviceId,
        mode: u32,
        params: ModeParams,
        reply: Reply<()>,
    },
    ResizeZone {
        device: DeviceId,
        zone: u32,
        size: u32,
        reply: Reply<Device>,
    },
    GetState(Reply<StateMap>),
    ApplyProfile {
        profile: Profile,
        reply: Reply<ApplyReport>,
    },
    Capture {
        name: String,
        reply: Reply<Profile>,
    },
    SetPrefs {
        prefer: Vec<String>,
        reply: Reply<()>,
    },
    /// Resolves once every backend has reported devices or a terminal status.
    WaitReady(Reply<()>),
    /// Replace the conflict list and exclusion settings.
    SetConflicts {
        conflicts: Vec<Conflict>,
        settings: ConflictSettings,
        reply: Reply<()>,
    },
    /// Devices the engine currently refuses to write to.
    Excluded(Reply<Vec<DeviceId>>),
    /// Forget what was last written to these devices and write their known state again.
    Reapply {
        devices: Vec<DeviceId>,
        reply: Reply<()>,
    },
    /// Stop the backend with the same id as `backend`, swap it in and start it.
    ReplaceBackend {
        backend: Box<dyn Backend>,
        reply: Reply<()>,
    },
    /// Start (or replace) the software effect; replies with the number of devices it drives.
    StartEffect {
        effect: EffectRef,
        reply: Reply<u32>,
    },
    /// Stop the effect and give the devices their stored state back.
    StopEffect(Reply<()>),
    GetEffect(Reply<Option<EffectRef>>),
    /// Turn compatibility mode (one solid color per frame, Static path) on or off for a device.
    SetCompat {
        device: DeviceId,
        on: bool,
        reply: Reply<()>,
    },
    /// Devices that have compatibility mode on.
    ListCompat(Reply<Vec<DeviceId>>),
    /// Change the running effect's speed and brightness (or colors) without a restart.
    UpdateEffect {
        params: crate::effects::EffectParams,
        reply: Reply<()>,
    },
    Shutdown(oneshot::Sender<()>),
}

/// Cheap, cloneable front door to the engine actor.
#[derive(Clone)]
pub struct EngineHandle {
    tx: mpsc::Sender<EngineMsg>,
}

fn gone() -> ApiError {
    ApiError::new("engine_stopped", "engine is not running")
}

impl EngineHandle {
    /// Raw sender, for callers that need to queue messages without awaiting replies.
    pub fn sender(&self) -> mpsc::Sender<EngineMsg> {
        self.tx.clone()
    }

    async fn call<T>(&self, f: impl FnOnce(Reply<T>) -> EngineMsg) -> ApiResult<T> {
        let (r, rx) = oneshot::channel();
        self.tx.send(f(r)).await.map_err(|_| gone())?;
        rx.await.map_err(|_| gone())?
    }

    pub async fn list_devices(&self) -> ApiResult<Vec<Device>> {
        self.call(EngineMsg::ListDevices).await
    }
    pub async fn rescan(&self) -> ApiResult<()> {
        self.call(EngineMsg::Rescan).await
    }
    pub async fn backend_status(&self) -> ApiResult<Vec<(String, BackendStatus)>> {
        self.call(EngineMsg::BackendStatus).await
    }
    pub async fn set_color(&self, target: Target, color: Color) -> ApiResult<()> {
        self.call(|reply| EngineMsg::SetColor {
            target,
            color,
            reply,
        })
        .await
    }
    pub async fn set_led_colors(
        &self,
        device: DeviceId,
        zone: Option<u32>,
        colors: Vec<Color>,
    ) -> ApiResult<()> {
        self.call(|reply| EngineMsg::SetLedColors {
            device,
            zone,
            colors,
            reply,
        })
        .await
    }
    pub async fn set_brightness(&self, target: Target, value: u8) -> ApiResult<()> {
        self.call(|reply| EngineMsg::SetBrightness {
            target,
            value,
            reply,
        })
        .await
    }
    pub async fn set_mode(&self, device: DeviceId, mode: u32, params: ModeParams) -> ApiResult<()> {
        self.call(|reply| EngineMsg::SetMode {
            device,
            mode,
            params,
            reply,
        })
        .await
    }
    /// Resize a zone, remember the size for later sessions, and return the updated device.
    pub async fn resize_zone(&self, device: DeviceId, zone: u32, size: u32) -> ApiResult<Device> {
        self.call(|reply| EngineMsg::ResizeZone {
            device,
            zone,
            size,
            reply,
        })
        .await
    }
    pub async fn get_state(&self) -> ApiResult<StateMap> {
        self.call(EngineMsg::GetState).await
    }
    pub async fn apply_profile(&self, profile: Profile) -> ApiResult<ApplyReport> {
        self.call(|reply| EngineMsg::ApplyProfile { profile, reply })
            .await
    }
    pub async fn capture(&self, name: String) -> ApiResult<Profile> {
        self.call(|reply| EngineMsg::Capture { name, reply }).await
    }
    pub async fn set_prefs(&self, prefer: Vec<String>) -> ApiResult<()> {
        self.call(|reply| EngineMsg::SetPrefs { prefer, reply })
            .await
    }
    pub async fn wait_ready(&self) -> ApiResult<()> {
        self.call(EngineMsg::WaitReady).await
    }
    pub async fn set_conflicts(
        &self,
        conflicts: Vec<Conflict>,
        settings: ConflictSettings,
    ) -> ApiResult<()> {
        self.call(|reply| EngineMsg::SetConflicts {
            conflicts,
            settings,
            reply,
        })
        .await
    }
    pub async fn excluded(&self) -> ApiResult<Vec<DeviceId>> {
        self.call(EngineMsg::Excluded).await
    }
    /// Write the known state to these devices again (a vendor app may have changed them).
    pub async fn reapply(&self, devices: Vec<DeviceId>) -> ApiResult<()> {
        self.call(|reply| EngineMsg::Reapply { devices, reply })
            .await
    }
    /// Restart one backend with a freshly built instance (e.g. after its settings changed).
    /// A backend id the engine does not host is ignored.
    pub async fn replace_backend(&self, backend: Box<dyn Backend>) -> ApiResult<()> {
        self.call(|reply| EngineMsg::ReplaceBackend { backend, reply })
            .await
    }
    pub async fn start_effect(&self, effect: EffectRef) -> ApiResult<u32> {
        self.call(|reply| EngineMsg::StartEffect { effect, reply })
            .await
    }
    pub async fn stop_effect(&self) -> ApiResult<()> {
        self.call(EngineMsg::StopEffect).await
    }
    pub async fn get_effect(&self) -> ApiResult<Option<EffectRef>> {
        self.call(EngineMsg::GetEffect).await
    }
    pub async fn set_compat_static(&self, device: DeviceId, on: bool) -> ApiResult<()> {
        self.call(|reply| EngineMsg::SetCompat { device, on, reply })
            .await
    }
    pub async fn update_effect_params(
        &self,
        params: crate::effects::EffectParams,
    ) -> ApiResult<()> {
        self.call(|reply| EngineMsg::UpdateEffect { params, reply })
            .await
    }
    pub async fn list_compat(&self) -> ApiResult<Vec<DeviceId>> {
        self.call(EngineMsg::ListCompat).await
    }
    pub async fn shutdown(&self) {
        let (r, rx) = oneshot::channel();
        if self.tx.send(EngineMsg::Shutdown(r)).await.is_ok() {
            let _ = rx.await;
        }
    }
}

struct Slot {
    id: &'static str,
    backend: Arc<Mutex<Box<dyn Backend>>>,
}

/// What needs (re)writing, resolved against the latest state at flush time.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Key {
    /// Whole device: mode, or all colors.
    Dev(DeviceId),
    Zone(DeviceId, u32),
    /// Hardware brightness.
    Hw(DeviceId),
}

impl Key {
    fn dev(&self) -> &DeviceId {
        match self {
            Key::Dev(d) | Key::Zone(d, _) | Key::Hw(d) => d,
        }
    }
}

/// Slot in the "last written" table.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum LastKey {
    Colors(DeviceId, Option<u32>),
    Mode(DeviceId),
    Hw(DeviceId),
}

#[derive(Clone, Debug, PartialEq)]
enum Payload {
    Colors(Option<u32>, ColorSpec),
    Mode(u32, ModeParams),
    Hw(u8),
}

struct Waiter {
    touched: Vec<DeviceId>,
    done: Box<dyn FnOnce(ApiResult<()>) + Send>,
}

struct Engine {
    slots: Vec<Slot>,
    /// Keeps the backend event channel open for the engine's lifetime (and seeds restarts).
    events_tx: mpsc::Sender<BackendEvent>,
    emitter: Arc<dyn Emitter>,
    lists: HashMap<&'static str, Vec<Device>>,
    devices: Vec<Device>,
    prefs: Vec<String>,
    statuses: HashMap<&'static str, BackendStatus>,
    down: HashSet<&'static str>,
    reported: HashSet<&'static str>,
    ready_waiters: Vec<Reply<()>>,
    states: HashMap<DeviceId, DeviceState>,
    global_brightness: u8,
    last: HashMap<LastKey, Payload>,
    soft_brightness: HashSet<DeviceId>,
    /// Mode we last switched each device to (falls back to its reported active mode).
    hw_mode: HashMap<DeviceId, u32>,
    conflicts: Vec<Conflict>,
    conflict_settings: ConflictSettings,
    pending: Vec<Key>,
    waiters: Vec<Waiter>,
    dirty: Vec<DeviceId>,
    /// Profile entries that matched no device yet; re-applied when devices appear.
    unmatched: Vec<ProfileDevice>,
    debounce: Option<Instant>,
    /// Where `zone_sizes.json` lives (`None`: sizes are kept in memory only).
    zone_dir: Option<PathBuf>,
    zone_sizes: ZoneSizes,
    /// Per-device options (`device_prefs.json`).
    dev_prefs: DevicePrefs,
    /// Saved sizes already attempted since the device last (re)appeared.
    resize_tried: HashSet<(DeviceId, u32, u32)>,
    /// The running software effect, if any (see `fx.rs`).
    effect: Option<fx::ActiveEffect>,
    /// The effect's layout must be rebuilt before the next frame.
    effect_stale: bool,
}

/// Start the engine actor on the current tokio runtime.
pub fn spawn(
    backends: Vec<Box<dyn Backend>>,
    prefer_backend: Vec<String>,
    emitter: Arc<dyn Emitter>,
) -> EngineHandle {
    spawn_on(
        &tokio::runtime::Handle::current(),
        backends,
        prefer_backend,
        emitter,
    )
}

/// Like [`spawn`], persisting zone sizes in `dir/zone_sizes.json`.
pub fn spawn_with_dir(
    backends: Vec<Box<dyn Backend>>,
    prefer_backend: Vec<String>,
    emitter: Arc<dyn Emitter>,
    dir: PathBuf,
) -> EngineHandle {
    spawn_on_with_dir(
        &tokio::runtime::Handle::current(),
        backends,
        prefer_backend,
        emitter,
        Some(dir),
    )
}

/// Start the engine actor on a specific runtime.
pub fn spawn_on(
    rt: &tokio::runtime::Handle,
    backends: Vec<Box<dyn Backend>>,
    prefer_backend: Vec<String>,
    emitter: Arc<dyn Emitter>,
) -> EngineHandle {
    spawn_on_with_dir(rt, backends, prefer_backend, emitter, None)
}

/// Start the engine on a specific runtime; `dir` is the config directory for zone sizes.
pub fn spawn_on_with_dir(
    rt: &tokio::runtime::Handle,
    backends: Vec<Box<dyn Backend>>,
    prefer_backend: Vec<String>,
    emitter: Arc<dyn Emitter>,
    dir: Option<PathBuf>,
) -> EngineHandle {
    let (tx, rx) = mpsc::channel(256);
    let (ev_tx, ev_rx) = mpsc::channel(64);
    let slots: Vec<Slot> = backends
        .into_iter()
        .map(|b| Slot {
            id: b.id(),
            backend: Arc::new(Mutex::new(b)),
        })
        .collect();
    // Backends start concurrently so a slow one never delays the others or the actor.
    for s in &slots {
        let backend = s.backend.clone();
        let id = s.id;
        let events = ev_tx.clone();
        rt.spawn(async move {
            let mut b = backend.lock().await;
            if let Err(e) = b.start(events.clone()).await {
                tracing::warn!("backend {id} failed to start: {e}");
                let _ = events
                    .send(BackendEvent::Status(
                        id,
                        BackendStatus::Unavailable {
                            reason: e.to_string(),
                            hint: None,
                        },
                    ))
                    .await;
            }
        });
    }
    let statuses = slots
        .iter()
        .map(|s| (s.id, BackendStatus::Connecting))
        .collect();
    let down = slots.iter().map(|s| s.id).collect();
    let engine = Engine {
        slots,
        events_tx: ev_tx,
        emitter,
        lists: HashMap::new(),
        devices: vec![],
        prefs: prefer_backend,
        statuses,
        down,
        reported: HashSet::new(),
        ready_waiters: vec![],
        states: HashMap::new(),
        global_brightness: 100,
        last: HashMap::new(),
        soft_brightness: HashSet::new(),
        hw_mode: HashMap::new(),
        conflicts: vec![],
        conflict_settings: ConflictSettings::default(),
        pending: vec![],
        waiters: vec![],
        dirty: vec![],
        unmatched: vec![],
        debounce: None,
        zone_sizes: dir.as_deref().map(zones::load).unwrap_or_default(),
        dev_prefs: dir.as_deref().map(prefs::load).unwrap_or_default(),
        zone_dir: dir,
        resize_tried: HashSet::new(),
        effect: None,
        effect_stale: false,
    };
    rt.spawn(engine.run(rx, ev_rx));
    EngineHandle { tx }
}

fn not_found_dev(id: &DeviceId) -> ApiError {
    ApiError::new("not_found", format!("device not found: {id}"))
}

fn is_connected(s: &BackendStatus) -> bool {
    matches!(s, BackendStatus::Connected { .. })
}

fn has_content(st: &DeviceState) -> bool {
    !st.zones.is_empty() || st.mode.is_some()
}

impl Engine {
    async fn run(
        mut self,
        mut rx: mpsc::Receiver<EngineMsg>,
        mut ev_rx: mpsc::Receiver<BackendEvent>,
    ) {
        let mut shutdown: Option<oneshot::Sender<()>> = None;
        loop {
            let deadline = self.debounce;
            let timer = async move {
                match deadline {
                    Some(d) => tokio::time::sleep_until(d).await,
                    None => std::future::pending().await,
                }
            };
            // Armed only while an effect has a frame due; otherwise it never fires.
            let tick_at = self.effect.as_ref().and_then(|e| e.next_tick);
            let tick = async move {
                match tick_at {
                    Some(d) => tokio::time::sleep_until(d).await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                m = rx.recv() => match m {
                    Some(m) => { if let Some(s) = self.handle(m).await { shutdown = Some(s); } }
                    None => break,
                },
                Some(e) = ev_rx.recv() => self.on_backend_event(e).await,
                _ = timer => self.emit_devices(),
                _ = tick => self.effect_tick().await,
            }
            // Fold everything already queued into state before touching hardware.
            if shutdown.is_none() {
                while let Ok(m) = rx.try_recv() {
                    if let Some(s) = self.handle(m).await {
                        shutdown = Some(s);
                        break;
                    }
                }
            }
            while let Ok(e) = ev_rx.try_recv() {
                self.on_backend_event(e).await;
            }
            self.flush().await;
            if let Some(done) = shutdown.take() {
                self.stop_backends().await;
                let _ = done.send(());
                break;
            }
        }
    }

    async fn stop_backends(&mut self) {
        for s in &self.slots {
            if let Ok(mut b) = timeout(LOCK_TIMEOUT, s.backend.lock()).await {
                let _ = timeout(LOCK_TIMEOUT, b.stop()).await;
            }
        }
    }

    // ---- message handling -------------------------------------------------------------

    /// Returns a shutdown acknowledgement channel when asked to stop.
    async fn handle(&mut self, msg: EngineMsg) -> Option<oneshot::Sender<()>> {
        match msg {
            EngineMsg::ListDevices(r) => {
                let _ = r.send(Ok(self.devices.clone()));
            }
            EngineMsg::Rescan(r) => {
                let res = self.rescan().await;
                let _ = r.send(res);
            }
            EngineMsg::BackendStatus(r) => {
                let v = self
                    .slots
                    .iter()
                    .map(|s| {
                        let st = self
                            .statuses
                            .get(s.id)
                            .cloned()
                            .unwrap_or(BackendStatus::Connecting);
                        (s.id.to_string(), st)
                    })
                    .collect();
                let _ = r.send(Ok(v));
            }
            EngineMsg::SetColor {
                target,
                color,
                reply,
            } => {
                let res = self.set_color(&target, color);
                if let Ok(t) = &res {
                    self.release(t);
                }
                self.finish(res, reply);
            }
            EngineMsg::SetLedColors {
                device,
                zone,
                colors,
                reply,
            } => {
                let res = self.set_led_colors(&device, zone, colors);
                if let Ok(t) = &res {
                    self.release(t);
                }
                self.finish(res, reply);
            }
            EngineMsg::SetBrightness {
                target,
                value,
                reply,
            } => {
                if value == 0 && matches!(target, Target::All) && self.effect.is_some() {
                    // All off ends the effect now: no ticker, no further frames.
                    let old = self.effect.take();
                    self.finish_stop(old, &[]).await;
                    self.emit_effect();
                }
                let res = self.set_brightness(&target, value);
                self.mark_effect_stale();
                self.finish(res, reply);
            }
            EngineMsg::SetMode {
                device,
                mode,
                params,
                reply,
            } => {
                let res = self.set_mode(&device, mode, params);
                if let Ok(t) = &res {
                    self.release(t);
                }
                self.finish(res, reply);
            }
            EngineMsg::ResizeZone {
                device,
                zone,
                size,
                reply,
            } => {
                let res = self.resize_zone(&device, zone, size).await;
                let _ = reply.send(res);
            }
            EngineMsg::GetState(r) => {
                let _ = r.send(Ok(self.states.clone()));
            }
            EngineMsg::ApplyProfile { profile, reply } => {
                let old = self.effect.take();
                let (mut report, touched) = self.apply_profile(&profile);
                self.finish_stop(old, &touched).await;
                if let Some(er) = &profile.effect {
                    match self.start_effect(er).await {
                        Ok(n) => report.applied = report.applied.max(n),
                        Err(e) => tracing::warn!("scene effect '{}' not started: {e}", er.id),
                    }
                }
                self.emit_effect();
                let name = profile.name.clone();
                let emitter = self.emitter.clone();
                self.waiters.push(Waiter {
                    touched,
                    done: Box::new(move |_| {
                        emitter.emit(EngineEvent::ProfileApplied(ProfileAppliedEvent {
                            name,
                            report: report.clone(),
                        }));
                        let _ = reply.send(Ok(report));
                    }),
                });
            }
            EngineMsg::Capture { name, reply } => {
                let _ = reply.send(self.capture(&name));
            }
            EngineMsg::SetPrefs { prefer, reply } => {
                self.prefs = prefer;
                self.recompute();
                let _ = reply.send(Ok(()));
            }
            EngineMsg::WaitReady(r) => {
                if self.is_ready() {
                    let _ = r.send(Ok(()));
                } else {
                    self.ready_waiters.push(r);
                }
            }
            EngineMsg::SetConflicts {
                conflicts,
                settings,
                reply,
            } => {
                self.set_conflicts(conflicts, settings);
                let _ = reply.send(Ok(()));
            }
            EngineMsg::Reapply { devices, reply } => {
                for id in devices {
                    let Some(dev) = self.devices.iter().find(|d| d.id == id).cloned() else {
                        continue;
                    };
                    self.invalidate_device(&id);
                    if self.states.get(&id).is_some_and(has_content) {
                        let hw = self.hw_effective(&dev);
                        self.mark(Key::Dev(id.clone()));
                        if hw {
                            self.mark(Key::Hw(id));
                        }
                    }
                }
                let _ = reply.send(Ok(()));
            }
            EngineMsg::Excluded(r) => {
                let v = self
                    .devices
                    .iter()
                    .filter(|d| self.yielded(d))
                    .map(|d| d.id.clone())
                    .collect();
                let _ = r.send(Ok(v));
            }
            EngineMsg::ReplaceBackend { backend, reply } => {
                let id = backend.id();
                let Some(slot) = self.slots.iter().find(|s| s.id == id) else {
                    let _ = reply.send(Ok(()));
                    return None;
                };
                let slot = slot.backend.clone();
                let events = self.events_tx.clone();
                self.statuses.insert(id, BackendStatus::Connecting);
                self.down.insert(id);
                // Off the actor: stopping can wait on the old backend's lock.
                tokio::spawn(async move {
                    let mut g = slot.lock().await;
                    g.stop().await;
                    *g = backend;
                    let res = g.start(events.clone()).await;
                    if let Err(e) = &res {
                        let _ = events
                            .send(BackendEvent::Status(
                                id,
                                BackendStatus::Unavailable {
                                    reason: e.to_string(),
                                    hint: None,
                                },
                            ))
                            .await;
                    }
                    let _ = reply.send(res.map_err(ApiError::from));
                });
            }
            EngineMsg::StartEffect { effect, reply } => {
                let res = self.start_effect(&effect).await;
                self.emit_effect();
                let _ = reply.send(res);
            }
            EngineMsg::StopEffect(r) => {
                let old = self.effect.take();
                self.finish_stop(old, &[]).await;
                self.emit_effect();
                let _ = r.send(Ok(()));
            }
            EngineMsg::GetEffect(r) => {
                let _ = r.send(Ok(self.effect.as_ref().map(|e| e.eref.clone())));
            }
            EngineMsg::SetCompat { device, on, reply } => {
                let res = self.set_compat(&device, on);
                let _ = reply.send(res);
            }
            EngineMsg::UpdateEffect { params, reply } => {
                let res = self.update_effect(params).await;
                self.emit_effect();
                let _ = reply.send(res);
            }
            EngineMsg::ListCompat(r) => {
                let _ = r.send(Ok(self.dev_prefs.compat_ids()));
            }
            EngineMsg::Shutdown(done) => return Some(done),
        }
        None
    }

    fn finish(&mut self, res: ApiResult<Vec<DeviceId>>, reply: Reply<()>) {
        match res {
            Ok(touched) => self.waiters.push(Waiter {
                touched,
                done: Box::new(move |r| {
                    let _ = reply.send(r);
                }),
            }),
            Err(e) => {
                let _ = reply.send(Err(e));
            }
        }
    }

    fn device(&self, id: &DeviceId) -> ApiResult<&Device> {
        self.devices
            .iter()
            .find(|d| &d.id == id)
            .ok_or_else(|| not_found_dev(id))
    }

    /// Resolve a target into `(device, zone)` pairs.
    fn resolve(&self, target: &Target) -> ApiResult<Vec<(DeviceId, Option<u32>)>> {
        match target {
            Target::All => Ok(self.devices.iter().map(|d| (d.id.clone(), None)).collect()),
            Target::Device(id) => {
                self.device(id)?;
                Ok(vec![(id.clone(), None)])
            }
            Target::Zone(id, z) => {
                let d = self.device(id)?;
                if !d.zones.iter().any(|x| x.id == *z) {
                    return Err(ApiError::new(
                        "not_found",
                        format!("zone {z} not found on {id}"),
                    ));
                }
                Ok(vec![(id.clone(), Some(*z))])
            }
        }
    }

    fn state_mut(&mut self, id: &DeviceId) -> &mut DeviceState {
        let gb = self.global_brightness;
        self.states
            .entry(id.clone())
            .or_insert_with(|| DeviceState {
                mode: None,
                mode_params: None,
                brightness: gb,
                zones: vec![],
            })
    }

    fn hw_effective(&self, dev: &Device) -> bool {
        dev.caps.hw_brightness && !self.soft_brightness.contains(&dev.id)
    }

    fn mark_dirty(&mut self, id: &DeviceId) {
        if !self.dirty.contains(id) {
            self.dirty.push(id.clone());
        }
    }

    /// Queue a write, collapsing it with anything already queued for the same target.
    fn mark(&mut self, key: Key) {
        match &key {
            Key::Dev(d) => self.pending.retain(|k| match k {
                Key::Zone(x, _) | Key::Dev(x) => x != d,
                Key::Hw(_) => true,
            }),
            Key::Zone(d, z) => {
                if self.pending.contains(&Key::Dev(d.clone())) {
                    return;
                }
                self.pending
                    .retain(|k| !matches!(k, Key::Zone(x, y) if x == d && y == z));
            }
            Key::Hw(_) => self.pending.retain(|k| k != &key),
        }
        self.pending.push(key);
    }

    fn set_zone_color(st: &mut DeviceState, zone: u32, color: ColorSpec) {
        match st.zones.iter_mut().find(|z| z.zone == zone) {
            Some(z) => z.color = color,
            None => st.zones.push(ZoneState { zone, color }),
        }
    }

    fn set_color(&mut self, target: &Target, color: Color) -> ApiResult<Vec<DeviceId>> {
        let targets = self.resolve(target)?;
        let mut touched = vec![];
        for (id, zone) in targets {
            let zones: Vec<u32> = self.device(&id)?.zones.iter().map(|z| z.id).collect();
            let st = self.state_mut(&id);
            let before = st.clone();
            st.mode = None;
            st.mode_params = None;
            match zone {
                Some(z) => Self::set_zone_color(st, z, ColorSpec::Solid(color)),
                None if zones.is_empty() => Self::set_zone_color(st, 0, ColorSpec::Solid(color)),
                None => {
                    for z in zones {
                        Self::set_zone_color(st, z, ColorSpec::Solid(color));
                    }
                }
            }
            if *st != before {
                self.mark_dirty(&id);
            }
            self.mark(match zone {
                Some(z) => Key::Zone(id.clone(), z),
                None => Key::Dev(id.clone()),
            });
            touched.push(id);
        }
        Ok(touched)
    }

    fn set_led_colors(
        &mut self,
        device: &DeviceId,
        zone: Option<u32>,
        colors: Vec<Color>,
    ) -> ApiResult<Vec<DeviceId>> {
        let dev = self.device(device)?.clone();
        if colors.is_empty() {
            return Err(ApiError::new("invalid_argument", "no colors given"));
        }
        let fit = |mut v: Vec<Color>, n: usize| {
            v.resize(n, Color::BLACK);
            v
        };
        let st = self.state_mut(device);
        let before = st.clone();
        st.mode = None;
        st.mode_params = None;
        match zone {
            Some(z) => {
                let zd = dev.zones.iter().find(|x| x.id == z).ok_or_else(|| {
                    ApiError::new("not_found", format!("zone {z} not found on {device}"))
                })?;
                let n = zd.leds.len();
                Self::set_zone_color(st, z, ColorSpec::PerLed(fit(colors, n)));
            }
            None => {
                let mut offset = 0;
                for z in &dev.zones {
                    let n = z.leds.len();
                    let slice: Vec<Color> = colors.iter().copied().skip(offset).take(n).collect();
                    Self::set_zone_color(st, z.id, ColorSpec::PerLed(fit(slice, n)));
                    offset += n;
                }
            }
        }
        if *st != before {
            self.mark_dirty(device);
        }
        self.mark(match zone {
            Some(z) => Key::Zone(device.clone(), z),
            None => Key::Dev(device.clone()),
        });
        Ok(vec![device.clone()])
    }

    fn set_brightness(&mut self, target: &Target, value: u8) -> ApiResult<Vec<DeviceId>> {
        let value = value.min(100);
        let targets = self.resolve(target)?;
        if matches!(target, Target::All) {
            self.global_brightness = value;
        }
        let mut touched = vec![];
        for (id, _) in targets {
            let hw = self.hw_effective(self.device(&id)?);
            let st = self.state_mut(&id);
            if st.brightness != value {
                st.brightness = value;
                self.mark_dirty(&id);
            }
            self.mark(if hw {
                Key::Hw(id.clone())
            } else {
                Key::Dev(id.clone())
            });
            touched.push(id);
        }
        Ok(touched)
    }

    fn set_mode(
        &mut self,
        device: &DeviceId,
        mode: u32,
        params: ModeParams,
    ) -> ApiResult<Vec<DeviceId>> {
        let dev = self.device(device)?;
        if !dev.modes.iter().any(|m| m.index == mode) {
            return Err(ApiError::new(
                "invalid_argument",
                format!("mode {mode} not found on {device}"),
            ));
        }
        let st = self.state_mut(device);
        let before = st.clone();
        st.mode = Some(mode);
        st.mode_params = Some(params);
        if *st != before {
            self.mark_dirty(device);
        }
        self.mark(Key::Dev(device.clone()));
        Ok(vec![device.clone()])
    }

    // ---- profiles ----------------------------------------------------------------------

    fn capture(&self, name: &str) -> ApiResult<Profile> {
        let name = profiles::validate_name(name)?;
        let now = now_rfc3339();
        let devices = self
            .devices
            .iter()
            .filter_map(|d| {
                let st = self.states.get(&d.id)?;
                has_content(st).then(|| ProfileDevice {
                    match_key: profiles::key_for(d),
                    state: st.clone(),
                })
            })
            .collect();
        Ok(Profile {
            schema: profiles::SCHEMA,
            name,
            created: now.clone(),
            modified: now,
            global_brightness: self.global_brightness,
            devices,
            effect: self.effect.as_ref().map(|e| e.eref.clone()),
        })
    }

    /// Install one saved device state onto a live device and queue its writes.
    fn apply_device_state(&mut self, dev: &Device, pd: &ProfileDevice) {
        let mut st = pd.state.clone();
        st.brightness = st.brightness.min(100);
        if let Some(m) = st.mode {
            if !dev.modes.iter().any(|x| x.index == m) {
                st.mode = None;
                st.mode_params = None;
            }
        }
        st.zones
            .retain(|z| dev.zones.iter().any(|x| x.id == z.zone));
        let hw = self.hw_effective(dev);
        self.states.insert(dev.id.clone(), st);
        self.mark_dirty(&dev.id);
        self.mark(Key::Dev(dev.id.clone()));
        if hw {
            self.mark(Key::Hw(dev.id.clone()));
        }
    }

    fn apply_profile(&mut self, profile: &Profile) -> (ApplyReport, Vec<DeviceId>) {
        self.global_brightness = profile.global_brightness.min(100);
        let keys: Vec<&MatchKey> = profile.devices.iter().map(|p| &p.match_key).collect();
        let matches = profiles::rematch(&keys, &self.devices);
        let mut touched = vec![];
        let mut missing = vec![];
        self.unmatched.clear();
        for (pd, m) in profile.devices.iter().zip(matches) {
            match m {
                Some(i) => {
                    let dev = self.devices[i].clone();
                    self.apply_device_state(&dev, pd);
                    touched.push(dev.id);
                }
                None => {
                    missing.push(pd.match_key.clone());
                    self.unmatched.push(pd.clone());
                }
            }
        }
        (
            ApplyReport {
                applied: touched.len() as u32,
                missing,
            },
            touched,
        )
    }

    /// Devices appeared: restore their saved state or pending profile entries.
    fn on_new_devices(&mut self, added: &[DeviceId]) {
        let new_devs: Vec<Device> = self
            .devices
            .iter()
            .filter(|d| added.contains(&d.id))
            .cloned()
            .collect();
        for d in &new_devs {
            self.invalidate_device(&d.id);
            if self.states.get(&d.id).is_some_and(has_content) {
                let hw = self.hw_effective(d);
                self.mark(Key::Dev(d.id.clone()));
                if hw {
                    self.mark(Key::Hw(d.id.clone()));
                }
            }
        }
        if self.unmatched.is_empty() {
            return;
        }
        let pending = std::mem::take(&mut self.unmatched);
        let keys: Vec<&MatchKey> = pending.iter().map(|p| &p.match_key).collect();
        let matches = profiles::rematch(&keys, &new_devs);
        for (pd, m) in pending.into_iter().zip(matches) {
            match m {
                Some(i) => self.apply_device_state(&new_devs[i], &pd),
                None => self.unmatched.push(pd),
            }
        }
    }

    fn yielded(&self, dev: &Device) -> bool {
        conflicts::should_yield(dev, &self.conflict_settings, &self.conflicts)
    }

    /// New conflict list: devices that stop being yielded get their known state back.
    fn set_conflicts(&mut self, list: Vec<Conflict>, settings: ConflictSettings) {
        let before: HashSet<DeviceId> = self
            .devices
            .iter()
            .filter(|d| self.yielded(d))
            .map(|d| d.id.clone())
            .collect();
        self.conflicts = list;
        self.conflict_settings = settings;
        self.mark_effect_stale();
        let resumed: Vec<Device> = self
            .devices
            .iter()
            .filter(|d| before.contains(&d.id) && !self.yielded(d))
            .cloned()
            .collect();
        for d in resumed {
            self.invalidate_device(&d.id);
            if self.states.get(&d.id).is_some_and(has_content) {
                let hw = self.hw_effective(&d);
                self.mark(Key::Dev(d.id.clone()));
                if hw {
                    self.mark(Key::Hw(d.id.clone()));
                }
            }
        }
    }

    fn invalidate_device(&mut self, id: &DeviceId) {
        self.hw_mode.remove(id);
        self.resize_tried.retain(|(d, _, _)| d != id);
        self.last.retain(|k, _| match k {
            LastKey::Colors(d, _) | LastKey::Mode(d) | LastKey::Hw(d) => d != id,
        });
    }

    // ---- device options ----------------------------------------------------------------

    fn save_prefs(&self) {
        if let Some(dir) = &self.zone_dir {
            if let Err(e) = prefs::save(dir, &self.dev_prefs) {
                tracing::warn!("could not save device prefs: {e}");
            }
        }
    }

    /// Known devices that need compatibility mode get it once, unless the user chose.
    fn seed_prefs(&mut self) {
        if self.dev_prefs.seed(&self.devices) {
            self.save_prefs();
        }
    }

    fn set_compat(&mut self, id: &DeviceId, on: bool) -> ApiResult<()> {
        self.device(id)?;
        self.dev_prefs.set_compat_static(id, on);
        self.save_prefs();
        self.compat_changed();
        Ok(())
    }

    // ---- zone sizes --------------------------------------------------------------------

    fn slot_id(&self, backend: &str) -> Option<&'static str> {
        self.slots.iter().map(|s| s.id).find(|b| *b == backend)
    }

    /// Ask the owning backend to resize one zone.
    async fn backend_resize(
        slots: &[Slot],
        dev: &Device,
        zone: u32,
        size: u32,
    ) -> Result<(), BackendError> {
        let slot = slots
            .iter()
            .find(|s| s.id == dev.backend)
            .ok_or(BackendError::NotConnected)?;
        let guard = timeout(LOCK_TIMEOUT, slot.backend.lock())
            .await
            .map_err(|_| BackendError::NotConnected)?;
        match timeout(RESIZE_TIMEOUT, guard.resize_zone(&dev.id, zone, size)).await {
            Ok(r) => r,
            Err(_) => Err(BackendError::Io("resize timed out".into())),
        }
    }

    /// Write black to every LED of a zone (best effort).
    async fn backend_blank(slots: &[Slot], dev: &Device, zone: u32, len: usize) {
        let Some(slot) = slots.iter().find(|s| s.id == dev.backend) else {
            return;
        };
        let Ok(guard) = timeout(LOCK_TIMEOUT, slot.backend.lock()).await else {
            return;
        };
        let black = ColorSpec::PerLed(vec![Color::BLACK; len]);
        match timeout(WRITE_TIMEOUT, guard.set_colors(&dev.id, Some(zone), &black)).await {
            Ok(Ok(())) => {}
            Ok(Err(e)) => tracing::debug!("blanking zone {zone} of {} failed: {e}", dev.id),
            Err(_) => tracing::debug!("blanking zone {zone} of {} timed out", dev.id),
        }
    }

    /// After a size change the device's LED layout differs: rewrite what we know of it.
    fn after_resize(&mut self, id: &DeviceId, zone: u32, size: u32) {
        self.invalidate_device(id);
        self.resize_tried.insert((id.clone(), zone, size));
        if self.states.get(id).is_some_and(has_content) {
            self.mark(Key::Dev(id.clone()));
        }
    }

    async fn resize_zone(&mut self, id: &DeviceId, zone: u32, size: u32) -> ApiResult<Device> {
        let dev = self.device(id)?.clone();
        let z =
            dev.zones.iter().find(|z| z.id == zone).ok_or_else(|| {
                ApiError::new("not_found", format!("zone {zone} not found on {id}"))
            })?;
        let Some((min, max)) = z.resizable else {
            return Err(ApiError::new(
                "invalid_argument",
                format!("zone '{}' cannot be resized", z.name),
            ));
        };
        if size < min || size > max {
            return Err(ApiError::new(
                "invalid_argument",
                format!("size {size} is outside {min}..={max}"),
            ));
        }
        let old_len = z.leds.len();
        if old_len as u32 != size {
            // Shrinking: LEDs beyond the new size would keep their last color, so turn the
            // whole zone off at its old size first.
            if (size as usize) < old_len && !self.yielded(&dev) {
                Self::backend_blank(&self.slots, &dev, zone, old_len).await;
            }
            Self::backend_resize(&self.slots, &dev, zone, size).await?;
        }
        self.zone_sizes.set(id, zone, size);
        if let Some(dir) = &self.zone_dir {
            if let Err(e) = zones::save(dir, &self.zone_sizes) {
                tracing::warn!("could not save zone sizes: {e}");
            }
        }
        if let Some(b) = self.slot_id(&dev.backend) {
            self.refresh_backend(b).await;
        }
        self.after_resize(id, zone, size);
        self.device(id).cloned()
    }

    /// Re-apply saved sizes to devices whose zones differ (new device, reconnect, reset).
    /// Runs before any color write so colors land on the right LED count.
    async fn apply_saved_sizes(&mut self) {
        let mut todo = vec![];
        let mut clamped = vec![];
        for d in &self.devices {
            if !d.available || self.yielded(d) {
                continue;
            }
            let saved = self.zone_sizes.for_device(&d.id);
            // Zones larger than their allowed maximum (a cap reported by the backend) shrink
            // even without a saved size.
            let oversize = d.zones.iter().filter_map(|z| {
                let (_, max) = z.resizable?;
                (z.leds.len() as u32 > max && !saved.iter().any(|(i, _)| *i == z.id))
                    .then_some((z.id, max))
            });
            let wanted: Vec<(u32, u32)> = saved.iter().copied().chain(oversize).collect();
            for (zone, size) in wanted {
                let Some(z) = d.zones.iter().find(|z| z.id == zone) else {
                    continue;
                };
                let Some((min, max)) = z.resizable else {
                    continue;
                };
                let target = zones::clamp_saved_size(size, min, max);
                if target != size {
                    tracing::info!(
                        "{} zone {}: saved size {size} clamped to {target} (allowed {min}..={max})",
                        d.id,
                        z.name
                    );
                    clamped.push((d.id.clone(), zone, target));
                }
                if z.leds.len() as u32 == target {
                    continue;
                }
                if self.resize_tried.contains(&(d.id.clone(), zone, target)) {
                    continue;
                }
                todo.push((d.clone(), zone, target));
            }
        }
        if !clamped.is_empty() {
            for (id, zone, size) in &clamped {
                self.zone_sizes.set(id, *zone, *size);
            }
            if let Some(dir) = &self.zone_dir {
                if let Err(e) = zones::save(dir, &self.zone_sizes) {
                    tracing::warn!("could not save zone sizes: {e}");
                }
            }
        }
        let mut backends: Vec<&'static str> = vec![];
        let mut done = vec![];
        for (d, zone, size) in todo {
            if let Err(e) = Self::backend_resize(&self.slots, &d, zone, size).await {
                tracing::warn!("restoring size of {} zone {zone} failed: {e}", d.id);
                self.resize_tried.insert((d.id.clone(), zone, size));
                continue;
            }
            if let Some(b) = self.slot_id(&d.backend) {
                if !backends.contains(&b) {
                    backends.push(b);
                }
            }
            done.push((d.id, zone, size));
        }
        for b in backends {
            self.refresh_backend(b).await;
        }
        for (id, zone, size) in done {
            self.after_resize(&id, zone, size);
        }
    }

    // ---- devices & backends ------------------------------------------------------------

    fn is_ready(&self) -> bool {
        self.slots.iter().all(|s| self.reported.contains(s.id))
    }

    fn check_ready(&mut self) {
        if self.is_ready() {
            for w in self.ready_waiters.drain(..) {
                let _ = w.send(Ok(()));
            }
        }
    }

    fn emit_devices(&mut self) {
        self.debounce = None;
        self.emitter
            .emit(EngineEvent::DevicesChanged(self.devices.clone()));
    }

    /// Re-read one backend's device list.
    async fn refresh_backend(&mut self, id: &'static str) {
        let Some(slot) = self.slots.iter().find(|s| s.id == id) else {
            return;
        };
        let Ok(guard) = timeout(LOCK_TIMEOUT, slot.backend.lock()).await else {
            return;
        };
        let list = match timeout(LOCK_TIMEOUT, guard.devices()).await {
            Ok(Ok(v)) => v,
            Ok(Err(e)) => {
                tracing::debug!("devices() of {id} failed: {e}");
                vec![]
            }
            Err(_) => return,
        };
        drop(guard);
        self.lists.insert(id, list);
        self.recompute();
    }

    /// Re-merge lists; queue events and restore state for changes.
    fn recompute(&mut self) {
        let lists: Vec<Vec<Device>> = self
            .slots
            .iter()
            .map(|s| self.lists.get(s.id).cloned().unwrap_or_default())
            .collect();
        let mut merged = registry::merge(&lists, &self.prefs);
        for d in &mut merged {
            if self.down.contains(d.backend.as_str()) {
                d.available = false;
            }
        }
        let old = std::mem::take(&mut self.devices);
        let mut structural = old.len() != merged.len();
        let mut flips = vec![];
        let mut added = vec![];
        for d in &merged {
            match old.iter().find(|o| o.id == d.id) {
                None => {
                    structural = true;
                    added.push(d.id.clone());
                }
                Some(o) => {
                    if o.available != d.available {
                        flips.push((d.id.clone(), d.available));
                    }
                    let mut o2 = o.clone();
                    o2.available = d.available;
                    if o2 != *d {
                        structural = true;
                    }
                }
            }
        }
        if !structural {
            // Same ids and contents: also catches reordering.
            structural = old.iter().zip(&merged).any(|(a, b)| a.id != b.id);
        }
        self.devices = merged;
        self.mark_effect_stale();
        if !added.is_empty() {
            self.on_new_devices(&added);
        }
        for (id, available) in flips {
            self.emitter
                .emit(EngineEvent::Availability(AvailabilityEvent {
                    id,
                    available,
                }));
        }
        if structural {
            self.debounce = Some(Instant::now() + DEBOUNCE);
        }
    }

    async fn rescan(&mut self) -> ApiResult<()> {
        let mut any_ok = self.slots.is_empty();
        let mut first_err: Option<ApiError> = None;
        for i in 0..self.slots.len() {
            let backend = self.slots[i].backend.clone();
            let id = self.slots[i].id;
            let res = match timeout(LOCK_TIMEOUT, backend.lock()).await {
                Ok(mut g) => match timeout(RESCAN_TIMEOUT, g.rescan()).await {
                    Ok(r) => r.map_err(ApiError::from),
                    Err(_) => Err(ApiError::new("io", "rescan timed out")),
                },
                // Still starting: its first DevicesChanged is on the way.
                Err(_) => Ok(()),
            };
            match res {
                Ok(()) => {
                    any_ok = true;
                    self.refresh_backend(id).await;
                }
                Err(e) => {
                    first_err.get_or_insert(e);
                }
            }
        }
        if any_ok {
            Ok(())
        } else {
            Err(first_err.unwrap_or_else(|| ApiError::new("io", "rescan failed")))
        }
    }

    async fn on_backend_event(&mut self, ev: BackendEvent) {
        match ev {
            BackendEvent::DevicesChanged(b) => {
                self.refresh_backend(b).await;
                self.reported.insert(b);
                self.check_ready();
            }
            BackendEvent::Status(b, status) => {
                self.statuses.insert(b, status.clone());
                self.emitter
                    .emit(EngineEvent::BackendStatus(BackendStatusEvent {
                        backend: b.to_string(),
                        status: status.clone(),
                    }));
                if is_connected(&status) {
                    let was_down = self.down.remove(b);
                    if was_down {
                        self.resync_backend(b);
                    }
                    self.refresh_backend(b).await;
                    self.reported.insert(b);
                    self.check_ready();
                } else {
                    self.down.insert(b);
                    if !matches!(status, BackendStatus::Connecting) {
                        self.reported.insert(b);
                    }
                    self.recompute();
                    self.check_ready();
                }
            }
            BackendEvent::Availability(id, available) => {
                for list in self.lists.values_mut() {
                    for d in list.iter_mut().filter(|d| d.id == id) {
                        d.available = available;
                    }
                }
                if available {
                    self.invalidate_device(&id);
                    if self.states.get(&id).is_some_and(has_content) {
                        self.mark(Key::Dev(id.clone()));
                    }
                }
                self.recompute();
            }
        }
    }

    /// Backend came back: hardware may have reset, so rewrite what we know.
    fn resync_backend(&mut self, b: &'static str) {
        let ids: Vec<DeviceId> = self
            .devices
            .iter()
            .filter(|d| d.backend == b)
            .map(|d| d.id.clone())
            .collect();
        for id in ids {
            self.invalidate_device(&id);
            if self.states.get(&id).is_some_and(has_content) {
                self.mark(Key::Dev(id.clone()));
            }
        }
    }

    // ---- hardware writes ---------------------------------------------------------------

    /// Brightness percentage to bake into colors for this device.
    fn color_pct(&self, dev: &Device, st: &DeviceState) -> u8 {
        if self.hw_effective(dev) {
            100
        } else {
            st.brightness
        }
    }

    fn render(&self, key: &Key) -> Vec<(LastKey, Payload)> {
        let Ok(dev) = self.device(key.dev()) else {
            return vec![];
        };
        let Some(st) = self.states.get(&dev.id) else {
            return vec![];
        };
        let pct = self.color_pct(dev, st);
        match key {
            Key::Hw(id) => vec![(LastKey::Hw(id.clone()), Payload::Hw(st.brightness))],
            Key::Zone(id, z) => {
                if st.mode.is_some() {
                    return vec![];
                }
                render::zone_spec(st, *z)
                    .map(|s| {
                        (
                            LastKey::Colors(id.clone(), Some(*z)),
                            Payload::Colors(Some(*z), render::scale_spec(&s, pct)),
                        )
                    })
                    .into_iter()
                    .collect()
            }
            Key::Dev(id) => {
                if let Some(mode) = st.mode {
                    let params = st.mode_params.clone().unwrap_or(ModeParams {
                        speed: None,
                        brightness: None,
                        direction: None,
                        colors: vec![],
                    });
                    return vec![(
                        LastKey::Mode(id.clone()),
                        Payload::Mode(mode, render::scale_params(&params, pct)),
                    )];
                }
                if let Some(spec) = render::device_spec(dev, st) {
                    return vec![(
                        LastKey::Colors(id.clone(), None),
                        Payload::Colors(None, render::scale_spec(&spec, pct)),
                    )];
                }
                // Partially colored device: only write the zones we know about.
                dev.zones
                    .iter()
                    .filter_map(|z| {
                        render::zone_spec(st, z.id).map(|s| {
                            (
                                LastKey::Colors(id.clone(), Some(z.id)),
                                Payload::Colors(Some(z.id), render::scale_spec(&s, pct)),
                            )
                        })
                    })
                    .collect()
            }
        }
    }

    /// If the device sits in an "Off" mode, the Direct/Static mode to switch to before coloring.
    fn direct_switch(&self, dev: &Device) -> Option<u32> {
        let cur = self.hw_mode.get(&dev.id).copied().or(dev.active_mode)?;
        let m = dev.modes.iter().find(|m| m.index == cur)?;
        let n = m.name.to_ascii_lowercase();
        if !(n == "off" || n == "disabled" || n == "none") {
            return None;
        }
        ["direct", "static"].iter().find_map(|want| {
            dev.modes
                .iter()
                .find(|m| m.name.eq_ignore_ascii_case(want))
                .map(|m| m.index)
        })
    }

    fn record_written(&mut self, id: &DeviceId, lk: LastKey, pl: Payload) {
        match &lk {
            LastKey::Colors(_, None) => self.last.retain(|k, _| match k {
                LastKey::Colors(d, _) | LastKey::Mode(d) => d != id,
                LastKey::Hw(_) => true,
            }),
            LastKey::Colors(_, Some(_)) => self.last.retain(|k, _| match k {
                LastKey::Colors(d, None) | LastKey::Mode(d) => d != id,
                _ => true,
            }),
            LastKey::Mode(_) => self.last.retain(|k, _| match k {
                LastKey::Colors(d, _) => d != id,
                _ => true,
            }),
            LastKey::Hw(_) => {}
        }
        self.last.insert(lk, pl);
    }

    async fn flush(&mut self) {
        self.seed_prefs();
        self.apply_saved_sizes().await;
        let waiters = std::mem::take(&mut self.waiters);
        let mut errors: HashMap<DeviceId, ApiError> = HashMap::new();
        loop {
            let pend = std::mem::take(&mut self.pending);
            if pend.is_empty() {
                break;
            }
            for key in pend {
                let Ok(dev) = self.device(key.dev()).cloned() else {
                    continue;
                };
                if self.yielded(&dev) {
                    continue;
                }
                // The effect owns this device's colors while it runs.
                if self.effect_owns(&dev.id) && !matches!(key, Key::Hw(_)) {
                    continue;
                }
                for (lk, pl) in self.render(&key) {
                    if self.last.get(&lk) == Some(&pl) {
                        continue;
                    }
                    if matches!(pl, Payload::Colors(..)) {
                        if let Some(sw) = self.direct_switch(&dev) {
                            let empty = ModeParams {
                                speed: None,
                                brightness: None,
                                direction: None,
                                colors: vec![],
                            };
                            match write(&self.slots, &dev, &Payload::Mode(sw, empty)).await {
                                Ok(()) => {
                                    self.hw_mode.insert(dev.id.clone(), sw);
                                }
                                Err(e) => tracing::warn!("switch {} to direct failed: {e}", dev.id),
                            }
                        }
                    }
                    match write(&self.slots, &dev, &pl).await {
                        Ok(()) => {
                            if let Payload::Mode(m, _) = &pl {
                                self.hw_mode.insert(dev.id.clone(), *m);
                            }
                            self.record_written(&dev.id, lk, pl)
                        }
                        Err(BackendError::Unsupported) if matches!(pl, Payload::Hw(_)) => {
                            // Hardware cannot dim itself: fall back to scaling colors.
                            self.soft_brightness.insert(dev.id.clone());
                            self.mark(Key::Dev(dev.id.clone()));
                        }
                        Err(e) => {
                            tracing::warn!("write to {} failed: {e}", dev.id);
                            self.last.remove(&lk);
                            errors.entry(dev.id.clone()).or_insert_with(|| e.into());
                        }
                    }
                }
            }
        }
        for w in waiters {
            let mut touched = w.touched;
            touched.sort();
            touched.dedup();
            let failed: Vec<&ApiError> = touched.iter().filter_map(|d| errors.get(d)).collect();
            // A write fails only when every device it touched failed.
            let res = if !touched.is_empty() && failed.len() == touched.len() {
                Err(failed[0].clone())
            } else {
                Ok(())
            };
            (w.done)(res);
        }
        for id in std::mem::take(&mut self.dirty) {
            if let Some(st) = self.states.get(&id) {
                self.emitter
                    .emit(EngineEvent::StateChanged(StateChangedEvent {
                        id,
                        state: st.clone(),
                    }));
            }
        }
    }
}

async fn write(slots: &[Slot], dev: &Device, payload: &Payload) -> Result<(), BackendError> {
    let slot = slots
        .iter()
        .find(|s| s.id == dev.backend)
        .ok_or(BackendError::NotConnected)?;
    // A locked backend is still starting up: treat it as not connected rather than waiting.
    let guard = slot
        .backend
        .try_lock()
        .map_err(|_| BackendError::NotConnected)?;
    let fut = async {
        match payload {
            Payload::Colors(zone, spec) => guard.set_colors(&dev.id, *zone, spec).await,
            Payload::Mode(mode, params) => guard.set_mode(&dev.id, *mode, params).await,
            Payload::Hw(v) => guard.set_hw_brightness(&dev.id, *v).await,
        }
    };
    match timeout(WRITE_TIMEOUT, fut).await {
        Ok(r) => r,
        Err(_) => Err(BackendError::Io("write timed out".into())),
    }
}
