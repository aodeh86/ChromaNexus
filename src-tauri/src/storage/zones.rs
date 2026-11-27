//! `zone_sizes.json`: LED counts chosen for resizable zones, keyed by stable device id + zone.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::{atomic_write, paths};
use crate::error::ApiResult;
use crate::model::DeviceId;

/// Saved zone sizes: device id -> zone index -> LED count.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ZoneSizes(BTreeMap<String, BTreeMap<u32, u32>>);

impl ZoneSizes {
    pub fn get(&self, dev: &DeviceId, zone: u32) -> Option<u32> {
        self.0.get(&dev.0)?.get(&zone).copied()
    }

    pub fn set(&mut self, dev: &DeviceId, zone: u32, size: u32) {
        self.0.entry(dev.0.clone()).or_default().insert(zone, size);
    }

    /// Saved `(zone, size)` pairs of one device, ordered by zone.
    pub fn for_device(&self, dev: &DeviceId) -> Vec<(u32, u32)> {
        self.0
            .get(&dev.0)
            .map(|m| m.iter().map(|(z, s)| (*z, *s)).collect())
            .unwrap_or_default()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// A saved size forced into the zone's currently allowed range (a backend may lower the
/// maximum, e.g. per-controller caps).
pub fn clamp_saved_size(size: u32, min: u32, max: u32) -> u32 {
    size.min(max).max(min.min(max))
}

/// Load saved sizes; a missing file yields none, a corrupt file is set aside as `.bad`.
pub fn load(dir: &Path) -> ZoneSizes {
    let path = paths::zone_sizes_path(dir);
    let Ok(text) = std::fs::read_to_string(&path) else {
        return ZoneSizes::default();
    };
    match serde_json::from_str::<ZoneSizes>(&text) {
        Ok(z) => z,
        Err(e) => {
            tracing::warn!("zone_sizes.json unreadable ({e}); ignoring");
            let _ = std::fs::rename(&path, path.with_extension("json.bad"));
            ZoneSizes::default()
        }
    }
}

pub fn save(dir: &Path, sizes: &ZoneSizes) -> ApiResult<()> {
    let text = serde_json::to_string_pretty(sizes)?;
    atomic_write(&paths::zone_sizes_path(dir), text.as_bytes())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_missing() {
        let d = tempfile::tempdir().unwrap();
        assert!(load(d.path()).is_empty());
        let id = DeviceId::new("openrgb", "HID: x|123");
        let mut z = ZoneSizes::default();
        z.set(&id, 2, 30);
        z.set(&id, 0, 16);
        save(d.path(), &z).unwrap();
        let back = load(d.path());
        assert_eq!(back, z);
        assert_eq!(back.get(&id, 2), Some(30));
        assert_eq!(back.for_device(&id), vec![(0, 16), (2, 30)]);
        assert_eq!(back.get(&id, 1), None);
    }

    #[test]
    fn saved_120_is_clamped_to_cap_and_rewritten() {
        assert_eq!(clamp_saved_size(120, 1, 40), 40);
        assert_eq!(clamp_saved_size(30, 1, 40), 30);
        assert_eq!(clamp_saved_size(0, 1, 40), 1);
        let d = tempfile::tempdir().unwrap();
        let id = DeviceId::new("openrgb", "msi");
        let mut z = ZoneSizes::default();
        z.set(&id, 2, 120);
        save(d.path(), &z).unwrap();
        let mut back = load(d.path());
        let t = clamp_saved_size(back.get(&id, 2).unwrap(), 1, 40);
        back.set(&id, 2, t);
        save(d.path(), &back).unwrap();
        assert_eq!(load(d.path()).get(&id, 2), Some(40));
    }

    #[test]
    fn corrupt_file_is_set_aside() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(paths::zone_sizes_path(d.path()), "{nope").unwrap();
        assert!(load(d.path()).is_empty());
        assert!(d.path().join("zone_sizes.json.bad").exists());
    }
}
