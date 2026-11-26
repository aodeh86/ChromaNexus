//! "Close app" for a conflict: ends the processes and stops the services of one known app.
//!
//! Safety model: the webview only sends an `app_id`. Everything that gets terminated is derived
//! here from (a) that app's entry in `known_apps.json` and (b) a fresh snapshot of what is
//! running right now. A process or service that is not listed in the entry, or is listed in
//! its `never_stop`, is never touched. Service start types are never changed.

use super::detect::name_matches;
use super::{known_apps, KnownApp};
use crate::error::{ApiError, ApiResult};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use ts_rs::TS;

/// Outcome of a close request.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct CloseReport {
    /// Process names that were terminated (repeated names are collapsed: `Name.exe x8`).
    pub killed: Vec<String>,
    pub stopped_services: Vec<String>,
    /// (name, reason)
    pub failed: Vec<(String, String)>,
    /// A service refused the stop because the app is not elevated.
    pub needs_admin: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ServiceView {
    pub name: String,
    pub display: String,
}

/// What "Close app" would do right now. Shown in the confirm dialog.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ClosePreview {
    pub app_id: String,
    pub name: String,
    pub closable: bool,
    /// Process names in kill order (repeated names collapsed: `Name.exe x8`).
    pub processes: Vec<String>,
    /// Services that will be stopped when the user opts in.
    pub services: Vec<ServiceView>,
    /// Matching services that are never stopped (listed as "left running").
    pub kept_services: Vec<ServiceView>,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcInfo {
    pub pid: u32,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SvcInfo {
    pub name: String,
    pub display: String,
    pub is_driver: bool,
}

/// What may be closed. Built only by [`plan_close`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClosePlan {
    /// In kill order.
    pub processes: Vec<ProcInfo>,
    /// Empty unless services were requested.
    pub services: Vec<SvcInfo>,
    /// Matching services protected by `never_stop`.
    pub kept: Vec<SvcInfo>,
}

fn any_match(patterns: &[String], name: &str) -> bool {
    patterns.iter().any(|p| name_matches(p, name))
}

/// Pure planner: intersect the entry's lists with what is running.
pub fn plan_close(
    app: &KnownApp,
    procs: &[ProcInfo],
    svcs: &[SvcInfo],
    include_services: bool,
) -> ClosePlan {
    let order_of = |name: &str| {
        app.close_order
            .iter()
            .position(|p| name_matches(p, name))
            .unwrap_or(app.close_order.len())
    };
    let mut processes: Vec<ProcInfo> = procs
        .iter()
        .filter(|p| !p.name.starts_with('@') && any_match(&app.processes, &p.name))
        .cloned()
        .collect();
    // Stable: equal ranks keep snapshot order.
    processes.sort_by_key(|p| order_of(&p.name));

    let mut services = Vec::new();
    let mut kept = Vec::new();
    for s in svcs {
        // Kernel drivers are never stopped from here.
        if s.is_driver || s.name.is_empty() {
            continue;
        }
        let listed = any_match(&app.services, &s.name) || any_match(&app.services, &s.display);
        if !listed {
            continue;
        }
        let never = any_match(&app.never_stop, &s.name) || any_match(&app.never_stop, &s.display);
        let list = if never { &mut kept } else { &mut services };
        if !list
            .iter()
            .any(|x: &SvcInfo| x.name.eq_ignore_ascii_case(&s.name))
        {
            list.push(s.clone());
        }
    }
    if !include_services {
        services.clear();
    }
    ClosePlan {
        processes,
        services,
        kept,
    }
}

fn collapse(names: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut order: Vec<String> = Vec::new();
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for n in names {
        let c = counts.entry(n.clone()).or_insert(0);
        if *c == 0 {
            order.push(n);
        }
        *c += 1;
    }
    order
        .into_iter()
        .map(|n| match counts[&n] {
            1 => n,
            c => format!("{n} x{c}"),
        })
        .collect()
}

/// One step of a close run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Killed(String),
    Stopped(String),
    Failed(String, String),
    /// A service refused the stop for lack of rights.
    AccessDenied(String, String),
}

