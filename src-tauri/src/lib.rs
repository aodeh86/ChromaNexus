//! Chroma Nexus core library. Author: Adel Odeh (AO).

pub mod backend;
pub mod backends;
pub mod commands;
pub mod conflict_ctl;
pub mod conflicts;
pub mod diagnostics;
pub mod effects;
pub mod engine;
pub mod error;
pub mod log_throttle;
pub mod model;
pub mod pawnio;
pub mod setup;
pub mod storage;
pub mod tray;
pub mod window;

use std::sync::Arc;

use tauri::{Emitter as _, Manager, RunEvent, WindowEvent};
use tauri_plugin_autostart::MacosLauncher;

use commands::Core;
use engine::{Emitter, EngineEvent};

/// Argument added to the autostart entry so Windows logins start in the tray.
const MINIMIZED_ARG: &str = "--minimized";

/// Forwards engine events to the webview. Skips all work when no webview exists.
struct TauriEmitter {
    app: tauri::AppHandle,
}

impl Emitter for TauriEmitter {
    fn emit(&self, event: EngineEvent) {
        if let EngineEvent::DevicesChanged(list) = &event {
            // Setup automation runs with or without a window.
            let app = self.app.clone();
            let list = list.clone();
            tauri::async_runtime::spawn(async move {
                setup::on_devices_changed(&app, list).await;
            });
        }
        if matches!(event, EngineEvent::DevicesChanged(_)) {
            // Device list changed: conflicts depend on which devices exist.
            // Core is managed after the engine starts: an early event has nothing to scan yet.
            if let Some(core) = self.app.try_state::<Core>() {
                let conflicts = core.conflicts.clone();
                tauri::async_runtime::spawn(async move {
                    conflicts.scan().await;
                });
            }
        }
        if self.app.get_webview_window(window::MAIN).is_none() {
            return;
        }
        let r = match event {
            EngineEvent::DevicesChanged(v) => self.app.emit("devices://changed", v),
            EngineEvent::BackendStatus(v) => self.app.emit("backend://status", v),
            EngineEvent::Availability(v) => self.app.emit("device://availability", v),
            EngineEvent::StateChanged(v) => self.app.emit("state://changed", v),
            EngineEvent::ProfileApplied(v) => self.app.emit("profile://applied", v),
            EngineEvent::EffectChanged(v) => self.app.emit("effect://changed", v),
        };
        if let Err(e) = r {
            tracing::debug!("emit failed: {e}");
        }
    }
}

/// Keeps the non-blocking log writer alive.
struct LogGuard(#[allow(dead_code)] tracing_appender::non_blocking::WorkerGuard);

fn init_logging(dir: &std::path::Path) -> Option<LogGuard> {
    let logs = storage::paths::logs_dir(dir);
    let appender = tracing_appender::rolling::RollingFileAppender::builder()
        .rotation(tracing_appender::rolling::Rotation::DAILY)
        .filename_prefix("chroma-nexus")
        .filename_suffix("log")
        .max_log_files(7)
        .build(logs)
        .ok()?;
    let (writer, guard) = tracing_appender::non_blocking(appender);
    let default = if cfg!(debug_assertions) {
        "debug"
    } else {
        "info"
    };
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new(default));
    tracing_subscriber::fmt()
        .with_writer(writer)
        .with_ansi(false)
        .with_env_filter(filter)
        .try_init()
        .ok()?;
    std::panic::set_hook(Box::new(|info| tracing::error!("panic: {info}")));
    Some(LogGuard(guard))
}

