//! OpenRGB.exe discovery and launch. Author: Adel Odeh (AO).
//!
//! Policy: we only ever start a server, never stop one. A server that was already running
//! (started by the user or a service) is left alone.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use tokio::net::TcpStream;
use tokio::time::{sleep, timeout};

use crate::model::OpenRgbSettings;

const EXE: &str = "OpenRGB.exe";
const RETRIES: u32 = 10;
const RETRY_DELAY: Duration = Duration::from_millis(500);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LaunchOutcome {
    /// A server already answered on the configured port; nothing was started.
    AlreadyRunning,
    /// We spawned OpenRGB and it started answering.
    Started,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum LaunchError {
    #[error("OpenRGB.exe not found")]
    NotFound,
    #[error("failed to start OpenRGB: {0}")]
    Spawn(String),
    #[error("OpenRGB started but its SDK server did not answer on port {0}")]
    NoResponse(u16),
}

// ---------------------------------------------------------------------------------------------
// Locating (pure core + thin environment shell)
// ---------------------------------------------------------------------------------------------

/// Everything `locate` looks at, injectable for tests.
#[derive(Clone, Debug, Default)]
pub struct LocateInput {
    /// `Settings.openrgb.exe_path`.
    pub configured: Option<String>,
    /// `InstallLocation` values from the Uninstall registry keys.
    pub install_locations: Vec<String>,
    pub program_files: Vec<PathBuf>,
    /// Raw `PATH` value.
    pub path_var: Option<String>,
    /// `%LOCALAPPDATA%`.
    pub local_app_data: Option<PathBuf>,
    /// The copy shipped inside the app (`<resource_dir>/openrgb/OpenRGB.exe`).
    pub bundled: Option<PathBuf>,
}

/// Where a located `OpenRGB.exe` came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// The copy shipped with the app.
    Bundled,
    /// An existing install (settings path, registry, Program Files, winget, PATH).
    Installed,
}

/// Relative location of the shipped copy below the resource directory.
pub fn bundled_exe_in(resource_dir: &Path) -> PathBuf {
    resource_dir.join("openrgb").join(EXE)
}

static BUNDLED: OnceLock<PathBuf> = OnceLock::new();

/// Remember where the shipped copy lives (set once at startup from `resource_dir()`).
pub fn set_bundled(path: PathBuf) {
    let _ = BUNDLED.set(path);
}

pub fn bundled() -> Option<PathBuf> {
    BUNDLED.get().cloned()
}

static BUNDLED_CONFIG: OnceLock<PathBuf> = OnceLock::new();

/// Private configuration directory for the bundled copy (`<app config>/openrgb`). Set once at
/// startup. A user's own OpenRGB install keeps its own configuration and is never given this.
pub fn set_bundled_config(dir: PathBuf) {
    let _ = BUNDLED_CONFIG.set(dir);
}

/// `--config` directory for `exe`: only the bundled copy gets one.
pub fn config_dir_for(exe: &Path) -> Option<PathBuf> {
    let dir = BUNDLED_CONFIG.get()?;
    (bundled().as_deref() == Some(exe)).then(|| dir.clone())
}

/// Hash OpenRGB stores in `LogManager.dialog_no_show_hashes` for its "I2C/SMBus interfaces
/// failed to initialize" popup on Windows. OpenRGB compares `std::hash<std::string>` of the
/// dialog text, which on its MSVC build is FNV-1a (64 bit) over the bytes. Verified against the
/// text inside the bundled OpenRGB 1.1.0 executable.
pub const I2C_WARNING_HASH: u64 = 7_835_242_688_557_535_639;