/// Pure report builder.
pub fn build_report(outcomes: Vec<Outcome>) -> CloseReport {
    let mut killed = Vec::new();
    let mut stopped = Vec::new();
    let mut failed = Vec::new();
    let mut needs_admin = false;
    for o in outcomes {
        match o {
            Outcome::Killed(n) => killed.push(n),
            Outcome::Stopped(n) => stopped.push(n),
            Outcome::Failed(n, why) => failed.push((n, why)),
            Outcome::AccessDenied(n, why) => {
                needs_admin = true;
                failed.push((n, why));
            }
        }
    }
    CloseReport {
        killed: collapse(killed),
        stopped_services: stopped,
        failed,
        needs_admin,
    }
}

/// Preview of the plan. Pure.
pub fn build_preview(app: &KnownApp, plan: &ClosePlan) -> ClosePreview {
    let view = |s: &SvcInfo| ServiceView {
        name: s.name.clone(),
        display: s.display.clone(),
    };
    ClosePreview {
        app_id: app.id.clone(),
        name: app.name.clone(),
        closable: app.closable,
        processes: collapse(plan.processes.iter().map(|p| p.name.clone())),
        services: plan.services.iter().map(view).collect(),
        kept_services: plan.kept.iter().map(view).collect(),
        warnings: app.warnings.clone(),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OpError {
    AccessDenied(String),
    Failed(String),
}

/// System access, injectable for tests.
pub trait SysOps {
    fn snapshot(&self) -> (Vec<ProcInfo>, Vec<SvcInfo>);
    /// Terminate one process and wait briefly for it to exit. Already gone counts as success.
    fn kill(&self, p: &ProcInfo) -> Result<(), OpError>;
    /// ControlService(STOP) from this (unelevated) process.
    fn stop_service(&self, name: &str) -> Result<(), OpError>;
    /// `sc.exe stop <name>` through a UAC prompt.
    fn stop_service_elevated(&self, name: &str) -> Result<(), OpError>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Processes first, then (optionally) services.
    Normal { include_services: bool },
    /// Services only, through the UAC prompt.
    ElevatedServices,
}

fn lookup<'a>(known: &'a [KnownApp], app_id: &str) -> ApiResult<&'a KnownApp> {
    let app = known
        .iter()
        .find(|a| a.id == app_id)
        .ok_or_else(|| ApiError::new("unknown_app", format!("unknown app '{app_id}'")))?;
    if !app.closable {
        return Err(ApiError::new(
            "not_closable",
            format!("{} cannot be closed from Chroma Nexus", app.name),
        ));
    }
    Ok(app)
}

/// Compute what a close would do right now. Refuses unknown and non-closable apps.
pub fn preview_in(known: &[KnownApp], app_id: &str, ops: &dyn SysOps) -> ApiResult<ClosePreview> {
    let app = lookup(known, app_id)?;
    let (procs, svcs) = ops.snapshot();
    Ok(build_preview(app, &plan_close(app, &procs, &svcs, true)))
}

