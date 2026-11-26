//! Process/service enumeration and the pure matching logic.

use super::{
    known_apps, BiosHint, Conflict, ConflictSettings, ExclusionMode, ExclusionRule, KnownApp,
    Severity,
};
use crate::model::{Device, DeviceId};
use std::collections::BTreeSet;

/// Marker injected into the process list when Windows Dynamic Lighting is on.
pub const OS_DYNAMIC_LIGHTING: &str = "@os:dynamic_lighting";

fn norm(s: &str) -> String {
    let l = s.trim().to_lowercase();
    l.strip_suffix(".exe").map(str::to_owned).unwrap_or(l)
}

/// Case-insensitive match, `.exe` ignored, trailing `*` = prefix match.
pub(crate) fn name_matches(pattern: &str, name: &str) -> bool {
    let p = norm(pattern);
    let n = norm(name);
    match p.strip_suffix('*') {
        Some(prefix) => n.starts_with(prefix),
        None => p == n,
    }
}

fn device_affected(app: &KnownApp, d: &Device) -> bool {
    let a = &app.affects;
    if a.multi_backend_only && d.also_seen_in.is_empty() && d.backend != "dynlight" {
        return false;
    }
    if a.all {
        return true;
    }
    if let Some(vid) = d.hw.vid {
        if a.vids.contains(&vid) {
            return true;
        }
    }
    let type_hit = a.device_types.contains(&d.kind);
    let vendor = d.vendor.to_lowercase();
    let name = d.name.to_lowercase();
    let vendor_hit = a.vendors.iter().any(|v| {
        let v = v.to_lowercase();
        vendor.contains(&v) || name.contains(&v)
    });
    // DRAM-only tools name vendors that also make motherboards (ASUS Aura DRAM), so
    // for entries without VIDs both the vendor and the device type must match.
    if a.vids.is_empty() && !a.vendors.is_empty() && !a.device_types.is_empty() {
        return vendor_hit && type_hit;
    }
    vendor_hit || (a.vendors.is_empty() && type_hit)
}

/// Read-only facts about the PC that decide whether a vendor app is reinstalled by the BIOS.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BoardInfo {
    pub manufacturer: String,
    pub product: String,
    /// `%SystemRoot%\System32\Wpbbin.exe` exists: firmware injects software at boot.
    pub wpbt_present: bool,
    /// Windows downloads device software automatically (the default).
    pub windows_auto_install: bool,
}

/// Does the board manufacturer string (for example "Micro-Star International Co., Ltd.")
/// belong to the vendor named in a `BiosHint`?
pub(crate) fn board_matches_vendor(vendor: &str, manufacturer: &str) -> bool {
    let m = manufacturer.to_lowercase();
    let keys: &[&str] = match vendor.to_lowercase().as_str() {
        "msi" => &["micro-star", "msi"],
        "asus" => &["asus"],
        "gigabyte" => &["gigabyte", "aorus"],
        _ => return false,
    };
    keys.iter().any(|k| m.contains(k))
}

/// Pure matcher. `procs` are image names, `svcs` are service short and display names.
pub fn evaluate(
    known: &[KnownApp],
    procs: &[String],
    svcs: &[String],
    devices: &[Device],
) -> Vec<Conflict> {
    evaluate_with(known, procs, svcs, devices, &BoardInfo::default())
}