/// MSVC `std::hash<std::string>`: 64-bit FNV-1a.
pub fn msvc_string_hash(text: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// Add `hash` to `LogManager.dialog_no_show_hashes` of an `OpenRGB.json` text, keeping every
/// other setting. Unparseable text starts a fresh document (this file is ours).
pub fn with_dialog_hash(existing: Option<&str>, hash: u64) -> String {
    use serde_json::{json, Map, Value};
    let mut root = existing
        .and_then(|t| serde_json::from_str::<Value>(t).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}));
    let obj = root.as_object_mut().expect("object");
    let lm = obj
        .entry("LogManager")
        .or_insert_with(|| Value::Object(Map::new()));
    if !lm.is_object() {
        *lm = Value::Object(Map::new());
    }
    let list = lm
        .as_object_mut()
        .expect("object")
        .entry("dialog_no_show_hashes")
        .or_insert_with(|| json!([]));
    if !list.is_array() {
        *list = json!([]);
    }
    let arr = list.as_array_mut().expect("array");
    let h = Value::from(hash);
    if !arr.contains(&h) {
        arr.push(h);
    }
    serde_json::to_string_pretty(&root).unwrap_or_default()
}

/// Create the bundled copy's config directory and switch off its I2C/SMBus warning popup.
/// Missing PawnIO is handled by Chroma Nexus itself, so the second window only gets in the way.
pub fn seed_bundled_config(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let file = dir.join("OpenRGB.json");
    let old = std::fs::read_to_string(&file).ok();
    let new = with_dialog_hash(old.as_deref(), I2C_WARNING_HASH);
    if old.as_deref() != Some(new.as_str()) {
        crate::storage::atomic_write(&file, new.as_bytes())?;
    }
    Ok(())
}

/// Ordered candidate executables (not yet checked for existence), without the winget scan.
pub fn candidates(input: &LocateInput) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    let mut push = |p: PathBuf| {
        if !out.contains(&p) {
            out.push(p);
        }
    };
    if let Some(c) = input
        .configured
        .as_deref()
        .map(str::trim)
        .filter(|c| !c.is_empty())
    {
        let p = PathBuf::from(c.trim_matches('"'));
        // Accept either the exe or the folder containing it.
        if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) {
            push(p);
        } else {
            push(p.join(EXE));
        }
    }
    if let Some(b) = &input.bundled {
        push(b.clone());
    }
    for loc in &input.install_locations {
        let loc = loc.trim().trim_matches('"');
        if !loc.is_empty() {
            push(PathBuf::from(loc).join(EXE));
        }
    }
    for pf in &input.program_files {
        push(pf.join("OpenRGB").join(EXE));
    }
    out
}

/// `PATH` directories: checked after every other source (they are user-writable more often
/// than not).
fn path_candidates(input: &LocateInput) -> Vec<PathBuf> {
    input
        .path_var
        .as_deref()
        .map(|path| {
            path.split(';')
                .map(str::trim)
                .filter(|d| !d.is_empty())
                .map(|d| PathBuf::from(d.trim_matches('"')).join(EXE))
                .collect()
        })
        .unwrap_or_default()
}

/// True for directory names winget uses for the OpenRGB package, e.g. `OpenRGB.OpenRGB_Microsoft...`.
pub fn is_winget_openrgb_dir(name: &str) -> bool {
    name.get(..7)
        .is_some_and(|p| p.eq_ignore_ascii_case("openrgb"))
}

/// True when `p` names an `OpenRGB.exe` file (case-insensitive). Nothing else is ever spawned.
pub fn is_openrgb_exe(p: &Path) -> bool {
    p.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case(EXE))
}

/// Settings-level check of a user supplied exe path: empty, a folder, or an `OpenRGB.exe`
/// file. Existence is checked at launch.
pub fn validate_configured(path: &str) -> Result<(), String> {
    let path = path.trim().trim_matches('"');
    if path.is_empty() {
        return Ok(());
    }
    let p = Path::new(path);
    if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) && !is_openrgb_exe(p) {
        return Err("OpenRGB path must point to OpenRGB.exe".into());
    }
    Ok(())
}

/// Pure locate: first existing candidate, then the supplied winget directories (each searched
/// for `OpenRGB.exe` one level deep, covering the extracted `OpenRGB Windows 64-bit` folder),
/// then `PATH` as a last resort. Only files named `OpenRGB.exe` qualify.
pub fn locate_in(
    input: &LocateInput,
    winget_dirs: &[PathBuf],
    exists: impl Fn(&Path) -> bool,
    list_subdirs: impl Fn(&Path) -> Vec<PathBuf>,
) -> Option<PathBuf> {
    let ok = |p: &Path| is_openrgb_exe(p) && exists(p);
    if let Some(p) = candidates(input).into_iter().find(|p| ok(p)) {
        return Some(p);
    }
    for dir in winget_dirs {
        let direct = dir.join(EXE);
        if ok(&direct) {
            return Some(direct);
        }
        for sub in list_subdirs(dir) {
            let nested = sub.join(EXE);
            if ok(&nested) {
                return Some(nested);
            }
        }
    }
    path_candidates(input).into_iter().find(|p| ok(p))
}

