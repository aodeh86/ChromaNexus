//! OpenRGB SDK backend. Author: Adel Odeh (AO).
//!
//! A manager task owns the connection lifecycle (connect, optional launch, load controllers,
//! react to `DEVICE_LIST_UPDATED`, reconnect with 2s..60s backoff). Writes go straight from the
//! caller to the socket. While connected the task sleeps on notifications only; no polling.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use async_trait::async_trait;
use tokio::sync::{mpsc, Notify};
use tokio::task::JoinHandle;
use tokio::time::sleep;

use crate::backend::{Backend, BackendError, BackendEvent};
use crate::model::{
    BackendStatus, Color, ColorSpec, Device, DeviceId, Hint, ModeParams, OpenRgbSettings,
};

pub mod convert;
pub mod launcher;
pub mod proto;
pub mod quirks;

use convert::{Controllable, CtrlInfo};
use proto::Client;

const ID: &str = "openrgb";
const CLIENT_NAME: &str = "Chroma Nexus";
const BACKOFF_MIN: Duration = Duration::from_secs(2);
const BACKOFF_MAX: Duration = Duration::from_secs(60);
/// Coalesce bursts of `DEVICE_LIST_UPDATED` (the server sends several while detecting).
const LIST_DEBOUNCE: Duration = Duration::from_millis(300);

#[derive(Default)]
struct Inner {
    status: Option<BackendStatus>,
    client: Option<Arc<Client>>,
    devices: Vec<Device>,
    ctrls: HashMap<DeviceId, CtrlInfo>,
    events: Option<mpsc::Sender<BackendEvent>>,
}

struct Shared {
    inner: Mutex<Inner>,
    /// Wake the manager: reload now / retry connection now.
    kick: Notify,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }
}

pub struct OpenRgbBackend {
    settings: OpenRgbSettings,
    shared: Arc<Shared>,
    task: Option<JoinHandle<()>>,
}

impl OpenRgbBackend {
    pub fn new(settings: OpenRgbSettings) -> Self {
        Self {
            settings,
            shared: Arc::new(Shared {
                inner: Mutex::new(Inner::default()),
                kick: Notify::new(),
            }),
            task: None,
        }
    }

    fn client(&self) -> Result<Arc<Client>, BackendError> {
        let c = self
            .shared
            .lock()
            .client
            .clone()
            .ok_or(BackendError::NotConnected)?;
        if c.is_closed() {
            return Err(BackendError::NotConnected);
        }
        Ok(c)
    }

    fn ctrl(&self, id: &DeviceId) -> Result<CtrlInfo, BackendError> {
        self.shared
            .lock()
            .ctrls
            .get(id)
            .cloned()
            .ok_or_else(|| BackendError::NotFound(id.clone()))
    }

    fn remember_mode(&self, id: &DeviceId, mode: usize, raw: Option<proto::RawMode>) {
        if let Some(info) = self.shared.lock().ctrls.get_mut(id) {
            info.active_mode = mode as i32;
            info.primed = true;
            match raw {
                Some(raw) => {
                    if let Some(slot) = info.modes.get_mut(mode) {
                        *slot = raw;
                    }
                }
                // A mode switch made by `prepare_controllable`.
                None => info.asserts = info.asserts.saturating_add(1),
            }
        }
    }

    /// Packets needed to make the device accept color writes (empty when it already does).
    /// Returns `(bytes, switched_to)`.
    fn prepare_controllable(
        info: &CtrlInfo,
        proto_v: u32,
        static_color: Option<Color>,
    ) -> Result<(Vec<u8>, Option<usize>), BackendError> {
        let Controllable { mode, direct } = info.controllable.ok_or(BackendError::Unsupported)?;
        let already = info.active_mode == mode as i32;
        let mut bytes = Vec::new();
        let mut reasserted = false;
        if direct {
            // The first write after each (re)load re-asserts Direct even when the cache says
            // it is active: the server's own state may have moved since.
            // Some controllers (MSI Mystic Light 185) drop the first Direct switch: send it
            // once more on the next frame, never more than that.
            let reassert = already
                && info.primed
                && info.asserts < 2
                && info.quirk.is_some_and(|q| q.reassert_direct);
            reasserted = reassert;
            if !already || !info.primed || reassert {
                // The server may already report Direct while the hardware still runs its
                // stored effect (ASUS Aura, Lian Li hubs): a redundant UPDATEMODE does not
                // reach the device. Bounce through an inert mode first so the switch into
                // Direct is a real transition.
                if already && !info.primed {
                    if let Some(b) = bounce_mode(&info.modes, mode) {
                        let mut m = full_brightness(info.modes[b].clone());
                        if m.flags & proto::flag::HAS_MODE_SPECIFIC_COLOR != 0 {
                            let n = (m.colors_min.max(1) as usize).min(m.colors_max as usize);
                            // Use the target color so a device that ignores the follow-up
                            // switch to Direct still shows the requested color, never black.
                            m.colors = vec![static_color.unwrap_or(Color::BLACK); n];
                            bytes.extend(proto::update_mode_packet(
                                info.index, b as u32, &m, proto_v,
                            ));
                        } else if m.flags & proto::flag::HAS_PER_LED_COLOR != 0 {
                            // Static with per-LED colors only: the mode packet carries no
                            // color, so paint the LEDs with the target color right after it.
                            bytes.extend(proto::update_mode_packet(
                                info.index, b as u32, &m, proto_v,
                            ));
                            if let Some(c) = static_color {
                                bytes.extend(proto::update_leds_packet(
                                    info.index,
                                    &vec![c; info.total_leds],
                                ));
                            }
                        } else {
                            bytes.extend(proto::update_mode_packet(
                                info.index, b as u32, &m, proto_v,
                            ));
                        }
                    }
                }
                bytes.extend(proto::update_mode_packet(
                    info.index,
                    mode as u32,
                    &full_brightness(info.modes[mode].clone()),
                    proto_v,
                ));
            }
        } else {
            // Static fallback: the color lives in the mode itself.
            let mut m = full_brightness(info.modes[mode].clone());
            if let Some(c) = static_color {
                m.colors = vec![c];
            }
            bytes = proto::update_mode_packet(info.index, mode as u32, &m, proto_v);
        }
        Ok((
            bytes,
            (!already || !info.primed || reasserted).then_some(mode),
        ))
    }
}