/// Run a close. Refuses unknown and non-closable apps.
pub fn run_close_in(
    known: &[KnownApp],
    app_id: &str,
    mode: Mode,
    ops: &dyn SysOps,
) -> ApiResult<CloseReport> {
    let app = lookup(known, app_id)?;
    let (procs, svcs) = ops.snapshot();
    let mut out: Vec<Outcome> = Vec::new();

    if let Mode::ElevatedServices = mode {
        let plan = plan_close(app, &procs, &svcs, true);
        for s in &plan.services {
            out.push(match ops.stop_service_elevated(&s.name) {
                Ok(()) => Outcome::Stopped(s.name.clone()),
                Err(OpError::AccessDenied(m) | OpError::Failed(m)) => {
                    Outcome::Failed(s.name.clone(), m)
                }
            });
        }
        return Ok(build_report(out));
    }

    let include_services = matches!(
        mode,
        Mode::Normal {
            include_services: true
        }
    );
    let plan = plan_close(app, &procs, &svcs, include_services);

    // Pass 1: processes in order (tray/launcher first). Failures are provisional: a process
    // owned by a service goes away once that service is stopped.
    let mut pending: Vec<(ProcInfo, String)> = Vec::new();
    for p in &plan.processes {
        match ops.kill(p) {
            Ok(()) => out.push(Outcome::Killed(p.name.clone())),
            Err(OpError::AccessDenied(m) | OpError::Failed(m)) => pending.push((p.clone(), m)),
        }
    }

    for s in &plan.services {
        out.push(match ops.stop_service(&s.name) {
            Ok(()) => Outcome::Stopped(s.name.clone()),
            Err(OpError::AccessDenied(m)) => Outcome::AccessDenied(s.name.clone(), m),
            Err(OpError::Failed(m)) => Outcome::Failed(s.name.clone(), m),
        });
    }

    // Pass 2: settle provisional failures and catch respawned children.
    let (procs2, svcs2) = ops.snapshot();
    let alive = |pid: u32| procs2.iter().any(|p| p.pid == pid);
    for (p, why) in pending {
        if alive(p.pid) {
            out.push(Outcome::Failed(p.name, why));
        } else {
            out.push(Outcome::Killed(p.name));
        }
    }
    let plan2 = plan_close(app, &procs2, &svcs2, false);
    for p in &plan2.processes {
        if plan.processes.iter().any(|q| q.pid == p.pid) {
            continue; // already handled (and still alive): not a respawn
        }
        out.push(match ops.kill(p) {
            Ok(()) => Outcome::Killed(p.name.clone()),
            Err(OpError::AccessDenied(m) | OpError::Failed(m)) => {
                Outcome::Failed(p.name.clone(), m)
            }
        });
    }
    Ok(build_report(out))
}

/// Live system implementation.
pub struct LiveOps;

pub fn preview(app_id: &str) -> ApiResult<ClosePreview> {
    preview_in(known_apps(), app_id, &LiveOps)
}

pub fn close_app(app_id: &str, include_services: bool) -> ApiResult<CloseReport> {
    run_close_in(
        known_apps(),
        app_id,
        Mode::Normal { include_services },
        &LiveOps,
    )
}

pub fn close_app_elevated(app_id: &str) -> ApiResult<CloseReport> {
    run_close_in(known_apps(), app_id, Mode::ElevatedServices, &LiveOps)
}

/// Device-independent: every pid/service name must pass this before reaching `sc.exe`.
pub fn safe_service_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 256
        && name.chars().all(|c| {
            c.is_ascii_alphanumeric() || matches!(c, ' ' | '_' | '-' | '.' | '+' | '(' | ')')
        })
}

