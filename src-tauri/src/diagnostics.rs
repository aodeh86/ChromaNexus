//! Debug bundle export. Author: Adel Odeh (AO).
//!
//! Writes one `.zip` the user can send when something does not work: recent app logs, a
//! plain-text system and device report, and the settings files. User names, profile paths and
//! hardware serial numbers never go into it.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use tauri::State;

use crate::backends::openrgb::launcher;
use crate::commands::Core;
use crate::conflicts::Conflict;
use crate::error::{ApiError, ApiResult};
use crate::model::{BackendStatus, Device};
use crate::pawnio::{self, PawnioStatus};
use crate::storage::paths;

/// Logs older than this are left out.
const LOG_DAYS: u64 = 7;
/// Largest single log or settings file taken (the newest part of a log is kept).
const MAX_FILE: usize = 4 * 1024 * 1024;

// ---------------------------------------------------------------------------------------------
// Redaction
// ---------------------------------------------------------------------------------------------

/// Removes everything that identifies the person or a specific piece of hardware.
#[derive(Clone, Debug, Default)]
pub struct Redactor {
    /// Profile folder, for example `C:\Users\name`.
    home: String,
    /// Windows user name.
    user: String,
    /// Hardware serial numbers seen in the device list.
    serials: Vec<String>,
}

/// Case-insensitive (ASCII) replace of every `needle` in `text`.
fn replace_ci(text: &str, needle: &str, with: &str) -> String {
    if needle.is_empty() {
        return text.to_string();
    }
    // ASCII lowering keeps byte offsets identical, so indices map back to `text`.
    let lower = text.to_ascii_lowercase();
    let n = needle.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while let Some(i) = lower[at..].find(&n) {
        let i = at + i;
        out.push_str(&text[at..i]);
        out.push_str(with);
        at = i + n.len();
    }
    out.push_str(&text[at..]);
    out
}

impl Redactor {
    pub fn new(home: &str, user: &str, serials: Vec<String>) -> Self {
        Self {
            home: home.trim().trim_end_matches(['\\', '/']).to_string(),
            user: user.trim().to_string(),
            serials: serials
                .into_iter()
                .map(|s| s.trim().to_string())
                .filter(|s| s.len() >= 3)
                .collect(),
        }
    }

    pub fn from_env(devices: &[Device]) -> Self {
        let var = |k: &str| std::env::var(k).unwrap_or_default();
        let serials = devices
            .iter()
            .filter_map(|d| d.hw.serial.clone())
            .collect::<Vec<_>>();
        Self::new(&var("USERPROFILE"), &var("USERNAME"), serials)
    }

    pub fn redact(&self, text: &str) -> String {
        let mut t = text.to_string();
        if !self.home.is_empty() {
            // Plain, JSON-escaped and forward-slash spellings of the same folder.
            let slash = self.home.replace('\\', "/");
            let escaped = self.home.replace('\\', "\\\\");
            for form in [&escaped, &self.home, &slash] {
                t = replace_ci(&t, form, "%USERPROFILE%");
            }
        }
        if self.user.len() >= 3 {
            t = replace_ci(&t, &self.user, "<user>");
        }
        for s in &self.serials {
            t = t.replace(s.as_str(), "<serial>");
        }
        t
    }
}

// ---------------------------------------------------------------------------------------------
// Report text
// ---------------------------------------------------------------------------------------------

/// Facts about the machine, read from Windows.
#[derive(Clone, Debug, Default)]
pub struct SystemInfo {
    pub windows: String,
    pub arch: String,
    pub smart_app_control: String,
}

/// Everything `diagnostics.txt` reports on.
pub struct Report<'a> {
    pub app_version: &'a str,
    pub system: &'a SystemInfo,
    pub pawnio: PawnioStatus,
    pub openrgb_path: Option<String>,
    pub openrgb_bundled: bool,
    pub openrgb_running: bool,
    pub backends: &'a [(String, BackendStatus)],
    pub devices: &'a [Device],
    pub conflicts: &'a [Conflict],
}

fn yes(b: bool) -> &'static str {
    if b {
        "yes"
    } else {
        "no"
    }
}

