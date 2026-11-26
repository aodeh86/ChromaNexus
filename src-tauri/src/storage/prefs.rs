//! `device_prefs.json`: per-device options, keyed by stable device id.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::{atomic_write, paths};
use crate::error::ApiResult;
use crate::model::{Device, DeviceId};

/// Options of one device.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DevicePref {
    /// Effects send one solid color per frame through the hardware Static path, because the
    /// device ignores per-LED writes.
    #[serde(default)]
    pub compat_static: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct DevicePrefs(BTreeMap<String, DevicePref>);

/// Devices known to ignore per-LED writes in Direct mode, matched on the HID ids.
const KNOWN_COMPAT: &[(&str, u16, u16)] = &[("VID_2516&PID_0101", 0x2516, 0x0101)];

/// Does this device need compatibility mode out of the box?
pub fn needs_compat_by_default(d: &Device) -> bool {
    let loc = d.location.to_ascii_uppercase();
    let id = d.id.0.to_ascii_uppercase();
    KNOWN_COMPAT.iter().any(|(pat, vid, pid)| {
        loc.contains(pat) || id.contains(pat) || (d.hw.vid == Some(*vid) && d.hw.pid == Some(*pid))
    })
}

impl DevicePrefs {
    pub fn compat_static(&self, id: &DeviceId) -> bool {
        self.0.get(&id.0).is_some_and(|p| p.compat_static)
    }

    /// Has the user (or the seed) decided for this device already?
    pub fn has(&self, id: &DeviceId) -> bool {
        self.0.contains_key(&id.0)
    }

    pub fn set_compat_static(&mut self, id: &DeviceId, on: bool) {
        self.0.entry(id.0.clone()).or_default().compat_static = on;
    }

    /// Ids with compatibility mode on.
    pub fn compat_ids(&self) -> Vec<DeviceId> {
        self.0
            .iter()
            .filter(|(_, p)| p.compat_static)
            .map(|(k, _)| DeviceId(k.clone()))
            .collect()
    }

    /// Seed known devices that have no entry yet. Returns true when something was added.
    pub fn seed(&mut self, devices: &[Device]) -> bool {
        let mut changed = false;
        for d in devices {
            if !self.has(&d.id) && needs_compat_by_default(d) {
                self.set_compat_static(&d.id, true);
                changed = true;
            }
        }
        changed
    }
}

/// Load; a missing file yields none, a corrupt file is set aside as `.bad`.
pub fn load(dir: &Path) -> DevicePrefs {
    let path = paths::device_prefs_path(dir);
    let Ok(text) = std::fs::read_to_string(&path) else {
        return DevicePrefs::default();
    };
    match serde_json::from_str::<DevicePrefs>(&text) {
        Ok(p) => p,
        Err(e) => {
            tracing::warn!("device_prefs.json unreadable ({e}); ignoring");
            let _ = std::fs::rename(&path, path.with_extension("json.bad"));
            DevicePrefs::default()
        }
    }
}

pub fn save(dir: &Path, prefs: &DevicePrefs) -> ApiResult<()> {
    let text = serde_json::to_string_pretty(prefs)?;
    atomic_write(&paths::device_prefs_path(dir), text.as_bytes())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::mock::demo_devices;

    #[test]
    fn roundtrip_and_missing() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(load(d.path()), DevicePrefs::default());
        let id = DeviceId::new("openrgb", "HID: x|1");
        let mut p = DevicePrefs::default();
        p.set_compat_static(&id, true);
        save(d.path(), &p).unwrap();
        let back = load(d.path());
        assert_eq!(back, p);
        assert!(back.compat_static(&id));
        assert_eq!(back.compat_ids(), vec![id]);
    }

    #[test]
    fn corrupt_file_is_set_aside() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(paths::device_prefs_path(d.path()), "{nope").unwrap();
        assert_eq!(load(d.path()), DevicePrefs::default());
        assert!(d.path().join("device_prefs.json.bad").exists());
    }

    #[test]
    fn seeds_the_mouse_by_location_and_respects_user_choice() {
        let mut mouse = demo_devices().remove(0);
        mouse.id = DeviceId::new("openrgb", r"HID: \\?\HID#VID_2516&PID_0101&MI_00#7&abc|1");
        mouse.location = r"HID: \\?\HID#VID_2516&PID_0101&MI_00#7&abc".into();
        mouse.hw.vid = None;
        mouse.hw.pid = None;
        let other = demo_devices().remove(1);
        let mut p = DevicePrefs::default();
        assert!(p.seed(&[mouse.clone(), other.clone()]));
        assert!(p.compat_static(&mouse.id));
        assert!(!p.compat_static(&other.id));
        // The user turns it off: seeding must not turn it back on.
        p.set_compat_static(&mouse.id, false);
        assert!(!p.seed(&[mouse.clone()]));
        assert!(!p.compat_static(&mouse.id));
    }
}