fn read_subdirs(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(Result::ok)
                .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
                .map(|e| e.path())
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(windows)]
fn registry_install_locations() -> Vec<String> {
    use winreg::enums::{
        HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY,
    };
    use winreg::RegKey;

    const UNINSTALL: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
    let mut out = Vec::new();
    for (hive, flags) in [
        (HKEY_LOCAL_MACHINE, KEY_READ | KEY_WOW64_64KEY),
        (HKEY_LOCAL_MACHINE, KEY_READ | KEY_WOW64_32KEY),
        (HKEY_CURRENT_USER, KEY_READ),
    ] {
        let Ok(root) = RegKey::predef(hive).open_subkey_with_flags(UNINSTALL, flags) else {
            continue;
        };
        for name in root.enum_keys().filter_map(Result::ok) {
            let Ok(k) = root.open_subkey_with_flags(&name, KEY_READ) else {
                continue;
            };
            let display: String = k.get_value("DisplayName").unwrap_or_default();
            if !display.to_ascii_lowercase().starts_with("openrgb") {
                continue;
            }
            let loc: String = k.get_value("InstallLocation").unwrap_or_default();
            if !loc.trim().is_empty() {
                out.push(loc);
            }
        }
    }
    out
}

#[cfg(not(windows))]
fn registry_install_locations() -> Vec<String> {
    Vec::new()
}

fn env_input(configured: Option<&str>) -> (LocateInput, Vec<PathBuf>) {
    let env_path = |k: &str| std::env::var_os(k).map(PathBuf::from);
    let local = env_path("LOCALAPPDATA");
    let input = LocateInput {
        configured: configured.map(str::to_string),
        install_locations: registry_install_locations(),
        program_files: ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"]
            .iter()
            .filter_map(|k| env_path(k))
            .collect(),
        path_var: std::env::var("PATH").ok(),
        local_app_data: local.clone(),
        bundled: bundled(),
    };
    let packages = local.map(|l| l.join("Microsoft").join("WinGet").join("Packages"));
    let winget_dirs = packages
        .map(|p| {
            read_subdirs(&p)
                .into_iter()
                .filter(|d| {
                    d.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(is_winget_openrgb_dir)
                })
                .collect()
        })
        .unwrap_or_default();
    (input, winget_dirs)
}

/// Find `OpenRGB.exe`: settings path, bundled copy, Uninstall registry, Program Files, winget
/// packages, PATH.
///
/// Exposed for the `openrgb_locate` command.
pub fn locate(configured: Option<&str>) -> Option<PathBuf> {
    let (input, winget) = env_input(configured);
    locate_in(&input, &winget, |p| p.is_file(), read_subdirs)
}

/// Like [`locate`], also telling whether the hit is the bundled copy.
pub fn locate_with_source(configured: Option<&str>) -> Option<(PathBuf, Source)> {
    let p = locate(configured)?;
    let src = if bundled().as_deref() == Some(p.as_path()) {
        Source::Bundled
    } else {
        Source::Installed
    };
    Some((p, src))
}

// ---------------------------------------------------------------------------------------------
// Launching
// ---------------------------------------------------------------------------------------------

/// Quick TCP probe (500 ms).
pub async fn server_reachable(host: &str, port: u16) -> bool {
    matches!(
        timeout(
            super::proto::CONNECT_TIMEOUT,
            TcpStream::connect((host, port))
        )
        .await,
        Ok(Ok(_))
    )
}