/// `evaluate` plus board facts for BIOS-reinstall guidance.
pub fn evaluate_with(
    known: &[KnownApp],
    procs: &[String],
    svcs: &[String],
    devices: &[Device],
    board: &BoardInfo,
) -> Vec<Conflict> {
    let mut out = Vec::new();
    for app in known {
        let mut rp: BTreeSet<String> = BTreeSet::new();
        for pat in &app.processes {
            for p in procs.iter().filter(|p| name_matches(pat, p)) {
                rp.insert(p.clone());
            }
        }
        let mut rs: BTreeSet<String> = BTreeSet::new();
        for pat in &app.services {
            for s in svcs.iter().filter(|s| name_matches(pat, s)) {
                rs.insert(s.clone());
            }
        }
        // Services the app never stops (fan control) are shown but cannot start a conflict:
        // otherwise the conflict could never clear.
        let triggers = !rp.is_empty()
            || rs
                .iter()
                .any(|s| !app.never_stop.iter().any(|n| name_matches(n, s)));
        if !triggers {
            continue;
        }
        let affected: Vec<DeviceId> = devices
            .iter()
            .filter(|d| device_affected(app, d))
            .map(|d| d.id.clone())
            .collect();
        if affected.is_empty() && !app.always_report {
            continue;
        }
        let bios: Option<BiosHint> = app
            .bios_reinstall
            .clone()
            .filter(|h| board.wpbt_present || board_matches_vendor(&h.vendor, &board.manufacturer));
        let reinstall_likely = bios.is_some() && board.wpbt_present;
        let win_hint = if bios.is_some() && board.windows_auto_install {
            app.windows_auto_install_hint.clone()
        } else {
            None
        };
        out.push(Conflict {
            app_id: app.id.clone(),
            name: app.name.clone(),
            running_processes: rp.into_iter().collect(),
            running_services: rs.into_iter().collect(),
            affected_devices: affected,
            severity: app.severity,
            fix: app.fix.clone(),
            closable: app.closable,
            warnings: app.warnings.clone(),
            bios_reinstall: bios,
            reinstall_likely,
            windows_auto_install_hint: win_hint,
        });
    }
    out.sort_by(|a, b| (a.severity as u8, &a.app_id).cmp(&(b.severity as u8, &b.app_id)));
    out
}

/// Scan the live system. Cost: one process snapshot, one SCM enumeration, one registry read.
/// Executable names of every running process (empty when it cannot be listed).
pub fn running_process_names() -> Vec<String> {
    sys::list_processes()
}

/// Running processes as (pid, image name).
pub fn running_processes() -> Vec<(u32, String)> {
    sys::list_processes_detailed()
}

/// Running services and drivers as (short name, display name, is_driver).
pub fn running_services() -> Vec<(String, String, bool)> {
    sys::list_running_services_detailed()
}

/// Short names of running services and drivers.
pub fn running_service_names() -> Vec<String> {
    sys::list_running_services()
}

pub fn scan(devices: &[Device]) -> Vec<Conflict> {
    let mut procs = sys::list_processes();
    if sys::dynamic_lighting_enabled() {
        procs.push(OS_DYNAMIC_LIGHTING.to_string());
    }
    let svcs = sys::list_running_services();
    evaluate_with(known_apps(), &procs, &svcs, devices, board_info())
}

/// Board facts, read once per run (they cannot change without a reboot).
pub fn board_info() -> &'static BoardInfo {
    static INFO: std::sync::OnceLock<BoardInfo> = std::sync::OnceLock::new();
    INFO.get_or_init(|| BoardInfo {
        manufacturer: sys::board_value("BaseBoardManufacturer"),
        product: sys::board_value("BaseBoardProduct"),
        wpbt_present: sys::wpbt_present(),
        windows_auto_install: sys::windows_auto_install(),
    })
}

/// True when the user's explicit rules exclude this device. `Ignore` mode never excludes.
pub fn is_excluded(dev: &Device, rules: &[ExclusionRule], conflicts: &[Conflict]) -> bool {
    rules.iter().any(|r| match r {
        ExclusionRule::Device(id) => *id == dev.id,
        ExclusionRule::Vendor { vid } => dev.hw.vid == Some(*vid),
        ExclusionRule::DeviceType(t) => dev.kind == *t,
        ExclusionRule::App {
            app_id,
            mode: ExclusionMode::YieldDevices,
        } => conflicts
            .iter()
            .any(|c| &c.app_id == app_id && c.affected_devices.contains(&dev.id)),
        ExclusionRule::App {
            mode: ExclusionMode::Ignore,
            ..
        } => false,
    })
}

fn ignored(app_id: &str, settings: &ConflictSettings) -> bool {
    settings.rules.iter().any(|r| {
        matches!(r, ExclusionRule::App { app_id: a, mode: ExclusionMode::Ignore } if a == app_id)
    })
}

