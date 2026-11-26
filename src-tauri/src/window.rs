//! Main window lifecycle: show, hide to tray, and destroying the webview while hidden.

use std::sync::Mutex;
use std::time::Duration;

use tauri::{AppHandle, Manager, WebviewWindowBuilder};
use tauri_plugin_window_state::{AppHandleExt, StateFlags};

use crate::commands::Core;

pub const MAIN: &str = "main";
const DESTROY_AFTER: Duration = Duration::from_secs(60);

/// Flags the window-state plugin persists (visibility and decorations stay under our control).
pub fn state_flags() -> StateFlags {
    StateFlags::SIZE | StateFlags::POSITION | StateFlags::MAXIMIZED
}

/// Holds the pending "destroy the webview" task.
#[derive(Default)]
pub struct WindowCtl {
    destroy_task: Mutex<Option<tauri::async_runtime::JoinHandle<()>>>,
}

impl WindowCtl {
    fn cancel(&self) {
        if let Some(t) = self.destroy_task.lock().unwrap().take() {
            t.abort();
        }
    }
}

/// Show (and, if it was destroyed, recreate) the main window.
/// Runs on the async runtime: building a window from the main thread can deadlock on Windows.
pub fn show_main(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move { show_now(&app) });
}

fn show_now(app: &AppHandle) {
    app.state::<WindowCtl>().cancel();
    let conflicts = app.state::<Core>().conflicts.clone();
    conflicts.set_window_visible(true);
    tauri::async_runtime::spawn(async move {
        conflicts.scan().await;
    });
    if let Some(w) = app.get_webview_window(MAIN) {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
        return;
    }
    let Some(cfg) = app.config().app.windows.iter().find(|w| w.label == MAIN) else {
        tracing::error!("main window config missing");
        return;
    };
    match WebviewWindowBuilder::from_config(app, cfg).and_then(|b| b.build()) {
        Ok(w) => {
            let _ = w.set_focus();
        }
        Err(e) => tracing::error!("failed to create main window: {e}"),
    }
}

pub fn is_visible(app: &AppHandle) -> bool {
    app.get_webview_window(MAIN)
        .is_some_and(|w| w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(false))
}

pub fn toggle_main(app: &AppHandle) {
    if is_visible(app) {
        hide_main(app);
    } else {
        show_main(app);
    }
}

/// Hide to tray; after 60 s hidden the webview is destroyed (if the setting is on).
pub fn hide_main(app: &AppHandle) {
    let Some(w) = app.get_webview_window(MAIN) else {
        return;
    };
    let _ = app.save_window_state(state_flags());
    let _ = w.hide();
    app.state::<Core>().conflicts.set_window_visible(false);
    let ctl = app.state::<WindowCtl>();
    ctl.cancel();
    if !app.state::<Core>().settings().destroy_webview_when_hidden {
        return;
    }
    let handle = app.clone();
    let task = tauri::async_runtime::spawn(async move {
        tokio::time::sleep(DESTROY_AFTER).await;
        if let Some(w) = handle.get_webview_window(MAIN) {
            if !w.is_visible().unwrap_or(true) {
                tracing::info!("destroying hidden webview");
                let _ = w.destroy();
            }
        }
    });
    *ctl.destroy_task.lock().unwrap() = Some(task);
}

/// Stop backends, then exit.
pub fn quit(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let _ = app.save_window_state(state_flags());
        let engine = app.state::<Core>().engine.clone();
        let _ = tokio::time::timeout(Duration::from_secs(3), engine.shutdown()).await;
        app.exit(0);
    });
}