/// Spawn `OpenRGB.exe --server --startminimized --server-port <port>` without a console window.
///
/// Refuses anything that is not an existing file named `OpenRGB.exe`.
pub fn spawn(exe: &Path, port: u16) -> Result<std::process::Child, LaunchError> {
    use std::process::{Command, Stdio};
    if !is_openrgb_exe(exe) || !exe.is_file() {
        return Err(LaunchError::Spawn(format!(
            "{} is not an OpenRGB.exe file",
            exe.display()
        )));
    }
    let mut cmd = Command::new(exe);
    cmd.args(["--server", "--startminimized", "--server-port"])
        .arg(port.to_string());
    if let Some(cfg) = config_dir_for(exe) {
        cmd.arg("--config").arg(cfg);
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(dir) = exe.parent() {
        cmd.current_dir(dir);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.spawn().map_err(|e| LaunchError::Spawn(e.to_string()))
}

/// Elevated start requested (remembered wizard choice): needed once for SMBus access
/// (motherboard and memory lighting).
static PREFER_ELEVATED: AtomicBool = AtomicBool::new(false);

pub fn set_prefer_elevated(v: bool) {
    PREFER_ELEVATED.store(v, Ordering::Relaxed);
}

pub fn prefer_elevated() -> bool {
    PREFER_ELEVATED.load(Ordering::Relaxed)
}

/// The unelevated server we started ourselves. Kept so the wizard can replace it with an
/// elevated one. A server we did not start is never stored, never killed.
static SPAWNED: Mutex<Option<std::process::Child>> = Mutex::new(None);

fn remember_child(c: std::process::Child) {
    *SPAWNED.lock().unwrap() = Some(c);
}

/// True while the server we started ourselves is still running.
pub fn spawned_alive() -> bool {
    SPAWNED
        .lock()
        .unwrap()
        .as_mut()
        .is_some_and(|c| matches!(c.try_wait(), Ok(None)))
}

/// Start OpenRGB according to the remembered choice. A cancelled elevated start falls back
/// to a normal one.
fn start_process(exe: &Path, port: u16) -> Result<(), LaunchError> {
    if prefer_elevated() {
        match spawn_elevated(exe, port) {
            Ok(()) => return Ok(()),
            Err(e) => tracing::warn!("openrgb: elevated start failed ({e}); starting normally"),
        }
    }
    remember_child(spawn(exe, port)?);
    Ok(())
}

/// Start `OpenRGB.exe --server ...` through a UAC prompt (`runas`). Fire and forget: the
/// elevated process cannot be watched or stopped from here, by design.
pub fn spawn_elevated(exe: &Path, port: u16) -> Result<(), LaunchError> {
    if !is_openrgb_exe(exe) || !exe.is_file() {
        return Err(LaunchError::Spawn(format!(
            "{} is not an OpenRGB.exe file",
            exe.display()
        )));
    }
    elevated_impl(exe, port)
}

#[cfg(windows)]
fn elevated_impl(exe: &Path, port: u16) -> Result<(), LaunchError> {
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::Foundation::{CloseHandle, ERROR_CANCELLED};
    use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWMINNOACTIVE;

    let verb = HSTRING::from("runas");
    let file = HSTRING::from(exe.as_os_str());
    let mut args = format!("--server --startminimized --server-port {port}");
    if let Some(cfg) = config_dir_for(exe) {
        args.push_str(&format!(" --config \"{}\"", cfg.display()));
    }
    let params = HSTRING::from(args);
    let dir = HSTRING::from(exe.parent().unwrap_or(Path::new(".")).as_os_str());
    // SAFETY: the structure and the strings it points to outlive the call.
    unsafe {
        let mut info = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS,
            lpVerb: PCWSTR(verb.as_ptr()),
            lpFile: PCWSTR(file.as_ptr()),
            lpParameters: PCWSTR(params.as_ptr()),
            lpDirectory: PCWSTR(dir.as_ptr()),
            nShow: SW_SHOWMINNOACTIVE.0,
            ..Default::default()
        };
        if let Err(e) = ShellExecuteExW(&mut info) {
            return Err(LaunchError::Spawn(
                if e.code() == windows::core::HRESULT::from_win32(ERROR_CANCELLED.0) {
                    "the administrator prompt was cancelled".to_string()
                } else {
                    e.message()
                },
            ));
        }
        if !info.hProcess.is_invalid() {
            let _ = CloseHandle(info.hProcess);
        }
    }
    Ok(())
}

#[cfg(not(windows))]
fn elevated_impl(_exe: &Path, _port: u16) -> Result<(), LaunchError> {
    Err(LaunchError::Spawn(
        "elevation is only available on Windows".into(),
    ))
}

/// Replace the server we started with an elevated one (after the user agreed to the UAC
/// prompt). Refuses when the running OpenRGB is not ours.
pub async fn restart_elevated(settings: &OpenRgbSettings) -> Result<LaunchOutcome, LaunchError> {
    let _guard = LAUNCH_LOCK.lock().await;
    let ours = SPAWNED.lock().unwrap().take();
    match ours {
        Some(mut child) => {
            if matches!(child.try_wait(), Ok(None)) {
                let _ = child.kill();
                let _ = child.wait();
                sleep(Duration::from_millis(500)).await;
            }
        }
        None => {
            if openrgb_running() {
                return Err(LaunchError::Spawn(
                    "OpenRGB is already running and was not started by Chroma Nexus. Close it first"
                        .into(),
                ));
            }
        }
    }
    let exe = locate(settings.exe_path.as_deref()).ok_or(LaunchError::NotFound)?;
    if let Err(e) = spawn_elevated(&exe, settings.port) {
        // Bring the normal server back so lighting keeps working.
        if let Ok(c) = spawn(&exe, settings.port) {
            remember_child(c);
        }
        return Err(e);
    }
    set_prefer_elevated(true);
    if wait_for_server(&settings.host, settings.port).await {
        Ok(LaunchOutcome::Started)
    } else {
        Err(LaunchError::NoResponse(settings.port))
    }
}

/// Wait for the server to answer: 10 tries, 500 ms apart.
pub async fn wait_for_server(host: &str, port: u16) -> bool {
    for _ in 0..RETRIES {
        if server_reachable(host, port).await {
            return true;
        }
        sleep(RETRY_DELAY).await;
    }
    false
}

/// Name of the Windows service some installs run OpenRGB under.
const SERVICE: &str = "OpenRGB";

/// Pure check: an `OpenRGB.exe` process, or a running service named `OpenRGB`.
pub fn openrgb_present(procs: &[String], services: &[String]) -> bool {
    procs.iter().any(|n| n.eq_ignore_ascii_case(EXE))
        || services.iter().any(|n| n.eq_ignore_ascii_case(SERVICE))
}

/// True when OpenRGB is running, as a process or as the `OpenRGB` Windows service (a second
/// instance on the same SMBus is a hardware risk, so we never spawn next to one).
pub fn openrgb_running() -> bool {
    let procs = crate::conflicts::detect::running_process_names();
    if procs.iter().any(|n| n.eq_ignore_ascii_case(EXE)) {
        return true;
    }
    openrgb_present(&procs, &crate::conflicts::detect::running_service_names())
}

/// What a launch attempt must do next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plan {
    /// The server answers already.
    Nothing,
    /// An OpenRGB process exists but does not answer yet: wait for its port.
    WaitOnly,
    /// No OpenRGB at all: spawn one, then wait.
    Spawn,
}

