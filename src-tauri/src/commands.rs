//! Application service layer (`Core`) and the thin Tauri commands over it.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tauri::{AppHandle, State};
use tauri_plugin_autostart::ManagerExt;

use crate::backends::openrgb::launcher::{self, LaunchError};
use crate::backends::openrgb::OpenRgbBackend;
use crate::conflict_ctl::{ConflictCtl, Notifier, Scanner};
use crate::conflicts::close::{self, CloseReport};
use crate::conflicts::{Conflict, ConflictSettings};
use crate::engine::EngineHandle;
use crate::error::{ApiError, ApiResult};
use crate::model::*;
use crate::storage::{now_rfc3339, profiles, settings as settings_store};
use crate::tray;

/// How long boot waits for the backends' first device lists.
const BOOT_WAIT: Duration = Duration::from_secs(10);

/// Engine plus persistence; everything the commands and the tray need.
pub struct Core {
    pub engine: EngineHandle,
    settings: Mutex<Settings>,
    dir: PathBuf,
    pub conflicts: Arc<ConflictCtl>,
}

impl Core {
    /// Core without conflict scanning (tests, headless use).
    pub fn new(engine: EngineHandle, settings: Settings, dir: PathBuf) -> Self {
        Self::with_conflicts(
            engine,
            settings,
            dir,
            Arc::new(|_| Vec::new()),
            Arc::new(|_| {}),
        )
    }

    pub fn with_conflicts(
        engine: EngineHandle,
        settings: Settings,
        dir: PathBuf,
        scanner: Scanner,
        notify: Notifier,
    ) -> Self {
        let conflicts = ConflictCtl::new(dir.clone(), engine.clone(), scanner, notify);
        Self {
            engine,
            settings: Mutex::new(settings),
            dir,
            conflicts,
        }
    }

    /// Manual rescan: devices, then conflicts.
    pub async fn rescan(&self) -> ApiResult<()> {
        let r = self.engine.rescan().await;
        self.conflicts.scan().await;
        r
    }

    /// Close one known app (see `conflicts::close`), then let the freed devices come back:
    /// rescan devices, rescan conflicts, rewrite the known state.
    pub async fn close_app(&self, app_id: &str, include_services: bool) -> ApiResult<CloseReport> {
        let id = app_id.to_string();
        let report = tokio::task::spawn_blocking(move || close::close_app(&id, include_services))
            .await
            .map_err(|e| ApiError::new("internal", e.to_string()))??;
        self.after_close(app_id).await;
        Ok(report)
    }

    /// Stop the app's services through a UAC prompt (`sc.exe stop`), then refresh.
    pub async fn close_app_elevated(&self, app_id: &str) -> ApiResult<CloseReport> {
        let id = app_id.to_string();
        let report = tokio::task::spawn_blocking(move || close::close_app_elevated(&id))
            .await
            .map_err(|e| ApiError::new("internal", e.to_string()))??;
        self.after_close(app_id).await;
        Ok(report)
    }

    pub async fn close_preview(&self, app_id: &str) -> ApiResult<close::ClosePreview> {
        let id = app_id.to_string();
        tokio::task::spawn_blocking(move || close::preview(&id))
            .await
            .map_err(|e| ApiError::new("internal", e.to_string()))?
    }