/// Conflicts to show in the UI: drops dismissed apps and apps set to `Ignore`.
pub fn visible(conflicts: &[Conflict], settings: &ConflictSettings) -> Vec<Conflict> {
    conflicts
        .iter()
        .filter(|c| !settings.dismissed.contains(&c.app_id) && !ignored(&c.app_id, settings))
        .cloned()
        .collect()
}

/// Full engine decision: explicit exclusion, or auto-yield for a Block conflict
/// (not ignored) that owns the device.
pub fn should_yield(dev: &Device, settings: &ConflictSettings, conflicts: &[Conflict]) -> bool {
    if is_excluded(dev, &settings.rules, conflicts) {
        return true;
    }
    settings.auto_yield
        && conflicts.iter().any(|c| {
            c.severity == Severity::Block
                && c.affected_devices.contains(&dev.id)
                && !ignored(&c.app_id, settings)
        })
}

#[cfg(windows)]
mod sys {
    use windows::Win32::Foundation::{CloseHandle, ERROR_MORE_DATA};
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    use windows::Win32::System::Services::{
        CloseServiceHandle, EnumServicesStatusExW, OpenSCManagerW, ENUM_SERVICE_STATUS_PROCESSW,
        SC_ENUM_PROCESS_INFO, SC_MANAGER_ENUMERATE_SERVICE, SERVICE_ACTIVE, SERVICE_DRIVER,
        SERVICE_WIN32,
    };

    fn wide(buf: &[u16]) -> String {
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..end])
    }

    pub fn list_processes() -> Vec<String> {
        list_processes_detailed()
            .into_iter()
            .map(|(_, n)| n)
            .collect()
    }

    /// Running processes as (pid, image name).
    pub fn list_processes_detailed() -> Vec<(u32, String)> {
        let mut out = Vec::new();
        unsafe {
            let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
                return out;
            };
            let mut e = PROCESSENTRY32W {
                dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
                ..Default::default()
            };
            if Process32FirstW(snap, &mut e).is_ok() {
                loop {
                    out.push((e.th32ProcessID, wide(&e.szExeFile)));
                    if Process32NextW(snap, &mut e).is_err() {
                        break;
                    }
                }
            }
            let _ = CloseHandle(snap);
        }
        out
    }

    /// Running Win32 services and kernel drivers: both short names and display names.
    pub fn list_running_services() -> Vec<String> {
        let mut out = Vec::new();
        for (name, display, _) in list_running_services_detailed() {
            out.push(name);
            out.push(display);
        }
        out
    }

    /// Running services and drivers as (short name, display name, is_driver).
    pub fn list_running_services_detailed() -> Vec<(String, String, bool)> {
        let mut out = Vec::new();
        unsafe {
            let Ok(scm) = OpenSCManagerW(None, None, SC_MANAGER_ENUMERATE_SERVICE) else {
                return out;
            };
            let mut buf = vec![0u8; 128 * 1024];
            let mut resume = 0u32;
            loop {
                let mut needed = 0u32;
                let mut count = 0u32;
                let r = EnumServicesStatusExW(
                    scm,
                    SC_ENUM_PROCESS_INFO,
                    SERVICE_WIN32 | SERVICE_DRIVER,
                    SERVICE_ACTIVE,
                    Some(&mut buf),
                    &mut needed,
                    &mut count,
                    Some(&mut resume),
                    None,
                );
                let more = match &r {
                    Ok(()) => false,
                    Err(e) if e.code() == ERROR_MORE_DATA.to_hresult() => true,
                    Err(_) => break,
                };
                let base = buf.as_ptr() as *const ENUM_SERVICE_STATUS_PROCESSW;
                for i in 0..count as usize {
                    let s = std::ptr::read_unaligned(base.add(i));
                    let name = if s.lpServiceName.is_null() {
                        String::new()
                    } else {
                        s.lpServiceName.to_string().unwrap_or_default()
                    };
                    let display = if s.lpDisplayName.is_null() {
                        String::new()
                    } else {
                        s.lpDisplayName.to_string().unwrap_or_default()
                    };
                    // SERVICE_KERNEL_DRIVER (1) and SERVICE_FILE_SYSTEM_DRIVER (2).
                    let is_driver = s.ServiceStatusProcess.dwServiceType.0 & 0x3 != 0;
                    out.push((name, display, is_driver));
                }
                if !more {
                    break;
                }
            }
            let _ = CloseServiceHandle(scm);
        }
        out
    }

    /// String value under `HKLM\HARDWARE\DESCRIPTION\System\BIOS` (read only).
    pub fn board_value(name: &str) -> String {
        use winreg::enums::HKEY_LOCAL_MACHINE;
        use winreg::RegKey;
        RegKey::predef(HKEY_LOCAL_MACHINE)
            .open_subkey("HARDWARE\\DESCRIPTION\\System\\BIOS")
            .and_then(|k| k.get_value::<String, _>(name))
            .map(|v| v.trim().to_string())
            .unwrap_or_default()
    }

    pub fn wpbt_present() -> bool {
        let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
        std::path::Path::new(&root)
            .join("System32")
            .join("Wpbbin.exe")
            .exists()
    }

    /// False when `PreventDeviceMetadataFromNetwork` = 1 (the user chose "No").
    pub fn windows_auto_install() -> bool {
        use winreg::enums::HKEY_LOCAL_MACHINE;
        use winreg::RegKey;
        let off = RegKey::predef(HKEY_LOCAL_MACHINE)
            .open_subkey("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Device Metadata")
            .and_then(|k| k.get_value::<u32, _>("PreventDeviceMetadataFromNetwork"))
            .map(|v| v == 1)
            .unwrap_or(false);
        !off
    }

    /// Windows 11 "Use Dynamic Lighting on my devices". Missing value is treated as off
    /// (unverified: the exact key is not publicly documented).
    pub fn dynamic_lighting_enabled() -> bool {
        use winreg::enums::HKEY_CURRENT_USER;
        use winreg::RegKey;
        RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey("Software\\Microsoft\\Lighting")
            .and_then(|k| k.get_value::<u32, _>("AmbientLightingEnabled"))
            .map(|v| v != 0)
            .unwrap_or(false)
    }
}

