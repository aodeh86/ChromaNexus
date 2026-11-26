//! WinRT side of the Dynamic Lighting backend. Everything WinRT lives on one dedicated MTA
//! thread; the async backend talks to it over channels. The thread blocks on `recv()`, so it
//! costs nothing while idle. Author: Adel Odeh (AO).

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::{mpsc, oneshot};
use windows::core::{IInspectable, HSTRING};
use windows::Devices::Enumeration::{DeviceInformation, DeviceInformationUpdate, DeviceWatcher};
use windows::Devices::Lights::LampArray;
use windows::Foundation::Metadata::ApiInformation;
use windows::Foundation::TypedEventHandler;
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};
use windows::UI::Color as WinColor;

use super::convert::{self, ArrayData, LampData};
use crate::backend::{BackendError, BackendEvent};
use crate::model::{BackendStatus, Color, ColorSpec, Device, DeviceId, Hint};

const ID: &str = "dynlight";
type Reply = oneshot::Sender<Result<(), BackendError>>;

pub enum Cmd {
    Added {
        id: String,
        name: String,
    },
    Removed(String),
    /// Availability of one array may have changed: re-read it.
    Refresh(String),
    EnumDone,
    SetColors {
        id: String,
        zone: Option<u32>,
        spec: ColorSpec,
        reply: Reply,
    },
    Frame {
        frame: Vec<(String, Vec<Color>)>,
        reply: Reply,
    },
    Brightness {
        id: String,
        percent: u8,
        reply: Reply,
    },
    Rescan,
    Stop,
}

#[derive(Default)]
pub struct Shared {
    pub devices: Mutex<Vec<Device>>,
    pub status: Mutex<Option<BackendStatus>>,
}

struct Entry {
    array: LampArray,
    data: ArrayData,
    zone_indices: Vec<Vec<i32>>,
    all: Vec<i32>,
    token: i64,
}

fn io<E: std::fmt::Display>(e: E) -> BackendError {
    BackendError::Io(e.to_string())
}

fn win_color(c: Color) -> WinColor {
    WinColor {
        A: 255,
        R: c.r,
        G: c.g,
        B: c.b,
    }
}

fn windows_build() -> u32 {
    use winreg::enums::HKEY_LOCAL_MACHINE;
    winreg::RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion")
        .and_then(|k| k.get_value::<String, _>("CurrentBuildNumber"))
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0)
}

/// `true` when the OS can do Dynamic Lighting at all.
pub fn os_supported() -> bool {
    let api = ApiInformation::IsTypePresent(&HSTRING::from("Windows.Devices.Lights.LampArray"))
        .unwrap_or(false);
    convert::supported(windows_build(), api)
}

struct Worker {
    tx: Sender<Cmd>,
    events: mpsc::Sender<BackendEvent>,
    shared: Arc<Shared>,
    entries: BTreeMap<String, Entry>,
    enum_done: bool,
    /// A `DevicesChanged` that did not fit into the full event channel (coalesced).
    owed_devices: Cell<bool>,
    /// Latest status that did not fit into the full event channel.
    owed_status: RefCell<Option<BackendStatus>>,
}

/// How often a worker with undelivered events retries.
const OWED_RETRY: Duration = Duration::from_millis(250);

impl Worker {
    /// Never blocks: the engine actor may be awaiting this very thread, so a full channel
    /// must not stall us. Events that do not fit are coalesced and retried.
    fn emit(&self, ev: BackendEvent) {
        self.flush_owed();
        if let Err(mpsc::error::TrySendError::Full(ev)) = self.events.try_send(ev) {
            match ev {
                BackendEvent::Status(_, st) => *self.owed_status.borrow_mut() = Some(st),
                // The engine re-reads the whole list (availability included) on this event.
                BackendEvent::DevicesChanged(_) | BackendEvent::Availability(..) => {
                    self.owed_devices.set(true);
                }
            }
        }
    }

    fn has_owed(&self) -> bool {
        self.owed_devices.get() || self.owed_status.borrow().is_some()
    }

