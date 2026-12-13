//! NZXT Function Elite MiniTKL backend (raw HID, vendor interface 0xFFCA). Author: Adel Odeh (AO).
//!
//! One device, two zones (keys, perimeter), one static color each plus brightness. The keyboard saves what it
//! receives, so writes go through a limiter (one per second per opcode, newest value only,
//! unchanged values skipped). Effect frames never reach it; a scene with a matching built-in
//! animation starts it with one write per change (`fx_map`). See `NOTES.md`.

use std::sync::mpsc as std_mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use tokio::sync::mpsc;

use crate::backend::{Backend, BackendError, BackendEvent};
use crate::effects::EffectParams;
use crate::model::{
    BackendStatus, Color, ColorSpec, Device, DeviceCaps, DeviceId, DeviceType, HardwareKey, Led,
    ModeParams, Zone, ZoneKind,
};

pub mod fx_map;
mod hid;
pub mod proto;

use proto::{Area, Command, Limiter};

pub const ID: &str = "nzxt";
/// Logical key count shown for the keyboard (the color applies to all of them).
const KEY_LEDS: u32 = 88;
/// Logical perimeter LED count (the 45-bit mask; one color for the whole strip).
const PERIM_LEDS: u32 = 45;
const RESCAN_DELAY: Duration = Duration::from_millis(400);
const OWED_RETRY: Duration = Duration::from_millis(250);

/// Effects must never animate this device: every write is saved to its memory.
pub fn excluded_from_effects(d: &Device) -> bool {
    d.backend == ID
}

enum Cmd {
    Send(Command),
    Rescan,
    /// A HID interface appeared or vanished somewhere.
    Hotplug,
    Stop,
}

#[derive(Default)]
struct Shared {
    devices: Mutex<Vec<Device>>,
    status: Mutex<Option<BackendStatus>>,
}

pub struct NzxtBackend {
    shared: Arc<Shared>,
    tx: Option<std_mpsc::Sender<Cmd>>,
}

impl Default for NzxtBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl NzxtBackend {
    pub fn new() -> Self {
        Self {
            shared: Arc::new(Shared::default()),
            tx: None,
        }
    }

    /// Queue commands for a known, present device.
    fn queue(&self, dev: &DeviceId, cmds: &[Command]) -> Result<(), BackendError> {
        let tx = self.tx.as_ref().ok_or(BackendError::NotConnected)?;
        let known = self
            .shared
            .devices
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .iter()
            .any(|d| &d.id == dev);
        if !known {
            return Err(BackendError::NotFound(dev.clone()));
        }
        for c in cmds {
            tx.send(Cmd::Send(*c))
                .map_err(|_| BackendError::NotConnected)?;
        }
        Ok(())
    }
}

fn zone(id: u32, name: &str, leds: u32, led_name: &str) -> Zone {
    Zone {
        id,
        name: name.into(),
        kind: ZoneKind::Single,
        leds: (0..leds)
            .map(|i| Led {
                index: i,
                name: format!("{led_name} {}", i + 1),
                pos: None,
            })
            .collect(),
        resizable: None,
    }
}

/// Commands for a color on one zone (0 keys, 1 perimeter) or, with `None`, on both.
fn color_commands(zone: Option<u32>, c: Color) -> Result<Vec<Command>, BackendError> {
    match zone {
        None => Ok(vec![Command::KeysColor(c), Command::PerimeterColor(c)]),
        Some(0) => Ok(vec![Command::KeysColor(c)]),
        Some(1) => Ok(vec![Command::PerimeterColor(c)]),
        Some(z) => Err(BackendError::Protocol(format!("no zone {z}"))),
    }
}

/// Hardware brightness goes to both areas.
fn brightness_commands(v: u8) -> Vec<Command> {
    Area::ALL
        .iter()
        .map(|a| Command::Brightness(*a, v.min(100)))
        .collect()
}

