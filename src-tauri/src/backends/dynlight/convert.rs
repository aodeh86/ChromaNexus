//! LampArray <-> model conversion. Pure data, no WinRT types, so it is unit testable.
//! Author: Adel Odeh (AO).

use crate::model::*;

pub const BACKEND: &str = "dynlight";

/// `LampPurposes` bit values.
pub mod purpose {
    pub const CONTROL: u32 = 1;
    pub const ACCENT: u32 = 2;
    pub const BRANDING: u32 = 4;
    pub const STATUS: u32 = 8;
    pub const ILLUMINATION: u32 = 16;
    pub const PRESENTATION: u32 = 32;
}

#[derive(Clone, Debug, PartialEq)]
pub struct LampData {
    pub index: i32,
    pub purposes: u32,
    /// Meters, relative to the array's bounding box origin.
    pub pos: (f32, f32, f32),
}

/// Everything read from a `LampArray` that the model needs.
#[derive(Clone, Debug, PartialEq)]
pub struct ArrayData {
    /// Device interface id (stable key).
    pub id: String,
    pub name: String,
    pub vid: u16,
    pub pid: u16,
    /// `LampArrayKind` raw value.
    pub kind: i32,
    pub lamps: Vec<LampData>,
    pub available: bool,
}

pub fn map_kind(kind: i32) -> DeviceType {
    match kind {
        1 => DeviceType::Keyboard,
        2 => DeviceType::Mouse,
        3 => DeviceType::Gamepad,
        4 => DeviceType::Accessory,
        5 | 6 | 9 | 10 => DeviceType::Light,
        7 => DeviceType::Case,
        8 => DeviceType::Accessory,
        11 => DeviceType::Headset,
        12 => DeviceType::Microphone,
        13 => DeviceType::Speaker,
        _ => DeviceType::Unknown,
    }
}

/// Zone buckets in display order: `(mask, name)`. A lamp goes to the first bucket it matches.
const BUCKETS: [(u32, &str); 6] = [
    (purpose::CONTROL, "Keys"),
    (purpose::ILLUMINATION, "Illumination"),
    (purpose::ACCENT, "Accent"),
    (purpose::BRANDING, "Branding"),
    (purpose::STATUS, "Status"),
    (purpose::PRESENTATION, "Presentation"),
];

fn bucket_of(purposes: u32) -> usize {
    BUCKETS
        .iter()
        .position(|(m, _)| purposes & m != 0)
        .unwrap_or(BUCKETS.len())
}

fn kind_of(n: usize) -> ZoneKind {
    if n == 1 {
        ZoneKind::Single
    } else {
        ZoneKind::Linear
    }
}

/// Group lamps into zones by purpose. A single group becomes one zone named "All".
/// Returns the zones plus, per zone, the lamp indices to address.
pub fn build_zones(lamps: &[LampData]) -> (Vec<Zone>, Vec<Vec<i32>>) {
    let mut groups: Vec<Vec<&LampData>> = vec![Vec::new(); BUCKETS.len() + 1];
    for l in lamps {
        groups[bucket_of(l.purposes)].push(l);
    }
    let used: Vec<usize> = (0..groups.len())
        .filter(|i| !groups[*i].is_empty())
        .collect();
    let single = used.len() <= 1;
    let mut zones = Vec::new();
    let mut indices = Vec::new();
    for (zi, gi) in used.iter().enumerate() {
        let name = if single {
            "All".to_string()
        } else {
            BUCKETS.get(*gi).map_or("Other", |b| b.1).to_string()
        };
        let leds: Vec<Led> = groups[*gi]
            .iter()
            .map(|l| Led {
                index: l.index as u32,
                name: format!("Lamp {}", l.index + 1),
                pos: Some(l.pos),
            })
            .collect();
        indices.push(groups[*gi].iter().map(|l| l.index).collect());
        zones.push(Zone {
            id: zi as u32,
            name,
            kind: kind_of(leds.len()),
            leds,
            resizable: None,
        });
    }
    (zones, indices)
}

