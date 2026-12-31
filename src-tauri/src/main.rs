#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::sync::Arc;
use tauri::{AppHandle, Manager, State};
use wally::hit_test::Rect;
use wally::overlay::{
    apply_flags, begin_text_input, end_text_input, place_top_right, spawn_hit_test, OverlayDiag,
    OverlayState,
};

const OVERLAY_LABEL: &str = "overlay";

#[tauri::command]
fn set_interactive_rects(rects: Vec<Rect>, state: State<'_, Arc<OverlayState>>) {
    *state.rects.lock().unwrap_or_else(|e| e.into_inner()) = rects;
}

#[tauri::command]
fn get_diag(state: State<'_, Arc<OverlayState>>) -> OverlayDiag {
    state.diag.lock().unwrap_or_else(|e| e.into_inner()).clone()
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

#[tauri::command]
fn close_app(app: AppHandle) {
    app.exit(0);
}

fn main() {
    let overlay_state = Arc::new(OverlayState::default());
    let ov_setup = Arc::clone(&overlay_state);

    tauri::Builder::default()
        .manage(overlay_state)
        .invoke_handler(tauri::generate_handler![
            set_interactive_rects,
            get_diag,
            begin_text_input_cmd,
            end_text_input_cmd,
            close_app
        ])
        .setup(move |app| {
            let window = app
                .get_webview_window(OVERLAY_LABEL)
                .expect("overlay window missing");
            apply_flags(&window, &ov_setup);
            place_top_right(&window);
            spawn_hit_test(window, Arc::clone(&ov_setup));
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("failed to run wally");
}
