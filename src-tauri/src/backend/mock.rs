//! In-memory backend used for tests and `--mock` runs.

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use tokio::sync::mpsc;

use super::{Backend, BackendError, BackendEvent};
use crate::effects::EffectParams;
use crate::model::*;

/// A call recorded by [`MockBackend`].
#[derive(Debug, Clone, PartialEq)]
pub enum Call {
    SetColors {
        dev: DeviceId,
        zone: Option<u32>,
        colors: ColorSpec,
    },
    SetMode {
        dev: DeviceId,
        mode: u32,
        params: ModeParams,
    },
    SetHwBrightness {
        dev: DeviceId,
        value: u8,
    },
    ApplyFrame(Vec<(DeviceId, Vec<Color>)>),
    /// `apply_onboard` that the mock accepted (see [`MockHandle::accept_onboard`]).
    Onboard {
        dev: DeviceId,
        effect_id: String,
        params: EffectParams,
    },
    ResizeZone {
        dev: DeviceId,
        zone: u32,
        size: u32,
    },
    Rescan,
}

#[derive(Default)]
struct Shared {
    devices: Vec<Device>,
    calls: Vec<Call>,
    /// When set, every write fails with this error.
    fail: Option<BackendError>,
    connected: bool,
    /// `apply_onboard` answers `true` and records a call.
    onboard: bool,
    /// Backend id reported to the engine; empty means "mock".
    id: &'static str,
    events: Option<mpsc::Sender<BackendEvent>>,
}

/// Cloneable handle for tests: inspect calls, inject failures, simulate hotplug.
#[derive(Clone)]
pub struct MockHandle(Arc<Mutex<Shared>>);

impl MockHandle {
    pub fn calls(&self) -> Vec<Call> {
        self.0.lock().unwrap().calls.clone()
    }
    pub fn clear_calls(&self) {
        self.0.lock().unwrap().calls.clear();
    }
    /// Make all subsequent writes fail (`None` to clear).
    pub fn inject_failure(&self, err: Option<BackendError>) {
        self.0.lock().unwrap().fail = err;
    }
    /// Make `apply_onboard` succeed (default: `Ok(false)`).
    pub fn accept_onboard(&self, yes: bool) {
        self.0.lock().unwrap().onboard = yes;
    }
    pub fn set_devices(&self, devices: Vec<Device>) {
        self.0.lock().unwrap().devices = devices;
    }
    /// Simulate the backend losing its connection; emits `Status(Unavailable)`.
    pub async fn disconnect(&self) {
        let (tx, id) = {
            let mut s = self.0.lock().unwrap();
            s.connected = false;
            (s.events.clone(), s.id())
        };
        if let Some(tx) = tx {
            let _ = tx
                .send(BackendEvent::Status(
                    id,
                    BackendStatus::Unavailable {
                        reason: "connection lost".into(),
                        hint: None,
                    },
                ))
                .await;
        }
    }
    /// Simulate reconnect; emits `Status(Connected)` and `DevicesChanged`.
    pub async fn reconnect(&self) {
        let (tx, id) = {
            let mut s = self.0.lock().unwrap();
            s.connected = true;
            (s.events.clone(), s.id())
        };
        if let Some(tx) = tx {
            let _ = tx
                .send(BackendEvent::Status(
                    id,
                    BackendStatus::Connected {
                        detail: "mock".into(),
                    },
                ))
                .await;
            let _ = tx.send(BackendEvent::DevicesChanged(id)).await;
        }
    }
    /// Emit an arbitrary event as the backend would.
    pub async fn emit(&self, ev: BackendEvent) {
        let tx = self.0.lock().unwrap().events.clone();
        if let Some(tx) = tx {
            let _ = tx.send(ev).await;
        }
    }
}

impl Shared {
    fn id(&self) -> &'static str {
        if self.id.is_empty() {
            "mock"
        } else {
            self.id
        }
    }
}

pub struct MockBackend {
    shared: Arc<Mutex<Shared>>,
}

impl MockBackend {
    pub fn new(devices: Vec<Device>) -> Self {
        Self {
            shared: Arc::new(Mutex::new(Shared {
                devices,
                ..Default::default()
            })),
        }
    }

    /// A mock that presents itself to the engine under another backend id (for example
    /// "nzxt", to exercise the effect exclusion).
    pub fn with_id(id: &'static str, devices: Vec<Device>) -> Self {
        let b = Self::new(devices);
        b.shared.lock().unwrap().id = id;
        b
    }

    pub fn handle(&self) -> MockHandle {
        MockHandle(self.shared.clone())
    }

    /// The six devices shown in the approved mockup.
    pub fn demo() -> Self {
        Self::new(demo_devices())
    }

    fn check_write(&self, dev: Option<&DeviceId>) -> Result<(), BackendError> {
        let s = self.shared.lock().unwrap();
        if !s.connected {
            return Err(BackendError::NotConnected);
        }
        if let Some(e) = &s.fail {
            return Err(e.clone());
        }
        if let Some(d) = dev {
            if !s.devices.iter().any(|x| &x.id == d) {
                return Err(BackendError::NotFound(d.clone()));
            }
        }
        Ok(())
    }