fn device_for(f: &hid::Found) -> Device {
    let name = proto::model_name(f.pid).unwrap_or("NZXT keyboard");
    let key = match &f.serial {
        Some(s) => format!("{:04x}_{:04x}_{s}", proto::VID, f.pid),
        None => format!("{:04x}_{:04x}", proto::VID, f.pid),
    };
    Device {
        id: DeviceId::new(ID, &key),
        backend: ID.into(),
        name: name.into(),
        vendor: "NZXT".into(),
        kind: DeviceType::Keyboard,
        description: format!("{name} (HID {:04X}:{:04X})", proto::VID, f.pid),
        location: f.path.clone(),
        hw: HardwareKey {
            vid: Some(proto::VID),
            pid: Some(f.pid),
            serial: f.serial.clone(),
            hid_path: Some(f.path.clone()),
        },
        zones: vec![
            zone(0, "Keys", KEY_LEDS, "Key"),
            zone(1, "Perimeter", PERIM_LEDS, "Edge"),
        ],
        led_count: KEY_LEDS + PERIM_LEDS,
        modes: vec![],
        active_mode: None,
        caps: DeviceCaps {
            per_led: false,
            per_zone: true,
            hw_brightness: true,
            modes: false,
        },
        available: true,
        also_seen_in: vec![],
    }
}

struct Worker {
    rx: std_mpsc::Receiver<Cmd>,
    events: mpsc::Sender<BackendEvent>,
    shared: Arc<Shared>,
    limiter: Limiter,
    found: Option<hid::Found>,
    conn: Option<hid::Conn>,
    rescan_at: Option<Instant>,
    owed: bool,
    /// Open and write failures repeat every retry while another app holds the keyboard.
    log: crate::log_throttle::Throttle,
}

impl Worker {
    fn emit(&mut self, ev: BackendEvent) {
        if self.events.try_send(ev).is_err() {
            // Full channel: the engine re-reads everything on one DevicesChanged.
            self.owed = true;
        }
    }

    fn flush_owed(&mut self) {
        if std::mem::take(&mut self.owed) {
            self.emit(BackendEvent::DevicesChanged(ID));
            let st = self.status();
            self.emit(BackendEvent::Status(ID, st));
        }
    }

    fn status(&self) -> BackendStatus {
        match &self.found {
            Some(f) => BackendStatus::Connected {
                detail: proto::model_name(f.pid).unwrap_or("NZXT keyboard").into(),
            },
            None => BackendStatus::Disabled,
        }
    }

    fn rescan(&mut self) {
        let now_found = hid::enumerate().into_iter().next();
        if now_found == self.found {
            return;
        }
        let appeared = now_found.is_some();
        if now_found.as_ref().map(|f| &f.path) != self.found.as_ref().map(|f| &f.path) {
            self.conn = None;
        }
        self.found = now_found;
        if appeared {
            // It may hold anything after a replug: write the wanted values once more.
            self.limiter.forget_sent();
        }
        let list: Vec<Device> = self.found.iter().map(device_for).collect();
        *self
            .shared
            .devices
            .lock()
            .unwrap_or_else(|p| p.into_inner()) = list;
        let st = self.status();
        *self.shared.status.lock().unwrap_or_else(|p| p.into_inner()) = Some(st.clone());
        tracing::info!(
            "nzxt: keyboard {}",
            if appeared { "present" } else { "gone" }
        );
        self.emit(BackendEvent::DevicesChanged(ID));
        self.emit(BackendEvent::Status(ID, st));
    }

    /// Write whatever the limiter releases now.
    fn pump(&mut self) {
        let Some(found) = self.found.clone() else {
            return;
        };
        for c in self.limiter.take_ready(Instant::now()) {
            if self.conn.is_none() {
                match hid::Conn::open(&found.path) {
                    Ok(c) => {
                        if let Some(line) = self.log.clear() {
                            tracing::warn!("{line}");
                        }
                        tracing::info!("nzxt: keyboard opened");
                        self.conn = Some(c);
                    }
                    Err(e) => {
                        crate::warn_throttled!(self.log, "nzxt: {e}");
                        self.limiter.failed(c);
                        self.rescan_at = Some(Instant::now() + RESCAN_DELAY);
                        continue;
                    }
                }
            }
            let sent = self
                .conn
                .as_ref()
                .map_or(Err("not open".to_string()), |h| h.send(&c.packet()));
            if let Err(e) = sent {
                crate::warn_throttled!(self.log, "nzxt: write failed: {e}");
                self.conn = None;
                self.limiter.failed(c);
                self.rescan_at = Some(Instant::now() + RESCAN_DELAY);
            }
        }
    }

    fn next_wake(&self) -> Option<Instant> {
        let due = if self.found.is_some() {
            self.limiter.next_due()
        } else {
            None
        };
        let owed = self.owed.then(|| Instant::now() + OWED_RETRY);
        [due, self.rescan_at, owed].into_iter().flatten().min()
    }

