//! Conflict detection and device exclusions (WP4).
//!
//! Detects other vendor RGB software (and OS features) that fight over the same
//! devices, and decides which devices Chroma Nexus should leave alone.
//! See `NOTES.md` for the scan strategy and integration points.

pub mod close;
pub mod detect;

use crate::model::{DeviceId, DeviceType};
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;
use ts_rs::TS;

pub use detect::{evaluate, is_excluded, scan, should_yield, visible};

const KNOWN_APPS_JSON: &str = include_str!("known_apps.json");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
pub enum Severity {
    /// Will almost certainly corrupt state or collide; devices should be yielded.
    Block,
    /// May interfere; surface a warning.
    Warn,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
pub enum FixKind {
    CloseApp,
    StopService,
    DisableModule,
    DisablePlugin,
    DisableOsSetting,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct Fix {
    pub kind: FixKind,
    pub text: String,
}

/// A motherboard BIOS option that reinstalls a vendor app at every boot (Windows
/// Platform Binary Table). Turning it off in the BIOS is the only lasting fix.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct BiosHint {
    /// Board vendor: "MSI", "ASUS" or "Gigabyte".
    pub vendor: String,
    /// Name of the BIOS option to disable.
    pub setting: String,
    /// Where to find it (menu path; varies by board).
    pub path_hint: String,
}

/// Which devices a known app competes for. A device matches when ANY of
/// `all`, `vids`, `vendors`, `device_types` matches, AND (if
/// `multi_backend_only`) the device is reachable through more than one backend.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(default)]
pub struct Affects {
    /// USB vendor ids (decimal in JSON).
    pub vids: Vec<u16>,
    /// Case-insensitive substrings of `Device.vendor`.
    pub vendors: Vec<String>,
    pub device_types: Vec<DeviceType>,
    /// Every device.
    pub all: bool,
    /// Only devices with `also_seen_in` set or on the `dynlight` backend.
    pub multi_backend_only: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct KnownApp {
    pub id: String,
    pub name: String,
    pub vendor: String,
    /// Process image names. Case-insensitive, `.exe` optional, trailing `*` wildcard.
    #[serde(default)]
    pub processes: Vec<String>,
    /// Service short names or display names. Same matching rules.
    #[serde(default)]
    pub services: Vec<String>,
    #[serde(default)]
    pub affects: Affects,
    pub severity: Severity,
    pub fix: Fix,
    /// Report even when no affected device is currently known (anti-cheat, multi-vendor tools).
    #[serde(default)]
    pub always_report: bool,
    /// Fields of this entry that were not verified against an installed copy.
    #[serde(default)]
    pub uncertain: Vec<String>,
    #[serde(default)]
    pub sources: Vec<String>,
    /// The "Close app" action may act on this entry. Off for anti-cheat and OS features.
    #[serde(default)]
    pub closable: bool,
    /// Services (same matching rules) that "Close app" never stops, e.g. fan control.
    /// They are shown as left running and never start a conflict on their own.
    #[serde(default)]
    pub never_stop: Vec<String>,
    /// Process kill order, same matching rules. Parent tray/launcher first so it cannot
    /// respawn its children. Processes matching nothing here are closed last.
    #[serde(default)]
    pub close_order: Vec<String>,
    /// Consequences shown in the confirm dialog (for example, audio routing stops).
    #[serde(default)]
    pub warnings: Vec<String>,
    /// BIOS option that reinstalls this app after an uninstall (MSI, ASUS, Gigabyte boards).
    #[serde(default)]
    pub bios_reinstall: Option<BiosHint>,
    /// Text for the Windows "Change device installation settings" step.
    #[serde(default)]
    pub windows_auto_install_hint: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct Conflict {
    pub app_id: String,
    pub name: String,
    pub running_processes: Vec<String>,
    pub running_services: Vec<String>,
    pub affected_devices: Vec<DeviceId>,
    pub severity: Severity,
    pub fix: Fix,
    /// Mirrors `KnownApp::closable`: the UI shows "Close app" only when true.
    #[serde(default)]
    pub closable: bool,
    #[serde(default)]
    pub warnings: Vec<String>,
    /// Set when the vendor BIOS may reinstall this app: the board matches the vendor
    /// or the WPBT binary is present.
    #[serde(default)]
    pub bios_reinstall: Option<BiosHint>,
    /// True when `Wpbbin.exe` exists in System32 (firmware injects software at boot).
    #[serde(default)]
    pub reinstall_likely: bool,
    /// Windows device-installation step; absent when Windows already downloads nothing.
    #[serde(default)]
    pub windows_auto_install_hint: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub enum ExclusionMode {
    /// Do not touch devices that app owns while it runs.
    YieldDevices,
    /// Never warn about or yield for this app.
    Ignore,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub enum ExclusionRule {
    Device(DeviceId),
    Vendor { vid: u16 },
    DeviceType(DeviceType),
    App { app_id: String, mode: ExclusionMode },
}

fn yes() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(default)]
pub struct ConflictSettings {
    pub rules: Vec<ExclusionRule>,
    /// Automatically yield devices affected by `Severity::Block` conflicts.
    pub auto_yield: bool,
    /// App ids whose banner the user dismissed.
    pub dismissed: Vec<String>,
}

impl Default for ConflictSettings {
    fn default() -> Self {
        Self {
            rules: Vec::new(),
            auto_yield: yes(),
            dismissed: Vec::new(),
        }
    }
}

/// Embedded database, parsed once. Panics only if the shipped JSON is invalid
/// (covered by a unit test).
pub fn known_apps() -> &'static [KnownApp] {
    static APPS: OnceLock<Vec<KnownApp>> = OnceLock::new();
    APPS.get_or_init(|| {
        serde_json::from_str(KNOWN_APPS_JSON).expect("conflicts/known_apps.json is valid")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_apps_parse_and_are_unique() {
        let apps = known_apps();
        assert!(apps.len() >= 28);
        let mut ids: Vec<_> = apps.iter().map(|a| a.id.as_str()).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), apps.len(), "duplicate ids");
        for a in apps {
            assert!(!a.sources.is_empty(), "{} lacks sources", a.id);
            assert!(
                !a.processes.is_empty() || !a.services.is_empty(),
                "{} has no match keys",
                a.id
            );
        }
    }

    #[test]
    fn bios_hints_are_complete_and_on_vendor_apps() {
        let with: Vec<_> = known_apps()
            .iter()
            .filter(|a| a.bios_reinstall.is_some())
            .collect();
        let ids: Vec<_> = with.iter().map(|a| a.id.as_str()).collect();
        for id in [
            "msi_center",
            "msi_mystic_light",
            "msi_dragon_center",
            "asus_armoury_crate",
            "asus_aura_sync",
            "gigabyte_rgbfusion",
            "gigabyte_gcc",
        ] {
            assert!(ids.contains(&id), "{id} lacks bios_reinstall");
        }
        assert_eq!(with.len(), 7);
        for a in with {
            let h = a.bios_reinstall.as_ref().unwrap();
            assert!(!h.vendor.is_empty() && !h.setting.is_empty() && !h.path_hint.is_empty());
            assert!(a.windows_auto_install_hint.is_some(), "{}", a.id);
        }
    }

    #[test]
    fn settings_default_auto_yield() {
        let s: ConflictSettings = serde_json::from_str("{}").unwrap();
        assert!(s.auto_yield);
        assert!(s.rules.is_empty());
    }

    /// Writes the conflict types into `src/lib/conflicts.gen.ts`.
    #[test]
    fn export_conflict_bindings() {
        let cfg = ts_rs::Config::default();
        let decls: Vec<String> = vec![
            Severity::decl(&cfg),
            FixKind::decl(&cfg),
            Fix::decl(&cfg),
            BiosHint::decl(&cfg),
            Affects::decl(&cfg),
            KnownApp::decl(&cfg),
            Conflict::decl(&cfg),
            ExclusionMode::decl(&cfg),
            ExclusionRule::decl(&cfg),
            ConflictSettings::decl(&cfg),
            close::CloseReport::decl(&cfg),
            close::ServiceView::decl(&cfg),
            close::ClosePreview::decl(&cfg),
        ];
        let mut out = String::from(
            "// Chroma Nexus - TypeScript bindings for conflict detection.\n// Author: Adel Odeh (AO). Regenerate with `cargo test export_conflict_bindings`; do not edit by hand.\n\nimport type { DeviceId, DeviceType } from \"./types.gen\";\n\n",
        );
        for d in decls {
            out.push_str("export ");
            out.push_str(d.trim_start_matches("export "));
            out.push_str("\n\n");
        }
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../src/lib/conflicts.gen.ts");
        std::fs::write(path, out).expect("write conflicts.gen.ts");
    }
}
