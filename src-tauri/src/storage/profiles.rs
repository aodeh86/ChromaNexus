//! Profile files (`profiles/<slug>.json`) and fuzzy device re-matching.

use std::path::{Path, PathBuf};

use super::{atomic_write, paths};
use crate::error::{ApiError, ApiResult};
use crate::model::{Device, MatchKey, Profile, ProfileMeta};

/// Newest profile schema this build understands.
pub const SCHEMA: u32 = 1;

/// Trim and validate a user-supplied profile name.
pub fn validate_name(name: &str) -> ApiResult<String> {
    let n = name.trim();
    if n.is_empty() {
        return Err(ApiError::new("invalid_argument", "profile name is empty"));
    }
    if n.chars().count() > 64 || n.chars().any(char::is_control) {
        return Err(ApiError::new("invalid_argument", "profile name is invalid"));
    }
    Ok(n.to_string())
}

fn not_found(name: &str) -> ApiError {
    ApiError::new("not_found", format!("profile '{name}' not found"))
}

fn read_profile(path: &Path) -> ApiResult<Profile> {
    let text = std::fs::read_to_string(path)?;
    let p: Profile = serde_json::from_str(&text)?;
    if p.schema > SCHEMA {
        return Err(ApiError::new(
            "unsupported_schema",
            format!(
                "profile schema {} is newer than supported {SCHEMA}",
                p.schema
            ),
        ));
    }
    Ok(p)
}

/// All readable profiles with their paths (unreadable files are skipped).
fn read_all(dir: &Path) -> Vec<(PathBuf, Profile)> {
    let Ok(rd) = std::fs::read_dir(paths::profiles_dir(dir)) else {
        return vec![];
    };
    rd.filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .filter_map(|p| match read_profile(&p) {
            Ok(prof) => Some((p, prof)),
            Err(e) => {
                tracing::warn!("skipping profile {}: {e}", p.display());
                None
            }
        })
        .collect()
}

fn find(dir: &Path, name: &str) -> Option<(PathBuf, Profile)> {
    let want = name.trim().to_lowercase();
    read_all(dir)
        .into_iter()
        .find(|(_, p)| p.name.to_lowercase() == want)
}

pub fn exists(dir: &Path, name: &str) -> bool {
    find(dir, name).is_some()
}

pub fn list(dir: &Path) -> Vec<ProfileMeta> {
    let mut v: Vec<ProfileMeta> = read_all(dir)
        .into_iter()
        .map(|(_, p)| ProfileMeta {
            name: p.name,
            modified: p.modified,
            device_count: p.devices.len() as u32,
        })
        .collect();
    v.sort_by_key(|m| m.name.to_lowercase());
    v
}

/// The effect of every saved scene that has one, as `(scene name, effect)`.
pub fn effects_by_name(dir: &Path) -> Vec<(String, crate::model::EffectRef)> {
    let mut v: Vec<_> = read_all(dir)
        .into_iter()
        .filter_map(|(_, p)| p.effect.map(|e| (p.name, e)))
        .collect();
    v.sort_by_key(|(n, _)| n.to_lowercase());
    v
}

pub fn load(dir: &Path, name: &str) -> ApiResult<Profile> {
    find(dir, name)
        .map(|(_, p)| p)
        .ok_or_else(|| not_found(name))
}

fn unique_path(dir: &Path, name: &str) -> PathBuf {
    let base = paths::slug(name);
    let pd = paths::profiles_dir(dir);
    let mut candidate = pd.join(format!("{base}.json"));
    let mut n = 2;
    while candidate.exists() {
        candidate = pd.join(format!("{base}-{n}.json"));
        n += 1;
    }
    candidate
}

/// Write a profile, replacing any existing profile of the same name.
pub fn save(dir: &Path, profile: &Profile) -> ApiResult<()> {
    let mut p = profile.clone();
    p.name = validate_name(&p.name)?;
    p.schema = SCHEMA;
    let path = match find(dir, &p.name) {
        Some((path, _)) => path,
        None => unique_path(dir, &p.name),
    };
    atomic_write(&path, serde_json::to_string_pretty(&p)?.as_bytes())?;
    Ok(())
}

pub fn delete(dir: &Path, name: &str) -> ApiResult<()> {
    let (path, _) = find(dir, name).ok_or_else(|| not_found(name))?;
    std::fs::remove_file(path)?;
    Ok(())
}

pub fn rename(dir: &Path, from: &str, to: &str) -> ApiResult<()> {
    let to = validate_name(to)?;
    let (old_path, mut p) = find(dir, from).ok_or_else(|| not_found(from))?;
    if let Some((other, _)) = find(dir, &to) {
        if other != old_path {
            return Err(ApiError::new(
                "exists",
                format!("profile '{to}' already exists"),
            ));
        }
    }
    p.name = to;
    p.modified = super::now_rfc3339();
    atomic_write(&old_path, serde_json::to_string_pretty(&p)?.as_bytes())?;
    Ok(())
}

