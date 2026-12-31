//! System tray icon for Wally.
//!
//! - Left-click restores Wally directly (in pill or window state, without stealing focus).
//! - Right-click opens the standard Windows menu (`Show`, `Settings`, `Quit`).
//!   Per `SPEC.md`, this Windows menu is the one exception that may appear in a screen share.

use crate::overlay::{restore_from_tray, OVERLAY_LABEL};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager};

const MENU_SHOW: &str = "tray-show";
const MENU_SETTINGS: &str = "tray-settings";
const MENU_QUIT: &str = "tray-quit";

pub fn setup_tray(app: &AppHandle) -> Result<(), tauri::Error> {
    let show = MenuItem::with_id(app, MENU_SHOW, "Show", true, None::<&str>)?;
    let settings = MenuItem::with_id(app, MENU_SETTINGS, "Settings", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, MENU_QUIT, "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &settings, &quit])?;

    let mut builder = TrayIconBuilder::with_id("wally-tray")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .tooltip("Wally")
        .on_menu_event(|app, event| match event.id.as_ref() {
            MENU_SHOW => restore_from_tray(app),
            MENU_SETTINGS => {
                // If Wally is hidden, show it first (without stealing focus), then show the note.
                restore_from_tray(app);
                if let Some(window) = app.get_webview_window(OVERLAY_LABEL) {
                    let _ = window.emit(
                        "notice",
                        serde_json::json!({ "text": "Settings arrives in Step 5." }),
                    );
                }
            }
            MENU_QUIT => {
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                restore_from_tray(tray.app_handle());
            }
        });

    if let Some(icon) = app.default_window_icon().cloned() {
        builder = builder.icon(icon);
    }

    let _tray = builder.build(app)?;
    Ok(())
}
