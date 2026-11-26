//! Backend contract. Every lighting source (OpenRGB, Dynamic Lighting, mock) implements [`Backend`].

use async_trait::async_trait;
use tokio::sync::mpsc;

use crate::effects::EffectParams;
pub use crate::model::{BackendStatus, Hint};
use crate::model::{Color, ColorSpec, Device, DeviceId, ModeParams};

pub mod mock;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BackendError {
    #[error("backend not connected")]
    NotConnected,
    #[error("device not found: {0}")]
    NotFound(DeviceId),
    #[error("operation not supported")]
    Unsupported,
    #[error("io error: {0}")]
    Io(String),
    #[error("protocol error: {0}")]
    Protocol(String),
}

/// Pushed by backends to the engine.
#[derive(Debug, Clone, PartialEq)]
pub enum BackendEvent {
    DevicesChanged(&'static str),
    Status(&'static str, BackendStatus),
    Availability(DeviceId, bool),
}

#[async_trait]
pub trait Backend: Send + Sync {
    fn id(&self) -> &'static str;
    async fn start(&mut self, events: mpsc::Sender<BackendEvent>) -> Result<(), BackendError>;
    async fn stop(&mut self);
    fn status(&self) -> BackendStatus;
    async fn devices(&self) -> Result<Vec<Device>, BackendError>;
    async fn rescan(&mut self) -> Result<(), BackendError>;
    async fn set_colors(
        &self,
        dev: &DeviceId,
        zone: Option<u32>,
        colors: &ColorSpec,
    ) -> Result<(), BackendError>;
    async fn set_mode(
        &self,
        dev: &DeviceId,
        mode: u32,
        params: &ModeParams,
    ) -> Result<(), BackendError>;
    async fn set_hw_brightness(&self, _d: &DeviceId, _v: u8) -> Result<(), BackendError> {
        Err(BackendError::Unsupported)
    }
    /// Change the LED count of a resizable zone, then refresh the device list.
    async fn resize_zone(
        &self,
        _dev: &DeviceId,
        _zone: u32,
        _size: u32,
    ) -> Result<(), BackendError> {
        Err(BackendError::Unsupported)
    }
    /// Start the device's own built-in animation that matches effect `effect_id`, once (devices
    /// that save every write; never per frame). `Ok(false)`: nothing matches or the device has
    /// no such animation, so the caller falls back to one static color.
    async fn apply_onboard(
        &self,
        _dev: &DeviceId,
        _effect_id: &str,
        _params: &EffectParams,
    ) -> Result<bool, BackendError> {
        Ok(false)
    }
    async fn apply_frame(&self, frame: &[(DeviceId, Vec<Color>)]) -> Result<(), BackendError>;
}