/// Import a profile file; a name clash gets a numeric suffix.
/// Import/export only touch `.json` files.
fn require_json(path: &Path) -> ApiResult<()> {
    if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("json"))
    {
        Ok(())
    } else {
        Err(ApiError::new(
            "invalid_argument",
            "profile files must have a .json extension",
        ))
    }
}

pub fn import(dir: &Path, src: &Path) -> ApiResult<ProfileMeta> {
    require_json(src)?;
    let mut p = read_profile(src)?;
    let base = validate_name(&p.name)?;
    let mut name = base.clone();
    let mut n = 2;
    while exists(dir, &name) {
        name = format!("{base} ({n})");
        n += 1;
    }
    p.name = name;
    save(dir, &p)?;
    Ok(ProfileMeta {
        name: p.name,
        modified: p.modified,
        device_count: p.devices.len() as u32,
    })
}

pub fn export(dir: &Path, name: &str, dest: &Path) -> ApiResult<()> {
    require_json(dest)?;
    let p = load(dir, name)?;
    atomic_write(dest, serde_json::to_string_pretty(&p)?.as_bytes())?;
    Ok(())
}

fn norm(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn non_empty(s: &Option<String>) -> Option<&str> {
    s.as_deref().filter(|x| !x.is_empty())
}

/// How well a saved key identifies a live device (0 = not at all).
pub fn match_score(k: &MatchKey, d: &Device) -> u32 {
    if k.device_id == d.id {
        return 100;
    }
    let mut best = 0;
    if k.hw.vid.is_some() && k.hw.vid == d.hw.vid && k.hw.pid == d.hw.pid {
        match (non_empty(&k.hw.serial), non_empty(&d.hw.serial)) {
            (Some(a), Some(b)) if a == b => best = best.max(90),
            (None, None) if norm(&k.name) == norm(&d.name) => best = best.max(65),
            _ => {}
        }
    }
    if let (Some(a), Some(b)) = (non_empty(&k.hw.hid_path), non_empty(&d.hw.hid_path)) {
        if norm(a) == norm(b) {
            best = best.max(80);
        }
    }
    if norm(&k.name) == norm(&d.name) {
        if norm(&k.vendor) == norm(&d.vendor) {
            best = best.max(if k.location == d.location { 70 } else { 50 });
        } else {
            best = best.max(40);
        }
    }
    best
}

/// Assign saved keys to live devices, best score first, one device per key.
/// Returns, per key, the index into `devices`.
pub fn rematch(keys: &[&MatchKey], devices: &[Device]) -> Vec<Option<usize>> {
    let mut cands: Vec<(u32, usize, usize)> = Vec::new();
    for (ki, k) in keys.iter().enumerate() {
        for (di, d) in devices.iter().enumerate() {
            let s = match_score(k, d);
            if s >= 40 {
                cands.push((s, ki, di));
            }
        }
    }
    cands.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
    let mut out = vec![None; keys.len()];
    let mut used = vec![false; devices.len()];
    for (_, ki, di) in cands {
        if out[ki].is_none() && !used[di] {
            out[ki] = Some(di);
            used[di] = true;
        }
    }
    out
}

/// Build the key stored in a profile for a live device.
pub fn key_for(d: &Device) -> MatchKey {
    MatchKey {
        device_id: d.id.clone(),
        name: d.name.clone(),
        vendor: d.vendor.clone(),
        hw: d.hw.clone(),
        location: d.location.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::mock::demo_devices;
    use crate::model::{DeviceId, DeviceState, HardwareKey, ProfileDevice};

    fn prof(name: &str) -> Profile {
        Profile {
            schema: 1,
            name: name.into(),
            created: "2026-01-01T00:00:00Z".into(),
            modified: "2026-01-01T00:00:00Z".into(),
            global_brightness: 80,
            devices: vec![],
            effect: None,
        }
    }

    #[test]
    fn crud() {
        let d = tempfile::tempdir().unwrap();
        save(d.path(), &prof("Movie Night")).unwrap();
        save(d.path(), &prof("Movie night")).unwrap(); // same name (case-insens.) overwrites
        assert_eq!(list(d.path()).len(), 1);
        rename(d.path(), "movie night", "Focus").unwrap();
        assert!(load(d.path(), "Movie Night").is_err());
        assert_eq!(load(d.path(), "focus").unwrap().name, "Focus");
        delete(d.path(), "Focus").unwrap();
        assert!(list(d.path()).is_empty());
    }

    #[test]
    fn slug_collision_gets_own_file() {
        let d = tempfile::tempdir().unwrap();
        save(d.path(), &prof("A B")).unwrap();
        save(d.path(), &prof("a-b")).unwrap();
        assert_eq!(list(d.path()).len(), 2);
    }

    #[test]
    fn import_export_require_json_extension() {
        let d = tempfile::tempdir().unwrap();
        save(d.path(), &prof("Night")).unwrap();
        let bad = d.path().join("x.exe");
        assert_eq!(
            export(d.path(), "Night", &bad).unwrap_err().code,
            "invalid_argument"
        );
        assert!(!bad.exists());
        std::fs::write(&bad, "{}").unwrap();
        assert_eq!(import(d.path(), &bad).unwrap_err().code, "invalid_argument");
    }

    #[test]
    fn rename_to_existing_fails() {
        let d = tempfile::tempdir().unwrap();
        save(d.path(), &prof("One")).unwrap();
        save(d.path(), &prof("Two")).unwrap();
        assert_eq!(rename(d.path(), "One", "two").unwrap_err().code, "exists");
    }

    #[test]
    fn import_export_and_clash() {
        let d = tempfile::tempdir().unwrap();
        save(d.path(), &prof("Night")).unwrap();
        let out = d.path().join("x.json");
        export(d.path(), "Night", &out).unwrap();
        let meta = import(d.path(), &out).unwrap();
        assert_eq!(meta.name, "Night (2)");
        assert_eq!(list(d.path()).len(), 2);
    }

    #[test]
    fn newer_schema_rejected() {
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("f.json");
        let mut p = prof("Future");
        p.schema = 9;
        std::fs::write(&src, serde_json::to_string(&p).unwrap()).unwrap();
        assert_eq!(
            import(d.path(), &src).unwrap_err().code,
            "unsupported_schema"
        );
    }

    #[test]
    fn bad_names() {
        assert!(validate_name("  ").is_err());
        assert!(validate_name("a\nb").is_err());
        assert_eq!(validate_name(" ok ").unwrap(), "ok");
    }

    #[test]
    fn rematch_exact_and_reordered() {
        let devs = demo_devices();
        let keys: Vec<MatchKey> = devs.iter().rev().map(key_for).collect();
        let refs: Vec<&MatchKey> = keys.iter().collect();
        let m = rematch(&refs, &devs);
        for (i, r) in m.iter().enumerate() {
            assert_eq!(*r, Some(devs.len() - 1 - i));
        }
    }

    #[test]
    fn rematch_after_backend_change() {
        let devs = demo_devices();
        // Saved under another backend with another location; hw (vid/pid, no serial) + name still match.
        let mut k = key_for(&devs[2]);
        k.device_id = DeviceId::new("openrgb", "gpu-old");
        k.location = "PCI: elsewhere".into();
        let m = rematch(&[&k], &devs);
        assert_eq!(m, vec![Some(2)]);
        // Renamed by vendor tool but same vid/pid and serial.
        let mut dev = devs[0].clone();
        dev.hw.serial = Some("SN1".into());
        let mut k = key_for(&dev);
        k.device_id = DeviceId::new("openrgb", "x");
        k.name = "Renamed board".into();
        assert_eq!(rematch(&[&k], &[dev]), vec![Some(0)]);
    }

    #[test]
    fn rematch_one_device_per_key_and_missing() {
        let devs = demo_devices();
        let k1 = key_for(&devs[1]);
        let k2 = key_for(&devs[1]);
        let mut k3 = key_for(&devs[3]);
        k3.name = "Totally different".into();
        k3.vendor = "Other".into();
        k3.hw = HardwareKey::default();
        k3.device_id = DeviceId::new("x", "y");
        let m = rematch(&[&k1, &k2, &k3], &devs);
        assert_eq!(m, vec![Some(1), None, None]);
    }

    #[test]
    fn serial_mismatch_does_not_match_by_hw() {
        let mut a = demo_devices().remove(0);
        a.hw.serial = Some("A".into());
        let mut b = a.clone();
        b.hw.serial = Some("B".into());
        b.name = "Other".into();
        b.id = DeviceId::new("mock", "other");
        let mut k = key_for(&a);
        k.device_id = DeviceId::new("zz", "1");
        assert_eq!(rematch(&[&k], &[b]), vec![None]);
    }

    #[test]
    fn profile_json_roundtrip() {
        let mut p = prof("RT");
        p.devices.push(ProfileDevice {
            match_key: key_for(&demo_devices()[0]),
            state: DeviceState {
                mode: None,
                mode_params: None,
                brightness: 70,
                zones: vec![],
            },
        });
        let d = tempfile::tempdir().unwrap();
        save(d.path(), &p).unwrap();
        assert_eq!(load(d.path(), "RT").unwrap(), p);
    }
}