pub fn plan(reachable: bool, process_running: bool) -> Plan {
    if reachable {
        Plan::Nothing
    } else if process_running {
        Plan::WaitOnly
    } else {
        Plan::Spawn
    }
}

/// The one process-wide launch path. Shared by the backend manager and the manual command so
/// that only a single `OpenRGB.exe` can ever be spawned.
static LAUNCH_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Make sure a server answers on `settings.host:port`, spawning OpenRGB only when no
/// `OpenRGB.exe` process exists. Never kills or restarts anything.
pub async fn ensure_server(settings: &OpenRgbSettings) -> Result<LaunchOutcome, LaunchError> {
    let _guard = LAUNCH_LOCK.lock().await;
    let (host, port) = (settings.host.as_str(), settings.port);
    let reachable = server_reachable(host, port).await;
    let running = !reachable && openrgb_running();
    match plan(reachable, running) {
        Plan::Nothing => return Ok(LaunchOutcome::AlreadyRunning),
        Plan::WaitOnly => tracing::info!("openrgb: process already running, waiting for its port"),
        Plan::Spawn => {
            let exe = locate(settings.exe_path.as_deref()).ok_or(LaunchError::NotFound)?;
            tracing::info!("openrgb: starting {}", exe.display());
            start_process(&exe, port)?;
        }
    }
    if wait_for_server(host, port).await {
        Ok(LaunchOutcome::Started)
    } else {
        Err(LaunchError::NoResponse(port))
    }
}

