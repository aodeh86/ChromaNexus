//! OpenRGB protocol <-> model conversion. Pure functions, no I/O. Author: Adel Odeh (AO).

use super::proto::{flag, RawController, RawMode, RawZone};
use crate::model::*;

pub const BACKEND: &str = "openrgb";

/// How a controller can be driven with plain colors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Controllable {
    pub mode: usize,
    /// `true` for Direct / per-LED modes, `false` for the Static fallback.
    pub direct: bool,
}

/// Per-controller data the backend keeps next to the public [`Device`].
#[derive(Clone, Debug)]
pub struct CtrlInfo {
    pub index: u32,
    pub modes: Vec<RawMode>,
    pub active_mode: i32,
    pub controllable: Option<Controllable>,
    /// Total LEDs in the controller (length of an `UPDATELEDS` color list).
    pub total_leds: usize,
    /// `(start, len)` of every zone in controller LED order.
    pub zone_ranges: Vec<(usize, usize)>,
    /// The controller reports no zones; the single "All" zone is ours, so zone writes must
    /// go out as whole-controller `UPDATE_LEDS`.
    pub synthetic_zone: bool,
    /// True once a mode packet went out since this controller was (re)loaded. The first
    /// color write after each load always re-asserts the Direct mode.
    pub primed: bool,
    /// Workarounds for this controller model, if it has any.
    pub quirk: Option<&'static super::quirks::Quirk>,
    /// Direct re-asserts sent since the last (re)load (see `Quirk::reassert_direct`).
    pub asserts: u8,
}

/// `DeviceType` from the protocol value. Protocol 5+ servers (OpenRGB 1.0+) use the long list,
/// older ones had `Unknown` at 14.
pub fn map_device_type(raw: i32, proto: u32) -> DeviceType {
    use DeviceType::*;
    match raw {
        0 => Motherboard,
        1 => Dram,
        2 => Gpu,
        3 => Cooler,
        4 => LedStrip,
        5 => Keyboard,
        6 => Mouse,
        7 => Mousemat,
        8 => Headset,
        9 => HeadsetStand,
        10 => Gamepad,
        11 => Light,
        12 => Speaker,
        13 => Virtual,
        14 if proto >= 5 => Storage,
        15 if proto >= 5 => Case,
        16 if proto >= 5 => Microphone,
        17 if proto >= 5 => Accessory,
        18 if proto >= 5 => Keypad,
        19 if proto >= 5 => Laptop,
        20 if proto >= 5 => Monitor,
        _ => Unknown,
    }
}

fn hex4_after(haystack_upper: &str, tag: &str) -> Option<u16> {
    let at = haystack_upper.find(tag)? + tag.len();
    let digits = haystack_upper.get(at..at + 4)?;
    u16::from_str_radix(digits, 16).ok()
}

/// Parse `VID_xxxx` / `PID_yyyy` out of a location such as
/// `HID: \\?\HID#VID_1B1C&PID_0C3F&MI_00#...`.
pub fn parse_vid_pid(location: &str) -> (Option<u16>, Option<u16>) {
    let up = location.to_ascii_uppercase();
    (hex4_after(&up, "VID_"), hex4_after(&up, "PID_"))
}

/// HID path portion of a `HID: ...` location.
pub fn hid_path(location: &str) -> Option<String> {
    let rest = location.strip_prefix("HID:")?.trim();
    (!rest.is_empty()).then(|| rest.to_string())
}

/// Stable per-device key: `location|serial`, falling back to `name#index` when the location is empty.
pub fn stable_key(raw: &RawController, index: u32) -> String {
    if raw.location.trim().is_empty() {
        format!("{}#{index}", raw.name)
    } else if raw.serial.trim().is_empty() {
        raw.location.clone()
    } else {
        format!("{}|{}", raw.location, raw.serial)
    }
}

/// Pick Direct (or any per-LED mode), else Static.
pub fn controllable_mode(modes: &[RawMode]) -> Option<Controllable> {
    let by_name = |n: &str| modes.iter().position(|m| m.name.eq_ignore_ascii_case(n));
    if let Some(i) = by_name("direct") {
        return Some(Controllable {
            mode: i,
            direct: true,
        });
    }
    if let Some(i) = modes
        .iter()
        .position(|m| m.color_mode == 1 && m.flags & flag::HAS_PER_LED_COLOR != 0)
    {
        return Some(Controllable {
            mode: i,
            direct: true,
        });
    }
    by_name("static")
        .or_else(|| {
            modes
                .iter()
                .position(|m| m.color_mode == 2 && m.colors_max >= 1)
        })
        .map(|i| Controllable {
            mode: i,
            direct: false,
        })
}

