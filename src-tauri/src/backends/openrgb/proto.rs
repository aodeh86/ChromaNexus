//! Minimal OpenRGB SDK client (protocol versions 0..=5).
//!
//! Own implementation instead of the `openrgb2` crate: that crate never listens for
//! `DEVICE_LIST_UPDATED`, hides zone/LED data behind `pub(crate)` accessors, panics on a
//! missing active mode and is GPL-2.0 licensed. Author: Adel Odeh (AO).
//!
//! Wire format: little endian. Header = `ORGB` + device index + packet id + payload size.
//! We cap the negotiated protocol at 5 (no acknowledgements, plain controller indices),
//! which every OpenRGB server from 0.9 onwards still accepts.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::net::TcpStream;
use tokio::sync::{oneshot, watch, Notify};
use tokio::task::JoinHandle;
use tokio::time::{timeout, Instant};

use crate::backend::BackendError;
use crate::model::Color;

/// Highest protocol version this client speaks.
pub const MAX_PROTOCOL: u32 = 5;
/// Connect timeout (plan: 500 ms).
pub const CONNECT_TIMEOUT: Duration = Duration::from_millis(500);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(3);
const WRITE_TIMEOUT: Duration = Duration::from_secs(2);
const MAGIC: [u8; 4] = *b"ORGB";
/// Sanity cap for a single packet body.
const MAX_BODY: usize = 32 * 1024 * 1024;

pub mod pkt {
    pub const REQUEST_CONTROLLER_COUNT: u32 = 0;
    pub const REQUEST_CONTROLLER_DATA: u32 = 1;
    pub const REQUEST_PROTOCOL_VERSION: u32 = 40;
    pub const SET_CLIENT_NAME: u32 = 50;
    pub const DEVICE_LIST_UPDATED: u32 = 100;
    pub const RESCAN_DEVICES: u32 = 140;
    pub const RESIZE_ZONE: u32 = 1000;
    pub const UPDATE_LEDS: u32 = 1050;
    pub const UPDATE_ZONE_LEDS: u32 = 1051;
    pub const UPDATE_SINGLE_LED: u32 = 1052;
    pub const UPDATE_MODE: u32 = 1101;
}

/// Mode flag bits (`MODE_FLAG_*`).
pub mod flag {
    pub const HAS_SPEED: u32 = 1 << 0;
    pub const HAS_DIRECTION_LR: u32 = 1 << 1;
    pub const HAS_DIRECTION_UD: u32 = 1 << 2;
    pub const HAS_DIRECTION_HV: u32 = 1 << 3;
    pub const HAS_DIRECTION: u32 = HAS_DIRECTION_LR | HAS_DIRECTION_UD | HAS_DIRECTION_HV;
    pub const HAS_BRIGHTNESS: u32 = 1 << 4;
    pub const HAS_PER_LED_COLOR: u32 = 1 << 5;
    pub const HAS_MODE_SPECIFIC_COLOR: u32 = 1 << 6;
    pub const HAS_RANDOM_COLOR: u32 = 1 << 7;
}