/// Start the SDK server unless one already answers.
///
/// Exposed for the `openrgb_launch` command.
pub async fn launch(settings: &OpenRgbSettings) -> Result<LaunchOutcome, LaunchError> {
    ensure_server(settings).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn set(paths: &[&str]) -> HashSet<PathBuf> {
        paths.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn openrgb_service_counts_as_running() {
        let none: Vec<String> = vec![];
        let procs = vec!["explorer.exe".to_string()];
        assert!(!openrgb_present(&procs, &none));
        assert!(openrgb_present(&["openrgb.EXE".to_string()], &none));
        assert!(openrgb_present(&procs, &["OpenRGB".to_string()]));
        assert!(openrgb_present(&procs, &["openrgb".to_string()]));
        assert!(!openrgb_present(&procs, &["OpenRGBHelper".to_string()]));
    }

    #[test]
    fn candidate_order() {
        let input = LocateInput {
            configured: Some("D:\\tools\\OpenRGB.exe".into()),
            install_locations: vec!["C:\\Apps\\OpenRGB".into(), "".into()],
            program_files: vec!["C:\\Program Files".into()],
            path_var: Some("C:\\a;;\"C:\\b\"".into()),
            local_app_data: None,
            bundled: None,
        };
        let c = candidates(&input);
        assert_eq!(
            c,
            vec![
                PathBuf::from("D:\\tools\\OpenRGB.exe"),
                PathBuf::from("C:\\Apps\\OpenRGB").join("OpenRGB.exe"),
                PathBuf::from("C:\\Program Files")
                    .join("OpenRGB")
                    .join("OpenRGB.exe"),
            ]
        );
        assert_eq!(
            path_candidates(&input),
            vec![
                PathBuf::from("C:\\a").join("OpenRGB.exe"),
                PathBuf::from("C:\\b").join("OpenRGB.exe"),
            ]
        );
    }

    #[test]
    fn path_dir_is_last_resort() {
        let input = LocateInput {
            program_files: vec!["C:\\Program Files".into()],
            path_var: Some("C:\\evil".into()),
            ..Default::default()
        };
        let have = set(&[
            "C:\\evil\\OpenRGB.exe",
            "C:\\Program Files\\OpenRGB\\OpenRGB.exe",
        ]);
        let found = locate_in(&input, &[], |p| have.contains(p), |_| vec![]);
        assert_eq!(
            found,
            Some(PathBuf::from("C:\\Program Files\\OpenRGB\\OpenRGB.exe"))
        );
        let only_path = set(&["C:\\evil\\OpenRGB.exe"]);
        assert!(locate_in(&input, &[], |p| only_path.contains(p), |_| vec![]).is_some());
    }

    #[test]
    fn exe_name_validation() {
        assert!(is_openrgb_exe(Path::new("C:\\x\\openrgb.EXE")));
        assert!(!is_openrgb_exe(Path::new("C:\\x\\calc.exe")));
        assert!(!is_openrgb_exe(Path::new("C:\\x\\OpenRGB.exe.bat")));
        assert!(validate_configured("").is_ok());
        assert!(validate_configured("C:\\x\\OpenRGB.exe").is_ok());
        assert!(validate_configured("C:\\x\\OpenRGB").is_ok()); // folder
        assert!(validate_configured("C:\\Windows\\System32\\cmd.exe").is_err());
    }

    #[test]
    fn spawn_refuses_foreign_or_missing_exe() {
        let d = tempfile::tempdir().unwrap();
        let other = d.path().join("notepad.exe");
        std::fs::write(&other, b"x").unwrap();
        assert!(matches!(spawn(&other, 6742), Err(LaunchError::Spawn(_))));
        let missing = d.path().join("OpenRGB.exe");
        assert!(matches!(spawn(&missing, 6742), Err(LaunchError::Spawn(_))));
    }

    #[test]
    fn launch_plan_single_instance() {
        assert_eq!(plan(true, true), Plan::Nothing);
        assert_eq!(plan(true, false), Plan::Nothing);
        // A process exists but the port is not open yet: never spawn a second one.
        assert_eq!(plan(false, true), Plan::WaitOnly);
        assert_eq!(plan(false, false), Plan::Spawn);
    }

    #[test]
    fn locate_skips_wrong_file_name() {
        let input = LocateInput {
            configured: Some("D:\\tools\\evil.exe".into()),
            ..Default::default()
        };
        let have = set(&["D:\\tools\\evil.exe"]);
        assert_eq!(
            locate_in(&input, &[], |p| have.contains(p), |_| vec![]),
            None
        );
    }

    #[test]
    fn configured_folder_gets_exe_appended() {
        let input = LocateInput {
            configured: Some("  \"D:\\tools\\rgb\"  ".into()),
            ..Default::default()
        };
        assert_eq!(
            candidates(&input),
            vec![PathBuf::from("D:\\tools\\rgb").join("OpenRGB.exe")]
        );
    }

    #[test]
    fn empty_configured_ignored_and_deduped() {
        let input = LocateInput {
            configured: Some("   ".into()),
            install_locations: vec!["C:\\x".into(), "C:\\x".into()],
            ..Default::default()
        };
        assert_eq!(candidates(&input).len(), 1);
    }

    #[test]
    fn first_existing_wins() {
        let input = LocateInput {
            configured: Some("D:\\gone\\OpenRGB.exe".into()),
            program_files: vec!["C:\\Program Files".into()],
            ..Default::default()
        };
        let have = set(&["C:\\Program Files\\OpenRGB\\OpenRGB.exe"]);
        let found = locate_in(&input, &[], |p| have.contains(p), |_| vec![]);
        assert_eq!(
            found,
            Some(PathBuf::from("C:\\Program Files\\OpenRGB\\OpenRGB.exe"))
        );
    }

    #[test]
    fn winget_nested_folder() {
        let input = LocateInput::default();
        let pkg = PathBuf::from("C:\\u\\Packages\\OpenRGB.OpenRGB_x");
        let nested = pkg.join("OpenRGB Windows 64-bit");
        let target = nested.join("OpenRGB.exe");
        let found = locate_in(
            &input,
            std::slice::from_ref(&pkg),
            |p| p == target,
            |d| {
                if d == pkg {
                    vec![nested.clone()]
                } else {
                    vec![]
                }
            },
        );
        assert_eq!(found, Some(target));
    }

    #[test]
    fn nothing_found() {
        assert_eq!(
            locate_in(&LocateInput::default(), &[], |_| false, |_| vec![]),
            None
        );
    }

    #[test]
    fn bundled_copy_beats_installed_but_not_configured() {
        let bundled = bundled_exe_in(Path::new("C:\\App\\resources"));
        assert_eq!(
            bundled,
            PathBuf::from("C:\\App\\resources")
                .join("openrgb")
                .join("OpenRGB.exe")
        );
        let installed = PathBuf::from("C:\\Program Files")
            .join("OpenRGB")
            .join("OpenRGB.exe");
        let input = LocateInput {
            program_files: vec!["C:\\Program Files".into()],
            bundled: Some(bundled.clone()),
            ..Default::default()
        };
        let have: HashSet<PathBuf> = [bundled.clone(), installed.clone()].into();
        assert_eq!(
            locate_in(&input, &[], |p| have.contains(p), |_| vec![]),
            Some(bundled.clone())
        );
        // Bundled copy missing (dev build): fall through to the installed one.
        let only: HashSet<PathBuf> = [installed.clone()].into();
        assert_eq!(
            locate_in(&input, &[], |p| only.contains(p), |_| vec![]),
            Some(installed.clone())
        );
        // An explicit user path still comes first.
        let custom = PathBuf::from("D:\\mine\\OpenRGB.exe");
        let input = LocateInput {
            configured: Some(custom.to_string_lossy().into_owned()),
            ..input
        };
        let all: HashSet<PathBuf> = [bundled, installed, custom.clone()].into();
        assert_eq!(
            locate_in(&input, &[], |p| all.contains(p), |_| vec![]),
            Some(custom)
        );
        assert_eq!(locate_in(&input, &[], |_| false, |_| vec![]), None);
    }

    #[test]
    fn elevated_spawn_refuses_foreign_exe() {
        let d = tempfile::tempdir().unwrap();
        let other = d.path().join("notepad.exe");
        std::fs::write(&other, b"x").unwrap();
        assert!(matches!(
            spawn_elevated(&other, 6742),
            Err(LaunchError::Spawn(_))
        ));
        let missing = d.path().join("OpenRGB.exe");
        assert!(matches!(
            spawn_elevated(&missing, 6742),
            Err(LaunchError::Spawn(_))
        ));
    }

    #[test]
    fn i2c_warning_hash_matches_dialog_text() {
        // The exact text of OpenRGB 1.1.0's Windows warning (see `I2C_WARNING_HASH`).
        let text = "<h2>Warning:</h2><p>One or more I2C/SMBus interfaces failed to initialize.</p><p>Depending on which interfaces failed to initialize, some RGB DRAM modules, some motherboards' onboard RGB lighting, and RGB graphics cards may not be available in OpenRGB.</p><p>On Windows, this is usually caused by a failure to load the PawnIO driver.</p><p>For OpenRGB to access these devices, you must install PawnIO from <a href='https://pawnio.eu/'>https://pawnio.eu</a> and run OpenRGB as administrator or as a system service.</p><p>If you are not using any of the devices listed above, you can safely ignore this message.</p>";
        assert_eq!(msvc_string_hash(text), I2C_WARNING_HASH);
        // FNV-1a reference values.
        assert_eq!(msvc_string_hash(""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(msvc_string_hash("a"), 0xaf63_dc4c_8601_ec8c);
    }

    #[test]
    fn dialog_hash_merges_without_losing_settings() {
        let fresh: serde_json::Value =
            serde_json::from_str(&with_dialog_hash(None, I2C_WARNING_HASH)).unwrap();
        assert_eq!(
            fresh["LogManager"]["dialog_no_show_hashes"][0].as_u64(),
            Some(I2C_WARNING_HASH)
        );
        let old =
            r#"{"Theme":{"theme":"dark"},"LogManager":{"loglevel":4,"dialog_no_show_hashes":[5]}}"#;
        let merged = with_dialog_hash(Some(old), I2C_WARNING_HASH);
        let v: serde_json::Value = serde_json::from_str(&merged).unwrap();
        assert_eq!(v["Theme"]["theme"], "dark");
        assert_eq!(v["LogManager"]["loglevel"], 4);
        let list = v["LogManager"]["dialog_no_show_hashes"].as_array().unwrap();
        assert_eq!(list.len(), 2);
        // Idempotent.
        assert_eq!(with_dialog_hash(Some(&merged), I2C_WARNING_HASH), merged);
        // Garbage becomes a fresh document.
        assert!(with_dialog_hash(Some("not json"), 1).contains("dialog_no_show_hashes"));
    }

    #[test]
    fn seeding_writes_only_the_given_dir() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("openrgb");
        seed_bundled_config(&dir).unwrap();
        seed_bundled_config(&dir).unwrap();
        let t = std::fs::read_to_string(dir.join("OpenRGB.json")).unwrap();
        assert!(t.contains(&I2C_WARNING_HASH.to_string()));
    }

    #[test]
    fn winget_dir_names() {
        assert!(is_winget_openrgb_dir(
            "OpenRGB.OpenRGB_Microsoft.Winget.Source_8wekyb3d8bbwe"
        ));
        assert!(is_winget_openrgb_dir("openrgb"));
        assert!(!is_winget_openrgb_dir("Git.Git_x"));
        assert!(!is_winget_openrgb_dir("Op"));
    }
}