fn color_mode(raw: u32) -> ColorMode {
    match raw {
        1 => ColorMode::PerLed,
        2 => ColorMode::ModeSpecific,
        3 => ColorMode::Random,
        _ => ColorMode::None,
    }
}

pub fn mode_to_model(index: usize, m: &RawMode) -> Mode {
    // Some devices report speed_min > speed_max (lower = faster); expose an ordered range.
    let range = |a: u32, b: u32, value| Range3 {
        min: a.min(b),
        max: a.max(b),
        value,
    };
    Mode {
        index: index as u32,
        name: m.name.clone(),
        flags: m.flags,
        speed: (m.flags & flag::HAS_SPEED != 0).then(|| range(m.speed_min, m.speed_max, m.speed)),
        brightness: (m.flags & flag::HAS_BRIGHTNESS != 0)
            .then(|| range(m.brightness_min, m.brightness_max, m.brightness)),
        direction: (m.flags & flag::HAS_DIRECTION != 0).then_some(m.direction.min(255) as u8),
        color_mode: color_mode(m.color_mode),
        colors: m.colors.clone(),
        colors_min_max: (m.colors_min, m.colors_max),
    }
}

fn zone_kind(z: &RawZone) -> ZoneKind {
    match z.kind {
        0 => ZoneKind::Single,
        2 | 4 | 5 => match z.matrix {
            Some((w, h)) if w > 0 && h > 0 => ZoneKind::Matrix { w, h },
            _ => ZoneKind::Linear,
        },
        _ => {
            if z.leds_count == 1 {
                ZoneKind::Single
            } else {
                ZoneKind::Linear
            }
        }
    }
}

/// Convert one controller. `key` must already be unique among controllers.
pub fn convert(index: u32, raw: &RawController, proto: u32, key: &str) -> (Device, CtrlInfo) {
    let zone_sum: usize = raw.zones.iter().map(|z| z.leds_count as usize).sum();
    let total_leds = if raw.leds.is_empty() {
        zone_sum
    } else {
        raw.leds.len()
    };

    let led_name = |i: usize| match raw.leds.get(i) {
        Some(l) if !l.name.is_empty() => l.name.clone(),
        _ => format!("LED {}", i + 1),
    };

    let zone_names: Vec<&str> = raw.zones.iter().map(|z| z.name.as_str()).collect();
    let quirk = super::quirks::find(&raw.vendor, &raw.description, &zone_names);

    let mut zones = Vec::new();
    let mut ranges = Vec::new();
    let mut offset = 0usize;
    for (zi, z) in raw.zones.iter().enumerate() {
        let len = (z.leds_count as usize).min(total_leds.saturating_sub(offset));
        let leds = (offset..offset + len)
            .map(|i| Led {
                index: i as u32,
                name: led_name(i),
                pos: None,
            })
            .collect();
        zones.push(Zone {
            id: zi as u32,
            name: if z.name.is_empty() {
                format!("Zone {}", zi + 1)
            } else {
                z.name.clone()
            },
            kind: zone_kind(z),
            leds,
            resizable: {
                let (mut lo, mut hi) = (z.leds_min, z.leds_max);
                if let Some(cap) = quirk.and_then(|q| q.cap_for(&z.name)) {
                    if hi > cap {
                        super::quirks::log_cap_once(&format!("{key}#{}", z.name), || {
                            format!(
                                "{}: zone {} capped to {cap} LEDs (controller reports up to {hi})",
                                raw.name, z.name
                            )
                        });
                        hi = cap;
                        lo = lo.min(cap);
                    }
                }
                (lo != hi).then_some((lo, hi))
            },
        });
        ranges.push((offset, len));
        offset += len;
    }
    let synthetic_zone = zones.is_empty() && total_leds > 0;
    if synthetic_zone {
        zones.push(Zone {
            id: 0,
            name: "All".into(),
            kind: if total_leds == 1 {
                ZoneKind::Single
            } else {
                ZoneKind::Linear
            },
            leds: (0..total_leds)
                .map(|i| Led {
                    index: i as u32,
                    name: led_name(i),
                    pos: None,
                })
                .collect(),
            resizable: None,
        });
        ranges.push((0, total_leds));
    }
    let led_count = zones.iter().map(|z| z.leds.len() as u32).sum();

    let controllable = controllable_mode(&raw.modes);
    let modes: Vec<Mode> = raw
        .modes
        .iter()
        .enumerate()
        .map(|(i, m)| mode_to_model(i, m))
        .collect();
    let (vid, pid) = parse_vid_pid(&raw.location);
    let caps = DeviceCaps {
        per_led: controllable.is_some_and(|c| c.direct),
        per_zone: controllable.is_some_and(|c| c.direct) && !zones.is_empty(),
        hw_brightness: controllable
            .is_some_and(|c| raw.modes[c.mode].flags & flag::HAS_BRIGHTNESS != 0),
        modes: raw.modes.len() > 1,
    };
    let active_mode = (raw.active_mode >= 0 && (raw.active_mode as usize) < raw.modes.len())
        .then_some(raw.active_mode as u32);

    let device = Device {
        id: DeviceId::new(BACKEND, key),
        backend: BACKEND.into(),
        name: raw.name.clone(),
        vendor: raw.vendor.clone(),
        kind: map_device_type(raw.device_type, proto),
        description: raw.description.clone(),
        location: raw.location.clone(),
        hw: HardwareKey {
            vid,
            pid,
            serial: (!raw.serial.trim().is_empty()).then(|| raw.serial.clone()),
            hid_path: hid_path(&raw.location),
        },
        zones,
        led_count,
        modes,
        active_mode,
        caps,
        available: true,
        also_seen_in: vec![],
    };
    let info = CtrlInfo {
        index,
        modes: raw.modes.clone(),
        active_mode: raw.active_mode,
        controllable,
        total_leds,
        zone_ranges: ranges,
        synthetic_zone,
        primed: false,
        quirk,
        asserts: 0,
    };
    (device, info)
}

