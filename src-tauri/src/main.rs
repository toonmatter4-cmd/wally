#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::sync::Arc;
use tauri::{AppHandle, Manager, State};
use wally::hit_test::Rect;
use wally::hotkeys::{self, HotkeyAction, HotkeyState};
use wally::overlay::{
    apply_flags, apply_tab_geometry, begin_text_input, end_text_input, hide_overlay, set_collapsed,
    spawn_hit_test, switch_tab, trigger_panic, OverlayDiag, OverlayState, OVERLAY_LABEL,
};
use wally::settings_store::{default_settings_path, LookSettings, Settings, SettingsState};
use wally::tray::setup_tray;

#[tauri::command]
fn set_interactive_rects(rects: Vec<Rect>, state: State<'_, Arc<OverlayState>>) {
    *state.rects.lock().unwrap_or_else(|e| e.into_inner()) = rects;
}

#[tauri::command]
fn get_diag(state: State<'_, Arc<OverlayState>>) -> OverlayDiag {
    state.diag.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

#[tauri::command]
fn get_settings(settings: State<'_, Arc<SettingsState>>) -> Settings {
    settings.snapshot()
}

#[tauri::command]
fn get_hotkey_warning(hk: State<'_, Arc<HotkeyState>>) -> Option<String> {
    hk.current_warning()
}

#[tauri::command]
fn switch_tab_cmd(
    tab: String,
    app: AppHandle,
    state: State<'_, Arc<OverlayState>>,
    settings: State<'_, Arc<SettingsState>>,
) -> String {
    if let Some(window) = app.get_webview_window(OVERLAY_LABEL) {
        switch_tab(&window, state.inner(), settings.inner(), &tab)
    } else {
        "ai".to_string()
    }
}

#[tauri::command]
fn set_collapsed_cmd(
    collapsed: bool,
    app: AppHandle,
    state: State<'_, Arc<OverlayState>>,
    settings: State<'_, Arc<SettingsState>>,
) {
    if let Some(window) = app.get_webview_window(OVERLAY_LABEL) {
        set_collapsed(&window, state.inner(), settings.inner(), collapsed);
    }
}

#[tauri::command]
fn hide_overlay_cmd(app: AppHandle, state: State<'_, Arc<OverlayState>>) {
    if let Some(window) = app.get_webview_window(OVERLAY_LABEL) {
        hide_overlay(&window, state.inner());
    }
}

#[tauri::command]
fn panic_cmd(app: AppHandle) {
    trigger_panic(&app);
}

#[tauri::command]
fn update_look_cmd(
    look: LookSettings,
    settings: State<'_, Arc<SettingsState>>,
) -> Result<Settings, String> {
    settings.update_and_save(|s| {
        s.look = look;
    })
}

#[tauri::command]
fn set_side_bar_side_cmd(
    side: String,
    settings: State<'_, Arc<SettingsState>>,
) -> Result<Settings, String> {
    settings.update_and_save(|s| {
        s.side_bar.side = side;
    })
}

#[tauri::command]
fn begin_text_input_cmd(app: AppHandle, state: State<'_, Arc<OverlayState>>) {
    if let Some(window) = app.get_webview_window(OVERLAY_LABEL) {
        begin_text_input(&window, state.inner());
    }
}

#[tauri::command]
fn end_text_input_cmd(restore_focus: bool, app: AppHandle, state: State<'_, Arc<OverlayState>>) {
    if let Some(window) = app.get_webview_window(OVERLAY_LABEL) {
        end_text_input(&window, state.inner(), restore_focus);
    }
}

fn main() {
    let settings = Arc::new(SettingsState::load(default_settings_path()));
    let initial_tab = settings.snapshot().active_tab;
    let overlay_state = Arc::new(OverlayState::new(initial_tab));
    let hk_state = Arc::new(HotkeyState::default());

    let ov_setup = Arc::clone(&overlay_state);
    let set_setup = Arc::clone(&settings);

    tauri::Builder::default()
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    if let Some(HotkeyAction::Panic) = hotkeys::lookup_action(app, shortcut, &event)
                    {
                        trigger_panic(app);
                    }
                })
                .build(),
        )
        .manage(settings)
        .manage(overlay_state)
        .manage(hk_state)
        .invoke_handler(tauri::generate_handler![
            set_interactive_rects,
            get_diag,
            get_settings,
            get_hotkey_warning,
            switch_tab_cmd,
            set_collapsed_cmd,
            hide_overlay_cmd,
            panic_cmd,
            update_look_cmd,
            set_side_bar_side_cmd,
            begin_text_input_cmd,
            end_text_input_cmd
        ])
        .setup(move |app| {
            let handle = app.handle().clone();
            let window = app
                .get_webview_window(OVERLAY_LABEL)
                .expect("overlay window missing");
            let snap = set_setup.snapshot();
            apply_flags(&window, &ov_setup);
            apply_tab_geometry(&window, &ov_setup, snap.window_for_tab(&snap.active_tab));
            let _ = hotkeys::register_panic(&handle, &snap.panic_hotkey);
            let _ = setup_tray(&handle);
            spawn_hit_test(window, Arc::clone(&ov_setup), Arc::clone(&set_setup));
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("failed to run wally");
}