#[cfg(not(windows))]
mod sys {
    pub fn list_processes() -> Vec<String> {
        Vec::new()
    }
    pub fn list_processes_detailed() -> Vec<(u32, String)> {
        Vec::new()
    }
    pub fn list_running_services() -> Vec<String> {
        Vec::new()
    }
    pub fn list_running_services_detailed() -> Vec<(String, String, bool)> {
        Vec::new()
    }
    pub fn dynamic_lighting_enabled() -> bool {
        false
    }
    pub fn board_value(_: &str) -> String {
        String::new()
    }
    pub fn wpbt_present() -> bool {
        false
    }
    pub fn windows_auto_install() -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{DeviceCaps, DeviceType, HardwareKey};

    fn dev(key: &str, backend: &str, vendor: &str, kind: DeviceType, vid: Option<u16>) -> Device {
        Device {
            id: DeviceId::new(backend, key),
            backend: backend.into(),
            name: format!("{vendor} {key}"),
            vendor: vendor.into(),
            kind,
            description: String::new(),
            location: String::new(),
            hw: HardwareKey {
                vid,
                ..Default::default()
            },
            zones: vec![],
            led_count: 0,
            modes: vec![],
            active_mode: None,
            caps: DeviceCaps::default(),
            available: true,
            also_seen_in: vec![],
        }
    }

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    fn fixture() -> Vec<Device> {
        vec![
            dev(
                "kbd",
                "openrgb",
                "Corsair",
                DeviceType::Keyboard,
                Some(0x1B1C),
            ),
            dev("ram", "openrgb", "Corsair", DeviceType::Dram, None),
            dev(
                "mouse",
                "openrgb",
                "Logitech",
                DeviceType::Mouse,
                Some(0x046D),
            ),
            dev("mobo", "openrgb", "ASUS", DeviceType::Motherboard, None),
            dev("gram", "openrgb", "Gigabyte", DeviceType::Dram, None),
        ]
    }

