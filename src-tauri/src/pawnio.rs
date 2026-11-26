//! PawnIO driver detection and install. Author: Adel Odeh (AO).
//!
//! OpenRGB reaches SMBus (RAM, motherboard and some GPU lighting) through the PawnIO kernel
//! driver. Detection only reads the Service Control Manager and the Uninstall registry keys.
//! The install runs the official winget package through one UAC prompt.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::error::{ApiError, ApiResult};

/// Kernel driver service name registered by the PawnIO installer.
pub const SERVICE: &str = "PawnIO";
/// winget package id (verified with `winget search PawnIO`).
pub const WINGET_ID: &str = "namazso.PawnIO";
/// Project page, used when winget is not available.
pub const HOME_URL: &str = "https://pawnio.eu";

/// `SERVICE_RUNNING` from winsvc.h.
const SERVICE_RUNNING: u32 = 4;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PawnioStatus {
    /// The driver service exists (or an uninstall entry names PawnIO).
    pub installed: bool,
    /// The driver service is running right now. It may start on demand, so `false` with
    /// `installed` is normal.
    pub running: bool,
}

/// Pure mapping from the service state (`None`: no such service) and the registry hint.
pub fn status_from(service_state: Option<u32>, uninstall_entry: bool) -> PawnioStatus {
    PawnioStatus {
        installed: service_state.is_some() || uninstall_entry,
        running: service_state == Some(SERVICE_RUNNING),
    }
}

/// True for an Uninstall `DisplayName` that belongs to PawnIO (`PawnIO`, `PawnIO 2.2.0`), not
/// to another product that merely mentions it.
pub fn is_pawnio_display_name(name: &str) -> bool {
    let n = name.trim().to_ascii_lowercase();
    n == "pawnio"
        || n.strip_prefix("pawnio ").is_some_and(|rest| {
            rest.trim_start_matches('v')
                .starts_with(|c: char| c.is_ascii_digit())
        })
}

/// Pure `sc query PawnIO` output parser (used for the diagnostics fallback and tests).
pub fn parse_sc_query(text: &str) -> PawnioStatus {
    let state = text.lines().find_map(|l| {
        let l = l.trim();
        let rest = l.strip_prefix("STATE")?;
        let rest = rest.trim_start().strip_prefix(':')?;
        rest.split_whitespace().next()?.parse::<u32>().ok()
    });
    status_from(state, false)
}

/// Current PawnIO state. Read-only.
pub fn status() -> PawnioStatus {
    sys::status()
}

/// Run `winget install namazso.PawnIO` through a UAC prompt and wait for it. Blocks.
pub fn install_blocking() -> ApiResult<PawnioStatus> {
    sys::install()?;
    // The service is registered by the time winget returns; give the SCM a moment.
    for _ in 0..10 {
        let s = status();
        if s.installed {
            return Ok(s);
        }
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
    Err(ApiError::new(
        "pawnio_install",
        "PawnIO was not installed. You can install it from pawnio.eu instead.",
    ))
}

/// Arguments after `cmd.exe /c`. Fixed text: nothing user supplied reaches the command line.
pub fn winget_command() -> String {
    format!(
        "winget install --id {WINGET_ID} -e --accept-package-agreements --accept-source-agreements"
    )
}

#[cfg(windows)]
mod sys {
    use super::*;
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::Foundation::{CloseHandle, ERROR_CANCELLED, WAIT_OBJECT_0};
    use windows::Win32::System::Services::{
        CloseServiceHandle, OpenSCManagerW, OpenServiceW, QueryServiceStatus, SC_MANAGER_CONNECT,
        SERVICE_QUERY_STATUS, SERVICE_STATUS,
    };
    use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
    use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
    use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

    /// Longest the install may take (download plus driver setup).
    const INSTALL_WAIT_MS: u32 = 10 * 60 * 1000;

    fn service_state() -> Option<u32> {
        // SAFETY: handles are closed on every path; the status struct outlives the call.
        unsafe {
            let scm = OpenSCManagerW(None, None, SC_MANAGER_CONNECT).ok()?;
            let name = HSTRING::from(SERVICE);
            let svc = OpenServiceW(scm, PCWSTR(name.as_ptr()), SERVICE_QUERY_STATUS);
            let out = match svc {
                Ok(h) => {
                    let mut st = SERVICE_STATUS::default();
                    let r = QueryServiceStatus(h, &mut st)
                        .ok()
                        .map(|_| st.dwCurrentState.0);
                    let _ = CloseServiceHandle(h);
                    r
                }
                Err(_) => None,
            };
            let _ = CloseServiceHandle(scm);
            out
        }
    }

    fn uninstall_entry() -> bool {
        use winreg::enums::{
            HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY,
        };
        use winreg::RegKey;
        const UNINSTALL: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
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
                if is_pawnio_display_name(&display) {
                    return true;
                }
            }
        }
        false
    }

    pub fn status() -> PawnioStatus {
        let state = service_state();
        // The registry scan is only a fallback for a service that cannot be queried.
        let entry = state.is_none() && uninstall_entry();
        status_from(state, entry)
    }

    pub fn install() -> ApiResult<()> {
        let verb = HSTRING::from("runas");
        let file = HSTRING::from("cmd.exe");
        let params = HSTRING::from(format!("/c {}", winget_command()));
        // SAFETY: the structure and the strings it points to outlive the call; the process
        // handle is closed on every path.
        unsafe {
            let mut info = SHELLEXECUTEINFOW {
                cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
                fMask: SEE_MASK_NOCLOSEPROCESS,
                lpVerb: PCWSTR(verb.as_ptr()),
                lpFile: PCWSTR(file.as_ptr()),
                lpParameters: PCWSTR(params.as_ptr()),
                nShow: SW_HIDE.0,
                ..Default::default()
            };
            if let Err(e) = ShellExecuteExW(&mut info) {
                let msg = if e.code() == windows::core::HRESULT::from_win32(ERROR_CANCELLED.0) {
                    "The administrator prompt was cancelled.".to_string()
                } else {
                    e.message()
                };
                return Err(ApiError::new("pawnio_install", msg));
            }
            if info.hProcess.is_invalid() {
                return Ok(());
            }
            let waited = WaitForSingleObject(info.hProcess, INSTALL_WAIT_MS);
            let mut code = 0u32;
            let got = GetExitCodeProcess(info.hProcess, &mut code).is_ok();
            let _ = CloseHandle(info.hProcess);
            if waited != WAIT_OBJECT_0 {
                return Err(ApiError::new(
                    "pawnio_install",
                    "The PawnIO install took too long.",
                ));
            }
            // winget exit codes are not all failures (already installed, reboot needed): the
            // caller checks the service instead. Only log the code.
            if got {
                tracing::info!("pawnio: winget exited with {code:#x}");
            }
        }
        Ok(())
    }
}