    fn record(&self, call: Call) {
        self.shared.lock().unwrap().calls.push(call);
    }
}

#[async_trait]
impl Backend for MockBackend {
    fn id(&self) -> &'static str {
        self.shared.lock().unwrap().id()
    }

    async fn start(&mut self, events: mpsc::Sender<BackendEvent>) -> Result<(), BackendError> {
        {
            let mut s = self.shared.lock().unwrap();
            s.connected = true;
            s.events = Some(events.clone());
        }
        let id = self.id();
        let _ = events
            .send(BackendEvent::Status(
                id,
                BackendStatus::Connected {
                    detail: "mock".into(),
                },
            ))
            .await;
        let _ = events.send(BackendEvent::DevicesChanged(id)).await;
        Ok(())
    }

    async fn stop(&mut self) {
        let mut s = self.shared.lock().unwrap();
        s.connected = false;
        s.events = None;
    }

    fn status(&self) -> BackendStatus {
        if self.shared.lock().unwrap().connected {
            BackendStatus::Connected {
                detail: "mock".into(),
            }
        } else {
            BackendStatus::Unavailable {
                reason: "not started".into(),
                hint: None,
            }
        }
    }

    async fn devices(&self) -> Result<Vec<Device>, BackendError> {
        let s = self.shared.lock().unwrap();
        if !s.connected {
            return Err(BackendError::NotConnected);
        }
        Ok(s.devices.clone())
    }

    async fn rescan(&mut self) -> Result<(), BackendError> {
        self.record(Call::Rescan);
        let tx = {
            let s = self.shared.lock().unwrap();
            if !s.connected {
                return Err(BackendError::NotConnected);
            }
            s.events.clone()
        };
        if let Some(tx) = tx {
            let _ = tx.send(BackendEvent::DevicesChanged(self.id())).await;
        }
        Ok(())
    }

    async fn set_colors(
        &self,
        dev: &DeviceId,
        zone: Option<u32>,
        colors: &ColorSpec,
    ) -> Result<(), BackendError> {
        self.check_write(Some(dev))?;
        self.record(Call::SetColors {
            dev: dev.clone(),
            zone,
            colors: colors.clone(),
        });
        Ok(())
    }

    async fn set_mode(
        &self,
        dev: &DeviceId,
        mode: u32,
        params: &ModeParams,
    ) -> Result<(), BackendError> {
        self.check_write(Some(dev))?;
        self.record(Call::SetMode {
            dev: dev.clone(),
            mode,
            params: params.clone(),
        });
        Ok(())
    }

    async fn set_hw_brightness(&self, d: &DeviceId, v: u8) -> Result<(), BackendError> {
        self.check_write(Some(d))?;
        self.record(Call::SetHwBrightness {
            dev: d.clone(),
            value: v,
        });
        Ok(())
    }

    async fn resize_zone(&self, dev: &DeviceId, zone: u32, size: u32) -> Result<(), BackendError> {
        self.check_write(Some(dev))?;
        let tx = {
            let mut s = self.shared.lock().unwrap();
            let d = s
                .devices
                .iter_mut()
                .find(|d| &d.id == dev)
                .ok_or_else(|| BackendError::NotFound(dev.clone()))?;
            let z = d
                .zones
                .iter_mut()
                .find(|z| z.id == zone)
                .ok_or_else(|| BackendError::NotFound(dev.clone()))?;
            let (min, max) = z.resizable.ok_or(BackendError::Unsupported)?;
            if size < min || size > max {
                return Err(BackendError::Protocol(format!(
                    "size {size} outside {min}..={max}"
                )));
            }
            z.leds = leds(size);
            d.led_count = d.zones.iter().map(|z| z.leds.len() as u32).sum();
            s.calls.push(Call::ResizeZone {
                dev: dev.clone(),
                zone,
                size,
            });
            s.events.clone()
        };
        if let Some(tx) = tx {
            let _ = tx.send(BackendEvent::DevicesChanged(self.id())).await;
        }
        Ok(())
    }

    async fn apply_onboard(
        &self,
        dev: &DeviceId,
        effect_id: &str,
        params: &EffectParams,
    ) -> Result<bool, BackendError> {
        if !self.shared.lock().unwrap().onboard {
            return Ok(false);
        }
        self.check_write(Some(dev))?;
        self.record(Call::Onboard {
            dev: dev.clone(),
            effect_id: effect_id.into(),
            params: params.clone(),
        });
        Ok(true)
    }

    async fn apply_frame(&self, frame: &[(DeviceId, Vec<Color>)]) -> Result<(), BackendError> {
        self.check_write(None)?;
        self.record(Call::ApplyFrame(frame.to_vec()));
        Ok(())
    }
}

fn leds(n: u32) -> Vec<Led> {
    (0..n)
        .map(|i| Led {
            index: i,
            name: format!("LED {}", i + 1),
            pos: None,
        })
        .collect()
}

fn zone(id: u32, name: &str, n: u32) -> Zone {
    Zone {
        id,
        name: name.into(),
        kind: if n == 1 {
            ZoneKind::Single
        } else {
            ZoneKind::Linear
        },
        leds: leds(n),
        resizable: None,
    }
}