    fn ids(c: &Conflict) -> Vec<String> {
        c.affected_devices.iter().map(|d| d.0.clone()).collect()
    }

    #[test]
    fn matches_process_case_insensitively_and_maps_vid_and_type() {
        let out = evaluate(
            known_apps(),
            &s(&["ICUE.EXE", "explorer.exe"]),
            &[],
            &fixture(),
        );
        assert_eq!(out.len(), 1);
        let c = &out[0];
        assert_eq!(c.app_id, "corsair_icue");
        assert_eq!(c.running_processes, vec!["ICUE.EXE"]);
        assert_eq!(ids(c), vec!["openrgb:kbd", "openrgb:ram"]);
        assert_eq!(c.severity, Severity::Block);
    }

    #[test]
    fn vendor_named_app_does_not_claim_other_vendor_dram() {
        let out = evaluate(known_apps(), &s(&["iCUE.exe"]), &[], &fixture());
        assert!(!ids(&out[0]).contains(&"openrgb:gram".to_string()));
    }

    #[test]
    fn service_match_by_short_and_display_name_and_wildcard() {
        let out = evaluate(
            known_apps(),
            &[],
            &s(&["steelseriesggupdateserviceproxy", "Spooler"]),
            &fixture(),
        );
        assert!(out.is_empty(), "no steelseries devices -> not reported");
        let mut devs = fixture();
        devs.push(dev(
            "apex",
            "openrgb",
            "SteelSeries",
            DeviceType::Keyboard,
            Some(0x1038),
        ));
        let out = evaluate(
            known_apps(),
            &[],
            &s(&["steelseriesggupdateserviceproxy"]),
            &devs,
        );
        assert_eq!(out[0].app_id, "steelseries_gg");
        assert_eq!(
            out[0].running_services,
            vec!["steelseriesggupdateserviceproxy"]
        );
        let out = evaluate(
            known_apps(),
            &[],
            &s(&["Razer Synapse Service"]),
            &[dev(
                "r",
                "openrgb",
                "Razer",
                DeviceType::Mouse,
                Some(0x1532),
            )],
        );
        assert_eq!(out[0].app_id, "razer_synapse3");
    }

    #[test]
    fn exe_suffix_optional() {
        let out = evaluate(known_apps(), &s(&["lghub_agent"]), &[], &fixture());
        assert_eq!(out[0].app_id, "logitech_ghub");
        assert_eq!(ids(&out[0]), vec!["openrgb:mouse"]);
    }

    #[test]
    fn nothing_running_nothing_reported() {
        assert!(evaluate(
            known_apps(),
            &s(&["chrome.exe"]),
            &s(&["Dnscache"]),
            &fixture()
        )
        .is_empty());
    }