    fn flush_owed(&self) {
        let status = self.owed_status.borrow_mut().take();
        if let Some(st) = status {
            if let Err(mpsc::error::TrySendError::Full(BackendEvent::Status(_, st))) =
                self.events.try_send(BackendEvent::Status(ID, st))
            {
                *self.owed_status.borrow_mut() = Some(st);
                return;
            }
        }
        if self.owed_devices.replace(false)
            && matches!(
                self.events.try_send(BackendEvent::DevicesChanged(ID)),
                Err(mpsc::error::TrySendError::Full(_))
            )
        {
            self.owed_devices.set(true);
        }
    }

    fn set_status(&self, st: BackendStatus) {
        {
            let mut g = self.shared.status.lock().unwrap_or_else(|p| p.into_inner());
            if g.as_ref() == Some(&st) {
                return;
            }
            *g = Some(st.clone());
        }
        self.emit(BackendEvent::Status(ID, st));
    }

    fn recompute_status(&self) {
        if !self.enum_done {
            return;
        }
        let total = self.entries.len();
        let live = self.entries.values().filter(|e| e.data.available).count();
        let st = if total == 0 {
            BackendStatus::Unavailable {
                reason: "No Dynamic Lighting devices found".into(),
                hint: Some(Hint::EnableDynamicLighting),
            }
        } else if live == 0 {
            BackendStatus::Unavailable {
                reason: "Dynamic Lighting devices found, but Windows has not given this app control of them".into(),
                hint: Some(Hint::MakeAmbientController),
            }
        } else {
            BackendStatus::Connected {
                detail: format!("{total} device(s), {live} controllable"),
            }
        };
        self.set_status(st);
    }

    fn publish(&self) {
        let list: Vec<Device> = self
            .entries
            .values()
            .map(|e| convert::to_device(&e.data).0)
            .collect();
        *self
            .shared
            .devices
            .lock()
            .unwrap_or_else(|p| p.into_inner()) = list;
    }

    fn load(&self, id: &str, name: &str) -> windows::core::Result<Entry> {
        let array = LampArray::FromIdAsync(&HSTRING::from(id))?.join()?;
        let _ = array.SetIsEnabled(true);
        let count = array.LampCount()?;
        let mut lamps = Vec::with_capacity(count.max(0) as usize);
        for i in 0..count {
            let li = array.GetLampInfo(i)?;
            let p = li.Position()?;
            lamps.push(LampData {
                index: li.Index()?,
                purposes: li.Purposes()?.0,
                pos: (p.X, p.Y, p.Z),
            });
        }
        let data = ArrayData {
            id: id.to_string(),
            name: if name.is_empty() {
                "Dynamic Lighting device".into()
            } else {
                name.to_string()
            },
            vid: array.HardwareVendorId().unwrap_or(0),
            pid: array.HardwareProductId().unwrap_or(0),
            kind: array.LampArrayKind().map(|k| k.0).unwrap_or(0),
            available: array.IsAvailable().unwrap_or(false),
            lamps,
        };
        let (_, zone_indices) = convert::to_device(&data);
        let all = (0..count).collect();
        let tx = self.tx.clone();
        let key = id.to_string();
        let token = array.AvailabilityChanged(
            &TypedEventHandler::<LampArray, IInspectable>::new(move |_, _| {
                let _ = tx.send(Cmd::Refresh(key.clone()));
                Ok(())
            }),
        )?;
        Ok(Entry {
            array,
            data,
            zone_indices,
            all,
            token,
        })
    }

    fn remove_entry(&mut self, id: &str) -> bool {
        match self.entries.remove(id) {
            Some(e) => {
                let _ = e.array.RemoveAvailabilityChanged(e.token);
                true
            }
            None => false,
        }
    }

    fn entry(&self, key: &str) -> Result<&Entry, BackendError> {
        let e = self
            .entries
            .get(key)
            .ok_or_else(|| BackendError::NotFound(DeviceId::new(ID, key)))?;
        if !e.data.available {
            return Err(BackendError::Io(
                "Windows has not given this app control of the device (foreground only / not ambient controller)".into(),
            ));
        }
        Ok(e)
    }

