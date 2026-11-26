//! System tray: Show, Scenes submenu, All off, Quit. Left click toggles the window.

use tauri::menu::{IsMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Wry};

use crate::commands::Core;
use crate::window;

const TRAY_ID: &str = "main";
const SCENE_PREFIX: &str = "scene:";

fn build_menu(app: &AppHandle) -> tauri::Result<Menu<Wry>> {
    let scenes = app
        .try_state::<Core>()
        .map(|c| c.list_profiles())
        .unwrap_or_default();
    let show = MenuItem::with_id(app, "show", "Show Chroma Nexus", true, None::<&str>)?;
    let off = MenuItem::with_id(app, "off", "All off", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;

    let mut items: Vec<MenuItem<Wry>> = Vec::new();
    for s in &scenes {
        items.push(MenuItem::with_id(
            app,
            format!("{SCENE_PREFIX}{}", s.name),
            &s.name,
            true,
            None::<&str>,
        )?);
    }
    if items.is_empty() {
        items.push(MenuItem::with_id(
            app,
            "no-scenes",
            "No scenes saved",
            false,
            None::<&str>,
        )?);
    }
    let refs: Vec<&dyn IsMenuItem<Wry>> = items.iter().map(|i| i as &dyn IsMenuItem<Wry>).collect();
    let submenu = Submenu::with_items(app, "Scenes", true, &refs)?;
    Menu::with_items(app, &[&show, &submenu, &off, &sep, &quit])
}

/// Create the tray icon.
pub fn build(app: &AppHandle) -> tauri::Result<()> {
    let menu = build_menu(app)?;
    let mut b = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip("Chroma Nexus")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| {
            let id = event.id().as_ref().to_string();
            match id.as_str() {
                "show" => window::show_main(app),
                "off" => {
                    let app = app.clone();
                    tauri::async_runtime::spawn(async move {
                        if let Err(e) = app.state::<Core>().all_off().await {
                            tracing::warn!("all off failed: {e}");
                        }
                    });
                }
                "quit" => window::quit(app),
                other => {
                    if let Some(name) = other.strip_prefix(SCENE_PREFIX) {
                        let app = app.clone();
                        let name = name.to_string();
                        tauri::async_runtime::spawn(async move {
                            if let Err(e) = app.state::<Core>().apply_profile(&name).await {
                                tracing::warn!("apply scene '{name}' failed: {e}");
                            }
                        });
                    }
                }
            }
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                window::toggle_main(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        b = b.icon(icon.clone());
    }
    b.build(app)?;
    Ok(())
}

/// Rebuild the Scenes submenu after profiles changed.
pub fn refresh(app: &AppHandle) {
    let Some(tray) = app.tray_by_id(TRAY_ID) else {
        return;
    };
    match build_menu(app) {
        Ok(menu) => {
            let _ = tray.set_menu(Some(menu));
        }
        Err(e) => tracing::warn!("tray menu refresh failed: {e}"),
    }
}