    #[test]
    fn always_report_without_devices() {
        let out = evaluate(known_apps(), &s(&["vgc.exe"]), &[], &[]);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].app_id, "riot_vanguard");
        assert_eq!(out[0].severity, Severity::Warn);
        assert!(out[0].affected_devices.is_empty());
    }

    #[test]
    fn dynamic_lighting_only_multi_backend_devices() {
        let single = dev(
            "a",
            "openrgb",
            "Logitech",
            DeviceType::Keyboard,
            Some(0x046D),
        );
        let mut both = dev("b", "openrgb", "Razer", DeviceType::Keyboard, Some(0x1532));
        both.also_seen_in = vec!["dynlight".into()];
        let dl = dev("c", "dynlight", "Razer", DeviceType::Keyboard, None);
        let out = evaluate(
            known_apps(),
            &s(&[OS_DYNAMIC_LIGHTING]),
            &[],
            &[single, both, dl],
        );
        assert_eq!(out[0].app_id, "windows_dynamic_lighting");
        assert_eq!(ids(&out[0]), vec!["openrgb:b", "dynlight:c"]);
    }

    #[test]
    fn warn_sorts_after_block() {
        let out = evaluate(known_apps(), &s(&["vgc.exe", "iCUE.exe"]), &[], &fixture());
        assert_eq!(out[0].severity, Severity::Block);
        assert_eq!(out[1].severity, Severity::Warn);
    }

    #[test]
    fn is_excluded_rules() {
        let devs = fixture();
        let conflicts = evaluate(known_apps(), &s(&["iCUE.exe"]), &[], &devs);
        let kbd = &devs[0];
        let mouse = &devs[2];
        assert!(!is_excluded(kbd, &[], &conflicts));
        assert!(is_excluded(
            kbd,
            &[ExclusionRule::Device(kbd.id.clone())],
            &conflicts
        ));
        assert!(!is_excluded(
            mouse,
            &[ExclusionRule::Device(kbd.id.clone())],
            &conflicts
        ));
        assert!(is_excluded(
            mouse,
            &[ExclusionRule::Vendor { vid: 0x046D }],
            &conflicts
        ));
        assert!(is_excluded(
            &devs[3],
            &[ExclusionRule::DeviceType(DeviceType::Motherboard)],
            &conflicts
        ));
        let yield_rule = ExclusionRule::App {
            app_id: "corsair_icue".into(),
            mode: ExclusionMode::YieldDevices,
        };
        assert!(is_excluded(
            kbd,
            std::slice::from_ref(&yield_rule),
            &conflicts
        ));
        assert!(!is_excluded(
            mouse,
            std::slice::from_ref(&yield_rule),
            &conflicts
        ));
        assert!(
            !is_excluded(kbd, &[yield_rule], &[]),
            "app not running -> not excluded"
        );
        let ignore = ExclusionRule::App {
            app_id: "corsair_icue".into(),
            mode: ExclusionMode::Ignore,
        };
        assert!(!is_excluded(kbd, &[ignore], &conflicts));
    }

    #[test]
    fn should_yield_auto_and_ignore_and_visible() {
        let devs = fixture();
        let conflicts = evaluate(known_apps(), &s(&["iCUE.exe"]), &[], &devs);
        let mut st = ConflictSettings::default();
        assert!(should_yield(&devs[0], &st, &conflicts));
        assert!(!should_yield(&devs[2], &st, &conflicts));
        st.auto_yield = false;
        assert!(!should_yield(&devs[0], &st, &conflicts));
        st.auto_yield = true;
        st.rules.push(ExclusionRule::App {
            app_id: "corsair_icue".into(),
            mode: ExclusionMode::Ignore,
        });
        assert!(!should_yield(&devs[0], &st, &conflicts));
        assert!(visible(&conflicts, &st).is_empty());
        st.rules.clear();
        st.dismissed.push("corsair_icue".into());
        assert!(visible(&conflicts, &st).is_empty());
        assert!(
            should_yield(&devs[0], &st, &conflicts),
            "dismissed still yields"
        );
    }

    fn board(m: &str, wpbt: bool, auto: bool) -> BoardInfo {
        BoardInfo {
            manufacturer: m.into(),
            product: "X".into(),
            wpbt_present: wpbt,
            windows_auto_install: auto,
        }
    }

    fn mobo_devs() -> Vec<Device> {
        vec![
            dev("m", "openrgb", "MSI", DeviceType::Motherboard, Some(0x1462)),
            dev(
                "a",
                "openrgb",
                "ASUS",
                DeviceType::Motherboard,
                Some(0x0B05),
            ),
            dev(
                "g",
                "openrgb",
                "Gigabyte",
                DeviceType::Motherboard,
                Some(0x1044),
            ),
        ]
    }

    fn run(b: &BoardInfo, p: &[&str]) -> Vec<Conflict> {
        evaluate_with(known_apps(), &s(p), &[], &mobo_devs(), b)
    }

    #[test]
    fn bios_hint_attaches_for_matching_board_vendor() {
        let out = run(
            &board("Micro-Star International Co., Ltd.", false, true),
            &["MSI Center.exe"],
        );
        let c = out.iter().find(|c| c.app_id == "msi_center").unwrap();
        assert_eq!(c.bios_reinstall.as_ref().unwrap().vendor, "MSI");
        assert!(!c.reinstall_likely);
        assert!(c.windows_auto_install_hint.is_some());
        let out = run(
            &board("ASUSTeK COMPUTER INC.", false, true),
            &["ArmouryCrate.exe"],
        );
        assert!(out[0]
            .bios_reinstall
            .as_ref()
            .unwrap()
            .setting
            .contains("ARMOURY"));
        let out = run(
            &board("Gigabyte Technology Co., Ltd.", false, true),
            &["GCC.exe"],
        );
        assert_eq!(out[0].app_id, "gigabyte_gcc");
        assert!(out[0].bios_reinstall.is_some());
    }

    #[test]
    fn bios_hint_absent_on_other_board_without_wpbt() {
        let out = run(
            &board("ASUSTeK COMPUTER INC.", false, true),
            &["MSI Center.exe"],
        );
        assert!(out[0].bios_reinstall.is_none());
        assert!(out[0].windows_auto_install_hint.is_none());
        let out = evaluate(known_apps(), &s(&["MSI Center.exe"]), &[], &mobo_devs());
        assert!(out[0].bios_reinstall.is_none() && !out[0].reinstall_likely);
    }

    #[test]
    fn wpbt_presence_attaches_hint_and_marks_likely() {
        let out = run(&board("Other Board Co", true, true), &["MSI Center.exe"]);
        assert!(out[0].bios_reinstall.is_some());
        assert!(out[0].reinstall_likely);
    }

    #[test]
    fn windows_line_omitted_when_off_and_unrelated_apps_get_no_hint() {
        let out = run(
            &board("ASUSTeK COMPUTER INC.", true, false),
            &["ArmouryCrate.exe"],
        );
        assert!(out[0].bios_reinstall.is_some());
        assert!(out[0].windows_auto_install_hint.is_none());
        let out = evaluate_with(
            known_apps(),
            &s(&["iCUE.exe", "vgc.exe"]),
            &[],
            &fixture(),
            &board("ASUSTeK COMPUTER INC.", true, true),
        );
        assert!(!out.is_empty());
        for c in out {
            assert!(
                c.bios_reinstall.is_none() && !c.reinstall_likely,
                "{}",
                c.app_id
            );
        }
    }

    /// `cargo test --lib live_board_info_prints -- --ignored --nocapture`
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn live_board_info_prints() {
        let b = board_info();
        println!("board: {:?} / {:?}", b.manufacturer, b.product);
        println!("wpbbin present: {}", b.wpbt_present);
        println!("windows auto-install on: {}", b.windows_auto_install);
        for c in scan(&real_devices()) {
            println!(
                "{} bios={:?} likely={}",
                c.app_id, c.bios_reinstall, c.reinstall_likely
            );
        }
    }

    /// The hardware on the development PC (as reported by OpenRGB).
    fn real_devices() -> Vec<Device> {
        vec![
            dev("dimm", "openrgb", "Kingston", DeviceType::Dram, None),
            dev(
                "hub",
                "openrgb",
                "Lian Li",
                DeviceType::LedStrip,
                Some(0x0CF2),
            ),
            dev(
                "z690",
                "openrgb",
                "ASUS",
                DeviceType::Motherboard,
                Some(0x0B05),
            ),
            dev(
                "mouse",
                "openrgb",
                "Cooler Master",
                DeviceType::Mouse,
                Some(0x2516),
            ),
        ]
    }

    #[test]
    fn observed_pc_vendor_apps_map_to_real_devices() {
        let mut devs = real_devices();
        devs.push(dev(
            "apex",
            "openrgb",
            "SteelSeries",
            DeviceType::Keyboard,
            Some(0x1038),
        ));
        let procs = s(&[
            "SteelSeriesGG.exe",
            "SteelSeriesEngine.exe",
            "SteelSeriesGGClient.exe",
            "SteelSeriesGGEZ.exe",
            "SteelSeriesSonar.exe",
            "OpenRGB.exe",
        ]);
        let svcs = s(&[
            "MPService",
            "CoolerMaster MasterPlus Technology Service",
            "asComSvc",
            "ASUS Com Service",
            "AsusCertService",
            "ASUS Certificate Service",
            "AsusFanControlService",
            "logi_lamparray_service",
            "Logitech LampArray Service",
            "OpenRGB",
        ]);
        let out = evaluate(known_apps(), &procs, &svcs, &devs);
        let by = |id: &str| out.iter().find(|c| c.app_id == id);
        assert_eq!(ids(by("steelseries_gg").unwrap()), vec!["openrgb:apex"]);
        assert_eq!(
            by("steelseries_gg").unwrap().running_processes.len(),
            5,
            "OpenRGB.exe is not part of GG"
        );
        assert_eq!(
            ids(by("coolermaster_masterplus").unwrap()),
            vec!["openrgb:mouse"]
        );
        assert_eq!(
            by("coolermaster_masterplus").unwrap().running_services,
            vec!["MPService"]
        );
        assert_eq!(ids(by("asus_armoury_crate").unwrap()), vec!["openrgb:z690"]);
        assert!(by("asus_armoury_crate")
            .unwrap()
            .running_services
            .contains(&"AsusFanControlService".to_string()));
        assert!(
            by("logitech_lamparray").is_none(),
            "no Logitech device here"
        );
        assert!(by("openrgb").is_none());
    }

    #[test]
    fn fan_control_and_cert_services_alone_are_not_a_conflict() {
        let out = evaluate(
            known_apps(),
            &[],
            &s(&["AsusFanControlService", "AsusCertService"]),
            &real_devices(),
        );
        assert!(out.is_empty());
    }

    #[test]
    fn logitech_lamparray_warns_for_logitech_devices() {
        let mouse = dev("g", "openrgb", "Logitech", DeviceType::Mouse, Some(0x046D));
        let out = evaluate(known_apps(), &[], &s(&["logi_lamparray_service"]), &[mouse]);
        assert_eq!(out[0].app_id, "logitech_lamparray");
        assert_eq!(out[0].severity, Severity::Warn);
        assert!(!out[0].closable);
    }

    /// `cargo test -- --ignored --nocapture live_scan_prints`
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn live_scan_prints() {
        let mut devs = real_devices();
        // On USB (Arctis Nova Pro Wireless); present here only if OpenRGB or Dynamic Lighting lists it.
        devs.push(dev(
            "arctis",
            "openrgb",
            "SteelSeries",
            DeviceType::Headset,
            Some(0x1038),
        ));
        let raw_p = sys::list_processes();
        let raw_s = sys::list_running_services();
        println!(
            "raw: {} processes, {} service names",
            raw_p.len(),
            raw_s.len()
        );
        for n in raw_p.iter().chain(raw_s.iter()) {
            let l = n.to_lowercase();
            if [
                "steel",
                "master",
                "mpservice",
                "ascom",
                "asus",
                "logi",
                "openrgb",
                "signal",
            ]
            .iter()
            .any(|k| l.contains(k))
            {
                println!("  seen: {n}");
            }
        }
        let out = scan(&devs);
        println!("--- live scan with {} devices ---", devs.len());
        for c in &out {
            println!(
                "{} [{:?}] closable={} procs={:?} svcs={:?} devices={:?}",
                c.app_id,
                c.severity,
                c.closable,
                c.running_processes,
                c.running_services,
                ids(c)
            );
        }
        if out.is_empty() {
            println!("(no conflicts)");
        }
        println!(
            "openrgb running (process or service): {}",
            crate::backends::openrgb::launcher::openrgb_running()
        );
        println!("--- close previews (read only) ---");
        for c in out.iter().filter(|c| c.closable) {
            let v = crate::conflicts::close::preview(&c.app_id).unwrap();
            println!("{:?}", v);
        }
    }

    #[cfg(windows)]
    #[test]
    fn live_scan_smoke() {
        let p = sys::list_processes();
        assert!(p.iter().any(|n| !n.is_empty()));
        let _ = sys::list_running_services();
        let _ = scan(&[]);
    }
}