/// Solid color on a controller whose "Static" mode has per-LED colors only (MSI Mystic Light
/// 185): the mode at full brightness, then every LED filled with `c`. Only for controllers
/// whose quirk row asks for it. Returns `(mode index, raw mode, packets)`.
fn per_led_static_solid(
    info: &CtrlInfo,
    c: Color,
    proto_v: u32,
) -> Option<(usize, proto::RawMode, Vec<u8>)> {
    if !info.quirk.is_some_and(|q| q.per_led_static_solid) {
        return None;
    }
    let idx = info
        .modes
        .iter()
        .position(|m| m.name.eq_ignore_ascii_case("static"))?;
    let m = full_brightness(info.modes[idx].clone());
    if m.flags & proto::flag::HAS_PER_LED_COLOR == 0
        || m.flags & proto::flag::HAS_MODE_SPECIFIC_COLOR != 0
    {
        return None;
    }
    let mut bytes = proto::update_mode_packet(info.index, idx as u32, &m, proto_v);
    bytes.extend(proto::update_leds_packet(
        info.index,
        &vec![c; info.total_leds],
    ));
    Some((idx, m, bytes))
}

/// The device's "Static" mode carrying `c` as its single mode color, if it has one.
fn static_mode_with(modes: &[proto::RawMode], c: Color) -> Option<(usize, proto::RawMode)> {
    let idx = modes
        .iter()
        .position(|m| m.name.eq_ignore_ascii_case("static"))?;
    let mut m = full_brightness(modes[idx].clone());
    if m.flags & proto::flag::HAS_MODE_SPECIFIC_COLOR == 0 || m.colors_max == 0 {
        return None;
    }
    let n = (m.colors_min.max(1) as usize).min(m.colors_max as usize);
    m.colors = vec![c; n];
    Some((idx, m))
}

/// Raises a mode's hardware brightness to its maximum. The app scales brightness in software,
/// so a low value stored on the device (left by a vendor app or a previous session) would
/// otherwise dim every color the app writes.
fn full_brightness(mut m: proto::RawMode) -> proto::RawMode {
    if m.flags & proto::flag::HAS_BRIGHTNESS != 0 {
        m.brightness = m.brightness_min.max(m.brightness_max);
    }
    m
}

/// Mode used to force a real mode transition: "Static" (set to the target color), else "Off".
/// Static first, because some devices (e.g. Cooler Master mice) stay dark if left in "Off".
fn bounce_mode(modes: &[proto::RawMode], not: usize) -> Option<usize> {
    ["static", "off"].iter().find_map(|n| {
        modes
            .iter()
            .position(|m| m.name.eq_ignore_ascii_case(n))
            .filter(|&i| i != not)
    })
}

fn pad(colors: &[Color], len: usize) -> Vec<Color> {
    let mut v: Vec<Color> = colors.iter().copied().take(len).collect();
    v.resize(len, Color::BLACK);
    v
}

fn first_color(spec: &ColorSpec) -> Option<Color> {
    match spec {
        ColorSpec::Solid(c) => Some(*c),
        ColorSpec::PerLed(v) => v.first().copied(),
    }
}

/// Re-read every controller and replace the cached device list.
async fn reload_shared(shared: &Shared, client: &Arc<Client>) -> Result<usize, BackendError> {
    let list = client.load_all().await?;
    let converted = convert::convert_all(&list, client.protocol());
    let n = converted.len();
    let mut g = shared.lock();
    g.devices = converted.iter().map(|(d, _)| d.clone()).collect();
    g.ctrls = converted.into_iter().map(|(d, i)| (d.id, i)).collect();
    Ok(n)
}

// ---------------------------------------------------------------------------------------------
// Manager task
// ---------------------------------------------------------------------------------------------

struct Manager {
    settings: OpenRgbSettings,
    shared: Arc<Shared>,
    events: mpsc::Sender<BackendEvent>,
}