/// Convert all controllers, de-duplicating colliding keys with a `#n` suffix.
pub fn convert_all(list: &[(u32, RawController)], proto: u32) -> Vec<(Device, CtrlInfo)> {
    let mut seen = std::collections::HashSet::new();
    list.iter()
        .map(|(i, raw)| {
            let base = stable_key(raw, *i);
            let mut key = base.clone();
            let mut n = 2;
            while !seen.insert(key.clone()) {
                key = format!("{base}#{n}");
                n += 1;
            }
            convert(*i, raw, proto, &key)
        })
        .collect()
}

/// Brightness percent (0..=100) onto a mode's brightness range.
pub fn brightness_for(mode: &RawMode, percent: u8) -> u32 {
    let p = percent.min(100);
    let span = mode.brightness_max.saturating_sub(mode.brightness_min);
    mode.brightness_min + ((span as u64 * p as u64 + 50) / 100) as u32
}

/// Apply UI mode parameters to a raw mode, clamped to the mode's ranges.
pub fn apply_params(mode: &mut RawMode, p: &ModeParams) {
    if mode.flags & flag::HAS_SPEED != 0 {
        if let Some(s) = p.speed {
            let (lo, hi) = (
                mode.speed_min.min(mode.speed_max),
                mode.speed_min.max(mode.speed_max),
            );
            mode.speed = s.clamp(lo, hi);
        }
    }
    if mode.flags & flag::HAS_BRIGHTNESS != 0 {
        if let Some(b) = p.brightness {
            let (lo, hi) = (
                mode.brightness_min.min(mode.brightness_max),
                mode.brightness_min.max(mode.brightness_max),
            );
            mode.brightness = b.clamp(lo, hi);
        }
    }
    if mode.flags & flag::HAS_DIRECTION != 0 {
        if let Some(d) = p.direction {
            mode.direction = d as u32;
        }
    }
    if mode.color_mode == 2 && !p.colors.is_empty() {
        let max = (mode.colors_max as usize).max(1);
        mode.colors = p.colors.iter().copied().take(max).collect();
    }
}

#[cfg(test)]
mod tests {
    use super::super::proto::{RawLed, RawZone};
    use super::*;

    fn mode(name: &str, flags: u32, cm: u32) -> RawMode {
        RawMode {
            name: name.into(),
            value: 0,
            flags,
            speed_min: 1,
            speed_max: 10,
            brightness_min: 0,
            brightness_max: 255,
            colors_min: 0,
            colors_max: 1,
            speed: 5,
            brightness: 255,
            direction: 0,
            color_mode: cm,
            colors: vec![],
        }
    }