    fn run(mut self) {
        self.rescan();
        loop {
            self.flush_owed();
            let cmd = match self.next_wake() {
                Some(t) => match self
                    .rx
                    .recv_timeout(t.saturating_duration_since(Instant::now()))
                {
                    Ok(c) => Some(c),
                    Err(std_mpsc::RecvTimeoutError::Timeout) => None,
                    Err(std_mpsc::RecvTimeoutError::Disconnected) => break,
                },
                None => match self.rx.recv() {
                    Ok(c) => Some(c),
                    Err(_) => break,
                },
            };
            match cmd {
                Some(Cmd::Stop) => break,
                Some(Cmd::Send(c)) => self.limiter.submit(c),
                Some(Cmd::Rescan) => self.rescan_at = Some(Instant::now()),
                Some(Cmd::Hotplug) => {
                    self.rescan_at.get_or_insert(Instant::now() + RESCAN_DELAY);
                }
                None => {}
            }
            if self.rescan_at.is_some_and(|t| t <= Instant::now()) {
                self.rescan_at = None;
                self.rescan();
            }
            self.pump();
        }
    }
}

#[async_trait]
impl Backend for NzxtBackend {
    fn id(&self) -> &'static str {
        ID
    }

    async fn start(&mut self, events: mpsc::Sender<BackendEvent>) -> Result<(), BackendError> {
        self.stop().await;
        let (tx, rx) = std_mpsc::channel();
        let hot = tx.clone();
        let worker = Worker {
            rx,
            events,
            shared: self.shared.clone(),
            limiter: Limiter::default(),
            found: None,
            conn: None,
            rescan_at: None,
            owed: false,
            log: crate::log_throttle::Throttle::new(),
        };
        std::thread::Builder::new()
            .name("nzxt-hid".into())
            .spawn(move || {
                let _watch = hid::watch(move || {
                    let _ = hot.send(Cmd::Hotplug);
                })
                .map_err(|e| tracing::warn!("nzxt: no hotplug notifications: {e}"))
                .ok();
                worker.run();
            })
            .map_err(|e| BackendError::Io(e.to_string()))?;
        self.tx = Some(tx);
        Ok(())
    }

    async fn stop(&mut self) {
        if let Some(tx) = self.tx.take() {
            let _ = tx.send(Cmd::Stop);
        }
        self.shared
            .devices
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clear();
        *self.shared.status.lock().unwrap_or_else(|p| p.into_inner()) = None;
    }

    fn status(&self) -> BackendStatus {
        self.shared
            .status
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
            .unwrap_or(BackendStatus::Disabled)
    }

    async fn devices(&self) -> Result<Vec<Device>, BackendError> {
        if self.tx.is_none() {
            return Err(BackendError::NotConnected);
        }
        Ok(self
            .shared
            .devices
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone())
    }

    async fn rescan(&mut self) -> Result<(), BackendError> {
        let tx = self.tx.as_ref().ok_or(BackendError::NotConnected)?;
        tx.send(Cmd::Rescan).map_err(|_| BackendError::NotConnected)
    }

    /// One color per zone (`None` = both): a solid color, or the first color of a per-LED list.
    async fn set_colors(
        &self,
        dev: &DeviceId,
        zone: Option<u32>,
        colors: &ColorSpec,
    ) -> Result<(), BackendError> {
        let c: Color = match colors {
            ColorSpec::Solid(c) => *c,
            ColorSpec::PerLed(v) => *v
                .first()
                .ok_or_else(|| BackendError::Protocol("empty color list".into()))?,
        };
        self.queue(dev, &color_commands(zone, c)?)
    }

    async fn set_mode(&self, _: &DeviceId, _: u32, _: &ModeParams) -> Result<(), BackendError> {
        Err(BackendError::Unsupported)
    }

    /// One onboard animation write per area, never a frame stream. `Ok(false)` when the scene
    /// has no matching keyboard animation (the caller then sends one static color).
    async fn apply_onboard(
        &self,
        dev: &DeviceId,
        effect_id: &str,
        params: &EffectParams,
    ) -> Result<bool, BackendError> {
        match fx_map::plan(effect_id, params) {
            fx_map::Plan::Static(_) => Ok(false),
            fx_map::Plan::Onboard(fx) => {
                self.queue(
                    dev,
                    &[Command::KeysEffect(fx), Command::PerimeterEffect(fx)],
                )?;
                Ok(true)
            }
        }
    }

    async fn set_hw_brightness(&self, dev: &DeviceId, v: u8) -> Result<(), BackendError> {
        self.queue(dev, &brightness_commands(v))
    }

    /// Effect frames are never written: the keyboard saves every packet to its memory.
    async fn apply_frame(&self, _frame: &[(DeviceId, Vec<Color>)]) -> Result<(), BackendError> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Device {
        device_for(&hid::Found {
            path: r"\\?\hid#vid_1e71&pid_212a&mi_01#x".into(),
            pid: 0x212A,
            serial: Some("ABC".into()),
        })
    }

    #[test]
    fn device_model() {
        let d = sample();
        assert_eq!(d.name, "NZXT Function Elite MiniTKL");
        assert_eq!(d.kind, DeviceType::Keyboard);
        assert_eq!(d.zones.len(), 2);
        assert_eq!(d.zones[0].name, "Keys");
        assert_eq!(d.zones[0].leds.len(), 88);
        assert_eq!(d.zones[1].name, "Perimeter");
        assert_eq!(d.zones[1].id, 1);
        assert_eq!(d.zones[1].leds.len(), 45);
        assert!(d.zones.iter().all(|z| z.kind == ZoneKind::Single));
        assert_eq!(d.led_count, 133);
        assert_eq!(d.id.0, "nzxt:1e71_212a_ABC");
        assert!(d.caps.hw_brightness && !d.caps.per_led && d.caps.per_zone && !d.caps.modes);
        assert!(d.modes.is_empty());
        assert!(excluded_from_effects(&d));
    }

    #[test]
    fn zone_routing() {
        let c = Color::new(1, 2, 3);
        assert_eq!(
            color_commands(None, c).unwrap(),
            vec![Command::KeysColor(c), Command::PerimeterColor(c)]
        );
        assert_eq!(
            color_commands(Some(0), c).unwrap(),
            vec![Command::KeysColor(c)]
        );
        assert_eq!(
            color_commands(Some(1), c).unwrap(),
            vec![Command::PerimeterColor(c)]
        );
        assert!(matches!(
            color_commands(Some(2), c),
            Err(BackendError::Protocol(_))
        ));
        assert_eq!(
            brightness_commands(250),
            vec![
                Command::Brightness(Area::Keys, 100),
                Command::Brightness(Area::Perimeter, 100)
            ]
        );
    }

    #[tokio::test]
    async fn unknown_device_and_stopped_backend_are_errors() {
        let b = NzxtBackend::new();
        let id = DeviceId::new(ID, "x");
        assert_eq!(
            b.set_hw_brightness(&id, 5).await,
            Err(BackendError::NotConnected)
        );
        assert_eq!(
            b.set_mode(
                &id,
                0,
                &ModeParams {
                    speed: None,
                    brightness: None,
                    direction: None,
                    colors: vec![]
                }
            )
            .await,
            Err(BackendError::Unsupported)
        );
        // Frames are swallowed, never written.
        assert!(b.apply_frame(&[]).await.is_ok());
    }
}

/// Read-only live check: `cargo test nzxt_live -- --ignored --nocapture`. Never writes.
#[cfg(test)]
mod live {
    #[test]
    #[ignore = "needs the keyboard; enumerates only, sends nothing"]
    fn nzxt_live() {
        let found = super::hid::enumerate();
        println!("matched interfaces: {}", found.len());
        for f in found {
            println!("path:   {}", f.path);
            println!("pid:    {:04X}", f.pid);
            println!("serial: {:?}", f.serial);
        }
    }
}

#[cfg(test)]
mod conflict_tests {
    use crate::conflicts::{evaluate, known_apps, Severity};

    #[test]
    fn nzxt_cam_blocks_the_keyboard() {
        let d = super::device_for(&super::hid::Found {
            path: String::new(),
            pid: 0x212A,
            serial: None,
        });
        let out = evaluate(
            known_apps(),
            &["NZXT CAM.exe".to_string()],
            &[],
            std::slice::from_ref(&d),
        );
        let c = out
            .iter()
            .find(|c| c.app_id == "nzxt_cam")
            .expect("conflict");
        assert_eq!(c.severity, Severity::Block);
        assert!(c.closable);
        assert_eq!(c.affected_devices, vec![d.id]);
    }
}