#[cfg(not(windows))]
mod sys {
    use super::*;

    pub fn status() -> PawnioStatus {
        PawnioStatus::default()
    }

    pub fn install() -> ApiResult<()> {
        Err(ApiError::new(
            "pawnio_install",
            "PawnIO is only available on Windows.",
        ))
    }
}

#[tauri::command]
pub async fn pawnio_status() -> ApiResult<PawnioStatus> {
    tokio::task::spawn_blocking(status)
        .await
        .map_err(|e| ApiError::new("internal", e.to_string()))
}

/// Install PawnIO (one UAC prompt), then report its state. The caller restarts OpenRGB.
#[tauri::command]
pub async fn pawnio_install() -> ApiResult<PawnioStatus> {
    tokio::task::spawn_blocking(install_blocking)
        .await
        .map_err(|e| ApiError::new("internal", e.to_string()))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_mapping() {
        assert_eq!(status_from(None, false), PawnioStatus::default());
        assert_eq!(
            status_from(Some(1), false),
            PawnioStatus {
                installed: true,
                running: false
            }
        );
        assert_eq!(
            status_from(Some(4), false),
            PawnioStatus {
                installed: true,
                running: true
            }
        );
        // No service but an uninstall entry: installed, not running.
        assert_eq!(
            status_from(None, true),
            PawnioStatus {
                installed: true,
                running: false
            }
        );
    }

    #[test]
    fn display_names() {
        assert!(is_pawnio_display_name("PawnIO"));
        assert!(is_pawnio_display_name(" pawnio 2.2.0 "));
        assert!(!is_pawnio_display_name("PawnIO Helper Tool"));
        assert!(!is_pawnio_display_name("OpenRGB (needs PawnIO)"));
    }

    #[test]
    fn sc_query_parsing() {
        let running = "SERVICE_NAME: PawnIO \n        TYPE               : 1  KERNEL_DRIVER  \n        STATE              : 4  RUNNING \n                                (STOPPABLE, NOT_PAUSABLE)\n";
        assert_eq!(
            parse_sc_query(running),
            PawnioStatus {
                installed: true,
                running: true
            }
        );
        let stopped = running.replace(": 4  RUNNING", ": 1  STOPPED");
        assert_eq!(
            parse_sc_query(&stopped),
            PawnioStatus {
                installed: true,
                running: false
            }
        );
        let missing = "[SC] EnumQueryServicesStatus:OpenService FAILED 1060:\n\nThe specified service does not exist as an installed service.\n";
        assert_eq!(parse_sc_query(missing), PawnioStatus::default());
    }

    #[test]
    fn winget_line_is_fixed() {
        let c = winget_command();
        assert!(c.contains("--id namazso.PawnIO -e"));
        assert!(c.contains("--accept-package-agreements --accept-source-agreements"));
    }
}
