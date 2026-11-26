//! Pure merge/dedupe of per-backend device lists.

use crate::model::Device;

/// Backend ids used by the dedupe rules.
const OPENRGB: &str = "openrgb";
const DYNLIGHT: &str = "dynlight";

fn norm_path(p: &str) -> String {
    p.trim()
        .trim_start_matches("\\\\?\\")
        .to_lowercase()
        .replace('/', "\\")
}

fn serial(d: &Device) -> &str {
    d.hw.serial.as_deref().unwrap_or("")
}

/// Do two devices from different backends describe the same hardware?
pub fn same_device(a: &Device, b: &Device) -> bool {
    if let (Some(av), Some(bv), Some(ap), Some(bp)) = (a.hw.vid, b.hw.vid, a.hw.pid, b.hw.pid) {
        if av == bv && ap == bp && serial(a).eq_ignore_ascii_case(serial(b)) {
            return true;
        }
    }
    match (&a.hw.hid_path, &b.hw.hid_path) {
        (Some(x), Some(y)) if !x.is_empty() && !y.is_empty() => norm_path(x) == norm_path(y),
        _ => false,
    }
}

fn has_direct(d: &Device) -> bool {
    d.modes
        .iter()
        .any(|m| m.name.eq_ignore_ascii_case("direct"))
}

fn rank(prefs: &[String], backend: &str) -> usize {
    prefs
        .iter()
        .position(|p| p == backend)
        .unwrap_or(usize::MAX)
}

/// True when `b` should replace `a` as the visible device.
fn challenger_wins(a: &Device, b: &Device, prefs: &[String]) -> bool {
    // OpenRGB without a Direct mode cannot do per-LED control: prefer Dynamic Lighting.
    if a.backend == OPENRGB && !has_direct(a) && b.backend == DYNLIGHT {
        return true;
    }
    if b.backend == OPENRGB && !has_direct(b) && a.backend == DYNLIGHT {
        return false;
    }
    rank(prefs, &b.backend) < rank(prefs, &a.backend)
}

struct Entry {
    dev: Device,
    /// Backends already represented by this entry (never pair two from one backend).
    backends: Vec<String>,
}