    fn set_colors(
        &self,
        key: &str,
        zone: Option<u32>,
        spec: &ColorSpec,
    ) -> Result<(), BackendError> {
        let e = self.entry(key)?;
        let idx: &[i32] = match zone {
            None => &e.all,
            Some(z) => e
                .zone_indices
                .get(z as usize)
                .ok_or_else(|| BackendError::NotFound(DeviceId::new(ID, key)))?,
        };
        match spec {
            ColorSpec::Solid(c) if zone.is_none() => e.array.SetColor(win_color(*c)),
            ColorSpec::Solid(c) => e.array.SetSingleColorForIndices(win_color(*c), idx),
            ColorSpec::PerLed(v) => {
                let cols: Vec<WinColor> = convert::fit(v, idx.len())
                    .into_iter()
                    .map(win_color)
                    .collect();
                e.array.SetColorsForIndices(&cols, idx)
            }
        }
        .map_err(io)
    }

    fn frame(&self, frame: &[(String, Vec<Color>)]) -> Result<(), BackendError> {
        let mut last = Ok(());
        for (key, colors) in frame {
            let Ok(e) = self.entry(key) else { continue };
            let cols: Vec<WinColor> = convert::fit(colors, e.all.len())
                .into_iter()
                .map(win_color)
                .collect();
            if let Err(err) = e.array.SetColorsForIndices(&cols, &e.all) {
                last = Err(io(err));
            }
        }
        last
    }

    fn handle(&mut self, cmd: Cmd, watcher: &DeviceWatcher) -> bool {
        match cmd {
            Cmd::Added { id, name } => {
                self.remove_entry(&id);
                match self.load(&id, &name) {
                    Ok(e) => {
                        self.entries.insert(id, e);
                        self.publish();
                        if self.enum_done {
                            self.emit(BackendEvent::DevicesChanged(ID));
                        }
                        self.recompute_status();
                    }
                    Err(e) => tracing::warn!("dynlight: cannot open {id}: {e}"),
                }
            }
            Cmd::Removed(id) => {
                if self.remove_entry(&id) {
                    self.publish();
                    self.emit(BackendEvent::DevicesChanged(ID));
                    self.recompute_status();
                }
            }
            Cmd::Refresh(id) => {
                let now = self
                    .entries
                    .get(&id)
                    .map(|e| e.array.IsAvailable().unwrap_or(false));
                if let (Some(now), Some(e)) = (now, self.entries.get_mut(&id)) {
                    if e.data.available != now {
                        e.data.available = now;
                        self.publish();
                        self.emit(BackendEvent::Availability(DeviceId::new(ID, &id), now));
                        self.recompute_status();
                    }
                }
            }
            Cmd::EnumDone => {
                self.enum_done = true;
                self.publish();
                self.emit(BackendEvent::DevicesChanged(ID));
                self.recompute_status();
            }
            Cmd::SetColors {
                id,
                zone,
                spec,
                reply,
            } => {
                let _ = reply.send(self.set_colors(&id, zone, &spec));
            }
            Cmd::Frame { frame, reply } => {
                let _ = reply.send(self.frame(&frame));
            }
            Cmd::Brightness { id, percent, reply } => {
                let r = self.entry(&id).and_then(|e| {
                    e.array
                        .SetBrightnessLevel(f64::from(percent.min(100)) / 100.0)
                        .map_err(io)
                });
                let _ = reply.send(r);
            }
            Cmd::Rescan => {
                // Watcher state 3/4 = stopping/stopped, 5 = aborted: restart it, which replays Added.
                if watcher.Status().map(|s| s.0 >= 3).unwrap_or(false) {
                    let _ = watcher.Start();
                }
                let ids: Vec<String> = self.entries.keys().cloned().collect();
                for id in ids {
                    let _ = self.tx.send(Cmd::Refresh(id));
                }
                self.publish();
                self.emit(BackendEvent::DevicesChanged(ID));
            }
            Cmd::Stop => return false,
        }
        true
    }
}