/// Start the application.
pub fn run() {
    let args: Vec<String> = std::env::args().collect();
    let mock = args.iter().any(|a| a == "--mock");
    let arg_minimized = args.iter().any(|a| a == MINIMIZED_ARG);

    // Two worker threads are plenty; the runtime lives for the whole process.
    let rt = Box::leak(Box::new(
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("tokio runtime"),
    ));
    let rt_handle = rt.handle().clone();
    tauri::async_runtime::set(rt_handle.clone());

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            window::show_main(app);
        }))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec![MINIMIZED_ARG]),
        ))
        .plugin(
            tauri_plugin_window_state::Builder::default()
                .with_state_flags(window::state_flags())
                .build(),
        )
        .manage(window::WindowCtl::default())
        .invoke_handler(tauri::generate_handler![
            commands::list_devices,
            commands::rescan,
            commands::backend_status,
            commands::set_color,
            commands::set_led_colors,
            commands::set_brightness,
            commands::set_mode,
            commands::resize_zone,
            commands::get_state,
            commands::list_profiles,
            commands::load_profile,
            commands::save_profile,
            commands::apply_profile,
            commands::delete_profile,
            commands::rename_profile,
            commands::import_profile,
            commands::export_profile,
            commands::get_settings,
            commands::set_settings,
            commands::openrgb_locate,
            commands::openrgb_launch,
            commands::list_effects,
            commands::list_conflicts,
            commands::rescan_conflicts,
            commands::get_conflict_settings,
            commands::set_conflict_settings,
            commands::dismiss_conflict,
            commands::list_excluded,
            commands::preview_close_conflicting_app,
            commands::close_conflicting_app,
            commands::close_conflicting_app_elevated,
            commands::effect_catalog,
            commands::list_audio_outputs,
            commands::get_audio_source,
            commands::set_audio_source,
            commands::audio_meter,
            commands::audio_levels,
            commands::start_effect,
            commands::update_effect_params,
            commands::list_compat_devices,
            commands::set_compat_static,
            commands::stop_effect,
            commands::get_effect,
            commands::list_builtin_scenes,
            commands::get_favorites,
            commands::set_favorite,
            commands::apply_builtin_scene,
            commands::duplicate_builtin_scene,
            commands::list_scene_effects,
            setup::setup_get,
            setup::setup_set,
            setup::setup_engine_probe,
            setup::setup_start_engine,
            setup::setup_auto_size,
            setup::setup_reapply,
            pawnio::pawnio_status,
            pawnio::pawnio_install,
            diagnostics::export_diagnostics,
        ])
        .on_window_event(|win, event| {
            // Closing hides to the tray; Quit in the tray menu exits.
            if let WindowEvent::CloseRequested { api, .. } = event {
                if win.label() == window::MAIN {
                    api.prevent_close();
                    window::hide_main(win.app_handle());
                }
            }
        })
        .setup(move |app| {
            let handle = app.handle().clone();
            let dir = handle.path().app_config_dir()?;
            std::fs::create_dir_all(&dir)?;
            if let Some(g) = init_logging(&dir) {
                app.manage(g);
            }
            tracing::info!("Chroma Nexus starting (mock={mock})");

            // The OpenRGB copy shipped in the installer, if any.
            if let Ok(res) = handle.path().resource_dir() {
                backends::openrgb::launcher::set_bundled(
                    backends::openrgb::launcher::bundled_exe_in(&res),
                );
            }
            // The bundled OpenRGB keeps its own configuration; its I2C/SMBus popup is off
            // because Chroma Nexus explains a missing PawnIO driver itself.
            let orgb_cfg = dir.join("openrgb");
            if let Err(e) = backends::openrgb::launcher::seed_bundled_config(&orgb_cfg) {
                tracing::warn!("could not prepare the OpenRGB config: {e}");
            }
            backends::openrgb::launcher::set_bundled_config(orgb_cfg);
            app.manage(setup::SetupCtl::new(dir.clone()));
            let settings = storage::settings::load(&dir);
            effects::audio::source::set_selection(&settings.audio_source);
            let backends = backends::create_backends(&settings, mock);
            let emitter = Arc::new(TauriEmitter {
                app: handle.clone(),
            });
            let engine = engine::spawn_on_with_dir(
                &rt_handle,
                backends,
                settings.prefer_backend.clone(),
                emitter,
                Some(dir.clone()),
            );
            let minimized = settings.start_minimized || arg_minimized;
            let notify_app = handle.clone();
            let notify: conflict_ctl::Notifier = Arc::new(move |list| {
                let (app, l) = (notify_app.clone(), list.clone());
                tauri::async_runtime::spawn(async move {
                    setup::on_conflicts(&app, l).await;
                });
                if notify_app.get_webview_window(window::MAIN).is_some() {
                    let _ = notify_app.emit("conflicts://changed", list);
                }
            });
            app.manage(Core::with_conflicts(
                engine,
                settings,
                dir,
                conflict_ctl::ConflictCtl::live_scanner(),
                notify,
            ));

            tray::build(&handle)?;
            if !minimized {
                window::show_main(&handle);
            }
            tauri::async_runtime::spawn(async move {
                let core = handle.state::<Core>();
                core.conflicts.scan().await;
                core.boot_apply().await;
            });
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building Chroma Nexus");

    app.run(|_app, event| {
        // Destroying the webview must not end the process: the tray keeps running.
        if let RunEvent::ExitRequested { api, code, .. } = event {
            if code.is_none() {
                api.prevent_exit();
            }
        }
    });
}