fn status_line(s: &BackendStatus) -> String {
    match s {
        BackendStatus::Disabled => "disabled".into(),
        BackendStatus::Connecting => "connecting".into(),
        BackendStatus::Connected { detail } => format!("connected ({detail})"),
        BackendStatus::Unavailable { reason, .. } => format!("unavailable ({reason})"),
    }
}

/// "VID:PID" in hex, or `-`.
fn vid_pid(d: &Device) -> String {
    match (d.hw.vid, d.hw.pid) {
        (Some(v), Some(p)) => format!("{v:04X}:{p:04X}"),
        _ => "-".into(),
    }
}

/// The plain-text report. Serial numbers, HID paths, and locations are not included.
pub fn render_report(r: &Report) -> String {
    let mut o = String::new();
    let mut line = |s: String| {
        o.push_str(&s);
        o.push('\n');
    };
    line("Chroma Nexus diagnostics".into());
    line(format!("App version: {}", r.app_version));
    line(format!("Windows: {}", r.system.windows));
    line(format!("CPU architecture: {}", r.system.arch));
    line(format!("Smart App Control: {}", r.system.smart_app_control));
    line(String::new());
    line("PawnIO driver (RAM, motherboard and GPU lighting)".into());
    line(format!("  installed: {}", yes(r.pawnio.installed)));
    line(format!("  running: {}", yes(r.pawnio.running)));
    line(String::new());
    line("OpenRGB".into());
    line(format!(
        "  path: {}",
        r.openrgb_path.as_deref().unwrap_or("not found")
    ));
    line(format!("  bundled copy: {}", yes(r.openrgb_bundled)));
    line(format!("  process running: {}", yes(r.openrgb_running)));
    let orgb = r.backends.iter().find(|(id, _)| id == "openrgb");
    let connected = orgb.is_some_and(|(_, s)| matches!(s, BackendStatus::Connected { .. }));
    line(format!("  connected: {}", yes(connected)));
    // The backend detail reads "OpenRGB SDK protocol N, M devices".
    if let Some((_, BackendStatus::Connected { detail })) = orgb {
        line(format!("  server: {detail}"));
    }
    line(String::new());
    line("Backends".into());
    for (id, s) in r.backends {
        line(format!("  {id}: {}", status_line(s)));
    }
    line(String::new());
    line(format!("Devices ({})", r.devices.len()));
    for d in r.devices {
        line(format!(
            "  {} | vendor {} | type {:?} | backend {} | VID:PID {} | {} | {} LEDs",
            d.name,
            if d.vendor.is_empty() { "-" } else { &d.vendor },
            d.kind,
            d.backend,
            vid_pid(d),
            if d.available { "available" } else { "paused" },
            d.led_count
        ));
        let active = d
            .active_mode
            .and_then(|i| d.modes.iter().find(|m| m.index == i))
            .map_or("-", |m| m.name.as_str());
        line(format!("      active mode: {active}"));
        for m in &d.modes {
            line(format!(
                "      mode {} '{}' flags 0x{:04x}",
                m.index, m.name, m.flags
            ));
        }
        for z in &d.zones {
            let range = z.resizable.map_or(String::new(), |(lo, hi)| {
                format!(" (resizable {lo}..={hi})")
            });
            line(format!(
                "      zone {}: {} LEDs{range}",
                z.name,
                z.leds.len()
            ));
        }
    }
    line(String::new());
    line(format!("Conflicts detected ({})", r.conflicts.len()));
    for c in r.conflicts {
        line(format!(
            "  {} | severity {:?} | processes: {} | services: {}",
            c.name,
            c.severity,
            c.running_processes.join(", "),
            c.running_services.join(", ")
        ));
    }
    o
}

// ---------------------------------------------------------------------------------------------
// Bundle
// ---------------------------------------------------------------------------------------------

/// One file inside the archive.
pub type Entry = (String, Vec<u8>);

/// Keep the last `MAX_FILE` bytes of a text, cut at a line start.
fn tail(mut text: String) -> String {
    if text.len() <= MAX_FILE {
        return text;
    }
    let mut cut = text.len() - MAX_FILE;
    while !text.is_char_boundary(cut) {
        cut += 1;
    }
    let nl = text[cut..].find('\n').map_or(cut, |i| cut + i + 1);
    text.drain(..nl);
    text
}

