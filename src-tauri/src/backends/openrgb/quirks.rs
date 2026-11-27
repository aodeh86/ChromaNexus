//! Per-controller workarounds for OpenRGB devices. Data table first: add a row to cover
//! another controller. Author: Adel Odeh (AO).

use std::collections::HashSet;
use std::sync::Mutex;

/// One known controller and the workarounds it needs.
#[derive(Debug)]
pub struct Quirk {
    pub id: &'static str,
    /// Vendor reported by OpenRGB (case-insensitive equality).
    pub vendor: &'static str,
    /// Text the controller description must contain (case-insensitive).
    pub description_has: &'static str,
    /// The controller must have at least one zone whose name starts with this.
    pub zone_prefix: &'static str,
    /// Maximum LED count per zone name (case-insensitive).
    pub zone_caps: &'static [(&'static str, u32)],
    /// "Static" has per-LED colors only: solid colors go out as Static plus a LED fill.
    pub per_led_static_solid: bool,
    /// Re-send Direct once on the frame after the first one.
    pub reassert_direct: bool,
}

/// MSI Mystic Light 185-byte boards (e.g. MPG Z790 EDGE WIFI). OpenRGB drives header LED
/// counts above 40 (JRAINBOW1/2) or 120 (JRAINBOW3) with a per-LED protocol that does not
/// light anything, so the zones must not exceed those counts.
pub const QUIRKS: &[Quirk] = &[Quirk {
    id: "msi-mystic-light-185",
    vendor: "MSI",
    description_has: "185",
    zone_prefix: "JRAINBOW",
    zone_caps: &[("JRAINBOW1", 40), ("JRAINBOW2", 40), ("JRAINBOW3", 120)],
    per_led_static_solid: true,
    reassert_direct: true,
}];

/// The quirk row for a controller, if any.
pub fn find(vendor: &str, description: &str, zone_names: &[&str]) -> Option<&'static Quirk> {
    let desc = description.to_ascii_lowercase();
    QUIRKS.iter().find(|q| {
        vendor.trim().eq_ignore_ascii_case(q.vendor)
            && desc.contains(&q.description_has.to_ascii_lowercase())
            && zone_names.iter().any(|z| {
                z.to_ascii_uppercase()
                    .starts_with(&q.zone_prefix.to_ascii_uppercase())
            })
    })
}

impl Quirk {
    pub fn cap_for(&self, zone_name: &str) -> Option<u32> {
        self.zone_caps
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(zone_name.trim()))
            .map(|(_, c)| *c)
    }
}

/// Cap for a zone of a controller, by vendor/description/zone names.
pub fn zone_cap(
    vendor: &str,
    description: &str,
    zone_names: &[&str],
    zone_name: &str,
) -> Option<u32> {
    find(vendor, description, zone_names)?.cap_for(zone_name)
}

static LOGGED: Mutex<Option<HashSet<String>>> = Mutex::new(None);

/// Log (once per process per key) that a cap was applied.
pub fn log_cap_once(key: &str, msg: impl FnOnce() -> String) {
    let mut g = LOGGED.lock().unwrap_or_else(|p| p.into_inner());
    if g.get_or_insert_with(HashSet::new).insert(key.to_string()) {
        tracing::info!("{}", msg());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_msi_185_only() {
        let z = ["JRGB1", "JRAINBOW1", "JRAINBOW2", "JRAINBOW3"];
        assert!(find("MSI", "MSI Mystic Light Device (185-byte)", &z).is_some());
        assert!(find("msi", "MSI Mystic Light Device (185-byte)", &z).is_some());
        assert!(find("MSI", "MSI Mystic Light Device (163-byte)", &z).is_none());
        assert!(find("ASUS", "MSI Mystic Light Device (185-byte)", &z).is_none());
        assert!(find("MSI", "MSI Mystic Light Device (185-byte)", &["JRGB1"]).is_none());
    }

    #[test]
    fn caps_per_zone() {
        let z = ["JRGB1", "JRAINBOW1", "JRAINBOW2", "JRAINBOW3"];
        let d = "MSI Mystic Light Device (185-byte)";
        assert_eq!(zone_cap("MSI", d, &z, "JRAINBOW1"), Some(40));
        assert_eq!(zone_cap("MSI", d, &z, "JRAINBOW2"), Some(40));
        assert_eq!(zone_cap("MSI", d, &z, "JRAINBOW3"), Some(120));
        assert_eq!(zone_cap("MSI", d, &z, "JRGB1"), None);
    }
}
