//! `settings.json` load/save.

use std::path::Path;

use super::{atomic_write, paths};
use crate::error::{ApiError, ApiResult};
use crate::model::Settings;

/// Load settings; a missing file yields defaults, a corrupt file is set aside as `settings.json.bad`.
pub fn load(dir: &Path) -> Settings {
    let path = paths::settings_path(dir);
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Settings::default();
    };
    match serde_json::from_str::<Settings>(&text) {
        Ok(s) => sanitize(s),
        Err(e) => {
            tracing::warn!("settings.json unreadable ({e}); using defaults");
            let _ = std::fs::rename(&path, path.with_extension("json.bad"));
            Settings::default()
        }
    }
}

pub fn save(dir: &Path, settings: &Settings) -> ApiResult<()> {
    let text = serde_json::to_string_pretty(settings)?;
    atomic_write(&paths::settings_path(dir), text.as_bytes())?;
    Ok(())
}

/// Reject values the app cannot work with.
pub fn validate(s: &Settings) -> ApiResult<()> {
    if s.openrgb.port == 0 {
        return Err(ApiError::new(
            "invalid_argument",
            "OpenRGB port must not be 0",
        ));
    }
    if s.openrgb.host.trim().is_empty() {
        return Err(ApiError::new("invalid_argument", "OpenRGB host is empty"));
    }
    if let Some(p) = s.openrgb.exe_path.as_deref() {
        crate::backends::openrgb::launcher::validate_configured(p)
            .map_err(|m| ApiError::new("invalid_argument", m))?;
    }
    Ok(())
}

/// Repair values that would break the engine (never fails).
pub fn sanitize(mut s: Settings) -> Settings {
    let d = Settings::default();
    if s.prefer_backend.is_empty() {
        s.prefer_backend = d.prefer_backend;
    }
    if s.audio_source.trim().is_empty() {
        s.audio_source = d.audio_source;
    }
    if s.openrgb.port == 0 {
        s.openrgb.port = d.openrgb.port;
    }
    if s.openrgb.host.trim().is_empty() {
        s.openrgb.host = d.openrgb.host;
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_defaults() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(load(d.path()), Settings::default());
        let s = Settings {
            start_minimized: true,
            last_profile: Some("Night".into()),
            ..Settings::default()
        };
        save(d.path(), &s).unwrap();
        assert_eq!(load(d.path()), s);
    }

    #[test]
    fn partial_file_fills_defaults() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(paths::settings_path(d.path()), r#"{"autostart":true}"#).unwrap();
        let s = load(d.path());
        assert!(s.autostart);
        assert_eq!(s.openrgb.port, 6742);
        assert_eq!(s.audio_source, "auto");
    }

    #[test]
    fn corrupt_file_falls_back() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(paths::settings_path(d.path()), "{nope").unwrap();
        assert_eq!(load(d.path()), Settings::default());
        assert!(d.path().join("settings.json.bad").exists());
    }

    #[test]
    fn validate_rejects_bad_port() {
        let s = Settings {
            openrgb: crate::model::OpenRgbSettings {
                port: 0,
                ..Default::default()
            },
            ..Settings::default()
        };
        assert!(validate(&s).is_err());
    }

    #[test]
    fn validate_rejects_foreign_exe() {
        let mk = |p: &str| Settings {
            openrgb: crate::model::OpenRgbSettings {
                exe_path: Some(p.into()),
                ..Default::default()
            },
            ..Settings::default()
        };
        assert!(validate(&mk("C:\\Windows\\System32\\cmd.exe")).is_err());
        assert!(validate(&mk("C:\\OpenRGB\\OpenRGB.exe")).is_ok());
        assert!(validate(&mk("")).is_ok());
    }
}
