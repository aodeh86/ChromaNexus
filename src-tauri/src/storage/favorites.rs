//! `favorites.json`: scenes the user starred, as stable keys (`builtin:<name>` or a saved
//! scene name). Keys that match no scene are kept and simply never shown.

use std::path::Path;
use std::sync::Mutex;

use super::{atomic_write, paths};
use crate::error::ApiResult;

/// Serializes read-modify-write cycles.
static LOCK: Mutex<()> = Mutex::new(());

/// Load the favorite keys; a missing file yields none, a corrupt file is set aside as `.bad`.
pub fn load(dir: &Path) -> Vec<String> {
    let path = paths::favorites_path(dir);
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Vec::new();
    };
    match serde_json::from_str::<Vec<String>>(&text) {
        Ok(v) => v,
        Err(e) => {
            tracing::warn!("favorites.json unreadable ({e}); ignoring");
            let _ = std::fs::rename(&path, path.with_extension("json.bad"));
            Vec::new()
        }
    }
}

fn save(dir: &Path, keys: &[String]) -> ApiResult<()> {
    let text = serde_json::to_string_pretty(keys)?;
    atomic_write(&paths::favorites_path(dir), text.as_bytes())?;
    Ok(())
}

/// Star or unstar `key`; returns the new list (no duplicates, order of starring).
pub fn set(dir: &Path, key: &str, on: bool) -> ApiResult<Vec<String>> {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let key = key.trim();
    let mut keys = load(dir);
    keys.retain(|k| k != key);
    if on && !key.is_empty() {
        keys.push(key.to_string());
    }
    save(dir, &keys)?;
    Ok(keys)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn star_unstar_roundtrip() {
        let d = tempfile::tempdir().unwrap();
        assert!(load(d.path()).is_empty());
        set(d.path(), "builtin:Candle", true).unwrap();
        set(d.path(), "My Scene", true).unwrap();
        let k = set(d.path(), "builtin:Candle", true).unwrap();
        assert_eq!(k, vec!["My Scene", "builtin:Candle"]);
        assert_eq!(load(d.path()), k);
        let k = set(d.path(), "My Scene", false).unwrap();
        assert_eq!(k, vec!["builtin:Candle"]);
        assert_eq!(set(d.path(), "  ", true).unwrap(), k);
    }

    #[test]
    fn corrupt_file_is_set_aside() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(paths::favorites_path(d.path()), "{nope").unwrap();
        assert!(load(d.path()).is_empty());
        assert!(d.path().join("favorites.json.bad").exists());
    }
}
