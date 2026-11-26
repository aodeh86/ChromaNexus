//! First-run setup and background automation. Author: Adel Odeh (AO).
//!
//! Setup state lives in its own `setup.json` (not in `Settings`). Automation is event driven:
//! `on_devices_changed` and `on_conflicts` are called from the existing engine and conflict
//! events. Nothing here polls or owns a timer.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter as _, Manager, State};
use ts_rs::TS;

use crate::backends::openrgb::launcher::{self, LaunchError, Source};
use crate::commands::Core;
use crate::conflicts::{Conflict, ConflictSettings, ExclusionMode, ExclusionRule};
use crate::error::{ApiError, ApiResult};
use crate::model::{Device, DeviceId};
use crate::storage::{atomic_write, zones};

/// Largest LED count automatic sizing gives a zone. ARGB headers report up to 500; sending
/// that many LEDs per frame wastes bandwidth, and over-sizing is harmless.
pub const ARGB_CAP: u32 = 120;

/// Event carrying a short text for the UI to toast.
pub const NOTICE_EVENT: &str = "setup://notice";

// ---------------------------------------------------------------------------------------------
// Persistent state
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(default)]
pub struct SetupState {
    /// The wizard ran to its end at least once.
    pub completed: bool,
    /// The user allowed the elevated OpenRGB start (SMBus: motherboard and memory lighting).
    pub smbus_elevated: bool,
    /// Apps closed automatically whenever they appear.
    pub always_close: Vec<String>,
    /// Apps with warnings (for example audio routing) that the user allowed to be closed.
    pub allow_warned: Vec<String>,
}

fn state_path(dir: &Path) -> PathBuf {
    dir.join("setup.json")
}