pub fn to_device(a: &ArrayData) -> (Device, Vec<Vec<i32>>) {
    let (zones, indices) = build_zones(&a.lamps);
    let led_count = a.lamps.len() as u32;
    let device = Device {
        id: DeviceId::new(BACKEND, &a.id),
        backend: BACKEND.into(),
        name: a.name.clone(),
        vendor: String::new(),
        kind: map_kind(a.kind),
        description: "Windows Dynamic Lighting".into(),
        location: a.id.clone(),
        hw: HardwareKey {
            vid: Some(a.vid),
            pid: Some(a.pid),
            serial: None,
            hid_path: Some(a.id.clone()),
        },
        zones,
        led_count,
        modes: vec![],
        active_mode: None,
        caps: DeviceCaps {
            per_led: true,
            per_zone: true,
            hw_brightness: true,
            modes: false,
        },
        available: a.available,
        also_seen_in: vec![],
    };
    (device, indices)
}

/// Dynamic Lighting needs Windows 11 and the LampArray runtime class.
pub fn supported(build: u32, api_present: bool) -> bool {
    api_present && build >= 22000
}

/// Fit `colors` to exactly `len` entries (pad with black).
pub fn fit(colors: &[Color], len: usize) -> Vec<Color> {
    let mut v: Vec<Color> = colors.iter().copied().take(len).collect();
    v.resize(len, Color::BLACK);
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lamp(i: i32, p: u32) -> LampData {
        LampData {
            index: i,
            purposes: p,
            pos: (i as f32 * 0.01, 0.0, 0.0),
        }
    }

    fn array(lamps: Vec<LampData>) -> ArrayData {
        ArrayData {
            id: "\\\\?\\HID#VID_046D&PID_C095#x".into(),
            name: "Test Keyboard".into(),
            vid: 0x046D,
            pid: 0xC095,
            kind: 1,
            lamps,
            available: false,
        }
    }

    #[test]
    fn single_purpose_is_one_zone() {
        let (d, idx) = to_device(&array((0..5).map(|i| lamp(i, purpose::CONTROL)).collect()));
        assert_eq!(d.zones.len(), 1);
        assert_eq!(d.zones[0].name, "All");
        assert_eq!(d.led_count, 5);
        assert_eq!(idx, vec![vec![0, 1, 2, 3, 4]]);
        assert_eq!(d.kind, DeviceType::Keyboard);
        assert_eq!(d.hw.vid, Some(0x046D));
        assert!(!d.available);
        assert_eq!(d.id.backend(), "dynlight");
        assert!(d.zones[0].leds[1].pos.is_some());
    }

    #[test]
    fn mixed_purposes_split_in_order() {
        let lamps = vec![
            lamp(0, purpose::ACCENT),
            lamp(1, purpose::CONTROL | purpose::ILLUMINATION),
            lamp(2, purpose::CONTROL),
            lamp(3, purpose::BRANDING),
            lamp(4, 0),
        ];
        let (zones, idx) = build_zones(&lamps);
        let names: Vec<_> = zones.iter().map(|z| z.name.as_str()).collect();
        assert_eq!(names, ["Keys", "Accent", "Branding", "Other"]);
        assert_eq!(idx, vec![vec![1, 2], vec![0], vec![3], vec![4]]);
        assert_eq!(zones[1].kind, ZoneKind::Single);
        assert_eq!(zones[3].id, 3);
    }

    #[test]
    fn kind_mapping() {
        assert_eq!(map_kind(2), DeviceType::Mouse);
        assert_eq!(map_kind(7), DeviceType::Case);
        assert_eq!(map_kind(0), DeviceType::Unknown);
        assert_eq!(map_kind(99), DeviceType::Unknown);
    }

    #[test]
    fn os_gate() {
        assert!(supported(22631, true));
        assert!(!supported(19045, true));
        assert!(!supported(26100, false));
    }

    #[test]
    fn fit_pads_and_truncates() {
        let c = Color::new(1, 2, 3);
        assert_eq!(fit(&[c], 3), vec![c, Color::BLACK, Color::BLACK]);
        assert_eq!(fit(&[c, c, c], 2).len(), 2);
    }
}