// ---------------------------------------------------------------------------------------------
// Raw data (what the server sends)
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawMode {
    pub name: String,
    pub value: i32,
    pub flags: u32,
    pub speed_min: u32,
    pub speed_max: u32,
    pub brightness_min: u32,
    pub brightness_max: u32,
    pub colors_min: u32,
    pub colors_max: u32,
    pub speed: u32,
    pub brightness: u32,
    pub direction: u32,
    /// 0 none, 1 per-LED, 2 mode specific, 3 random.
    pub color_mode: u32,
    pub colors: Vec<Color>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawZone {
    pub name: String,
    /// 0 single, 1 linear, 2 matrix, 3 linear loop, 4/5 matrix loop, 6 segmented.
    pub kind: u32,
    pub leds_min: u32,
    pub leds_max: u32,
    pub leds_count: u32,
    /// `(width, height)` when the zone carries a matrix map.
    pub matrix: Option<(u32, u32)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawLed {
    pub name: String,
    pub value: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawController {
    pub device_type: i32,
    pub name: String,
    pub vendor: String,
    pub description: String,
    pub version: String,
    pub serial: String,
    pub location: String,
    pub active_mode: i32,
    pub modes: Vec<RawMode>,
    pub zones: Vec<RawZone>,
    pub leds: Vec<RawLed>,
    pub colors: Vec<Color>,
}

// ---------------------------------------------------------------------------------------------
// Encoding helpers
// ---------------------------------------------------------------------------------------------

fn proto_err(msg: impl Into<String>) -> BackendError {
    BackendError::Protocol(msg.into())
}

pub(crate) struct Rd<'a> {
    b: &'a [u8],
    p: usize,
}

impl<'a> Rd<'a> {
    pub(crate) fn new(b: &'a [u8]) -> Self {
        Self { b, p: 0 }
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8], BackendError> {
        let end = self
            .p
            .checked_add(n)
            .filter(|e| *e <= self.b.len())
            .ok_or_else(|| proto_err("truncated packet"))?;
        let s = &self.b[self.p..end];
        self.p = end;
        Ok(s)
    }
    pub(crate) fn u16(&mut self) -> Result<u16, BackendError> {
        let s = self.take(2)?;
        Ok(u16::from_le_bytes([s[0], s[1]]))
    }
    pub(crate) fn u32(&mut self) -> Result<u32, BackendError> {
        let s = self.take(4)?;
        Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    }
    pub(crate) fn i32(&mut self) -> Result<i32, BackendError> {
        Ok(self.u32()? as i32)
    }
    /// u16 length (includes the trailing NUL) + bytes.
    pub(crate) fn string(&mut self) -> Result<String, BackendError> {
        let len = self.u16()? as usize;
        let raw = self.take(len)?;
        let raw = match raw.iter().position(|b| *b == 0) {
            Some(i) => &raw[..i],
            None => raw,
        };
        Ok(String::from_utf8_lossy(raw).into_owned())
    }
    /// 4 bytes per color (r, g, b, padding).
    fn color(&mut self) -> Result<Color, BackendError> {
        let s = self.take(4)?;
        Ok(Color::new(s[0], s[1], s[2]))
    }
    fn colors(&mut self) -> Result<Vec<Color>, BackendError> {
        let n = self.u16()? as usize;
        (0..n).map(|_| self.color()).collect()
    }
}

#[derive(Default)]
pub(crate) struct Wr(pub Vec<u8>);

impl Wr {
    pub(crate) fn u16(&mut self, v: u16) -> &mut Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    pub(crate) fn u32(&mut self, v: u32) -> &mut Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    pub(crate) fn string(&mut self, s: &str) -> &mut Self {
        self.u16((s.len() + 1) as u16);
        self.0.extend_from_slice(s.as_bytes());
        self.0.push(0);
        self
    }
    fn color(&mut self, c: Color) -> &mut Self {
        self.0.extend_from_slice(&[c.r, c.g, c.b, 0]);
        self
    }
    fn colors(&mut self, cs: &[Color]) -> &mut Self {
        self.u16(cs.len().min(u16::MAX as usize) as u16);
        for c in cs.iter().take(u16::MAX as usize) {
            self.color(*c);
        }
        self
    }
}

/// Parse a `REQUEST_CONTROLLER_DATA` response body.
pub fn parse_controller(data: &[u8], proto: u32) -> Result<RawController, BackendError> {
    let mut r = Rd::new(data);
    let _size = r.u32()?;
    let device_type = r.i32()?;
    let name = r.string()?;
    let vendor = if proto >= 1 {
        r.string()?
    } else {
        String::new()
    };
    let description = r.string()?;
    let version = r.string()?;
    let serial = r.string()?;
    let location = r.string()?;
    let num_modes = r.u16()? as usize;
    let active_mode = r.i32()?;
    let mut modes = Vec::with_capacity(num_modes);
    for _ in 0..num_modes {
        modes.push(parse_mode(&mut r, proto)?);
    }
    let num_zones = r.u16()? as usize;
    let mut zones = Vec::with_capacity(num_zones);
    for _ in 0..num_zones {
        zones.push(parse_zone(&mut r, proto)?);
    }
    let num_leds = r.u16()? as usize;
    let mut leds = Vec::with_capacity(num_leds);
    for _ in 0..num_leds {
        let name = r.string()?;
        let value = r.u32()?;
        leds.push(RawLed { name, value });
    }
    let colors = r.colors()?;
    // Trailing LED alt names / flags (protocol 5) are not needed.
    Ok(RawController {
        device_type,
        name,
        vendor,
        description,
        version,
        serial,
        location,
        active_mode,
        modes,
        zones,
        leds,
        colors,
    })
}

fn parse_mode(r: &mut Rd<'_>, proto: u32) -> Result<RawMode, BackendError> {
    let name = r.string()?;
    let value = r.i32()?;
    let flags = r.u32()?;
    let speed_min = r.u32()?;
    let speed_max = r.u32()?;
    let (brightness_min, brightness_max) = if proto >= 3 {
        (r.u32()?, r.u32()?)
    } else {
        (0, 0)
    };
    let colors_min = r.u32()?;
    let colors_max = r.u32()?;
    let speed = r.u32()?;
    let brightness = if proto >= 3 { r.u32()? } else { 0 };
    let direction = r.u32()?;
    let color_mode = r.u32()?;
    let colors = r.colors()?;
    Ok(RawMode {
        name,
        value,
        flags,
        speed_min,
        speed_max,
        brightness_min,
        brightness_max,
        colors_min,
        colors_max,
        speed,
        brightness,
        direction,
        color_mode,
        colors,
    })
}

fn parse_zone(r: &mut Rd<'_>, proto: u32) -> Result<RawZone, BackendError> {
    let name = r.string()?;
    let kind = r.u32()?;
    let leds_min = r.u32()?;
    let leds_max = r.u32()?;
    let leds_count = r.u32()?;
    let matrix_len = r.u16()? as usize;
    let matrix = if matrix_len > 0 {
        let body = r.take(matrix_len)?;
        let mut m = Rd::new(body);
        let height = m.u32()?;
        let width = m.u32()?;
        Some((width, height))
    } else {
        None
    };
    if proto >= 4 {
        let segs = r.u16()? as usize;
        for _ in 0..segs {
            r.string()?;
            r.u32()?; // type
            r.u32()?; // start
            r.u32()?; // count
        }
    }
    if proto >= 5 {
        r.u32()?; // zone flags
    }
    Ok(RawZone {
        name,
        kind,
        leds_min,
        leds_max,
        leds_count,
        matrix,
    })
}

fn write_mode(w: &mut Wr, m: &RawMode, proto: u32) {
    w.string(&m.name);
    w.u32(m.value as u32)
        .u32(m.flags)
        .u32(m.speed_min)
        .u32(m.speed_max);
    if proto >= 3 {
        w.u32(m.brightness_min).u32(m.brightness_max);
    }
    w.u32(m.colors_min).u32(m.colors_max).u32(m.speed);
    if proto >= 3 {
        w.u32(m.brightness);
    }
    w.u32(m.direction).u32(m.color_mode).colors(&m.colors);
}

/// Serialize a controller the way a server would. Used by tests and fixtures.
pub fn encode_controller(c: &RawController, proto: u32) -> Vec<u8> {
    let mut w = Wr::default();
    w.u32(0); // size placeholder
    w.u32(c.device_type as u32);
    w.string(&c.name);
    if proto >= 1 {
        w.string(&c.vendor);
    }
    w.string(&c.description)
        .string(&c.version)
        .string(&c.serial)
        .string(&c.location);
    w.u16(c.modes.len() as u16).u32(c.active_mode as u32);
    for m in &c.modes {
        write_mode(&mut w, m, proto);
    }
    w.u16(c.zones.len() as u16);
    for z in &c.zones {
        w.string(&z.name)
            .u32(z.kind)
            .u32(z.leds_min)
            .u32(z.leds_max)
            .u32(z.leds_count);
        match z.matrix {
            Some((width, height)) => {
                let len = 8 + 4 * width * height;
                w.u16(len as u16).u32(height).u32(width);
                for i in 0..width * height {
                    w.u32(i);
                }
            }
            None => {
                w.u16(0);
            }
        }
        if proto >= 4 {
            w.u16(0);
        }
        if proto >= 5 {
            w.u32(0);
        }
    }
    w.u16(c.leds.len() as u16);
    for l in &c.leds {
        w.string(&l.name).u32(l.value);
    }
    w.colors(&c.colors);
    if proto >= 5 {
        w.u16(0).u32(0); // alt names, flags
    }
    let total = w.0.len() as u32;
    w.0[0..4].copy_from_slice(&total.to_le_bytes());
    w.0
}

// ---------------------------------------------------------------------------------------------
// Packet builders (header included, ready to write)
// ---------------------------------------------------------------------------------------------

pub fn frame(dev: u32, id: u32, payload: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(16 + payload.len());
    v.extend_from_slice(&MAGIC);
    v.extend_from_slice(&dev.to_le_bytes());
    v.extend_from_slice(&id.to_le_bytes());
    v.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    v.extend_from_slice(payload);
    v
}

/// `NET_PACKET_ID_RGBCONTROLLER_RESIZEZONE`: zone index and new size, both i32.
pub fn resize_zone_packet(dev: u32, zone: u32, size: u32) -> Vec<u8> {
    let mut w = Wr::default();
    w.u32(zone).u32(size);
    frame(dev, pkt::RESIZE_ZONE, &w.0)
}

pub fn update_leds_packet(dev: u32, colors: &[Color]) -> Vec<u8> {
    let n = colors.len().min(u16::MAX as usize);
    let size = 4 + 2 + 4 * n as u32;
    let mut w = Wr::default();
    w.u32(size).colors(&colors[..n]);
    frame(dev, pkt::UPDATE_LEDS, &w.0)
}

pub fn update_zone_leds_packet(dev: u32, zone: u32, colors: &[Color]) -> Vec<u8> {
    let n = colors.len().min(u16::MAX as usize);
    let size = 4 + 4 + 2 + 4 * n as u32;
    let mut w = Wr::default();
    w.u32(size).u32(zone).colors(&colors[..n]);
    frame(dev, pkt::UPDATE_ZONE_LEDS, &w.0)
}

pub fn update_mode_packet(dev: u32, index: u32, mode: &RawMode, proto: u32) -> Vec<u8> {
    let mut body = Wr::default();
    body.u32(index);
    write_mode(&mut body, mode, proto);
    let mut w = Wr::default();
    w.u32(body.0.len() as u32 + 4);
    w.0.extend_from_slice(&body.0);
    frame(dev, pkt::UPDATE_MODE, &w.0)
}

// ---------------------------------------------------------------------------------------------
// Client
// ---------------------------------------------------------------------------------------------

/// How long a late response to a timed-out request is still recognised and dropped.
const STALE_TTL: Duration = Duration::from_secs(10);

/// Response routing state. Exchanges are serialised (see `Client::exchange`), so at most one
/// waiter exists at a time; `stale` remembers timed-out requests whose late answer must be
/// discarded instead of being handed to the next request with the same key.
#[derive(Default)]
struct PendingState {
    waiters: HashMap<(u32, u32), oneshot::Sender<Vec<u8>>>,
    stale: HashMap<(u32, u32), Instant>,
}

type Pending = Arc<Mutex<PendingState>>;

impl PendingState {
    /// Route a response: to its waiter, or drop it when stale or unexpected.
    fn route(&mut self, key: (u32, u32), body: Vec<u8>) {
        self.stale.retain(|_, t| t.elapsed() < STALE_TTL);
        if self.stale.remove(&key).is_some() {
            return;
        }
        if let Some(tx) = self.waiters.remove(&key) {
            let _ = tx.send(body);
        }
    }
}

/// Connected SDK client. Reader task routes responses and surfaces `DEVICE_LIST_UPDATED`.
pub struct Client {
    writer: tokio::sync::Mutex<OwnedWriteHalf>,
    pending: Pending,
    /// Held for a whole request/response exchange: overlapping requests cannot steal each
    /// other's responses.
    exchange: tokio::sync::Mutex<()>,
    proto: u32,
    list_updated: Arc<Notify>,
    closed: watch::Receiver<bool>,
    reader: JoinHandle<()>,
}

impl Drop for Client {
    fn drop(&mut self) {
        self.reader.abort();
    }
}

/// `read_exact` without tokio's `io-util` feature.
pub(crate) async fn read_exact(rd: &OwnedReadHalf, buf: &mut [u8]) -> std::io::Result<()> {
    let mut off = 0;
    while off < buf.len() {
        rd.readable().await?;
        match rd.try_read(&mut buf[off..]) {
            Ok(0) => return Err(std::io::ErrorKind::UnexpectedEof.into()),
            Ok(n) => off += n,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// `write_all` without tokio's `io-util` feature.
pub(crate) async fn write_all(wr: &OwnedWriteHalf, buf: &[u8]) -> std::io::Result<()> {
    let mut off = 0;
    while off < buf.len() {
        wr.writable().await?;
        match wr.try_write(&buf[off..]) {
            Ok(0) => return Err(std::io::ErrorKind::WriteZero.into()),
            Ok(n) => off += n,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

async fn reader_loop(
    rd: OwnedReadHalf,
    pending: Pending,
    list_updated: Arc<Notify>,
    closed: watch::Sender<bool>,
) {
    let mut header = [0u8; 16];
    loop {
        if read_exact(&rd, &mut header).await.is_err() || header[..4] != MAGIC {
            break;
        }
        let dev = u32::from_le_bytes([header[4], header[5], header[6], header[7]]);
        let id = u32::from_le_bytes([header[8], header[9], header[10], header[11]]);
        let size = u32::from_le_bytes([header[12], header[13], header[14], header[15]]) as usize;
        if size > MAX_BODY {
            break;
        }
        let mut body = vec![0u8; size];
        if size > 0 && read_exact(&rd, &mut body).await.is_err() {
            break;
        }
        if id == pkt::DEVICE_LIST_UPDATED {
            list_updated.notify_one();
            continue;
        }
        if let Ok(mut p) = pending.lock() {
            p.route((id, dev), body);
        }
    }
    if let Ok(mut p) = pending.lock() {
        p.waiters.clear();
        p.stale.clear();
    }
    let _ = closed.send(true);
}

impl Client {
    /// Connect, negotiate the protocol version and announce `client_name`.
    pub async fn connect(host: &str, port: u16, client_name: &str) -> Result<Self, BackendError> {
        let stream = timeout(CONNECT_TIMEOUT, TcpStream::connect((host, port)))
            .await
            .map_err(|_| BackendError::Io("connect timed out".into()))?
            .map_err(|e| BackendError::Io(e.to_string()))?;
        let _ = stream.set_nodelay(true);
        let (rd, wr) = stream.into_split();
        let pending: Pending = Arc::default();
        let list_updated = Arc::new(Notify::new());
        let (closed_tx, closed_rx) = watch::channel(false);
        let reader = tokio::spawn(reader_loop(
            rd,
            pending.clone(),
            list_updated.clone(),
            closed_tx,
        ));
        let mut client = Self {
            writer: tokio::sync::Mutex::new(wr),
            pending,
            exchange: tokio::sync::Mutex::new(()),
            proto: 0,
            list_updated,
            closed: closed_rx,
            reader,
        };
        // Servers too old to know packet 40 stay silent: fall back to protocol 0.
        let server = match client
            .request(
                0,
                pkt::REQUEST_PROTOCOL_VERSION,
                &MAX_PROTOCOL.to_le_bytes(),
                Duration::from_secs(1),
                false, // old servers never answer: nothing late to expect
            )
            .await
        {
            Ok(b) if b.len() >= 4 => u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
            _ => 0,
        };
        client.proto = server.min(MAX_PROTOCOL);
        let mut name = client_name.as_bytes().to_vec();
        name.push(0);
        client.send(&frame(0, pkt::SET_CLIENT_NAME, &name)).await?;
        Ok(client)
    }

    pub fn protocol(&self) -> u32 {
        self.proto
    }

    pub fn list_updated(&self) -> Arc<Notify> {
        self.list_updated.clone()
    }

    pub fn is_closed(&self) -> bool {
        *self.closed.borrow()
    }

    /// Resolves once the connection is gone.
    pub async fn closed(&self) {
        let mut rx = self.closed.clone();
        let _ = rx.wait_for(|c| *c).await;
    }

    /// Write raw, already framed packets in a single syscall.
    pub async fn send(&self, bytes: &[u8]) -> Result<(), BackendError> {
        if self.is_closed() {
            return Err(BackendError::NotConnected);
        }
        let w = self.writer.lock().await;
        match timeout(WRITE_TIMEOUT, write_all(&w, bytes)).await {
            Ok(Ok(())) => Ok(()),
            Ok(Err(e)) => Err(BackendError::Io(e.to_string())),
            Err(_) => Err(BackendError::Io("write timed out".into())),
        }
    }

    async fn request(
        &self,
        dev: u32,
        id: u32,
        payload: &[u8],
        wait: Duration,
        track_stale: bool,
    ) -> Result<Vec<u8>, BackendError> {
        let _turn = self.exchange.lock().await;
        let key = (id, dev);
        let (tx, rx) = oneshot::channel();
        if let Ok(mut p) = self.pending.lock() {
            p.waiters.insert(key, tx);
        }
        if let Err(e) = self.send(&frame(dev, id, payload)).await {
            if let Ok(mut p) = self.pending.lock() {
                p.waiters.remove(&key);
            }
            return Err(e);
        }
        match timeout(wait, rx).await {
            Ok(Ok(body)) => Ok(body),
            Ok(Err(_)) => Err(BackendError::NotConnected),
            Err(_) => {
                if let Ok(mut p) = self.pending.lock() {
                    p.waiters.remove(&key);
                    if track_stale {
                        p.stale.insert(key, Instant::now());
                    }
                }
                Err(BackendError::Io(format!("no response to packet {id}")))
            }
        }
    }

    pub async fn controller_count(&self) -> Result<u32, BackendError> {
        let b = self
            .request(0, pkt::REQUEST_CONTROLLER_COUNT, &[], REQUEST_TIMEOUT, true)
            .await?;
        Rd::new(&b).u32()
    }

    pub async fn controller(&self, index: u32) -> Result<RawController, BackendError> {
        let b = self
            .request(
                index,
                pkt::REQUEST_CONTROLLER_DATA,
                &self.proto.to_le_bytes(),
                REQUEST_TIMEOUT,
                true,
            )
            .await?;
        parse_controller(&b, self.proto)
    }

    /// Load every controller. Controllers that fail to parse are skipped (logged), not fatal.
    pub async fn load_all(&self) -> Result<Vec<(u32, RawController)>, BackendError> {
        let count = self.controller_count().await?;
        let mut out = Vec::with_capacity(count as usize);
        for i in 0..count {
            match self.controller(i).await {
                Ok(c) => out.push((i, c)),
                Err(BackendError::Protocol(e)) => {
                    tracing::warn!("openrgb: controller {i} unreadable: {e}");
                }
                Err(e) => return Err(e),
            }
        }
        Ok(out)
    }

    /// Ask the server to re-run device detection (protocol 5+).
    pub async fn rescan_devices(&self) -> Result<(), BackendError> {
        if self.proto < 5 {
            return Err(BackendError::Unsupported);
        }
        self.send(&frame(0, pkt::RESCAN_DEVICES, &[])).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn sample_mode(name: &str, flags: u32, color_mode: u32) -> RawMode {
        RawMode {
            name: name.into(),
            value: 7,
            flags,
            speed_min: 1,
            speed_max: 5,
            brightness_min: 0,
            brightness_max: 100,
            colors_min: 0,
            colors_max: 2,
            speed: 3,
            brightness: 90,
            direction: 1,
            color_mode,
            colors: vec![Color::new(1, 2, 3)],
        }
    }

    pub(crate) fn sample_controller() -> RawController {
        RawController {
            device_type: 2,
            name: "Test GPU".into(),
            vendor: "ACME".into(),
            description: "desc".into(),
            version: "1.0".into(),
            serial: "SN1".into(),
            location: "HID: \\\\?\\HID#VID_1462&PID_4080#7&1".into(),
            active_mode: 1,
            modes: vec![
                sample_mode("Off", 0, 0),
                sample_mode("Direct", flag::HAS_PER_LED_COLOR, 1),
            ],
            zones: vec![RawZone {
                name: "Z".into(),
                kind: 2,
                leds_min: 4,
                leds_max: 4,
                leds_count: 4,
                matrix: Some((2, 2)),
            }],
            leds: (0..4)
                .map(|i| RawLed {
                    name: format!("L{i}"),
                    value: i,
                })
                .collect(),
            colors: vec![Color::BLACK; 4],
        }
    }

    #[test]
    fn controller_roundtrip_all_versions() {
        for proto in [1u32, 3, 4, 5] {
            let mut c = sample_controller();
            if proto < 3 {
                for m in &mut c.modes {
                    m.brightness = 0;
                    m.brightness_min = 0;
                    m.brightness_max = 0;
                }
            }
            let bytes = encode_controller(&c, proto);
            let back = parse_controller(&bytes, proto).unwrap();
            assert_eq!(back, c, "proto {proto}");
        }
    }

    #[test]
    fn truncated_is_error() {
        let bytes = encode_controller(&sample_controller(), 5);
        assert!(parse_controller(&bytes[..bytes.len() / 2], 5).is_err());
    }

    #[test]
    fn led_packet_layout() {
        let p = update_leds_packet(3, &[Color::new(1, 2, 3), Color::new(4, 5, 6)]);
        assert_eq!(&p[..4], b"ORGB");
        assert_eq!(u32::from_le_bytes(p[4..8].try_into().unwrap()), 3);
        assert_eq!(u32::from_le_bytes(p[8..12].try_into().unwrap()), 1050);
        let size = u32::from_le_bytes(p[12..16].try_into().unwrap());
        assert_eq!(size as usize, p.len() - 16);
        // data_size field includes itself
        assert_eq!(u32::from_le_bytes(p[16..20].try_into().unwrap()), size);
        assert_eq!(u16::from_le_bytes(p[20..22].try_into().unwrap()), 2);
        assert_eq!(&p[22..26], &[1, 2, 3, 0]);
    }

    #[test]
    fn zone_packet_layout() {
        let p = update_zone_leds_packet(0, 2, &[Color::new(9, 8, 7)]);
        let body = &p[16..];
        assert_eq!(
            u32::from_le_bytes(body[0..4].try_into().unwrap()) as usize,
            body.len()
        );
        assert_eq!(u32::from_le_bytes(body[4..8].try_into().unwrap()), 2);
        assert_eq!(u16::from_le_bytes(body[8..10].try_into().unwrap()), 1);
        assert_eq!(&body[10..14], &[9, 8, 7, 0]);
    }

    #[test]
    fn resize_zone_packet_layout() {
        let p = resize_zone_packet(3, 2, 30);
        assert_eq!(&p[0..4], b"ORGB");
        assert_eq!(u32::from_le_bytes(p[4..8].try_into().unwrap()), 3);
        assert_eq!(u32::from_le_bytes(p[8..12].try_into().unwrap()), 1000);
        assert_eq!(u32::from_le_bytes(p[12..16].try_into().unwrap()), 8);
        assert_eq!(p.len(), 24);
        assert_eq!(i32::from_le_bytes(p[16..20].try_into().unwrap()), 2);
        assert_eq!(i32::from_le_bytes(p[20..24].try_into().unwrap()), 30);
    }

    #[test]
    fn mode_packet_size_matches() {
        let m = sample_mode("Static", flag::HAS_MODE_SPECIFIC_COLOR, 2);
        for proto in [3u32, 5] {
            let p = update_mode_packet(1, 4, &m, proto);
            let body = &p[16..];
            assert_eq!(
                u32::from_le_bytes(body[0..4].try_into().unwrap()) as usize,
                body.len()
            );
            assert_eq!(u32::from_le_bytes(body[4..8].try_into().unwrap()), 4);
        }
    }

    #[tokio::test]
    async fn client_against_fake_server() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let ctrl = sample_controller();
        let encoded = encode_controller(&ctrl, 5);
        tokio::spawn(async move {
            let (s, _) = listener.accept().await.unwrap();
            let (rd, wr) = s.into_split();
            loop {
                let mut h = [0u8; 16];
                if read_exact(&rd, &mut h).await.is_err() {
                    return;
                }
                let dev = u32::from_le_bytes(h[4..8].try_into().unwrap());
                let id = u32::from_le_bytes(h[8..12].try_into().unwrap());
                let size = u32::from_le_bytes(h[12..16].try_into().unwrap()) as usize;
                let mut body = vec![0u8; size];
                read_exact(&rd, &mut body).await.unwrap();
                let reply = match id {
                    40 => Some(frame(dev, 40, &6u32.to_le_bytes())),
                    0 => Some(frame(dev, 0, &1u32.to_le_bytes())),
                    1 => Some(frame(dev, 1, &encoded)),
                    _ => None,
                };
                if let Some(r) = reply {
                    write_all(&wr, &r).await.unwrap();
                    if id == 1 {
                        write_all(&wr, &frame(0, pkt::DEVICE_LIST_UPDATED, &[]))
                            .await
                            .unwrap();
                    }
                }
            }
        });
        let c = Client::connect("127.0.0.1", port, "Chroma Nexus")
            .await
            .unwrap();
        assert_eq!(c.protocol(), 5); // capped
        let all = c.load_all().await.unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].1, ctrl);
        timeout(Duration::from_secs(1), c.list_updated().notified())
            .await
            .expect("device list notification");
    }

    /// Overlapping exchanges are serialised: each gets its own answer, in order, even when
    /// the server replies strictly one at a time.
    #[tokio::test]
    async fn concurrent_requests_do_not_cross() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let ctrl = sample_controller();
        let encoded = encode_controller(&ctrl, 5);
        tokio::spawn(async move {
            let (s, _) = listener.accept().await.unwrap();
            let (rd, wr) = s.into_split();
            loop {
                let mut h = [0u8; 16];
                if read_exact(&rd, &mut h).await.is_err() {
                    return;
                }
                let dev = u32::from_le_bytes(h[4..8].try_into().unwrap());
                let id = u32::from_le_bytes(h[8..12].try_into().unwrap());
                let size = u32::from_le_bytes(h[12..16].try_into().unwrap()) as usize;
                let mut body = vec![0u8; size];
                read_exact(&rd, &mut body).await.unwrap();
                let reply = match id {
                    40 => Some(frame(dev, 40, &5u32.to_le_bytes())),
                    0 => Some(frame(dev, 0, &1u32.to_le_bytes())),
                    1 => Some(frame(dev, 1, &encoded)),
                    _ => None,
                };
                if let Some(r) = reply {
                    write_all(&wr, &r).await.unwrap();
                }
            }
        });
        let c = Arc::new(
            Client::connect("127.0.0.1", port, "Chroma Nexus")
                .await
                .unwrap(),
        );
        let mut tasks = Vec::new();
        for _ in 0..8 {
            let c = c.clone();
            tasks.push(tokio::spawn(async move { c.load_all().await }));
        }
        for t in tasks {
            let all = t.await.unwrap().unwrap();
            assert_eq!(all.len(), 1);
            assert_eq!(all[0].1, ctrl);
        }
    }

    #[test]
    fn stale_response_is_dropped_once() {
        let mut st = PendingState::default();
        st.stale.insert((1, 0), Instant::now());
        let (tx, mut rx) = oneshot::channel();
        st.waiters.insert((1, 0), tx);
        st.route((1, 0), vec![9]); // late answer to the timed-out request
        assert!(rx.try_recv().is_err());
        st.route((1, 0), vec![7]); // the real one
        assert_eq!(rx.try_recv().unwrap(), vec![7]);
    }
}