    async fn after_close(&self, app_id: &str) {
        // Processes need a moment to release their devices.
        tokio::time::sleep(Duration::from_millis(600)).await;
        let affected: Vec<DeviceId> = self
            .conflicts
            .all()
            .into_iter()
            .filter(|c| c.app_id == app_id)
            .flat_map(|c| c.affected_devices)
            .collect();
        if let Err(e) = self.engine.rescan().await {
            tracing::warn!("rescan after close failed: {e}");
        }
        // Emits `conflicts://changed`; devices that stop being yielded resume here.
        self.conflicts.scan().await;
        // Devices that were never yielded (Warn apps) may still hold the vendor's colors.
        if let Err(e) = self.engine.reapply(affected).await {
            tracing::warn!("reapply after close failed: {e}");
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn settings(&self) -> Settings {
        self.settings.lock().unwrap().clone()
    }

    fn update_settings(&self, f: impl FnOnce(&mut Settings)) {
        let snapshot = {
            let mut s = self.settings.lock().unwrap();
            f(&mut s);
            s.clone()
        };
        if let Err(e) = settings_store::save(&self.dir, &snapshot) {
            tracing::warn!("could not save settings: {e}");
        }
    }

    /// Replace settings. `last_profile` is owned by the backend and is kept as is.
    /// Returns the previous settings.
    pub async fn set_settings(&self, new: Settings) -> ApiResult<Settings> {
        settings_store::validate(&new)?;
        let new = settings_store::sanitize(new);
        let prev = self.settings();
        let mut merged = new;
        merged.last_profile = prev.last_profile.clone();
        if merged.prefer_backend != prev.prefer_backend {
            self.engine.set_prefs(merged.prefer_backend.clone()).await?;
        }
        settings_store::save(&self.dir, &merged)?;
        let openrgb_changed = merged.openrgb != prev.openrgb;
        let openrgb = merged.openrgb.clone();
        crate::effects::audio::source::set_selection(&merged.audio_source);
        *self.settings.lock().unwrap() = merged;
        if openrgb_changed {
            // New host/port/launch settings take effect now, not after a restart.
            let b = OpenRgbBackend::new(openrgb);
            if let Err(e) = self.engine.replace_backend(Box::new(b)).await {
                tracing::warn!("could not restart the OpenRGB backend: {e}");
            }
        }
        Ok(prev)
    }

    pub fn list_profiles(&self) -> Vec<ProfileMeta> {
        profiles::list(&self.dir)
    }

    pub fn load_profile(&self, name: &str) -> ApiResult<Profile> {
        profiles::load(&self.dir, name)
    }

    /// Capture the current state under `name` (overwrites a profile of the same name).
    pub async fn save_profile(&self, name: &str) -> ApiResult<()> {
        let mut p = self.engine.capture(name.to_string()).await?;
        if let Ok(old) = profiles::load(&self.dir, &p.name) {
            p.created = old.created;
            p.name = old.name; // keep the stored spelling
        }
        p.modified = now_rfc3339();
        profiles::save(&self.dir, &p)?;
        let saved = p.name.clone();
        self.update_settings(|s| s.last_profile = Some(saved));
        Ok(())
    }

    pub async fn apply_profile(&self, name: &str) -> ApiResult<ApplyReport> {
        let (p, builtin) = self.load_any(name)?;
        let stored = if builtin {
            name.to_string()
        } else {
            p.name.clone()
        };
        let report = self.engine.apply_profile(p).await?;
        self.update_settings(|s| s.last_profile = Some(stored));
        Ok(report)
    }

    pub fn delete_profile(&self, name: &str) -> ApiResult<()> {
        let stored = profiles::load(&self.dir, name)?.name;
        profiles::delete(&self.dir, name)?;
        self.update_settings(|s| {
            if s.last_profile.as_deref() == Some(stored.as_str()) {
                s.last_profile = None;
            }
        });
        Ok(())
    }

    pub fn rename_profile(&self, from: &str, to: &str) -> ApiResult<()> {
        let old = profiles::load(&self.dir, from)?.name;
        profiles::rename(&self.dir, from, to)?;
        let new = to.trim().to_string();
        self.update_settings(|s| {
            if s.last_profile.as_deref() == Some(old.as_str()) {
                s.last_profile = Some(new);
            }
        });
        Ok(())
    }

    pub fn import_profile(&self, path: &str) -> ApiResult<ProfileMeta> {
        profiles::import(&self.dir, Path::new(path))
    }

    pub fn export_profile(&self, name: &str, path: &str) -> ApiResult<()> {
        profiles::export(&self.dir, name, Path::new(path))
    }

    /// Turn every light off by dimming to 0 (colors are kept, so brightness restores them).
    pub async fn all_off(&self) -> ApiResult<()> {
        self.engine.set_brightness(Target::All, 0).await
    }

    pub fn openrgb_locate(&self) -> Option<String> {
        let s = self.settings().openrgb;
        launcher::locate(s.exe_path.as_deref()).map(|p| p.to_string_lossy().into_owned())
    }

    pub async fn openrgb_launch(&self) -> ApiResult<()> {
        let s = self.settings().openrgb;
        launcher::launch(&s).await.map_err(|e| {
            let code = match &e {
                LaunchError::NotFound => "not_found",
                LaunchError::Spawn(_) => "spawn",
                LaunchError::NoResponse(_) => "no_response",
            };
            ApiError::new(code, e.to_string())
        })?;
        // The backend reconnects on its own; nudge it so the UI updates promptly.
        let _ = self.engine.rescan().await;
        Ok(())
    }

    /// Boot: wait for the first device lists, then apply the last profile.
    pub async fn boot_apply(&self) {
        let s = self.settings();
        let Some(name) = s.last_profile.filter(|_| s.apply_last_on_boot) else {
            return;
        };
        match tokio::time::timeout(BOOT_WAIT, self.engine.wait_ready()).await {
            Ok(Ok(())) => {}
            _ => tracing::info!("backends not ready after {BOOT_WAIT:?}; applying anyway"),
        }
        match self.apply_profile(&name).await {
            Ok(r) => tracing::info!(
                "boot profile '{name}': {} applied, {} missing",
                r.applied,
                r.missing.len()
            ),
            Err(e) => tracing::warn!("boot profile '{name}' failed: {e}"),
        }
    }
}

// ---- Tauri commands ----------------------------------------------------------------------

#[tauri::command]
pub async fn list_devices(core: State<'_, Core>) -> ApiResult<Vec<Device>> {
    core.engine.list_devices().await
}

#[tauri::command]
pub async fn rescan(core: State<'_, Core>) -> ApiResult<()> {
    core.rescan().await
}

#[tauri::command]
pub async fn backend_status(core: State<'_, Core>) -> ApiResult<Vec<(String, BackendStatus)>> {
    core.engine.backend_status().await
}

#[tauri::command]
pub async fn set_color(core: State<'_, Core>, target: Target, color: Color) -> ApiResult<()> {
    core.engine.set_color(target, color).await
}

#[tauri::command]
pub async fn set_led_colors(
    core: State<'_, Core>,
    device: DeviceId,
    zone: Option<u32>,
    colors: Vec<Color>,
) -> ApiResult<()> {
    core.engine.set_led_colors(device, zone, colors).await
}

#[tauri::command]
pub async fn set_brightness(core: State<'_, Core>, target: Target, value: u8) -> ApiResult<()> {
    core.engine.set_brightness(target, value).await
}

#[tauri::command]
pub async fn set_mode(
    core: State<'_, Core>,
    device: DeviceId,
    mode: u32,
    params: ModeParams,
) -> ApiResult<()> {
    core.engine.set_mode(device, mode, params).await
}

#[tauri::command]
pub async fn resize_zone(
    core: State<'_, Core>,
    device: DeviceId,
    zone: u32,
    size: u32,
) -> ApiResult<Device> {
    core.engine.resize_zone(device, zone, size).await
}

#[tauri::command]
pub async fn get_state(core: State<'_, Core>) -> ApiResult<StateMap> {
    core.engine.get_state().await
}

#[tauri::command]
pub async fn list_profiles(core: State<'_, Core>) -> ApiResult<Vec<ProfileMeta>> {
    Ok(core.list_profiles())
}

#[tauri::command]
pub async fn load_profile(core: State<'_, Core>, name: String) -> ApiResult<Profile> {
    core.load_profile(&name)
}

#[tauri::command]
pub async fn save_profile(app: AppHandle, core: State<'_, Core>, name: String) -> ApiResult<()> {
    core.save_profile(&name).await?;
    tray::refresh(&app);
    Ok(())
}

#[tauri::command]
pub async fn apply_profile(core: State<'_, Core>, name: String) -> ApiResult<ApplyReport> {
    core.apply_profile(&name).await
}

#[tauri::command]
pub async fn delete_profile(app: AppHandle, core: State<'_, Core>, name: String) -> ApiResult<()> {
    core.delete_profile(&name)?;
    tray::refresh(&app);
    Ok(())
}

#[tauri::command]
pub async fn rename_profile(
    app: AppHandle,
    core: State<'_, Core>,
    from: String,
    to: String,
) -> ApiResult<()> {
    core.rename_profile(&from, &to)?;
    tray::refresh(&app);
    Ok(())
}

#[tauri::command]
pub async fn import_profile(
    app: AppHandle,
    core: State<'_, Core>,
    path: String,
) -> ApiResult<ProfileMeta> {
    let meta = core.import_profile(&path)?;
    tray::refresh(&app);
    Ok(meta)
}

#[tauri::command]
pub async fn export_profile(core: State<'_, Core>, name: String, path: String) -> ApiResult<()> {
    core.export_profile(&name, &path)
}

#[tauri::command]
pub async fn get_settings(app: AppHandle, core: State<'_, Core>) -> ApiResult<Settings> {
    let mut s = core.settings();
    // The registry entry is the truth for "start with Windows".
    if let Ok(on) = app.autolaunch().is_enabled() {
        s.autostart = on;
    }
    Ok(s)
}

#[tauri::command]
pub async fn set_settings(
    app: AppHandle,
    core: State<'_, Core>,
    settings: Settings,
) -> ApiResult<()> {
    let launcher = app.autolaunch();
    let actual = launcher.is_enabled().unwrap_or(core.settings().autostart);
    if settings.autostart != actual {
        let r = if settings.autostart {
            launcher.enable()
        } else {
            launcher.disable()
        };
        r.map_err(|e| ApiError::new("autostart", e.to_string()))?;
    }
    core.set_settings(settings).await?;
    Ok(())
}

#[tauri::command]
pub async fn openrgb_locate(core: State<'_, Core>) -> ApiResult<Option<String>> {
    Ok(core.openrgb_locate())
}

#[tauri::command]
pub async fn openrgb_launch(core: State<'_, Core>) -> ApiResult<()> {
    core.openrgb_launch().await
}

#[tauri::command]
pub async fn list_effects() -> ApiResult<Vec<EffectMeta>> {
    Ok(crate::effects::list())
}

#[tauri::command]
pub async fn list_conflicts(core: State<'_, Core>) -> ApiResult<Vec<Conflict>> {
    Ok(core.conflicts.visible())
}

#[tauri::command]
pub async fn rescan_conflicts(core: State<'_, Core>) -> ApiResult<Vec<Conflict>> {
    core.conflicts.scan().await;
    Ok(core.conflicts.visible())
}

#[tauri::command]
pub async fn get_conflict_settings(core: State<'_, Core>) -> ApiResult<ConflictSettings> {
    Ok(core.conflicts.settings())
}

#[tauri::command]
pub async fn set_conflict_settings(
    core: State<'_, Core>,
    settings: ConflictSettings,
) -> ApiResult<()> {
    core.conflicts.set_settings(settings).await
}

#[tauri::command]
pub async fn dismiss_conflict(core: State<'_, Core>, app_id: String) -> ApiResult<()> {
    core.conflicts.dismiss(&app_id).await
}

/// Devices the engine currently does not write to because of a conflict or exclusion rule.
#[tauri::command]
pub async fn list_excluded(core: State<'_, Core>) -> ApiResult<Vec<DeviceId>> {
    core.engine.excluded().await
}

/// What closing this app would do right now: processes, services, warnings.
#[tauri::command]
pub async fn preview_close_conflicting_app(
    core: State<'_, Core>,
    app_id: String,
) -> ApiResult<close::ClosePreview> {
    core.close_preview(&app_id).await
}

/// Close a known conflicting app. Only the app id comes from the webview; the targets are
/// derived from `known_apps.json` and what is running.
#[tauri::command]
pub async fn close_conflicting_app(
    core: State<'_, Core>,
    app_id: String,
    include_services: bool,
) -> ApiResult<CloseReport> {
    core.close_app(&app_id, include_services).await
}

/// Stop the app's services with administrator rights (UAC prompt).
#[tauri::command]
pub async fn close_conflicting_app_elevated(
    core: State<'_, Core>,
    app_id: String,
) -> ApiResult<CloseReport> {
    core.close_app_elevated(&app_id).await
}

// ---- Effects -------------------------------------------------------------------------------

impl Core {
    /// A saved scene, or a built-in one when `name` is a `builtin:` reference.
    /// The flag tells which one it was.
    fn load_any(&self, name: &str) -> ApiResult<(Profile, bool)> {
        if let Some(b) = crate::effects::builtin::from_ref(name) {
            return Ok((crate::effects::builtin::to_profile(&b), true));
        }
        profiles::load(&self.dir, name).map(|p| (p, false))
    }

    /// Start (or replace) the software effect on the chosen devices (`params.targets`).
    pub async fn start_effect(
        &self,
        id: &str,
        params: crate::effects::EffectParams,
    ) -> ApiResult<u32> {
        let params = serde_json::to_value(params.sanitized())?;
        self.engine
            .start_effect(EffectRef {
                id: id.to_string(),
                params,
            })
            .await
    }

    /// Apply a built-in scene. The scene is remembered as the startup scene source
    /// (`last_profile` = `builtin:Name`) like any other applied scene.
    pub async fn apply_builtin(&self, name: &str) -> ApiResult<ApplyReport> {
        let scene = crate::effects::builtin::find(name).ok_or_else(|| {
            ApiError::new("not_found", format!("built-in scene '{name}' not found"))
        })?;
        self.apply_profile(&format!(
            "{}{}",
            crate::effects::builtin::PREFIX,
            scene.name
        ))
        .await
    }

    /// Copy a built-in scene into the user's scenes. A name clash gets a numeric suffix.
    pub fn duplicate_builtin(
        &self,
        name: &str,
        new_name: Option<&str>,
        params: Option<crate::effects::EffectParams>,
    ) -> ApiResult<ProfileMeta> {
        let scene = crate::effects::builtin::find(name).ok_or_else(|| {
            ApiError::new("not_found", format!("built-in scene '{name}' not found"))
        })?;
        let base = profiles::validate_name(new_name.unwrap_or(&scene.name))?;
        let mut unique = base.clone();
        let mut n = 2;
        while profiles::exists(&self.dir, &unique) {
            unique = format!("{base} ({n})");
            n += 1;
        }
        let mut p = crate::effects::builtin::to_profile(&scene);
        p.name = unique;
        // Copy with the tuned settings instead of the scene defaults.
        if let (Some(er), Some(params)) = (p.effect.as_mut(), params) {
            er.params = serde_json::to_value(params.sanitized())?;
        }
        profiles::save(&self.dir, &p)?;
        Ok(ProfileMeta {
            name: p.name,
            modified: p.modified,
            device_count: 0,
        })
    }
}

/// Everything the Effects screen needs to describe the effects.
#[tauri::command]
pub async fn effect_catalog() -> ApiResult<Vec<crate::effects::EffectInfo>> {
    Ok(crate::effects::catalog())
}

/// Sound outputs for the picker, and which one the current choice resolves to.
#[tauri::command]
pub async fn list_audio_outputs() -> ApiResult<crate::effects::audio::source::AudioOutputs> {
    let sel = crate::effects::audio::source::selection();
    tauri::async_runtime::spawn_blocking(move || crate::effects::audio::source::outputs_for(&sel))
        .await
        .map_err(|e| ApiError::new("audio", e.to_string()))?
        .map_err(|e| ApiError::new("audio", e))
}

/// The saved audio source: `auto`, `default` or an endpoint id.
#[tauri::command]
pub async fn get_audio_source(core: State<'_, Core>) -> ApiResult<String> {
    Ok(core.settings().audio_source)
}

/// Save the audio source and make a running capture follow it.
#[tauri::command]
pub async fn set_audio_source(core: State<'_, Core>, value: String) -> ApiResult<()> {
    let v = value.trim();
    let v = if v.is_empty() { "auto" } else { v }.to_string();
    core.update_settings(|s| s.audio_source = v.clone());
    crate::effects::audio::source::set_selection(&v);
    Ok(())
}

/// Hold (`on`) or release the audio feed so the Settings level bar has something to show.
#[tauri::command]
pub async fn audio_meter(on: bool) -> ApiResult<()> {
    meter::set(on);
    Ok(())
}

/// Current overall level (0 to 1) and feed status for the level bar.
#[tauri::command]
pub async fn audio_levels() -> ApiResult<crate::effects::audio::source::AudioLevel> {
    meter::touch();
    let lv = crate::effects::audio::Hub::global().shared().load();
    Ok(crate::effects::audio::source::AudioLevel {
        level: lv.level.clamp(0.0, 1.0),
        status: lv.status.as_str().to_string(),
    })
}

mod meter {
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    use crate::effects::audio::{Hub, Lease};

    /// The meter lets go on its own when the page stops polling (window destroyed).
    const IDLE: Duration = Duration::from_secs(4);

    struct State {
        /// Held only to keep the feed running; dropping it lets go.
        _lease: Lease,
        polled: Instant,
    }

    static STATE: Mutex<Option<State>> = Mutex::new(None);

    fn lock() -> std::sync::MutexGuard<'static, Option<State>> {
        STATE.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn set(on: bool) {
        let mut g = lock();
        if !on {
            *g = None;
            return;
        }
        if g.is_some() {
            return;
        }
        *g = Some(State {
            _lease: Hub::global().acquire(),
            polled: Instant::now(),
        });
        let spawned = std::thread::Builder::new()
            .name("audio-meter-watch".into())
            .spawn(|| loop {
                std::thread::sleep(Duration::from_secs(1));
                let mut g = lock();
                match g.as_ref() {
                    None => return,
                    Some(s) if s.polled.elapsed() > IDLE => {
                        *g = None;
                        return;
                    }
                    Some(_) => {}
                }
            });
        if spawned.is_err() {
            *g = None;
        }
    }

    pub fn touch() {
        if let Some(s) = lock().as_mut() {
            s.polled = Instant::now();
        }
    }
}

/// Start or replace the software effect. Returns how many devices it drives.
#[tauri::command]
pub async fn start_effect(
    core: State<'_, Core>,
    id: String,
    params: crate::effects::EffectParams,
) -> ApiResult<u32> {
    core.start_effect(&id, params).await
}

/// Change speed and brightness of the running effect without restarting it.
#[tauri::command]
pub async fn update_effect_params(
    core: State<'_, Core>,
    params: crate::effects::EffectParams,
) -> ApiResult<()> {
    core.engine.update_effect_params(params).await
}

/// Devices with compatibility mode (single color effects) on.
#[tauri::command]
pub async fn list_compat_devices(core: State<'_, Core>) -> ApiResult<Vec<DeviceId>> {
    core.engine.list_compat().await
}

/// Turn compatibility mode on or off for one device.
#[tauri::command]
pub async fn set_compat_static(
    core: State<'_, Core>,
    device: DeviceId,
    enabled: bool,
) -> ApiResult<()> {
    core.engine.set_compat_static(device, enabled).await
}

/// Stop the effect; devices return to their stored state.
#[tauri::command]
pub async fn stop_effect(core: State<'_, Core>) -> ApiResult<()> {
    core.engine.stop_effect().await
}

/// The running effect, if any.
#[tauri::command]
pub async fn get_effect(core: State<'_, Core>) -> ApiResult<Option<EffectRef>> {
    core.engine.get_effect().await
}

/// Starred scene keys (`builtin:<name>` or a saved scene name).
#[tauri::command]
pub async fn get_favorites(core: State<'_, Core>) -> ApiResult<Vec<String>> {
    Ok(crate::storage::favorites::load(core.dir()))
}

/// Star or unstar a scene; returns the new list.
#[tauri::command]
pub async fn set_favorite(core: State<'_, Core>, key: String, on: bool) -> ApiResult<Vec<String>> {
    crate::storage::favorites::set(core.dir(), &key, on)
}

#[tauri::command]
pub async fn list_builtin_scenes() -> ApiResult<Vec<crate::effects::builtin::BuiltinScene>> {
    Ok(crate::effects::builtin::scenes())
}

#[tauri::command]
pub async fn apply_builtin_scene(core: State<'_, Core>, name: String) -> ApiResult<ApplyReport> {
    core.apply_builtin(&name).await
}

#[tauri::command]
pub async fn duplicate_builtin_scene(
    app: AppHandle,
    core: State<'_, Core>,
    name: String,
    new_name: Option<String>,
    params: Option<crate::effects::EffectParams>,
) -> ApiResult<ProfileMeta> {
    let meta = core.duplicate_builtin(&name, new_name.as_deref(), params)?;
    tray::refresh(&app);
    Ok(meta)
}

/// Effect of each saved scene that has one (scene name, effect).
#[tauri::command]
pub async fn list_scene_effects(core: State<'_, Core>) -> ApiResult<Vec<(String, EffectRef)>> {
    Ok(profiles::effects_by_name(core.dir()))
}
