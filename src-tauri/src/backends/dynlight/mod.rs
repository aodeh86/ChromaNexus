//! Windows Dynamic Lighting (HID LampArray) backend. Author: Adel Odeh (AO).
//!
//! WinRT objects live on one dedicated MTA thread (`worker`); this type only owns channels.
//! See `NOTES.md` for the foreground vs ambient control findings.

use std::sync::mpsc as std_mpsc;
use std::sync::Arc;

use async_trait::async_trait;
use tokio::sync::{mpsc, oneshot};

use crate::backend::{Backend, BackendError, BackendEvent};
use crate::model::{BackendStatus, Color, ColorSpec, Device, DeviceId, ModeParams};

pub mod convert;
mod worker;

use worker::{Cmd, Shared};

const ID: &str = "dynlight";

pub struct DynLightBackend {
    shared: Arc<Shared>,
    tx: Option<std_mpsc::Sender<Cmd>>,
}

impl Default for DynLightBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl DynLightBackend {
    pub fn new() -> Self {
        Self {
            shared: Arc::new(Shared::default()),
            tx: None,
        }
    }

    fn key(dev: &DeviceId) -> Result<String, BackendError> {
        dev.0
            .strip_prefix("dynlight:")
            .map(str::to_string)
            .ok_or_else(|| BackendError::NotFound(dev.clone()))
    }

    async fn call(
        &self,
        make: impl FnOnce(oneshot::Sender<Result<(), BackendError>>) -> Cmd,
    ) -> Result<(), BackendError> {
        let tx = self.tx.as_ref().ok_or(BackendError::NotConnected)?;
        let (r_tx, r_rx) = oneshot::channel();
        tx.send(make(r_tx))
            .map_err(|_| BackendError::NotConnected)?;
        r_rx.await.map_err(|_| BackendError::NotConnected)?
    }
}

#[async_trait]
impl Backend for DynLightBackend {
    fn id(&self) -> &'static str {
        ID
    }

    async fn start(&mut self, events: mpsc::Sender<BackendEvent>) -> Result<(), BackendError> {
        self.stop().await;
        let (tx, rx) = std_mpsc::channel();
        let shared = self.shared.clone();
        let worker_tx = tx.clone();
        std::thread::Builder::new()
            .name("dynlight-mta".into())
            .spawn(move || worker::run(worker_tx, rx, events, shared))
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

    async fn set_colors(
        &self,
        dev: &DeviceId,
        zone: Option<u32>,
        colors: &ColorSpec,
    ) -> Result<(), BackendError> {
        let id = Self::key(dev)?;
        let spec = colors.clone();
        self.call(|reply| Cmd::SetColors {
            id,
            zone,
            spec,
            reply,
        })
        .await
    }

    /// LampArray has no hardware effect modes.
    async fn set_mode(&self, _: &DeviceId, _: u32, _: &ModeParams) -> Result<(), BackendError> {
        Err(BackendError::Unsupported)
    }

    async fn set_hw_brightness(&self, dev: &DeviceId, v: u8) -> Result<(), BackendError> {
        let id = Self::key(dev)?;
        self.call(|reply| Cmd::Brightness {
            id,
            percent: v,
            reply,
        })
        .await
    }

    async fn apply_frame(&self, frame: &[(DeviceId, Vec<Color>)]) -> Result<(), BackendError> {
        let frame: Vec<(String, Vec<Color>)> = frame
            .iter()
            .filter_map(|(d, c)| Self::key(d).ok().map(|k| (k, c.clone())))
            .collect();
        if frame.is_empty() {
            return Ok(());
        }
        self.call(|reply| Cmd::Frame { frame, reply }).await
    }
}

/// Read-only live check: `cargo test dynlight_live -- --ignored --nocapture`.
#[cfg(test)]
mod live {
    use super::*;

    #[tokio::test]
    #[ignore = "needs Windows 11 Dynamic Lighting hardware; read-only discovery"]
    async fn dynlight_live() {
        let (tx, mut rx) = mpsc::channel(32);
        let mut b = DynLightBackend::new();
        b.start(tx).await.unwrap();
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(8);
        while let Ok(Some(ev)) = tokio::time::timeout_at(deadline, rx.recv()).await {
            println!("event: {ev:?}");
            if matches!(ev, BackendEvent::DevicesChanged(_)) {
                break;
            }
        }
        println!("status: {:?}", b.status());
        for d in b.devices().await.unwrap() {
            println!(
                "- {} | {:?} leds={} zones={} available={} vid={:?} pid={:?}",
                d.name,
                d.kind,
                d.led_count,
                d.zones.len(),
                d.available,
                d.hw.vid,
                d.hw.pid
            );
        }
        b.stop().await;
    }
}