    fn ctrl() -> RawController {
        RawController {
            device_type: 1,
            name: "Corsair Vengeance".into(),
            vendor: "Corsair".into(),
            description: "RGB RAM".into(),
            version: String::new(),
            serial: "ABC123".into(),
            location: "HID: \\\\?\\HID#VID_1b1c&PID_0c3f&MI_00#8&2".into(),
            active_mode: 0,
            modes: vec![
                mode("Direct", flag::HAS_PER_LED_COLOR, 1),
                mode(
                    "Static",
                    flag::HAS_MODE_SPECIFIC_COLOR | flag::HAS_BRIGHTNESS,
                    2,
                ),
                mode("Rainbow", flag::HAS_SPEED | flag::HAS_DIRECTION_LR, 0),
            ],
            zones: vec![
                RawZone {
                    name: "Left".into(),
                    kind: 1,
                    leds_min: 3,
                    leds_max: 3,
                    leds_count: 3,
                    matrix: None,
                },
                RawZone {
                    name: "Pad".into(),
                    kind: 2,
                    leds_min: 4,
                    leds_max: 8,
                    leds_count: 4,
                    matrix: Some((2, 2)),
                },
                RawZone {
                    name: "Logo".into(),
                    kind: 0,
                    leds_min: 1,
                    leds_max: 1,
                    leds_count: 1,
                    matrix: None,
                },
            ],
            leds: (0..8)
                .map(|i| RawLed {
                    name: if i == 7 {
                        String::new()
                    } else {
                        format!("L{i}")
                    },
                    value: i,
                })
                .collect(),
            colors: vec![],
        }
    }

    #[test]
    fn vid_pid_parsing() {
        assert_eq!(
            parse_vid_pid("HID: \\\\?\\HID#VID_1B1C&PID_0C3F&MI_00#8&2"),
            (Some(0x1B1C), Some(0x0C3F))
        );
        assert_eq!(
            parse_vid_pid("hid#vid_046d&pid_c095"),
            (Some(0x046D), Some(0xC095))
        );
        assert_eq!(
            parse_vid_pid("I2C: SMBus PIIX4, address 0x58"),
            (None, None)
        );
        assert_eq!(parse_vid_pid("HID: \\\\?\\HID#VID_12"), (None, None));
    }

    #[test]
    fn type_mapping() {
        assert_eq!(map_device_type(0, 5), DeviceType::Motherboard);
        assert_eq!(map_device_type(1, 5), DeviceType::Dram);
        assert_eq!(map_device_type(6, 4), DeviceType::Mouse);
        assert_eq!(map_device_type(14, 4), DeviceType::Unknown);
        assert_eq!(map_device_type(14, 5), DeviceType::Storage);
        assert_eq!(map_device_type(20, 5), DeviceType::Monitor);
        assert_eq!(map_device_type(99, 5), DeviceType::Unknown);
        assert_eq!(map_device_type(-1, 5), DeviceType::Unknown);
    }

    #[test]
    fn keys() {
        let mut c = ctrl();
        assert_eq!(stable_key(&c, 3), format!("{}|ABC123", c.location));
        c.serial.clear();
        assert_eq!(stable_key(&c, 3), c.location);
        c.location.clear();
        assert_eq!(stable_key(&c, 3), "Corsair Vengeance#3");
    }

    #[test]
    fn duplicate_keys_are_suffixed() {
        let mut a = ctrl();
        a.serial.clear();
        let b = a.clone();
        let out = convert_all(&[(0, a), (1, b)], 5);
        assert_ne!(out[0].0.id, out[1].0.id);
        assert!(out[1].0.id.0.ends_with("#2"));
    }

    #[test]
    fn controller_to_device() {
        let (d, info) = convert(4, &ctrl(), 5, "k");
        assert_eq!(d.id, DeviceId::new("openrgb", "k"));
        assert_eq!(d.kind, DeviceType::Dram);
        assert_eq!(d.hw.vid, Some(0x1B1C));
        assert_eq!(d.hw.pid, Some(0x0C3F));
        assert_eq!(d.hw.serial.as_deref(), Some("ABC123"));
        assert!(d
            .hw
            .hid_path
            .as_deref()
            .unwrap()
            .starts_with("\\\\?\\HID#VID_"));
        assert_eq!(d.zones.len(), 3);
        assert_eq!(d.led_count, 8);
        assert_eq!(d.zones[1].kind, ZoneKind::Matrix { w: 2, h: 2 });
        assert_eq!(d.zones[1].resizable, Some((4, 8)));
        assert_eq!(d.zones[2].kind, ZoneKind::Single);
        assert_eq!(d.zones[1].leds[0].index, 3);
        assert_eq!(d.zones[2].leds[0].name, "LED 8");
        assert_eq!(d.active_mode, Some(0));
        assert_eq!(d.modes.len(), 3);
        assert!(d.modes[1].brightness.is_some());
        assert!(d.modes[2].speed.is_some());
        assert_eq!(d.modes[2].direction, Some(0));
        assert!(d.caps.per_led && d.caps.per_zone && d.caps.modes);
        assert!(!d.caps.hw_brightness); // Direct has no brightness
        assert_eq!(info.index, 4);
        assert_eq!(info.zone_ranges, vec![(0, 3), (3, 4), (7, 1)]);
        assert_eq!(
            info.controllable,
            Some(Controllable {
                mode: 0,
                direct: true
            })
        );
    }