impl Manager {
    async fn set_status(&self, status: BackendStatus) {
        {
            let mut g = self.shared.lock();
            if g.status.as_ref() == Some(&status) {
                return;
            }
            g.status = Some(status.clone());
        }
        let _ = self.events.send(BackendEvent::Status(ID, status)).await;
    }

    fn is_local(&self) -> bool {
        matches!(
            self.settings.host.as_str(),
            "127.0.0.1" | "localhost" | "::1" | "[::1]"
        )
    }

    /// One connection attempt, launching OpenRGB if allowed and needed.
    async fn connect_once(&mut self) -> Result<Client, BackendStatus> {
        let (host, port) = (self.settings.host.clone(), self.settings.port);
        let err = match Client::connect(&host, port, CLIENT_NAME).await {
            Ok(c) => return Ok(c),
            Err(e) => e,
        };
        let down = |reason: String, hint| BackendStatus::Unavailable { reason, hint };
        if !self.settings.auto_launch || !self.is_local() {
            return Err(down(
                format!("OpenRGB server not reachable at {host}:{port} ({err})"),
                Some(Hint::StartOpenRgbServer),
            ));
        }
        // One process-wide launch path (shared with the manual command): never a second
        // OpenRGB.exe, and an already running one is only waited for.
        match launcher::ensure_server(&self.settings).await {
            Ok(_) => Client::connect(&host, port, CLIENT_NAME)
                .await
                .map_err(|e| {
                    down(
                        format!("OpenRGB server refused the connection ({e})"),
                        Some(Hint::StartOpenRgbServer),
                    )
                }),
            Err(launcher::LaunchError::NotFound) => Err(down(
                "OpenRGB is not installed".into(),
                Some(Hint::InstallOpenRgb),
            )),
            Err(launcher::LaunchError::Spawn(e)) => Err(down(e, Some(Hint::StartOpenRgbServer))),
            Err(launcher::LaunchError::NoResponse(_)) => Err(down(
                format!("OpenRGB started but its SDK server is not answering on port {port}"),
                Some(Hint::StartOpenRgbServer),
            )),
        }
    }

    async fn reload(&self, client: &Arc<Client>) -> Result<usize, BackendError> {
        reload_shared(&self.shared, client).await
    }

    async fn run(mut self) {
        let mut backoff = BACKOFF_MIN;
        self.set_status(BackendStatus::Connecting).await;
        loop {
            match self.connect_once().await {
                Ok(client) => {
                    let client = Arc::new(client);
                    self.shared.lock().client = Some(client.clone());
                    match self.reload(&client).await {
                        Ok(n) => {
                            backoff = BACKOFF_MIN;
                            self.set_status(BackendStatus::Connected {
                                detail: format!(
                                    "OpenRGB SDK protocol {}, {n} devices",
                                    client.protocol()
                                ),
                            })
                            .await;
                            let _ = self.events.send(BackendEvent::DevicesChanged(ID)).await;
                            self.serve(&client).await;
                        }
                        Err(e) => tracing::warn!("openrgb: initial load failed: {e}"),
                    }
                    {
                        let mut g = self.shared.lock();
                        g.client = None;
                        g.devices.clear();
                        g.ctrls.clear();
                    }
                    self.set_status(BackendStatus::Unavailable {
                        reason: "connection to OpenRGB lost".into(),
                        hint: Some(Hint::StartOpenRgbServer),
                    })
                    .await;
                }
                Err(status) => self.set_status(status).await,
            }
            tokio::select! {
                _ = sleep(backoff) => backoff = (backoff * 2).min(BACKOFF_MAX),
                _ = self.shared.kick.notified() => backoff = BACKOFF_MIN,
            }
        }
    }