/// Log files changed within the last [`LOG_DAYS`] days, redacted, as `logs/<name>`.
pub fn collect_logs(dir: &Path, now: SystemTime, red: &Redactor) -> Vec<Entry> {
    let limit = Duration::from_secs(LOG_DAYS * 86_400);
    let Ok(rd) = std::fs::read_dir(paths::logs_dir(dir)) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for e in rd.filter_map(Result::ok) {
        let p = e.path();
        if !p.is_file() {
            continue;
        }
        let recent = e
            .metadata()
            .and_then(|m| m.modified())
            .map(|m| now.duration_since(m).unwrap_or_default() <= limit)
            .unwrap_or(false);
        if !recent {
            continue;
        }
        let Ok(bytes) = std::fs::read(&p) else {
            continue;
        };
        let name = e.file_name().to_string_lossy().into_owned();
        let text = tail(String::from_utf8_lossy(&bytes).into_owned());
        out.push((format!("logs/{name}"), red.redact(&text).into_bytes()));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// The settings files, redacted. Files that do not exist are skipped.
pub fn collect_settings(dir: &Path, red: &Redactor) -> Vec<Entry> {
    let files: [(&str, PathBuf); 4] = [
        ("settings.json", paths::settings_path(dir)),
        ("setup.json", dir.join("setup.json")),
        ("zone_sizes.json", paths::zone_sizes_path(dir)),
        ("device_prefs.json", paths::device_prefs_path(dir)),
    ];
    files
        .into_iter()
        .filter_map(|(name, p)| {
            let text = std::fs::read_to_string(p).ok()?;
            Some((name.to_string(), red.redact(&tail(text)).into_bytes()))
        })
        .collect()
}

/// Write the entries into a new zip at `dest` (replaces an existing file).
pub fn write_zip(dest: &Path, entries: &[Entry]) -> std::io::Result<()> {
    use zip::write::SimpleFileOptions;
    use zip::CompressionMethod;
    let file = std::fs::File::create(dest)?;
    let mut zw = zip::ZipWriter::new(std::io::BufWriter::new(file));
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for (name, bytes) in entries {
        zw.start_file(name.as_str(), opts).map_err(zip_err)?;
        zw.write_all(bytes)?;
    }
    zw.finish().map_err(zip_err)?.flush()
}

fn zip_err(e: zip::result::ZipError) -> std::io::Error {
    std::io::Error::other(e.to_string())
}

// ---------------------------------------------------------------------------------------------
// System facts
// ---------------------------------------------------------------------------------------------

/// Text for the Smart App Control policy value (`VerifiedAndReputablePolicyState`).
pub fn smart_app_control_text(state: Option<u32>) -> String {
    match state {
        Some(0) => "off".into(),
        Some(1) => "on".into(),
        Some(2) => "evaluation".into(),
        Some(n) => format!("unknown ({n})"),
        None => "not readable".into(),
    }
}

#[cfg(windows)]
fn system_info() -> SystemInfo {
    use winreg::enums::HKEY_LOCAL_MACHINE;
    use winreg::RegKey;
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let windows = hklm
        .open_subkey(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion")
        .map(|k| {
            let s = |n: &str| k.get_value::<String, _>(n).unwrap_or_default();
            let ubr: u32 = k.get_value("UBR").unwrap_or(0);
            format!(
                "{} {} (build {}.{ubr})",
                s("ProductName"),
                s("DisplayVersion"),
                s("CurrentBuild")
            )
        })
        .unwrap_or_else(|_| "unknown".into());
    let sac = hklm
        .open_subkey(r"SYSTEM\CurrentControlSet\Control\CI\Policy")
        .and_then(|k| k.get_value::<u32, _>("VerifiedAndReputablePolicyState"))
        .ok();
    SystemInfo {
        windows,
        arch: std::env::consts::ARCH.into(),
        smart_app_control: smart_app_control_text(sac),
    }
}

#[cfg(not(windows))]
fn system_info() -> SystemInfo {
    SystemInfo {
        windows: "not Windows".into(),
        arch: std::env::consts::ARCH.into(),
        smart_app_control: smart_app_control_text(None),
    }
}

// ---------------------------------------------------------------------------------------------
// Command
// ---------------------------------------------------------------------------------------------

/// Gather everything and write the bundle. Returns the file written.
pub async fn export(core: &Core, version: &str, dest: &Path) -> ApiResult<PathBuf> {
    let devices = core.engine.list_devices().await.unwrap_or_default();
    let backends = core.engine.backend_status().await.unwrap_or_default();
    let conflicts = core.conflicts.all();
    let settings = core.settings();
    let exe = settings.openrgb.exe_path.clone();
    let (pawnio, located, orgb_running) = tokio::task::spawn_blocking(move || {
        (
            pawnio::status(),
            launcher::locate_with_source(exe.as_deref()),
            launcher::openrgb_running(),
        )
    })
    .await
    .map_err(|e| ApiError::new("internal", e.to_string()))?;
    let system = system_info();
    let red = Redactor::from_env(&devices);
    let report = render_report(&Report {
        app_version: version,
        system: &system,
        pawnio,
        openrgb_path: located
            .as_ref()
            .map(|(p, _)| p.to_string_lossy().into_owned()),
        openrgb_bundled: located
            .as_ref()
            .is_some_and(|(_, s)| *s == launcher::Source::Bundled),
        openrgb_running: orgb_running,
        backends: &backends,
        devices: &devices,
        conflicts: &conflicts,
    });
    let mut entries: Vec<Entry> =
        vec![("diagnostics.txt".into(), red.redact(&report).into_bytes())];
    entries.extend(collect_settings(core.dir(), &red));
    entries.extend(collect_logs(core.dir(), SystemTime::now(), &red));
    let dest = dest.to_path_buf();
    let out = dest.clone();
    tokio::task::spawn_blocking(move || write_zip(&dest, &entries))
        .await
        .map_err(|e| ApiError::new("internal", e.to_string()))?
        .map_err(|e| ApiError::new("io", format!("could not write the file: {e}")))?;
    Ok(out)
}

/// Save a debug bundle (.zip) to `path`. Returns the path written.
#[tauri::command]
pub async fn export_diagnostics(
    app: tauri::AppHandle,
    core: State<'_, Core>,
    path: String,
) -> ApiResult<String> {
    let p = PathBuf::from(path.trim());
    if p.as_os_str().is_empty() || !p.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip")) {
        return Err(ApiError::new(
            "invalid",
            "Choose a file name that ends in .zip",
        ));
    }
    let version = app.package_info().version.to_string();
    let out = export(&core, &version, &p).await?;
    Ok(out.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::mock::demo_devices;
    use std::io::Read;

    fn red() -> Redactor {
        Redactor::new(
            r"C:\Users\jdoe",
            "jdoe",
            vec!["SN-12345678".into(), "xx".into()],
        )
    }

    #[test]
    fn redacts_user_paths_and_serials() {
        let r = red();
        let t = r"opened C:\Users\JDoe\AppData\Roaming\x and C:/Users/jdoe/y; json C:\\Users\\jdoe\\z; user jdoe; serial SN-12345678 xx";
        let out = r.redact(t);
        assert!(!out.to_lowercase().contains("jdoe"), "{out}");
        assert!(!out.contains("SN-12345678"));
        assert!(out.contains(r"%USERPROFILE%\AppData\Roaming\x"));
        assert!(out.contains("%USERPROFILE%/y"));
        assert!(out.contains(r"%USERPROFILE%\\z"));
        // Too short to be a serial: left alone.
        assert!(out.ends_with("<serial> xx"));
        // Short user names would wreck normal words: not replaced.
        let short = Redactor::new("", "ab", vec![]);
        assert_eq!(short.redact("a lab table"), "a lab table");
    }

    #[test]
    fn report_has_no_serial_or_username() {
        let mut devs = demo_devices();
        devs[0].hw.serial = Some("SN-12345678".into());
        devs[0].hw.vid = Some(0x1e71);
        devs[0].hw.pid = Some(0x212a);
        devs[0].location = r"HID: \\?\hid#vid_1e71#SN-12345678#jdoe".into();
        let backends = vec![
            (
                "openrgb".to_string(),
                BackendStatus::Connected {
                    detail: "OpenRGB SDK protocol 5, 3 devices".into(),
                },
            ),
            ("dynlight".to_string(), BackendStatus::Disabled),
        ];
        let sys = SystemInfo {
            windows: "Windows 11 Pro 25H2 (build 26300.1)".into(),
            arch: "x86_64".into(),
            smart_app_control: smart_app_control_text(Some(0)),
        };
        let text = render_report(&Report {
            app_version: "0.1.2",
            system: &sys,
            pawnio: PawnioStatus {
                installed: true,
                running: false,
            },
            openrgb_path: Some(r"C:\Users\jdoe\app\OpenRGB.exe".into()),
            openrgb_bundled: true,
            openrgb_running: true,
            backends: &backends,
            devices: &devs,
            conflicts: &[],
        });
        let out = Redactor::new(r"C:\Users\jdoe", "jdoe", vec!["SN-12345678".into()]).redact(&text);
        assert!(!out.contains("SN-12345678"));
        assert!(!out.contains("jdoe"));
        assert!(out.contains("1E71:212A"));
        assert!(out.contains("%USERPROFILE%"));
        assert!(out.contains("protocol 5"));
        assert!(out.contains("Smart App Control: off"));
        assert!(out.contains("installed: yes"));
        assert!(out.contains("connected: yes"));
        assert!(out.contains(&devs[0].name));
        assert!(out.contains("active mode:"));
        assert!(out.contains("flags 0x"));
    }

    #[test]
    fn sac_states() {
        assert_eq!(smart_app_control_text(Some(1)), "on");
        assert_eq!(smart_app_control_text(Some(2)), "evaluation");
        assert_eq!(smart_app_control_text(None), "not readable");
    }

    #[test]
    fn zip_lists_expected_files_with_redacted_content() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = dir.path();
        std::fs::write(
            paths::settings_path(cfg),
            r#"{"openrgb":{"exe_path":"C:\\Users\\jdoe\\tools\\OpenRGB.exe"}}"#,
        )
        .unwrap();
        std::fs::write(cfg.join("setup.json"), "{}").unwrap();
        let logs = paths::logs_dir(cfg);
        std::fs::create_dir_all(&logs).unwrap();
        std::fs::write(logs.join("chroma-nexus.2026-11-26.log"), "user jdoe ok\n").unwrap();
        let red = red();
        let mut entries: Vec<Entry> = vec![("diagnostics.txt".into(), b"x".to_vec())];
        entries.extend(collect_settings(cfg, &red));
        entries.extend(collect_logs(cfg, SystemTime::now(), &red));
        let zip_path = cfg.join("out.zip");
        write_zip(&zip_path, &entries).unwrap();

        let mut z = zip::ZipArchive::new(std::fs::File::open(&zip_path).unwrap()).unwrap();
        let mut names: Vec<String> = z
            .file_names()
            .filter_map(|n| n.ok().map(|c| c.into_owned()))
            .collect();
        names.sort();
        assert_eq!(
            names,
            vec![
                "diagnostics.txt",
                "logs/chroma-nexus.2026-11-26.log",
                "settings.json",
                "setup.json"
            ]
        );
        let mut s = String::new();
        z.by_name("settings.json")
            .unwrap()
            .read_to_string(&mut s)
            .unwrap();
        assert!(s.contains("%USERPROFILE%"));
        assert!(!s.contains("jdoe"));
        s.clear();
        z.by_name("logs/chroma-nexus.2026-11-26.log")
            .unwrap()
            .read_to_string(&mut s)
            .unwrap();
        assert_eq!(s, "user <user> ok\n");
    }

    #[test]
    fn old_logs_are_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let logs = paths::logs_dir(dir.path());
        std::fs::create_dir_all(&logs).unwrap();
        std::fs::write(logs.join("a.log"), "x").unwrap();
        let far = SystemTime::now() + Duration::from_secs(10 * 86_400);
        assert!(collect_logs(dir.path(), far, &Redactor::default()).is_empty());
        assert_eq!(
            collect_logs(dir.path(), SystemTime::now(), &Redactor::default()).len(),
            1
        );
    }

    #[test]
    fn huge_file_keeps_its_tail() {
        let line = "0123456789abcdef\n";
        let text = line.repeat(MAX_FILE / line.len() + 1000);
        let t = tail(text);
        assert!(t.len() <= MAX_FILE);
        assert!(t.starts_with("0123456789abcdef\n"));
    }
}