    #[test]
    fn static_fallback_without_direct() {
        let mut c = ctrl();
        c.modes.remove(0);
        let (d, info) = convert(0, &c, 5, "k");
        assert_eq!(
            info.controllable,
            Some(Controllable {
                mode: 0,
                direct: false
            })
        );
        assert!(!d.caps.per_led);
        assert!(d.caps.hw_brightness);
    }

    #[test]
    fn no_zones_synthesizes_one() {
        let mut c = ctrl();
        c.zones.clear();
        let (d, info) = convert(0, &c, 5, "k");
        assert_eq!(d.zones.len(), 1);
        assert_eq!(d.led_count, 8);
        assert_eq!(info.zone_ranges, vec![(0, 8)]);
        assert!(info.synthetic_zone);
        assert!(!convert(0, &ctrl(), 5, "k").1.synthetic_zone);
    }

    #[test]
    fn brightness_scaling_does_not_overflow() {
        let mut m = mode("X", flag::HAS_BRIGHTNESS, 2);
        m.brightness_min = 0;
        m.brightness_max = u32::MAX;
        assert_eq!(brightness_for(&m, 100), u32::MAX);
        assert_eq!(brightness_for(&m, 0), 0);
    }

    #[test]
    fn params_clamped() {
        let mut m = mode(
            "Wave",
            flag::HAS_SPEED
                | flag::HAS_BRIGHTNESS
                | flag::HAS_DIRECTION_LR
                | flag::HAS_MODE_SPECIFIC_COLOR,
            2,
        );
        m.colors_max = 2;
        apply_params(
            &mut m,
            &ModeParams {
                speed: Some(99),
                brightness: Some(100),
                direction: Some(1),
                colors: vec![
                    Color::new(1, 1, 1),
                    Color::new(2, 2, 2),
                    Color::new(3, 3, 3),
                ],
            },
        );
        assert_eq!((m.speed, m.brightness, m.direction), (10, 100, 1));
        assert_eq!(m.colors.len(), 2);
    }

    #[test]
    fn brightness_scaling() {
        let m = mode("x", flag::HAS_BRIGHTNESS, 2);
        assert_eq!(brightness_for(&m, 0), 0);
        assert_eq!(brightness_for(&m, 100), 255);
        assert_eq!(brightness_for(&m, 50), 128);
    }

    #[test]
    fn msi_185_zones_are_capped() {
        let mut raw = ctrl();
        raw.vendor = "MSI".into();
        raw.description = "MSI Mystic Light Device (185-byte)".into();
        raw.zones = ["JRGB1", "JRAINBOW1", "JRAINBOW2", "JRAINBOW3"]
            .iter()
            .map(|n| RawZone {
                name: (*n).into(),
                kind: 1,
                leds_min: if *n == "JRGB1" { 1 } else { 0 },
                leds_max: if *n == "JRGB1" { 1 } else { 200 },
                leds_count: 0,
                matrix: None,
            })
            .collect();
        raw.leds.clear();
        let (d, info) = convert(0, &raw, 5, "k");
        assert!(info.quirk.is_some());
        assert_eq!(d.zones[0].resizable, None);
        assert_eq!(d.zones[1].resizable, Some((0, 40)));
        assert_eq!(d.zones[2].resizable, Some((0, 40)));
        assert_eq!(d.zones[3].resizable, Some((0, 120)));
        // Auto-size never exceeds the capped maximum.
        let (_, max) = d.zones[1].resizable.unwrap();
        assert_eq!(crate::setup::auto_size_for(0, max), Some(40));
        // Same zones on another vendor keep the reported range.
        raw.vendor = "ASUS".into();
        let (d, info) = convert(0, &raw, 5, "k");
        assert!(info.quirk.is_none());
        assert_eq!(d.zones[1].resizable, Some((0, 200)));
    }
}
