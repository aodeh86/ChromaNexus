use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Error returned by every Tauri command.
#[derive(Debug, Clone, Serialize, Deserialize, TS, thiserror::Error)]
#[error("{code}: {message}")]
pub struct ApiError {
    pub code: String,
    pub message: String,
}

impl ApiError {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }
}

impl From<crate::backend::BackendError> for ApiError {
    fn from(e: crate::backend::BackendError) -> Self {
        use crate::backend::BackendError as B;
        let code = match &e {
            B::NotConnected => "not_connected",
            B::NotFound(_) => "not_found",
            B::Unsupported => "unsupported",
            B::Io(_) => "io",
            B::Protocol(_) => "protocol",
        };
        Self::new(code, e.to_string())
    }
}

impl From<std::io::Error> for ApiError {
    fn from(e: std::io::Error) -> Self {
        Self::new("io", e.to_string())
    }
}

impl From<serde_json::Error> for ApiError {
    fn from(e: serde_json::Error) -> Self {
        Self::new("json", e.to_string())
    }
}

pub type ApiResult<T> = Result<T, ApiError>;