pub fn load_state(dir: &Path) -> SetupState {
    std::fs::read_to_string(state_path(dir))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

/// Managed Tauri state.
pub struct SetupCtl {
    dir: PathBuf,
    state: Mutex<SetupState>,
    /// Zones auto-sizing already tried this session (`device#zone`): no retry loops.
    tried: Mutex<HashSet<String>>,
    /// Apps an automatic close is in flight or was attempted for while they stay running.
    closing: Mutex<HashSet<String>>,
    sizing: AtomicBool,
}

impl SetupCtl {
    pub fn new(dir: PathBuf) -> Self {
        let state = load_state(&dir);
        launcher::set_prefer_elevated(state.smbus_elevated);
        Self {
            dir,
            state: Mutex::new(state),
            tried: Mutex::default(),
            closing: Mutex::default(),
            sizing: AtomicBool::new(false),
        }
    }

    pub fn state(&self) -> SetupState {
        self.state.lock().unwrap().clone()
    }

    fn save(&self, s: SetupState) -> ApiResult<()> {
        atomic_write(
            &state_path(&self.dir),
            serde_json::to_string_pretty(&s)?.as_bytes(),
        )?;
        launcher::set_prefer_elevated(s.smbus_elevated);
        *self.state.lock().unwrap() = s;
        Ok(())
    }
}

// ---------------------------------------------------------------------------------------------
// Auto-size rule (pure)
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct SizedZone {
    pub device: DeviceId,
    pub zone: u32,
    pub name: String,
    pub size: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct AutoSizeReport {
    pub sized: Vec<SizedZone>,
    /// Zones that could not be resized (name, reason).
    pub failed: Vec<(String, String)>,
}

/// Target size for a zone that currently has no LEDs: its maximum, capped at [`ARGB_CAP`].
pub fn auto_size_for(min: u32, max: u32) -> Option<u32> {
    if max == 0 || min > max {
        return None;
    }
    Some(max.min(ARGB_CAP).max(min))
}

/// Resizable zones of available devices that have 0 LEDs, with their target size. `skip`
/// excludes zones by `(device, zone)`.
pub fn plan_auto_size(devices: &[Device], skip: &dyn Fn(&DeviceId, u32) -> bool) -> Vec<SizedZone> {
    let mut out = Vec::new();
    for d in devices.iter().filter(|d| d.available) {
        for z in &d.zones {
            let Some((min, max)) = z.resizable else {
                continue;
            };
            if !z.leds.is_empty() || skip(&d.id, z.id) {
                continue;
            }
            if let Some(size) = auto_size_for(min, max) {
                out.push(SizedZone {
                    device: d.id.clone(),
                    zone: z.id,
                    name: format!("{} / {}", d.name, z.name),
                    size,
                });
            }
        }
    }
    out
}

fn zone_key(d: &DeviceId, zone: u32) -> String {
    format!("{d}#{zone}")
}

/// Apply a plan through the engine, then rewrite the known state of the changed devices.
async fn run_plan(core: &Core, plan: Vec<SizedZone>) -> AutoSizeReport {
    let mut report = AutoSizeReport::default();
    for p in plan {
        match core
            .engine
            .resize_zone(p.device.clone(), p.zone, p.size)
            .await
        {
            Ok(_) => report.sized.push(p),
            Err(e) => report.failed.push((p.name, e.message)),
        }
    }
    if !report.sized.is_empty() {
        let mut ids: Vec<DeviceId> = report.sized.iter().map(|s| s.device.clone()).collect();
        ids.dedup();
        if let Err(e) = core.engine.reapply(ids).await {
            tracing::warn!("reapply after auto-size failed: {e}");
        }
    }
    report
}

/// Wizard step 3: size every empty resizable zone now.
async fn auto_size_now(core: &Core) -> ApiResult<AutoSizeReport> {
    let devices = core.engine.list_devices().await?;
    let plan = plan_auto_size(&devices, &|_, _| false);
    Ok(run_plan(core, plan).await)
}

// ---------------------------------------------------------------------------------------------
// Automatic closing (pure target selection)
// ---------------------------------------------------------------------------------------------

/// Apps that may be closed without asking: in the always-close list, closable, and either
/// free of warnings or explicitly allowed. `skip` filters out apps already attempted or ignored.
pub fn auto_close_targets(
    list: &[Conflict],
    state: &SetupState,
    skip: &dyn Fn(&str) -> bool,
) -> Vec<String> {
    list.iter()
        .filter(|c| c.closable && state.always_close.contains(&c.app_id))
        .filter(|c| c.warnings.is_empty() || state.allow_warned.contains(&c.app_id))
        .filter(|c| !skip(&c.app_id))
        .map(|c| c.app_id.clone())
        .collect()
}

fn ignored(settings: &ConflictSettings, app_id: &str) -> bool {
    settings.dismissed.iter().any(|d| d == app_id)
        || settings.rules.iter().any(|r| {
            matches!(r, ExclusionRule::App { app_id: a, mode: ExclusionMode::Ignore } if a == app_id)
        })
}

// ---------------------------------------------------------------------------------------------
// Event hooks
// ---------------------------------------------------------------------------------------------

fn notice(app: &AppHandle, text: String) {
    if app.get_webview_window(crate::window::MAIN).is_some() {
        let _ = app.emit(NOTICE_EVENT, text);
    }
}

/// Called on every `DevicesChanged`: new device or a resizable zone with 0 LEDs gets sized.
pub async fn on_devices_changed(app: &AppHandle, devices: Vec<Device>) {
    let (Some(core), Some(ctl)) = (app.try_state::<Core>(), app.try_state::<SetupCtl>()) else {
        return;
    };
    if ctl.sizing.swap(true, Ordering::AcqRel) {
        return; // a pass is running; its own changes raise the next event
    }
    let saved = zones::load(&ctl.dir);
    let plan = {
        let mut tried = ctl.tried.lock().unwrap();
        // Sizes the user or an earlier run chose are restored by the engine itself.
        let p = plan_auto_size(&devices, &|d, z| {
            saved.get(d, z).is_some() || tried.contains(&zone_key(d, z))
        });
        for s in &p {
            tried.insert(zone_key(&s.device, s.zone));
        }
        p
    };
    if !plan.is_empty() {
        let report = run_plan(&core, plan).await;
        for (name, why) in &report.failed {
            tracing::warn!("auto-size {name}: {why}");
        }
        if !report.sized.is_empty() {
            tracing::info!("auto-sized {} zone(s)", report.sized.len());
            notice(
                app,
                format!(
                    "Sized {} lighting channel(s) automatically",
                    report.sized.len()
                ),
            );
        }
    }
    ctl.sizing.store(false, Ordering::Release);
}

/// Called whenever the conflict list changes: close what the user asked to always close.
pub async fn on_conflicts(app: &AppHandle, list: Vec<Conflict>) {
    let (Some(core), Some(ctl)) = (app.try_state::<Core>(), app.try_state::<SetupCtl>()) else {
        return;
    };
    let state = ctl.state();
    if state.always_close.is_empty() {
        return;
    }
    let cs = core.conflicts.settings();
    let targets = {
        let mut closing = ctl.closing.lock().unwrap();
        // Forget apps that are gone, so a later reappearance is handled again.
        closing.retain(|id| list.iter().any(|c| &c.app_id == id));
        let t = auto_close_targets(&list, &state, &|id| {
            closing.contains(id) || ignored(&cs, id)
        });
        closing.extend(t.iter().cloned());
        t
    };
    for id in targets {
        // Processes only: services need administrator rights and are left alone here.
        match core.close_app(&id, false).await {
            Ok(r) => {
                tracing::info!("auto-closed {id}: {} killed", r.killed.len());
                let name = list
                    .iter()
                    .find(|c| c.app_id == id)
                    .map_or(id.clone(), |c| c.name.clone());
                notice(app, format!("Closed {name} so your lights stay yours"));
            }
            Err(e) => tracing::warn!("auto-close {id} failed: {e}"),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Engine probe
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub enum EngineSource {
    /// The copy shipped with the app.
    Bundled,
    /// An OpenRGB install found on this PC.
    Installed,
    /// A server or process we did not start is already running.
    Running,
    /// OpenRGB is not available: offer the download.
    Missing,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct EngineProbe {
    pub source: EngineSource,
    pub path: Option<String>,
    /// The SDK server answers.
    pub reachable: bool,
    /// Chroma Nexus started the running copy itself (so it may restart it elevated).
    pub ours: bool,
    /// The elevated start is possible right now.
    pub can_elevate: bool,
}

/// Pure source decision. `located` is the exe found on disk, if any.
pub fn classify(
    reachable: bool,
    running: bool,
    ours: bool,
    located: Option<Source>,
) -> EngineSource {
    if ours {
        return located.map_or(EngineSource::Running, from_source);
    }
    if reachable || running {
        return EngineSource::Running;
    }
    located.map_or(EngineSource::Missing, from_source)
}

fn from_source(s: Source) -> EngineSource {
    match s {
        Source::Bundled => EngineSource::Bundled,
        Source::Installed => EngineSource::Installed,
    }
}

async fn probe(core: &Core) -> EngineProbe {
    let s = core.settings().openrgb;
    let reachable = launcher::server_reachable(&s.host, s.port).await;
    let exe = s.exe_path.clone();
    let (running, located) = tokio::task::spawn_blocking(move || {
        (
            launcher::openrgb_running(),
            launcher::locate_with_source(exe.as_deref()),
        )
    })
    .await
    .unwrap_or((false, None));
    let ours = launcher::spawned_alive();
    let source = classify(reachable, running, ours, located.as_ref().map(|l| l.1));
    let can_elevate = located.is_some() && (ours || !(reachable || running));
    EngineProbe {
        source,
        path: located.map(|l| l.0.to_string_lossy().into_owned()),
        reachable,
        ours,
        can_elevate,
    }
}

fn launch_err(e: LaunchError) -> ApiError {
    let code = match &e {
        LaunchError::NotFound => "not_found",
        LaunchError::Spawn(_) => "spawn",
        LaunchError::NoResponse(_) => "no_response",
    };
    ApiError::new(code, e.to_string())
}

// ---------------------------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------------------------

#[tauri::command]
pub async fn setup_get(ctl: State<'_, SetupCtl>) -> ApiResult<SetupState> {
    Ok(ctl.state())
}

/// Replace the user-editable setup state.
#[tauri::command]
pub async fn setup_set(ctl: State<'_, SetupCtl>, state: SetupState) -> ApiResult<()> {
    ctl.save(state)
}

#[tauri::command]
pub async fn setup_engine_probe(core: State<'_, Core>) -> ApiResult<EngineProbe> {
    Ok(probe(&core).await)
}

/// Start the lighting engine (OpenRGB server). `elevated` restarts the copy we started with
/// a UAC prompt, for motherboard and memory lighting; the choice is remembered.
#[tauri::command]
pub async fn setup_start_engine(
    core: State<'_, Core>,
    ctl: State<'_, SetupCtl>,
    elevated: bool,
) -> ApiResult<EngineProbe> {
    let s = core.settings().openrgb;
    if elevated {
        launcher::restart_elevated(&s).await.map_err(launch_err)?;
        let mut st = ctl.state();
        st.smbus_elevated = true;
        ctl.save(st)?;
    } else {
        launcher::launch(&s).await.map_err(launch_err)?;
    }
    // The backend reconnects on its own; nudge it so devices show up promptly.
    let _ = core.engine.rescan().await;
    Ok(probe(&core).await)
}

#[tauri::command]
pub async fn setup_auto_size(core: State<'_, Core>) -> ApiResult<AutoSizeReport> {
    auto_size_now(&core).await
}

/// Write the known state to these devices again (also bounces the mode on first write).
#[tauri::command]
pub async fn setup_reapply(core: State<'_, Core>, devices: Vec<DeviceId>) -> ApiResult<()> {
    core.engine.reapply(devices).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::mock::{demo_devices, MockBackend};
    use crate::conflicts::{Fix, FixKind, Severity};
    use crate::engine::{self, NullEmitter};
    use crate::model::{Led, Zone, ZoneKind};
    use std::sync::Arc;

    fn zone(id: u32, leds: usize, resizable: Option<(u32, u32)>) -> Zone {
        Zone {
            id,
            name: format!("Z{id}"),
            kind: ZoneKind::Linear,
            leds: (0..leds as u32)
                .map(|i| Led {
                    index: i,
                    name: format!("L{i}"),
                    pos: None,
                })
                .collect(),
            resizable,
        }
    }

    fn device(zones: Vec<Zone>) -> Device {
        let mut d = demo_devices().remove(0);
        d.zones = zones;
        d.available = true;
        d
    }

    #[test]
    fn size_is_max_capped_and_never_below_min() {
        assert_eq!(auto_size_for(1, 96), Some(96)); // Lian Li SL Infinity
        assert_eq!(auto_size_for(1, 500), Some(ARGB_CAP)); // ASUS ARGB header
        assert_eq!(auto_size_for(1, 120), Some(120));
        assert_eq!(auto_size_for(200, 300), Some(200)); // min wins over the cap
        assert_eq!(auto_size_for(1, 0), None);
        assert_eq!(auto_size_for(10, 5), None);
    }

    #[test]
    fn plan_sizes_only_empty_resizable_zones() {
        let d = device(vec![
            zone(0, 0, Some((1, 500))), // empty resizable: sized to cap
            zone(1, 0, Some((1, 96))),  // empty resizable: sized to max
            zone(2, 24, Some((1, 96))), // already sized: skipped
            zone(3, 0, None),           // fixed size: skipped
        ]);
        let plan = plan_auto_size(std::slice::from_ref(&d), &|_, _| false);
        let got: Vec<(u32, u32)> = plan.iter().map(|p| (p.zone, p.size)).collect();
        assert_eq!(got, vec![(0, 120), (1, 96)]);
    }

    #[test]
    fn plan_skips_unavailable_devices_and_skip_list() {
        let mut d = device(vec![zone(0, 0, Some((1, 96))), zone(1, 0, Some((1, 96)))]);
        let plan = plan_auto_size(std::slice::from_ref(&d), &|_, z| z == 1);
        assert_eq!(plan.len(), 1);
        assert_eq!(plan[0].zone, 0);
        d.available = false;
        assert!(plan_auto_size(&[d], &|_, _| false).is_empty());
    }

    #[tokio::test]
    async fn auto_size_runs_through_engine_and_is_idempotent() {
        let mut devs = demo_devices();
        let id = devs[0].id.clone();
        devs[0].zones[3].leds.clear();
        devs[0].zones[3].resizable = Some((1, 500));
        let dir = tempfile::tempdir().unwrap();
        let engine = engine::spawn(
            vec![Box::new(MockBackend::new(devs))],
            vec!["openrgb".into()],
            Arc::new(NullEmitter),
        );
        engine.wait_ready().await.unwrap();
        let core = Core::new(engine.clone(), Default::default(), dir.path().into());
        let r = auto_size_now(&core).await.unwrap();
        assert_eq!(r.sized.len(), 1);
        assert_eq!(r.sized[0].size, ARGB_CAP);
        let dev = engine.list_devices().await.unwrap();
        let dev = dev.iter().find(|d| d.id == id).unwrap();
        assert_eq!(dev.zones[3].leds.len(), ARGB_CAP as usize);
        // Second pass: nothing left to do.
        assert!(auto_size_now(&core).await.unwrap().sized.is_empty());
    }

    fn conflict(id: &str, closable: bool, warnings: &[&str]) -> Conflict {
        Conflict {
            app_id: id.into(),
            name: id.into(),
            running_processes: vec![],
            running_services: vec![],
            affected_devices: vec![],
            severity: Severity::Block,
            fix: Fix {
                kind: FixKind::CloseApp,
                text: String::new(),
            },
            closable,
            warnings: warnings.iter().map(|s| s.to_string()).collect(),
            bios_reinstall: None,
            reinstall_likely: false,
            windows_auto_install_hint: None,
        }
    }

    #[test]
    fn auto_close_respects_list_warnings_and_closable() {
        let list = vec![
            conflict("a", true, &[]),
            conflict("sonar", true, &["audio stops"]),
            conflict("anticheat", false, &[]),
            conflict("other", true, &[]),
        ];
        let mut st = SetupState {
            always_close: vec!["a".into(), "sonar".into(), "anticheat".into()],
            ..Default::default()
        };
        // Warned app stays unless the user opted in; non-closable never; unlisted never.
        assert_eq!(auto_close_targets(&list, &st, &|_| false), vec!["a"]);
        st.allow_warned.push("sonar".into());
        assert_eq!(
            auto_close_targets(&list, &st, &|_| false),
            vec!["a", "sonar"]
        );
        assert_eq!(
            auto_close_targets(&list, &st, &|id| id == "a"),
            vec!["sonar"]
        );
    }

    #[test]
    fn classify_sources() {
        use EngineSource::*;
        assert_eq!(
            classify(false, false, false, Some(Source::Bundled)),
            Bundled
        );
        assert_eq!(
            classify(false, false, false, Some(Source::Installed)),
            Installed
        );
        assert_eq!(classify(false, false, false, None), Missing);
        // Somebody else's server wins over what we could start.
        assert_eq!(classify(true, true, false, Some(Source::Bundled)), Running);
        assert_eq!(classify(false, true, false, None), Running);
        // Our own server keeps its origin.
        assert_eq!(classify(true, true, true, Some(Source::Bundled)), Bundled);
    }

    #[test]
    fn state_roundtrip_and_defaults() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(load_state(dir.path()), SetupState::default());
        let ctl = SetupCtl::new(dir.path().into());
        let s = SetupState {
            completed: true,
            always_close: vec!["x".into()],
            ..Default::default()
        };
        ctl.save(s.clone()).unwrap();
        assert_eq!(load_state(dir.path()), s);
        let old: SetupState = serde_json::from_str("{\"completed\":true}").unwrap();
        assert!(old.completed && old.always_close.is_empty());
        launcher::set_prefer_elevated(false);
    }

    /// Writes the setup types into `src/lib/setup.gen.ts`.
    #[test]
    fn export_setup_bindings() {
        let cfg = ts_rs::Config::default();
        let decls = [
            SetupState::decl(&cfg),
            SizedZone::decl(&cfg),
            AutoSizeReport::decl(&cfg),
            EngineSource::decl(&cfg),
            EngineProbe::decl(&cfg),
            crate::pawnio::PawnioStatus::decl(&cfg),
        ];
        let mut out = String::from(
            "// Chroma Nexus - TypeScript bindings for first-run setup.\n// Author: Adel Odeh (AO). Regenerate with `cargo test export_setup_bindings`; do not edit by hand.\n\nimport type { DeviceId } from \"./types.gen\";\n\n",
        );
        for d in decls {
            out.push_str("export ");
            out.push_str(d.trim_start_matches("export "));
            out.push_str("\n\n");
        }
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../src/lib/setup.gen.ts");
        std::fs::write(path, out).expect("write setup.gen.ts");
    }
}