#[cfg(windows)]
mod sys {
    use super::{safe_service_name, OpError};
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED, ERROR_CANCELLED};
    use windows::Win32::System::Services::{
        CloseServiceHandle, ControlService, OpenSCManagerW, OpenServiceW, QueryServiceStatus,
        SC_MANAGER_CONNECT, SERVICE_CONTROL_STOP, SERVICE_QUERY_STATUS, SERVICE_STATUS,
        SERVICE_STOP, SERVICE_STOPPED,
    };
    use windows::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, TerminateProcess, WaitForSingleObject,
        PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
    };
    use windows::Win32::UI::Shell::{
        ShellExecuteExW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
    };
    use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

    const EXIT_WAIT_MS: u32 = 2000;
    const STOP_POLLS: u32 = 25; // x 200 ms
    const ERROR_INVALID_PARAMETER: u32 = 87;
    const ERROR_SERVICE_NOT_ACTIVE: u32 = 1062;

    fn is_denied(e: &windows::core::Error) -> bool {
        e.code() == ERROR_ACCESS_DENIED.to_hresult()
    }
    fn is_win32(e: &windows::core::Error, code: u32) -> bool {
        e.code() == windows::core::HRESULT::from_win32(code)
    }
    fn op_err(e: windows::core::Error) -> OpError {
        if is_denied(&e) {
            OpError::AccessDenied("access denied".into())
        } else {
            OpError::Failed(e.message())
        }
    }

    pub fn kill(pid: u32) -> Result<(), OpError> {
        unsafe {
            let h = match OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, pid) {
                Ok(h) => h,
                // No such process: it already exited.
                Err(e) if is_win32(&e, ERROR_INVALID_PARAMETER) => return Ok(()),
                Err(e) => return Err(op_err(e)),
            };
            let r = TerminateProcess(h, 1);
            if r.is_ok() {
                let _ = WaitForSingleObject(h, EXIT_WAIT_MS);
            }
            let _ = CloseHandle(h);
            r.map_err(op_err)
        }
    }

    unsafe fn wait_stopped(
        svc: windows::Win32::System::Services::SC_HANDLE,
    ) -> Result<(), OpError> {
        let mut st = SERVICE_STATUS::default();
        for _ in 0..STOP_POLLS {
            if QueryServiceStatus(svc, &mut st).is_ok() && st.dwCurrentState == SERVICE_STOPPED {
                return Ok(());
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        Err(OpError::Failed("did not stop within 5 seconds".into()))
    }

    pub fn stop_service(name: &str) -> Result<(), OpError> {
        unsafe {
            let scm = OpenSCManagerW(None, None, SC_MANAGER_CONNECT).map_err(op_err)?;
            let wname = HSTRING::from(name);
            let svc = OpenServiceW(
                scm,
                PCWSTR(wname.as_ptr()),
                SERVICE_STOP | SERVICE_QUERY_STATUS,
            );
            let svc = match svc {
                Ok(s) => s,
                Err(e) => {
                    let _ = CloseServiceHandle(scm);
                    return Err(op_err(e));
                }
            };
            let mut st = SERVICE_STATUS::default();
            let r = match ControlService(svc, SERVICE_CONTROL_STOP, &mut st) {
                Ok(()) => wait_stopped(svc),
                Err(e) if is_win32(&e, ERROR_SERVICE_NOT_ACTIVE) => Ok(()),
                Err(e) => Err(op_err(e)),
            };
            let _ = CloseServiceHandle(svc);
            let _ = CloseServiceHandle(scm);
            r
        }
    }

    pub fn stop_service_elevated(name: &str) -> Result<(), OpError> {
        if !safe_service_name(name) {
            return Err(OpError::Failed("unsafe service name".into()));
        }
        let root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
        let sc = format!("{root}\\System32\\sc.exe");
        let verb = HSTRING::from("runas");
        let file = HSTRING::from(sc);
        let params = HSTRING::from(format!("stop \"{name}\""));
        unsafe {
            let mut info = SHELLEXECUTEINFOW {
                cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
                fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
                lpVerb: PCWSTR(verb.as_ptr()),
                lpFile: PCWSTR(file.as_ptr()),
                lpParameters: PCWSTR(params.as_ptr()),
                nShow: SW_HIDE.0,
                ..Default::default()
            };
            if let Err(e) = ShellExecuteExW(&mut info) {
                return Err(if is_win32(&e, ERROR_CANCELLED.0) {
                    OpError::Failed("the administrator prompt was cancelled".into())
                } else {
                    OpError::Failed(e.message())
                });
            }
            let h = info.hProcess;
            if h.is_invalid() {
                return Err(OpError::Failed("could not start sc.exe".into()));
            }
            let _ = WaitForSingleObject(h, 20_000);
            let mut code = 0u32;
            let _ = GetExitCodeProcess(h, &mut code);
            let _ = CloseHandle(h);
            // 0 = stop sent, 1062 = was not running.
            if code != 0 && code != ERROR_SERVICE_NOT_ACTIVE {
                return Err(OpError::Failed(format!(
                    "sc.exe stop exited with code {code}"
                )));
            }
            // Confirm without elevation: query rights are enough.
            let scm = OpenSCManagerW(None, None, SC_MANAGER_CONNECT).map_err(op_err)?;
            let wname = HSTRING::from(name);
            let r = match OpenServiceW(scm, PCWSTR(wname.as_ptr()), SERVICE_QUERY_STATUS) {
                Ok(svc) => {
                    let r = wait_stopped(svc);
                    let _ = CloseServiceHandle(svc);
                    r
                }
                Err(e) => Err(op_err(e)),
            };
            let _ = CloseServiceHandle(scm);
            r
        }
    }
}

#[cfg(windows)]
impl SysOps for LiveOps {
    fn snapshot(&self) -> (Vec<ProcInfo>, Vec<SvcInfo>) {
        let me = std::process::id();
        let procs = super::detect::running_processes()
            .into_iter()
            .filter(|(pid, _)| *pid != me && *pid != 0)
            .map(|(pid, name)| ProcInfo { pid, name })
            .collect();
        let svcs = super::detect::running_services()
            .into_iter()
            .map(|(name, display, is_driver)| SvcInfo {
                name,
                display,
                is_driver,
            })
            .collect();
        (procs, svcs)
    }
    fn kill(&self, p: &ProcInfo) -> Result<(), OpError> {
        sys::kill(p.pid)
    }
    fn stop_service(&self, name: &str) -> Result<(), OpError> {
        sys::stop_service(name)
    }
    fn stop_service_elevated(&self, name: &str) -> Result<(), OpError> {
        sys::stop_service_elevated(name)
    }
}

#[cfg(not(windows))]
impl SysOps for LiveOps {
    fn snapshot(&self) -> (Vec<ProcInfo>, Vec<SvcInfo>) {
        (Vec::new(), Vec::new())
    }
    fn kill(&self, _: &ProcInfo) -> Result<(), OpError> {
        Err(OpError::Failed("unsupported platform".into()))
    }
    fn stop_service(&self, _: &str) -> Result<(), OpError> {
        Err(OpError::Failed("unsupported platform".into()))
    }
    fn stop_service_elevated(&self, _: &str) -> Result<(), OpError> {
        Err(OpError::Failed("unsupported platform".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conflicts::{Affects, Fix, FixKind, Severity};
    use std::cell::RefCell;

    fn app(id: &str, closable: bool) -> KnownApp {
        KnownApp {
            id: id.into(),
            name: id.into(),
            vendor: "V".into(),
            processes: vec![
                "tray.exe".into(),
                "engine.exe".into(),
                "client.exe".into(),
                "late*".into(),
            ],
            services: vec!["lightsvc".into(), "fansvc".into(), "Fan Display*".into()],
            affects: Affects::default(),
            severity: Severity::Block,
            fix: Fix {
                kind: FixKind::CloseApp,
                text: String::new(),
            },
            always_report: false,
            uncertain: vec![],
            sources: vec![],
            closable,
            never_stop: vec!["fansvc".into(), "Fan Display*".into()],
            close_order: vec!["tray.exe".into(), "engine.exe".into()],
            bios_reinstall: None,
            windows_auto_install_hint: None,
            warnings: vec!["audio stops".into()],
        }
    }

    fn p(pid: u32, n: &str) -> ProcInfo {
        ProcInfo {
            pid,
            name: n.into(),
        }
    }
    fn s(n: &str, d: &str, drv: bool) -> SvcInfo {
        SvcInfo {
            name: n.into(),
            display: d.into(),
            is_driver: drv,
        }
    }

    fn fixture() -> (Vec<ProcInfo>, Vec<SvcInfo>) {
        (
            vec![
                p(1, "client.exe"),
                p(2, "explorer.exe"),
                p(3, "engine.exe"),
                p(4, "client.exe"),
                p(5, "TRAY.EXE"),
                p(6, "unlisted.exe"),
            ],
            vec![
                s("lightsvc", "Light Service", false),
                s("fansvc", "Fan Display Service", false),
                s("Spooler", "Print Spooler", false),
                s("lightsvc2", "Light Driver", true),
            ],
        )
    }

    struct Fake {
        procs: RefCell<Vec<ProcInfo>>,
        svcs: RefCell<Vec<SvcInfo>>,
        calls: RefCell<Vec<String>>,
        deny_service: bool,
        deny_pid: Option<u32>,
        respawn: RefCell<Option<ProcInfo>>,
    }

    impl Fake {
        fn new() -> Self {
            let (procs, svcs) = fixture();
            Self {
                procs: RefCell::new(procs),
                svcs: RefCell::new(svcs),
                calls: RefCell::new(vec![]),
                deny_service: false,
                deny_pid: None,
                respawn: RefCell::new(None),
            }
        }
        fn calls(&self) -> Vec<String> {
            self.calls.borrow().clone()
        }
    }

    impl SysOps for Fake {
        fn snapshot(&self) -> (Vec<ProcInfo>, Vec<SvcInfo>) {
            (self.procs.borrow().clone(), self.svcs.borrow().clone())
        }
        fn kill(&self, pr: &ProcInfo) -> Result<(), OpError> {
            self.calls.borrow_mut().push(format!("kill {}", pr.pid));
            if Some(pr.pid) == self.deny_pid {
                return Err(OpError::AccessDenied("access denied".into()));
            }
            self.procs.borrow_mut().retain(|x| x.pid != pr.pid);
            if pr.name.eq_ignore_ascii_case("tray.exe") {
                if let Some(r) = self.respawn.borrow_mut().take() {
                    self.procs.borrow_mut().push(r);
                }
            }
            Ok(())
        }
        fn stop_service(&self, name: &str) -> Result<(), OpError> {
            self.calls.borrow_mut().push(format!("stop {name}"));
            if self.deny_service {
                return Err(OpError::AccessDenied("access denied".into()));
            }
            self.svcs.borrow_mut().retain(|x| x.name != name);
            Ok(())
        }
        fn stop_service_elevated(&self, name: &str) -> Result<(), OpError> {
            self.calls.borrow_mut().push(format!("elevated {name}"));
            self.svcs.borrow_mut().retain(|x| x.name != name);
            Ok(())
        }
    }

    #[test]
    fn refuses_unknown_and_non_closable() {
        let known = vec![app("a", true), app("locked", false)];
        let ops = Fake::new();
        let mode = Mode::Normal {
            include_services: true,
        };
        let e = run_close_in(&known, "../../cmd", mode, &ops).unwrap_err();
        assert_eq!(e.code, "unknown_app");
        let e = run_close_in(&known, "locked", mode, &ops).unwrap_err();
        assert_eq!(e.code, "not_closable");
        let e = run_close_in(&known, "locked", Mode::ElevatedServices, &ops).unwrap_err();
        assert_eq!(e.code, "not_closable");
        assert!(preview_in(&known, "locked", &ops).is_err());
        assert!(ops.calls().is_empty(), "nothing touched on refusal");
    }

    #[test]
    fn plan_only_contains_listed_and_running_names() {
        let (procs, svcs) = fixture();
        let plan = plan_close(&app("a", true), &procs, &svcs, true);
        let pids: Vec<u32> = plan.processes.iter().map(|x| x.pid).collect();
        assert!(!pids.contains(&2), "explorer is not listed");
        assert!(!pids.contains(&6), "unlisted.exe is not listed");
        assert_eq!(plan.services.len(), 1);
        assert_eq!(plan.services[0].name, "lightsvc");
        // drivers and unlisted services never appear
        assert!(plan
            .services
            .iter()
            .all(|x| !x.is_driver && x.name != "Spooler"));
    }

    #[test]
    fn never_stop_is_respected_by_short_and_display_name() {
        let (procs, svcs) = fixture();
        let plan = plan_close(&app("a", true), &procs, &svcs, true);
        assert!(plan.services.iter().all(|x| x.name != "fansvc"));
        assert_eq!(plan.kept.len(), 1);
        assert_eq!(plan.kept[0].name, "fansvc");
        // protected even when only the display name matches the never_stop wildcard
        let mut a = app("a", true);
        a.never_stop = vec!["Fan Display*".into()];
        let plan = plan_close(&a, &procs, &svcs, true);
        assert!(plan.services.iter().all(|x| x.name != "fansvc"));
    }

    #[test]
    fn services_only_when_requested() {
        let (procs, svcs) = fixture();
        let plan = plan_close(&app("a", true), &procs, &svcs, false);
        assert!(plan.services.is_empty());
        assert_eq!(plan.kept.len(), 1, "kept is informational");
        assert!(!plan.processes.is_empty());
    }

    #[test]
    fn kill_order_follows_close_order_then_rest() {
        let (procs, svcs) = fixture();
        let plan = plan_close(&app("a", true), &procs, &svcs, false);
        let names: Vec<&str> = plan.processes.iter().map(|x| x.name.as_str()).collect();
        assert_eq!(
            names,
            vec!["TRAY.EXE", "engine.exe", "client.exe", "client.exe"]
        );
        let pids: Vec<u32> = plan.processes.iter().map(|x| x.pid).collect();
        assert_eq!(pids, vec![5, 3, 1, 4], "stable among equal ranks");
    }

    #[test]
    fn run_kills_in_order_then_stops_services() {
        let known = vec![app("a", true)];
        let ops = Fake::new();
        let r = run_close_in(
            &known,
            "a",
            Mode::Normal {
                include_services: true,
            },
            &ops,
        )
        .unwrap();
        assert_eq!(
            ops.calls(),
            vec!["kill 5", "kill 3", "kill 1", "kill 4", "stop lightsvc"]
        );
        assert_eq!(r.killed, vec!["TRAY.EXE", "engine.exe", "client.exe x2"]);
        assert_eq!(r.stopped_services, vec!["lightsvc"]);
        assert!(r.failed.is_empty());
        assert!(!r.needs_admin);
        // untouched
        let left: Vec<String> = ops.procs.borrow().iter().map(|x| x.name.clone()).collect();
        assert_eq!(left, vec!["explorer.exe", "unlisted.exe"]);
        assert!(ops.svcs.borrow().iter().any(|x| x.name == "fansvc"));
    }

    #[test]
    fn without_include_services_no_service_is_stopped() {
        let known = vec![app("a", true)];
        let ops = Fake::new();
        let r = run_close_in(
            &known,
            "a",
            Mode::Normal {
                include_services: false,
            },
            &ops,
        )
        .unwrap();
        assert!(ops.calls().iter().all(|c| c.starts_with("kill")));
        assert!(r.stopped_services.is_empty());
    }

    #[test]
    fn access_denied_service_sets_needs_admin() {
        let known = vec![app("a", true)];
        let mut ops = Fake::new();
        ops.deny_service = true;
        let r = run_close_in(
            &known,
            "a",
            Mode::Normal {
                include_services: true,
            },
            &ops,
        )
        .unwrap();
        assert!(r.needs_admin);
        assert_eq!(
            r.failed,
            vec![("lightsvc".to_string(), "access denied".to_string())]
        );
        assert!(r.stopped_services.is_empty());
    }

    #[test]
    fn denied_process_that_died_with_its_service_is_not_a_failure() {
        let known = vec![app("a", true)];
        let mut ops = Fake::new();
        ops.deny_pid = Some(3);
        // pid 3 vanishes when the service stops
        struct Wrap(Fake);
        impl SysOps for Wrap {
            fn snapshot(&self) -> (Vec<ProcInfo>, Vec<SvcInfo>) {
                self.0.snapshot()
            }
            fn kill(&self, p: &ProcInfo) -> Result<(), OpError> {
                self.0.kill(p)
            }
            fn stop_service(&self, n: &str) -> Result<(), OpError> {
                self.0.procs.borrow_mut().retain(|x| x.pid != 3);
                self.0.stop_service(n)
            }
            fn stop_service_elevated(&self, n: &str) -> Result<(), OpError> {
                self.0.stop_service_elevated(n)
            }
        }
        let w = Wrap(ops);
        let r = run_close_in(
            &known,
            "a",
            Mode::Normal {
                include_services: true,
            },
            &w,
        )
        .unwrap();
        assert!(r.failed.is_empty());
        assert!(r.killed.iter().any(|k| k == "engine.exe"));
    }

    #[test]
    fn denied_process_still_alive_is_reported_without_admin_flag() {
        let known = vec![app("a", true)];
        let mut ops = Fake::new();
        ops.deny_pid = Some(3);
        let r = run_close_in(
            &known,
            "a",
            Mode::Normal {
                include_services: false,
            },
            &ops,
        )
        .unwrap();
        assert_eq!(
            r.failed,
            vec![("engine.exe".to_string(), "access denied".to_string())]
        );
        assert!(!r.needs_admin);
    }

    #[test]
    fn respawned_child_is_killed_in_second_pass() {
        let known = vec![app("a", true)];
        let ops = Fake::new();
        *ops.respawn.borrow_mut() = Some(p(99, "late_child.exe"));
        let r = run_close_in(
            &known,
            "a",
            Mode::Normal {
                include_services: false,
            },
            &ops,
        )
        .unwrap();
        assert_eq!(ops.calls().last().unwrap(), "kill 99");
        assert!(r.killed.iter().any(|k| k == "late_child.exe"));
    }

    #[test]
    fn elevated_touches_only_stoppable_services() {
        let known = vec![app("a", true)];
        let ops = Fake::new();
        let r = run_close_in(&known, "a", Mode::ElevatedServices, &ops).unwrap();
        assert_eq!(ops.calls(), vec!["elevated lightsvc"]);
        assert_eq!(r.stopped_services, vec!["lightsvc"]);
        assert!(!r.needs_admin);
    }

    #[test]
    fn report_building_collapses_and_flags() {
        let r = build_report(vec![
            Outcome::Killed("a.exe".into()),
            Outcome::Killed("b.exe".into()),
            Outcome::Killed("a.exe".into()),
            Outcome::Killed("a.exe".into()),
            Outcome::Stopped("svc".into()),
            Outcome::Failed("x.exe".into(), "nope".into()),
        ]);
        assert_eq!(r.killed, vec!["a.exe x3", "b.exe"]);
        assert_eq!(r.stopped_services, vec!["svc"]);
        assert_eq!(r.failed.len(), 1);
        assert!(!r.needs_admin);
        let r = build_report(vec![Outcome::AccessDenied("svc".into(), "denied".into())]);
        assert!(r.needs_admin);
        assert_eq!(r.failed.len(), 1);
        assert_eq!(build_report(vec![]), CloseReport::default());
    }

    #[test]
    fn preview_lists_exact_targets_and_warnings() {
        let known = vec![app("a", true)];
        let ops = Fake::new();
        let v = preview_in(&known, "a", &ops).unwrap();
        assert_eq!(v.processes, vec!["TRAY.EXE", "engine.exe", "client.exe x2"]);
        assert_eq!(v.services.len(), 1);
        assert_eq!(v.services[0].display, "Light Service");
        assert_eq!(v.kept_services[0].name, "fansvc");
        assert_eq!(v.warnings, vec!["audio stops"]);
    }

    #[test]
    fn service_name_guard() {
        assert!(safe_service_name("logi_lamparray_service"));
        assert!(safe_service_name("Razer Synapse Service"));
        assert!(!safe_service_name("x\" & calc & \""));
        assert!(!safe_service_name("a%PATH%"));
        assert!(!safe_service_name(""));
    }

    #[test]
    fn shipped_data_is_consistent() {
        for a in known_apps() {
            for n in &a.never_stop {
                assert!(
                    a.services.iter().any(|s| s == n),
                    "{}: never_stop '{n}' is not in services",
                    a.id
                );
            }
            if a.closable {
                assert!(
                    a.processes.iter().all(|p| !p.starts_with('@')),
                    "{}: os markers are not closable",
                    a.id
                );
            }
        }
        let by = |id: &str| known_apps().iter().find(|a| a.id == id).unwrap();
        for id in [
            "riot_vanguard",
            "faceit_ac",
            "windows_dynamic_lighting",
            "logitech_lamparray",
        ] {
            assert!(!by(id).closable, "{id} must not be closable");
        }
        assert!(by("asus_armoury_crate")
            .never_stop
            .contains(&"AsusFanControlService".to_string()));
        assert!(by("steelseries_gg")
            .warnings
            .iter()
            .any(|w| w.contains("Sonar")));
        let sg = by("steelseries_gg");
        assert_eq!(sg.close_order[0], "SteelSeriesGG.exe", "launcher first");
    }
}