type Undo = Box<dyn Fn(&DeviceWatcher)>;

fn make_watcher(tx: &Sender<Cmd>) -> windows::core::Result<(DeviceWatcher, Vec<Undo>)> {
    let selector = LampArray::GetDeviceSelector()?;
    let watcher = DeviceInformation::CreateWatcherAqsFilter(&selector)?;
    let mut undo: Vec<Undo> = Vec::new();

    let t = tx.clone();
    let tok = watcher.Added(&TypedEventHandler::<DeviceWatcher, DeviceInformation>::new(
        move |_, info| {
            if let Some(i) = info.as_ref() {
                let _ = t.send(Cmd::Added {
                    id: i.Id()?.to_string(),
                    name: i.Name().map(|n| n.to_string()).unwrap_or_default(),
                });
            }
            Ok(())
        },
    ))?;
    undo.push(Box::new(move |w| {
        let _ = w.RemoveAdded(tok);
    }));

    let t = tx.clone();
    let tok = watcher.Removed(
        &TypedEventHandler::<DeviceWatcher, DeviceInformationUpdate>::new(move |_, upd| {
            if let Some(u) = upd.as_ref() {
                let _ = t.send(Cmd::Removed(u.Id()?.to_string()));
            }
            Ok(())
        }),
    )?;
    undo.push(Box::new(move |w| {
        let _ = w.RemoveRemoved(tok);
    }));

    let t = tx.clone();
    let tok = watcher.EnumerationCompleted(
        &TypedEventHandler::<DeviceWatcher, IInspectable>::new(move |_, _| {
            let _ = t.send(Cmd::EnumDone);
            Ok(())
        }),
    )?;
    undo.push(Box::new(move |w| {
        let _ = w.RemoveEnumerationCompleted(tok);
    }));
    Ok((watcher, undo))
}

/// Thread body. Returns when `Cmd::Stop` arrives or the channel closes.
pub fn run(
    tx: Sender<Cmd>,
    rx: Receiver<Cmd>,
    events: mpsc::Sender<BackendEvent>,
    shared: Arc<Shared>,
) {
    // Dedicated MTA thread. Ignore "already initialized" results.
    unsafe {
        let _ = RoInitialize(RO_INIT_MULTITHREADED);
    }
    let mut w = Worker {
        tx: tx.clone(),
        events,
        shared,
        entries: BTreeMap::new(),
        enum_done: false,
        owed_devices: Cell::new(false),
        owed_status: RefCell::new(None),
    };
    if !os_supported() {
        w.set_status(BackendStatus::Disabled);
        return;
    }
    w.set_status(BackendStatus::Connecting);
    let (watcher, undo) = match make_watcher(&tx) {
        Ok(v) => v,
        Err(e) => {
            w.set_status(BackendStatus::Unavailable {
                reason: format!("Dynamic Lighting watcher failed: {e}"),
                hint: Some(Hint::EnableDynamicLighting),
            });
            return;
        }
    };
    if let Err(e) = watcher.Start() {
        w.set_status(BackendStatus::Unavailable {
            reason: format!("Dynamic Lighting watcher failed to start: {e}"),
            hint: Some(Hint::EnableDynamicLighting),
        });
        return;
    }
    loop {
        let cmd = if w.has_owed() {
            match rx.recv_timeout(OWED_RETRY) {
                Ok(c) => c,
                Err(RecvTimeoutError::Timeout) => {
                    w.flush_owed();
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => break,
            }
        } else {
            match rx.recv() {
                Ok(c) => c,
                Err(_) => break,
            }
        };
        if !w.handle(cmd, &watcher) {
            break;
        }
    }
    for u in &undo {
        u(&watcher);
    }
    let _ = watcher.Stop();
    let ids: Vec<String> = w.entries.keys().cloned().collect();
    for id in ids {
        w.remove_entry(&id);
    }
}