    /// Idle until the connection drops. Reloads on device-list changes and explicit kicks.
    async fn serve(&self, client: &Arc<Client>) {
        let list_updated = client.list_updated();
        loop {
            tokio::select! {
                _ = client.closed() => return,
                _ = list_updated.notified() => {
                    sleep(LIST_DEBOUNCE).await;
                    // Drop notifications that arrived during the debounce window.
                    let _ = tokio::time::timeout(Duration::from_millis(1), list_updated.notified()).await;
                }
                _ = self.shared.kick.notified() => {}
            }
            match self.reload(client).await {
                Ok(_) => {
                    let _ = self.events.send(BackendEvent::DevicesChanged(ID)).await;
                }
                Err(e) => {
                    tracing::warn!("openrgb: reload failed: {e}");
                    if client.is_closed() {
                        return;
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Backend trait
// ---------------------------------------------------------------------------------------------

#[async_trait]
impl Backend for OpenRgbBackend {
    fn id(&self) -> &'static str {
        ID
    }

    async fn start(&mut self, events: mpsc::Sender<BackendEvent>) -> Result<(), BackendError> {
        if let Some(t) = self.task.take() {
            t.abort();
        }
        self.shared.lock().events = Some(events.clone());
        let mgr = Manager {
            settings: self.settings.clone(),
            shared: self.shared.clone(),
            events,
        };
        self.task = Some(tokio::spawn(mgr.run()));
        Ok(())
    }

    async fn stop(&mut self) {
        if let Some(t) = self.task.take() {
            t.abort();
        }
        // Dropping the client closes the socket. A server we spawned is intentionally left
        // running so lighting persists after the app exits.
        let mut g = self.shared.lock();
        g.client = None;
        g.devices.clear();
        g.ctrls.clear();
        g.status = None;
        g.events = None;
    }

    fn status(&self) -> BackendStatus {
        self.shared
            .lock()
            .status
            .clone()
            .unwrap_or(BackendStatus::Disabled)
    }

    async fn devices(&self) -> Result<Vec<Device>, BackendError> {
        self.client()?;
        Ok(self.shared.lock().devices.clone())
    }

    async fn rescan(&mut self) -> Result<(), BackendError> {
        match self.client() {
            Ok(c) => {
                // Ask the server to re-detect hardware; it answers with DEVICE_LIST_UPDATED.
                // Older servers cannot, so just reload what they already know.
                if c.rescan_devices().await.is_err() {
                    self.shared.kick.notify_one();
                }
                Ok(())
            }
            Err(_) => {
                self.shared.kick.notify_one();
                Err(BackendError::NotConnected)
            }
        }
    }

    async fn set_colors(
        &self,
        dev: &DeviceId,
        zone: Option<u32>,
        colors: &ColorSpec,
    ) -> Result<(), BackendError> {
        let client = self.client()?;
        let info = self.ctrl(dev)?;

        // One solid color for the whole device: use the hardware "Static" mode. It is the
        // most widely honoured path (some devices, e.g. Cooler Master mice, ignore Direct
        // after a mode change) and the device holds the color with no further writes.
        let whole = zone.is_none() || info.zone_ranges.len() == 1;
        if let (true, ColorSpec::Solid(c)) = (whole, colors) {
            if let Some((idx, raw)) = static_mode_with(&info.modes, *c) {
                client
                    .send(&proto::update_mode_packet(
                        info.index,
                        idx as u32,
                        &raw,
                        client.protocol(),
                    ))
                    .await?;
                self.remember_mode(dev, idx, Some(raw));
                return Ok(());
            }
            if let Some((idx, raw, bytes)) = per_led_static_solid(&info, *c, client.protocol()) {
                client.send(&bytes).await?;
                self.remember_mode(dev, idx, Some(raw));
                return Ok(());
            }
        }

        let (mut bytes, switched) =
            Self::prepare_controllable(&info, client.protocol(), first_color(colors))?;

        // A zone write on a controller without real zones is a whole-controller write.
        let zone = zone.filter(|_| !info.synthetic_zone);
        match zone {
            None => {
                let list = match colors {
                    ColorSpec::Solid(c) => vec![*c; info.total_leds],
                    ColorSpec::PerLed(v) => pad(v, info.total_leds),
                };
                bytes.extend(proto::update_leds_packet(info.index, &list));
            }
            Some(z) => {
                let (_, len) = *info
                    .zone_ranges
                    .get(z as usize)
                    .ok_or_else(|| BackendError::NotFound(dev.clone()))?;
                let list = match colors {
                    ColorSpec::Solid(c) => vec![*c; len],
                    ColorSpec::PerLed(v) => pad(v, len),
                };
                bytes.extend(proto::update_zone_leds_packet(info.index, z, &list));
            }
        }
        client.send(&bytes).await?;
        if let Some(m) = switched {
            self.remember_mode(dev, m, None);
        }
        Ok(())
    }

    async fn set_mode(
        &self,
        dev: &DeviceId,
        mode: u32,
        params: &ModeParams,
    ) -> Result<(), BackendError> {
        let client = self.client()?;
        let info = self.ctrl(dev)?;
        let idx = mode as usize;
        let mut raw = info
            .modes
            .get(idx)
            .cloned()
            .ok_or(BackendError::Unsupported)?;
        convert::apply_params(&mut raw, params);
        let bytes = proto::update_mode_packet(info.index, mode, &raw, client.protocol());
        client.send(&bytes).await?;
        self.remember_mode(dev, idx, Some(raw));
        Ok(())
    }

    async fn set_hw_brightness(&self, dev: &DeviceId, v: u8) -> Result<(), BackendError> {
        let client = self.client()?;
        let info = self.ctrl(dev)?;
        let c = info.controllable.ok_or(BackendError::Unsupported)?;
        let mut raw = info.modes[c.mode].clone();
        if raw.flags & proto::flag::HAS_BRIGHTNESS == 0 {
            return Err(BackendError::Unsupported);
        }
        raw.brightness = convert::brightness_for(&raw, v);
        let bytes = proto::update_mode_packet(info.index, c.mode as u32, &raw, client.protocol());
        client.send(&bytes).await?;
        self.remember_mode(dev, c.mode, Some(raw));
        Ok(())
    }

    async fn resize_zone(&self, dev: &DeviceId, zone: u32, size: u32) -> Result<(), BackendError> {
        let client = self.client()?;
        let info = self.ctrl(dev)?;
        let (min, max) = self
            .shared
            .lock()
            .devices
            .iter()
            .find(|d| &d.id == dev)
            .and_then(|d| d.zones.get(zone as usize))
            .ok_or_else(|| BackendError::NotFound(dev.clone()))?
            .resizable
            .ok_or(BackendError::Unsupported)?;
        if size < min || size > max {
            return Err(BackendError::Protocol(format!(
                "size {size} outside {min}..={max}"
            )));
        }
        client
            .send(&proto::resize_zone_packet(info.index, zone, size))
            .await?;
        // The server does not answer; the follow-up read is ordered after the resize.
        reload_shared(&self.shared, &client).await?;
        let events = self.shared.lock().events.clone();
        if let Some(tx) = events {
            // try_send: the engine actor may be awaiting this very call, so never block on
            // its event channel. A full channel already has a refresh queued.
            let _ = tx.try_send(BackendEvent::DevicesChanged(ID));
        }
        Ok(())
    }

    async fn apply_frame(&self, frame: &[(DeviceId, Vec<Color>)]) -> Result<(), BackendError> {
        let client = self.client()?;
        let mut bytes = Vec::new();
        let mut switched = Vec::new();
        for (id, colors) in frame {
            let Ok(info) = self.ctrl(id) else { continue };
            let Ok((mut pre, sw)) =
                Self::prepare_controllable(&info, client.protocol(), colors.first().copied())
            else {
                continue;
            };
            bytes.append(&mut pre);
            bytes.extend(proto::update_leds_packet(
                info.index,
                &pad(colors, info.total_leds),
            ));
            if let Some(m) = sw {
                switched.push((id.clone(), m));
            }
        }
        if bytes.is_empty() {
            return Ok(());
        }
        client.send(&bytes).await?;
        for (id, m) in switched {
            self.remember_mode(&id, m, None);
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------------------------
// Live smoke test (read-only): `cargo test openrgb_live -- --ignored --nocapture`
// ---------------------------------------------------------------------------------------------

#[cfg(test)]
mod live {
    use super::*;

    /// Connects to a running OpenRGB server (launching it if absent) and prints discovered
    /// devices. Reads only; never writes colors or modes.
    #[tokio::test]
    #[ignore = "needs OpenRGB installed; read-only discovery"]
    async fn openrgb_live() {
        let settings = OpenRgbSettings::default();
        match launcher::locate(None) {
            Some(p) => println!("locate(): {}", p.display()),
            None => println!("locate(): not found"),
        }
        let outcome = launcher::launch(&settings).await;
        println!("launch(): {outcome:?}");
        let client = Client::connect(&settings.host, settings.port, CLIENT_NAME)
            .await
            .expect("connect");
        println!("protocol negotiated: {}", client.protocol());
        let list = client.load_all().await.expect("load controllers");
        println!("controllers: {}", list.len());
        // Field-order sanity: ranges must bracket the current values.
        for (_, c) in &list {
            for m in &c.modes {
                if m.flags & proto::flag::HAS_SPEED != 0 {
                    assert!(
                        m.speed_min.min(m.speed_max) <= m.speed
                            && m.speed <= m.speed_min.max(m.speed_max),
                        "{}: {m:?}",
                        c.name
                    );
                }
                if m.flags & proto::flag::HAS_BRIGHTNESS != 0 {
                    assert!(
                        m.brightness_min <= m.brightness && m.brightness <= m.brightness_max,
                        "{}: {m:?}",
                        c.name
                    );
                }
                assert!(m.colors_min <= m.colors_max, "{}: {m:?}", c.name);
            }
        }
        println!("mode field order verified against live data");
        for (dev, info) in convert::convert_all(&list, client.protocol()) {
            println!(
                "- [{}] {} | vendor={} kind={:?} leds={} zones={} modes={} active={:?} vid={:?} pid={:?} serial={:?}",
                info.index,
                dev.name,
                dev.vendor,
                dev.kind,
                dev.led_count,
                dev.zones.len(),
                dev.modes.len(),
                dev.active_mode,
                dev.hw.vid,
                dev.hw.pid,
                dev.hw.serial,
            );
            println!("    id={} location={}", dev.id, dev.location);
            println!(
                "    caps={:?} controllable={:?}",
                dev.caps, info.controllable
            );
            let names: Vec<_> = dev.modes.iter().map(|m| m.name.as_str()).collect();
            println!("    modes: {}", names.join(", "));
            for z in &dev.zones {
                println!(
                    "    zone {} '{}' {:?} leds={} resizable={:?}",
                    z.id,
                    z.name,
                    z.kind,
                    z.leds.len(),
                    z.resizable
                );
            }
        }
        assert!(!list.is_empty(), "server reported no controllers");
    }

    /// Lists zones and their resizable ranges. Read-only: never sends a resize.
    #[tokio::test]
    #[ignore = "needs a running OpenRGB server; read-only"]
    async fn openrgb_live_zones() {
        let settings = OpenRgbSettings::default();
        let client = Client::connect(&settings.host, settings.port, CLIENT_NAME)
            .await
            .expect("connect");
        let list = client.load_all().await.expect("load controllers");
        for (dev, _) in convert::convert_all(&list, client.protocol()) {
            let resizable = dev.zones.iter().filter(|z| z.resizable.is_some()).count();
            println!("{} ({}): {} resizable zones", dev.name, dev.id, resizable);
            for z in &dev.zones {
                if let Some((min, max)) = z.resizable {
                    println!(
                        "    zone {} '{}' leds={} range={min}..={max}",
                        z.id,
                        z.name,
                        z.leds.len()
                    );
                }
            }
        }
    }

    /// ASUS board diagnostic: dumps modes/zones and writes known colors step by step.
    /// Writes only to the controller whose name contains `ASUS`. Never saves to device.
    #[tokio::test]
    #[ignore = "needs OpenRGB server; writes colors to the ASUS board"]
    async fn openrgb_live_asus() {
        let settings = OpenRgbSettings::default();
        let client = Client::connect(&settings.host, settings.port, CLIENT_NAME)
            .await
            .expect("connect");
        let list = client.load_all().await.expect("load");
        let (idx, raw) = list
            .iter()
            .find(|(_, c)| {
                c.name
                    .contains(std::env::var("DIAG_DEV").as_deref().unwrap_or("ASUS"))
            })
            .expect("no ASUS controller");
        let idx = *idx;
        println!(
            "ASUS idx={idx} name={} loc={} active_mode={}",
            raw.name, raw.location, raw.active_mode
        );
        for (i, m) in raw.modes.iter().enumerate() {
            println!(
                "  mode {i} '{}' flags={:#x} color_mode={} colors={}..{} cols={:?} bri={} [{}..{}]",
                m.name,
                m.flags,
                m.color_mode,
                m.colors_min,
                m.colors_max,
                m.colors,
                m.brightness,
                m.brightness_min,
                m.brightness_max
            );
        }
        let mut off = 0;
        for (i, z) in raw.zones.iter().enumerate() {
            println!(
                "  zone {i} '{}' kind={} leds={} min={} max={} offset={off}",
                z.name, z.kind, z.leds_count, z.leds_min, z.leds_max
            );
            off += z.leds_count;
        }
        println!(
            "  leds.len={} colors.len={} zone_sum={off}",
            raw.leds.len(),
            raw.colors.len()
        );
        let (_, info) = convert::convert_all(&list, client.protocol())
            .into_iter()
            .find(|(_, i)| i.index == idx)
            .unwrap();
        println!(
            "  ranges={:?} total={} controllable={:?} synthetic={}",
            info.zone_ranges, info.total_leds, info.controllable, info.synthetic_zone
        );

        let pause = || tokio::time::sleep(Duration::from_secs(4));
        let green = Color { r: 0, g: 255, b: 0 };
        let red = Color { r: 255, g: 0, b: 0 };
        let blue = Color { r: 0, g: 0, b: 255 };
        let white = Color {
            r: 255,
            g: 255,
            b: 255,
        };
        let direct = info.controllable.filter(|c| c.direct).map(|c| c.mode);
        let proto = client.protocol();
        let step = std::env::var("ASUS_STEP").unwrap_or_default();
        if step.contains('a') {
            if let Some(d) = direct {
                client
                    .send(&proto::update_mode_packet(
                        idx,
                        d as u32,
                        &raw.modes[d],
                        proto,
                    ))
                    .await
                    .unwrap();
                println!("STEP a: Direct, zone0 RED(mainboard), z1 GREEN, z2 BLUE, z3 WHITE");
                let mut b = Vec::new();
                let pal = [
                    red,
                    green,
                    blue,
                    white,
                    Color {
                        r: 255,
                        g: 0,
                        b: 255,
                    },
                    Color {
                        r: 0,
                        g: 255,
                        b: 255,
                    },
                    Color {
                        r: 255,
                        g: 128,
                        b: 0,
                    },
                    Color {
                        r: 160,
                        g: 255,
                        b: 0,
                    },
                ];
                for (z, zr) in raw.zones.iter().enumerate() {
                    let c = if raw.name.contains("ASUS") {
                        [red, green, blue, white][z % 4]
                    } else {
                        pal[z % 8]
                    };
                    println!("  zone {z} '{}' -> {c:?}", zr.name);
                    b.extend(proto::update_zone_leds_packet(
                        idx,
                        z as u32,
                        &vec![c; zr.leds_count as usize],
                    ));
                }
                client.send(&b).await.unwrap();
                pause().await;
            }
        }
        if step.contains('b') {
            println!("STEP b: UPDATELEDS whole device: first 2 LEDs (mainboard) RED, rest GREEN");
            let total = info.total_leds;
            let mut v = vec![green; total];
            v[0] = red;
            if total > 1 {
                v[1] = red;
            }
            client
                .send(&proto::update_leds_packet(idx, &v))
                .await
                .unwrap();
            pause().await;
        }
        if step.contains('c') {
            if let Some(s) = raw
                .modes
                .iter()
                .position(|m| m.name.eq_ignore_ascii_case("static"))
            {
                let mut m = raw.modes[s].clone();
                m.colors = vec![blue];
                println!("STEP c: Static mode, color BLUE everywhere");
                client
                    .send(&proto::update_mode_packet(idx, s as u32, &m, proto))
                    .await
                    .unwrap();
                pause().await;
            }
        }
        if step.contains('z') {
            if let Some(d) = direct {
                client
                    .send(&proto::update_mode_packet(
                        idx,
                        d as u32,
                        &raw.modes[d],
                        proto,
                    ))
                    .await
                    .unwrap();
            }
            println!("FINAL: Direct, all green");
            client
                .send(&proto::update_leds_packet(
                    idx,
                    &vec![green; info.total_leds],
                ))
                .await
                .unwrap();
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    }
}

#[cfg(test)]
mod prepare_tests {
    use super::*;

    fn rm(name: &str, flags: u32) -> proto::RawMode {
        proto::RawMode {
            name: name.into(),
            flags,
            value: 0,
            speed_min: 0,
            speed_max: 0,
            brightness_min: 0,
            brightness_max: 0,
            colors_min: 1,
            colors_max: 1,
            speed: 0,
            brightness: 0,
            direction: 0,
            color_mode: 2,
            colors: vec![],
        }
    }

    fn info(active: i32, primed: bool, modes: Vec<proto::RawMode>) -> CtrlInfo {
        let controllable = convert::controllable_mode(&modes);
        CtrlInfo {
            index: 2,
            modes,
            active_mode: active,
            controllable,
            total_leds: 4,
            zone_ranges: vec![(0, 4)],
            synthetic_zone: false,
            primed,
            quirk: None,
            asserts: 0,
        }
    }

    #[derive(Debug, PartialEq)]
    enum Op {
        Mode(u32),
        Leds(Vec<Color>),
    }

    /// Mode and LED writes of a packet stream, in order.
    fn ops(bytes: &[u8]) -> Vec<Op> {
        let (mut i, mut out) = (0, vec![]);
        while i + 16 <= bytes.len() {
            let id = u32::from_le_bytes(bytes[i + 8..i + 12].try_into().unwrap());
            let sz = u32::from_le_bytes(bytes[i + 12..i + 16].try_into().unwrap()) as usize;
            let body = &bytes[i + 16..i + 16 + sz];
            if id == proto::pkt::UPDATE_MODE {
                out.push(Op::Mode(u32::from_le_bytes(body[4..8].try_into().unwrap())));
            } else if id == proto::pkt::UPDATE_LEDS {
                let n = u16::from_le_bytes(body[4..6].try_into().unwrap()) as usize;
                out.push(Op::Leds(
                    (0..n)
                        .map(|k| {
                            let c = &body[6 + 4 * k..];
                            Color::new(c[0], c[1], c[2])
                        })
                        .collect(),
                ));
            }
            i += 16 + sz;
        }
        out
    }

    /// MSI-like: Direct, plus Static that has per-LED colors but no mode-specific color.
    fn msi_modes() -> Vec<proto::RawMode> {
        let mut st = rm(
            "Static",
            proto::flag::HAS_PER_LED_COLOR | proto::flag::HAS_BRIGHTNESS,
        );
        st.colors_min = 0;
        st.colors_max = 0;
        st.color_mode = 1;
        st.brightness_max = 10;
        let mut d = rm("Direct", proto::flag::HAS_PER_LED_COLOR);
        d.color_mode = 1;
        vec![d, st]
    }

    fn msi_info(active: i32, primed: bool, asserts: u8) -> CtrlInfo {
        let mut i = info(active, primed, msi_modes());
        i.quirk = quirks::find(
            "MSI",
            "MSI Mystic Light Device (185-byte)",
            &["JRGB1", "JRAINBOW1"],
        );
        assert!(i.quirk.is_some());
        i.asserts = asserts;
        i
    }

    const RED: Color = Color { r: 255, g: 0, b: 0 };

    #[test]
    fn per_led_static_bounce_paints_target_color() {
        let i = msi_info(0, false, 0);
        let (b, sw) = OpenRgbBackend::prepare_controllable(&i, 5, Some(RED)).unwrap();
        let o = ops(&b);
        assert_eq!(o, vec![Op::Mode(1), Op::Leds(vec![RED; 4]), Op::Mode(0)]);
        assert_eq!(sw, Some(0));
        for op in &o {
            if let Op::Leds(v) = op {
                assert!(v.iter().any(|c| *c != Color::BLACK));
            }
        }
    }

    #[test]
    fn mode_specific_bounce_sequence_is_unchanged() {
        // ASUS / Lian Li / Cooler Master style: Static carries its color in the mode.
        let mut st = rm("Static", proto::flag::HAS_MODE_SPECIFIC_COLOR);
        st.colors_min = 1;
        st.colors_max = 1;
        let mut d = rm("Direct", proto::flag::HAS_PER_LED_COLOR);
        d.color_mode = 1;
        let i = info(0, false, vec![d, st]);
        let (b, _) = OpenRgbBackend::prepare_controllable(&i, 5, Some(RED)).unwrap();
        // Two mode writes, no LED write, and the bounce mode carries the target color.
        assert_eq!(ops(&b), vec![Op::Mode(1), Op::Mode(0)]);
        let first = &b[..16 + u32::from_le_bytes(b[12..16].try_into().unwrap()) as usize];
        let mut m = i.modes[1].clone();
        m.colors = vec![RED];
        assert_eq!(first, &proto::update_mode_packet(2, 1, &m, 5)[..]);
        // No quirk: never re-asserts.
        let (b, sw) = OpenRgbBackend::prepare_controllable(
            &info(0, true, vec![rm("Direct", proto::flag::HAS_PER_LED_COLOR)]),
            5,
            Some(RED),
        )
        .unwrap();
        assert!(b.is_empty() && sw.is_none());
    }

    #[test]
    fn msi_reasserts_direct_once_after_first_frame() {
        let (b, sw) =
            OpenRgbBackend::prepare_controllable(&msi_info(0, true, 1), 5, Some(RED)).unwrap();
        assert_eq!(ops(&b), vec![Op::Mode(0)]);
        assert_eq!(sw, Some(0));
        let (b, sw) =
            OpenRgbBackend::prepare_controllable(&msi_info(0, true, 2), 5, Some(RED)).unwrap();
        assert!(b.is_empty() && sw.is_none());
    }

    #[test]
    fn solid_fallback_only_for_allowlisted_controller() {
        let on = msi_info(0, true, 2);
        let (idx, m, bytes) = per_led_static_solid(&on, RED, 5).unwrap();
        assert_eq!(idx, 1);
        assert_eq!(m.brightness, 10);
        assert_eq!(ops(&bytes), vec![Op::Mode(1), Op::Leds(vec![RED; 4])]);
        let off = info(0, true, msi_modes());
        assert!(per_led_static_solid(&off, RED, 5).is_none());
    }

    /// Mode indices of every UPDATE_MODE packet in `bytes`.
    fn mode_writes(bytes: &[u8]) -> Vec<u32> {
        let (mut i, mut out) = (0, vec![]);
        while i + 16 <= bytes.len() {
            let id = u32::from_le_bytes(bytes[i + 8..i + 12].try_into().unwrap());
            let sz = u32::from_le_bytes(bytes[i + 12..i + 16].try_into().unwrap()) as usize;
            if id == proto::pkt::UPDATE_MODE {
                out.push(u32::from_le_bytes(
                    bytes[i + 20..i + 24].try_into().unwrap(),
                ));
            }
            i += 16 + sz;
        }
        out
    }

    fn modes() -> Vec<proto::RawMode> {
        vec![
            rm("Direct", proto::flag::HAS_PER_LED_COLOR),
            rm("Static", proto::flag::HAS_MODE_SPECIFIC_COLOR),
        ]
    }

    #[test]
    fn unprimed_direct_bounces_through_static() {
        let i = info(0, false, modes());
        let (b, sw) = OpenRgbBackend::prepare_controllable(&i, 5, None).unwrap();
        assert_eq!(mode_writes(&b), vec![1, 0]);
        assert_eq!(sw, Some(0));
    }

    #[test]
    fn primed_direct_sends_nothing() {
        let i = info(0, true, modes());
        let (b, sw) = OpenRgbBackend::prepare_controllable(&i, 5, None).unwrap();
        assert!(b.is_empty() && sw.is_none());
    }

    #[test]
    fn inactive_direct_is_a_plain_switch() {
        let i = info(1, true, modes());
        let (b, _) = OpenRgbBackend::prepare_controllable(&i, 5, None).unwrap();
        assert_eq!(mode_writes(&b), vec![0]);
    }

    #[test]
    fn static_mode_with_sets_single_color() {
        let mut s = rm("Static", proto::flag::HAS_MODE_SPECIFIC_COLOR);
        s.colors_min = 1;
        s.colors_max = 1;
        let ms = vec![rm("Direct", proto::flag::HAS_PER_LED_COLOR), s];
        let red = Color { r: 255, g: 0, b: 0 };
        let (i, m) = static_mode_with(&ms, red).unwrap();
        assert_eq!((i, m.colors), (1, vec![red]));
        assert!(static_mode_with(&ms[..1], red).is_none());
    }

    #[test]
    fn mode_writes_use_full_hardware_brightness() {
        let mut s = rm(
            "Static",
            proto::flag::HAS_MODE_SPECIFIC_COLOR | proto::flag::HAS_BRIGHTNESS,
        );
        s.colors_min = 1;
        s.colors_max = 1;
        s.brightness_min = 0;
        s.brightness_max = 4;
        s.brightness = 1;
        let (_, m) = static_mode_with(&[s], Color { r: 0, g: 255, b: 0 }).unwrap();
        assert_eq!(m.brightness, 4);
    }

    #[test]
    fn no_bounce_mode_falls_back_to_single_write() {
        let i = info(0, false, vec![rm("Direct", proto::flag::HAS_PER_LED_COLOR)]);
        let (b, _) = OpenRgbBackend::prepare_controllable(&i, 5, None).unwrap();
        assert_eq!(mode_writes(&b), vec![0]);
    }
}