/// Merge device lists (given in backend order) into one list.
///
/// Devices of different backends that are the same hardware collapse into the preferred
/// one; the hidden backends' ids are listed in `also_seen_in`. Devices of one backend are
/// never merged with each other.
pub fn merge(lists: &[Vec<Device>], prefs: &[String]) -> Vec<Device> {
    let mut entries: Vec<Entry> = Vec::new();
    for d in lists.iter().flatten() {
        let pos = entries
            .iter()
            .position(|e| !e.backends.contains(&d.backend) && same_device(&e.dev, d));
        match pos {
            None => entries.push(Entry {
                backends: vec![d.backend.clone()],
                dev: d.clone(),
            }),
            Some(i) => {
                let e = &mut entries[i];
                e.backends.push(d.backend.clone());
                let (mut winner, loser) = if challenger_wins(&e.dev, d, prefs) {
                    (d.clone(), e.dev.clone())
                } else {
                    (e.dev.clone(), d.clone())
                };
                let mut seen = winner.also_seen_in.clone();
                for s in std::iter::once(loser.backend.clone()).chain(loser.also_seen_in) {
                    if s != winner.backend && !seen.contains(&s) {
                        seen.push(s);
                    }
                }
                winner.also_seen_in = seen;
                e.dev = winner;
            }
        }
    }
    entries.into_iter().map(|e| e.dev).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::*;

    fn dev(backend: &str, key: &str, vid_pid: Option<(u16, u16)>, serial: Option<&str>) -> Device {
        Device {
            id: DeviceId::new(backend, key),
            backend: backend.into(),
            name: key.into(),
            vendor: String::new(),
            kind: DeviceType::Keyboard,
            description: String::new(),
            location: String::new(),
            hw: HardwareKey {
                vid: vid_pid.map(|x| x.0),
                pid: vid_pid.map(|x| x.1),
                serial: serial.map(Into::into),
                hid_path: None,
            },
            zones: vec![],
            led_count: 0,
            modes: vec![Mode {
                index: 0,
                name: "Direct".into(),
                flags: 0,
                speed: None,
                brightness: None,
                direction: None,
                color_mode: ColorMode::PerLed,
                colors: vec![],
                colors_min_max: (0, 0),
            }],
            active_mode: None,
            caps: DeviceCaps::default(),
            available: true,
            also_seen_in: vec![],
        }
    }

    fn prefs() -> Vec<String> {
        vec!["openrgb".into(), "dynlight".into()]
    }

    fn ids(v: &[Device]) -> Vec<String> {
        v.iter().map(|d| d.id.0.clone()).collect()
    }

    #[test]
    fn distinct_devices_kept() {
        let m = merge(
            &[
                vec![dev("openrgb", "a", Some((1, 2)), None)],
                vec![dev("dynlight", "b", Some((3, 4)), None)],
            ],
            &prefs(),
        );
        assert_eq!(ids(&m), vec!["openrgb:a", "dynlight:b"]);
    }

    #[test]
    fn same_vid_pid_dedupes_to_preferred() {
        let m = merge(
            &[
                vec![dev("openrgb", "a", Some((1, 2)), Some("S"))],
                vec![dev("dynlight", "b", Some((1, 2)), Some("s"))],
            ],
            &prefs(),
        );
        assert_eq!(ids(&m), vec!["openrgb:a"]);
        assert_eq!(m[0].also_seen_in, vec!["dynlight"]);
    }

    #[test]
    fn preference_order_respected() {
        let p = vec!["dynlight".to_string(), "openrgb".to_string()];
        let m = merge(
            &[
                vec![dev("openrgb", "a", Some((1, 2)), None)],
                vec![dev("dynlight", "b", Some((1, 2)), None)],
            ],
            &p,
        );
        assert_eq!(ids(&m), vec!["dynlight:b"]);
        assert_eq!(m[0].also_seen_in, vec!["openrgb"]);
    }

    #[test]
    fn serial_mismatch_not_deduped() {
        let m = merge(
            &[
                vec![dev("openrgb", "a", Some((1, 2)), Some("X"))],
                vec![dev("dynlight", "b", Some((1, 2)), Some("Y"))],
            ],
            &prefs(),
        );
        assert_eq!(m.len(), 2);
        let m = merge(
            &[
                vec![dev("openrgb", "a", Some((1, 2)), Some("X"))],
                vec![dev("dynlight", "b", Some((1, 2)), None)],
            ],
            &prefs(),
        );
        assert_eq!(m.len(), 2);
    }

    #[test]
    fn hid_path_match_when_no_vid_pid() {
        let mut a = dev("openrgb", "a", None, None);
        a.hw.hid_path = Some("\\\\?\\HID#VID_1&PID_2#7&abc".into());
        let mut b = dev("dynlight", "b", None, None);
        b.hw.hid_path = Some("hid#vid_1&pid_2#7&ABC".into());
        assert_eq!(merge(&[vec![a], vec![b]], &prefs()).len(), 1);
    }

    #[test]
    fn never_dedupe_within_one_backend() {
        let m = merge(
            &[vec![
                dev("openrgb", "a", Some((1, 2)), None),
                dev("openrgb", "b", Some((1, 2)), None),
            ]],
            &prefs(),
        );
        assert_eq!(m.len(), 2);
    }

    #[test]
    fn pairs_one_to_one_across_backends() {
        let m = merge(
            &[
                vec![
                    dev("openrgb", "a1", Some((1, 2)), None),
                    dev("openrgb", "a2", Some((1, 2)), None),
                ],
                vec![
                    dev("dynlight", "b1", Some((1, 2)), None),
                    dev("dynlight", "b2", Some((1, 2)), None),
                    dev("dynlight", "b3", Some((1, 2)), None),
                ],
            ],
            &prefs(),
        );
        assert_eq!(ids(&m), vec!["openrgb:a1", "openrgb:a2", "dynlight:b3"]);
        assert_eq!(m[0].also_seen_in, vec!["dynlight"]);
        assert_eq!(m[1].also_seen_in, vec!["dynlight"]);
        assert!(m[2].also_seen_in.is_empty());
    }

    #[test]
    fn openrgb_without_direct_loses_to_dynlight() {
        let mut a = dev("openrgb", "a", Some((1, 2)), None);
        a.modes[0].name = "Static".into();
        let b = dev("dynlight", "b", Some((1, 2)), None);
        let m = merge(&[vec![a], vec![b]], &prefs());
        assert_eq!(ids(&m), vec!["dynlight:b"]);
        assert_eq!(m[0].also_seen_in, vec!["openrgb"]);
    }

    #[test]
    fn unknown_backend_ranks_last_and_empty_ok() {
        let m = merge(
            &[
                vec![dev("mock", "a", Some((1, 2)), None)],
                vec![dev("dynlight", "b", Some((1, 2)), None)],
            ],
            &prefs(),
        );
        assert_eq!(ids(&m), vec!["dynlight:b"]);
        assert!(merge(&[], &prefs()).is_empty());
    }
}