fn simple_modes() -> Vec<Mode> {
    let mk = |index, name: &str, color_mode| Mode {
        index,
        name: name.into(),
        flags: 0,
        speed: None,
        brightness: None,
        direction: None,
        color_mode,
        colors: vec![],
        colors_min_max: (0, 0),
    };
    let speed = Some(Range3 {
        min: 0,
        max: 100,
        value: 50,
    });
    vec![
        mk(0, "Direct", ColorMode::PerLed),
        mk(1, "Static", ColorMode::ModeSpecific),
        Mode {
            speed,
            ..mk(2, "Breathing", ColorMode::ModeSpecific)
        },
        Mode {
            speed,
            ..mk(3, "Wave", ColorMode::Random)
        },
        mk(4, "Off", ColorMode::None),
    ]
}

fn device(
    key: &str,
    name: &str,
    vendor: &str,
    kind: DeviceType,
    desc: &str,
    zones: Vec<Zone>,
    vid_pid: (u16, u16),
) -> Device {
    let led_count = zones.iter().map(|z| z.leds.len() as u32).sum();
    Device {
        id: DeviceId::new("mock", key),
        backend: "mock".into(),
        name: name.into(),
        vendor: vendor.into(),
        kind,
        description: desc.into(),
        location: format!("mock://{key}"),
        hw: HardwareKey {
            vid: Some(vid_pid.0),
            pid: Some(vid_pid.1),
            serial: None,
            hid_path: None,
        },
        zones,
        led_count,
        modes: simple_modes(),
        active_mode: Some(0),
        caps: DeviceCaps {
            per_led: true,
            per_zone: true,
            hw_brightness: false,
            modes: true,
        },
        available: true,
        also_seen_in: vec![],
    }
}

/// Six devices matching the approved mockup rows (LED counts 42, 16, 16, 64, 110, 8).
pub fn demo_devices() -> Vec<Device> {
    vec![
        device(
            "motherboard",
            "ASUS ROG Strix Z790-E",
            "ASUS",
            DeviceType::Motherboard,
            "Motherboard",
            vec![
                zone(0, "Back I/O", 10),
                zone(1, "PCH", 12),
                zone(2, "Header 1", 10),
                Zone {
                    resizable: Some((1, 60)),
                    ..zone(3, "Header 2", 10)
                },
            ],
            (0x0B05, 0x19AF),
        ),
        device(
            "memory",
            "G.Skill Trident Z5 (2 sticks)",
            "G.Skill",
            DeviceType::Dram,
            "Memory",
            vec![zone(0, "Stick 1", 8), zone(1, "Stick 2", 8)],
            (0x0000, 0x0001),
        ),
        device(
            "gpu",
            "MSI RTX 4080 Super",
            "MSI",
            DeviceType::Gpu,
            "Graphics",
            vec![zone(0, "Shroud", 16)],
            (0x1462, 0x4080),
        ),
        device(
            "cooling",
            "Corsair AIO + 3 fans",
            "Corsair",
            DeviceType::Cooler,
            "Cooling",
            vec![
                zone(0, "Pump", 16),
                zone(1, "Fan 1", 16),
                zone(2, "Fan 2", 16),
                zone(3, "Fan 3", 16),
            ],
            (0x1B1C, 0x0C3F),
        ),
        device(
            "keyboard",
            "Razer BlackWidow V4",
            "Razer",
            DeviceType::Keyboard,
            "Keyboard",
            vec![Zone {
                kind: ZoneKind::Matrix { w: 22, h: 5 },
                ..zone(0, "Keys", 110)
            }],
            (0x1532, 0x0287),
        ),
        device(
            "mouse",
            "Logitech G502 X Plus",
            "Logitech",
            DeviceType::Mouse,
            "Mouse",
            vec![zone(0, "Logo", 1), zone(1, "Body", 7)],
            (0x046D, 0xC095),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_has_six_devices() {
        let d = demo_devices();
        assert_eq!(d.len(), 6);
        assert_eq!(
            d.iter().map(|x| x.led_count).collect::<Vec<_>>(),
            vec![42, 16, 16, 64, 110, 8]
        );
        assert_eq!(d[0].zones.len(), 4);
    }

    #[tokio::test]
    async fn records_calls_and_injects_failure() {
        let mut b = MockBackend::demo();
        let h = b.handle();
        let (tx, mut rx) = mpsc::channel(8);
        b.start(tx).await.unwrap();
        assert!(matches!(rx.recv().await, Some(BackendEvent::Status(..))));
        let id = DeviceId::new("mock", "gpu");
        let c = ColorSpec::Solid(Color::new(1, 2, 3));
        b.set_colors(&id, None, &c).await.unwrap();
        assert_eq!(h.calls().len(), 1);
        h.inject_failure(Some(BackendError::Io("x".into())));
        assert!(b.set_colors(&id, None, &c).await.is_err());
        h.inject_failure(None);
        h.disconnect().await;
        assert_eq!(
            b.set_colors(&id, None, &c).await,
            Err(BackendError::NotConnected)
        );
    }
}
