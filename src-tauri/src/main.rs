#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use serde::Serialize;
use std::sync::Arc;
use std::time::Duration;
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{AppHandle, Emitter, Manager, State};
use tokio_util::sync::CancellationToken;
use wally::ai::{AiController, AiSnapshot, LastInput};
use wally::audio::loopback::{self, AudioControl, MeetingStatus};
use wally::clipboard;
use wally::hit_test::Rect;
use wally::hotkeys::{self, HotkeyAction, HotkeyState};
use wally::keystore::{mask_key_tail, KeyProvider, WinCredentialStore, MAX_SLOTS_PER_PROVIDER};
use wally::overlay::{
    apply_flags, apply_tab_geometry, begin_text_input, end_text_input, harden_settings_window,
    hide_overlay, restore_from_tray, set_collapsed, spawn_hit_test, switch_tab,
    toggle_settings_window, trigger_panic, OverlayDiag, OverlayState, OVERLAY_LABEL,
    SETTINGS_LABEL,
};
use wally::phone::adb::{adb_connect, adb_pair};
use wally::phone::control::{analog_scroll_amount, button_scroll_amount};
use wally::phone::session::SessionManager;
use wally::phone::status::StatusSnapshot as PhoneStatus;
use wally::providers::CallContext;
use wally::settings_store::{
    default_settings_path, toggle_fast_clear, LookSettings, ModelSettings, PhoneSettings, Settings,
    SettingsState, SideBarSettings,
};
use wally::tray::setup_tray;
use wally::web_routing::WebMode;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct KeySlotStatus {
    provider: String,
    slot: u8,
    has_key: bool,
    masked_tail: String,
}

fn emit_ai_snapshot(app: &AppHandle, snap: AiSnapshot) {
    let _ = app.emit_to(OVERLAY_LABEL, "ai_state", snap);
}

fn emit_meeting_status(app: &AppHandle, st: MeetingStatus) {
    let _ = app.emit_to(OVERLAY_LABEL, "meeting_status", st);
}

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
fn get_ai_state(ai: State<'_, Arc<AiController>>) -> AiSnapshot {
    ai.snapshot()
}

#[tauri::command]
fn get_meeting_status(audio: State<'_, Arc<AudioControl>>) -> MeetingStatus {
    audio.status()
}

#[tauri::command]
fn toggle_meeting_cmd(
    app: AppHandle,
    state: State<'_, Arc<OverlayState>>,
    audio: State<'_, Arc<AudioControl>>,
) -> MeetingStatus {
    let next_on = !audio.is_enabled();
    if next_on {
        audio.enable();
    } else {
        audio.stop_and_wipe();
    }
    state
        .shell
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .meeting_on = next_on;
    let st = audio.status();
    emit_meeting_status(&app, st.clone());
    st
}

#[tauri::command]
fn listen_cmd(
    app: AppHandle,
    ai: State<'_, Arc<AiController>>,
    audio: State<'_, Arc<AudioControl>>,
    settings: State<'_, Arc<SettingsState>>,
) -> Result<(), String> {
    let meeting_on = audio.is_enabled();
    let (handle, snap) = ai.start_listen(meeting_on).map_err(|e| {
        let msg = e.user_message();
        let _ = app.emit_to(OVERLAY_LABEL, "notice", serde_json::json!({ "text": msg }));
        msg
    })?;
    let samples = audio.snapshot();
    emit_ai_snapshot(&app, snap);
    let ai_cfg = settings.snapshot().ai;
    let ctrl = Arc::clone(ai.inner());
    let app_for_task = app.clone();
    ai.runtime_handle().spawn(async move {
        ctrl.execute_listen(handle, samples, None, ai_cfg, move |s| {
            emit_ai_snapshot(&app_for_task, s);
        })
        .await;
    });
    Ok(())
}

#[tauri::command]
fn get_key_statuses(ai: State<'_, Arc<AiController>>) -> Result<Vec<KeySlotStatus>, String> {
    let mut out = Vec::new();
    for provider in [KeyProvider::Groq, KeyProvider::Gemini] {
        for slot in 1..=MAX_SLOTS_PER_PROVIDER {
            let secret = ai
                .keystore
                .get(provider, slot)
                .map_err(|e| e.user_message())?;
            let (has_key, masked_tail) = match secret {
                Some(s) => (true, mask_key_tail(&s)),
                None => (false, String::new()),
            };
            out.push(KeySlotStatus {
                provider: provider.as_str().to_string(),
                slot,
                has_key,
                masked_tail,
            });
        }
    }
    Ok(out)
}

#[tauri::command]
async fn save_and_test_key_cmd(
    provider: String,
    slot: u8,
    secret: String,
    ai: State<'_, Arc<AiController>>,
) -> Result<String, String> {
    let prov = KeyProvider::parse(&provider)
        .ok_or_else(|| "Unknown provider (choose Groq or Gemini).".to_string())?;
    let trimmed = secret.trim().to_string();
    if trimmed.is_empty() {
        return Err("Paste an API key first.".to_string());
    }
    ai.keystore
        .set(prov, slot, &trimmed)
        .map_err(|e| e.user_message())?;
    let Some(client) = ai.client.clone() else {
        return Err("Saved key, but could not start HTTP client to test it.".to_string());
    };
    let ctx = CallContext {
        api_key: trimmed.clone(),
        base_url: None,
        timeout: Duration::from_secs(12),
        cancel: CancellationToken::new(),
    };
    match client.test_key(prov, &ctx).await {
        Ok(model_count) => Ok(format!(
            "Saved & OK ({} {}). {model_count} models reachable.",
            prov.display_name(),
            mask_key_tail(&trimmed)
        )),
        Err(err) => Err(format!(
            "Saved ({}), but test failed: {:?}",
            mask_key_tail(&trimmed),
            err
        )),
    }
}

#[tauri::command]
fn remove_key_cmd(
    provider: String,
    slot: u8,
    ai: State<'_, Arc<AiController>>,
) -> Result<(), String> {
    let prov = KeyProvider::parse(&provider)
        .ok_or_else(|| "Unknown provider (choose Groq or Gemini).".to_string())?;
    ai.keystore.delete(prov, slot).map_err(|e| e.user_message())
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct AiSettingsPayload {
    follow_ups: bool,
    listen_seconds: u32,
    web_mode: String,
    active_profile: String,
    models: ModelSettings,
}

#[tauri::command]
fn update_ai_settings_cmd(
    payload: AiSettingsPayload,
    app: AppHandle,
    audio: State<'_, Arc<AudioControl>>,
    settings: State<'_, Arc<SettingsState>>,
) -> Result<Settings, String> {
    let parsed_mode = match payload.web_mode.trim().to_ascii_lowercase().as_str() {
        "always" => WebMode::Always,
        "never" => WebMode::Never,
        _ => WebMode::Auto,
    };
    let saved = settings.update_and_save(|s| {
        s.ai.follow_ups = payload.follow_ups;
        s.ai.listen_seconds = payload.listen_seconds;
        s.ai.active_profile = payload.active_profile;
        s.ai.models = payload.models;
        let active_name = s.ai.active_profile.clone();
        if let Some(p) =
            s.ai.profiles
                .iter_mut()
                .find(|p| p.name.eq_ignore_ascii_case(&active_name))
        {
            p.web.mode = parsed_mode;
        }
    })?;
    audio.set_buffer_seconds(saved.ai.listen_seconds);
    emit_meeting_status(&app, audio.status());
    let _ = app.emit("settings_changed", saved.clone());
    Ok(saved)
}

#[tauri::command]
fn ask_question_cmd(
    question: String,
    app: AppHandle,
    ai: State<'_, Arc<AiController>>,
    settings: State<'_, Arc<SettingsState>>,
) -> Result<(), String> {
    let (handle, snap) = ai.start_question(question.clone()).map_err(|e| {
        let msg = e.user_message();
        let _ = app.emit_to(OVERLAY_LABEL, "notice", serde_json::json!({ "text": msg }));
        msg
    })?;
    emit_ai_snapshot(&app, snap);
    let ai_cfg = settings.snapshot().ai;
    let ctrl = Arc::clone(ai.inner());
    let app_for_task = app.clone();
    ai.runtime_handle().spawn(async move {
        ctrl.execute_question(handle, question, ai_cfg, move |s| {
            emit_ai_snapshot(&app_for_task, s);
        })
        .await;
    });
    Ok(())
}

#[tauri::command]
fn see_screen_cmd(
    app: AppHandle,
    ai: State<'_, Arc<AiController>>,
    settings: State<'_, Arc<SettingsState>>,
) -> Result<(), String> {
    let (handle, snap) = ai.start_see().map_err(|e| {
        let msg = e.user_message();
        let _ = app.emit_to(OVERLAY_LABEL, "notice", serde_json::json!({ "text": msg }));
        msg
    })?;
    emit_ai_snapshot(&app, snap);
    let ai_cfg = settings.snapshot().ai;
    let ctrl = Arc::clone(ai.inner());
    let app_for_task = app.clone();
    ai.runtime_handle().spawn(async move {
        ctrl.execute_see(handle, None, ai_cfg, move |s| {
            emit_ai_snapshot(&app_for_task, s);
        })
        .await;
    });
    Ok(())
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
fn see_phone_cmd(
    jpeg_bytes: Vec<u8>,
    stream_gen: u64,
    app: AppHandle,
    ai: State<'_, Arc<AiController>>,
    phone: State<'_, Arc<SessionManager>>,
    settings: State<'_, Arc<SettingsState>>,
    overlay: State<'_, Arc<OverlayState>>,
) -> Result<(), String> {
    if !phone.should_emit_frame(stream_gen) {
        let msg = wally::errors::WallyError::NoPhonePicture.user_message();
        let _ = app.emit_to(OVERLAY_LABEL, "notice", serde_json::json!({ "text": msg }));
        return Err(msg);
    }
    let normalized = wally::capture::normalize_phone_jpeg(&jpeg_bytes).map_err(|_| {
        let msg = wally::errors::WallyError::NoPhonePicture.user_message();
        let _ = app.emit_to(OVERLAY_LABEL, "notice", serde_json::json!({ "text": msg }));
        msg
    })?;
    let (handle, snap) = ai.start_see_phone(normalized.clone()).map_err(|e| {
        let msg = e.user_message();
        let _ = app.emit_to(OVERLAY_LABEL, "notice", serde_json::json!({ "text": msg }));
        msg
    })?;
    if settings.snapshot().active_tab != "ai" {
        if let Some(window) = app.get_webview_window(OVERLAY_LABEL) {
            switch_tab(&window, overlay.inner(), settings.inner(), "ai");
        }
    }
    emit_ai_snapshot(&app, snap);
    let ai_cfg = settings.snapshot().ai;
    let ctrl = Arc::clone(ai.inner());
    let app_for_task = app.clone();
    ai.runtime_handle().spawn(async move {
        ctrl.execute_see_phone(handle, normalized, ai_cfg, move |s| {
            emit_ai_snapshot(&app_for_task, s);
        })
        .await;
    });
    Ok(())
}

#[tauri::command]
fn retry_ai_cmd(
    app: AppHandle,
    ai: State<'_, Arc<AiController>>,
    settings: State<'_, Arc<SettingsState>>,
) -> Result<(), String> {
    let (handle, last, snap) = ai.start_retry().map_err(|e| {
        let msg = e.user_message();
        let _ = app.emit_to(OVERLAY_LABEL, "notice", serde_json::json!({ "text": msg }));
        msg
    })?;
    emit_ai_snapshot(&app, snap);
    let ai_cfg = settings.snapshot().ai;
    let ctrl = Arc::clone(ai.inner());
    let app_for_task = app.clone();
    ai.runtime_handle().spawn(async move {
        match last {
            LastInput::Question(q) => {
                ctrl.execute_question(handle, q, ai_cfg, move |s| {
                    emit_ai_snapshot(&app_for_task, s);
                })
                .await;
            }
            LastInput::Screenshot(bytes) => {
                ctrl.execute_see(handle, Some(bytes), ai_cfg, move |s| {
                    emit_ai_snapshot(&app_for_task, s);
                })
                .await;
            }
            LastInput::PhoneImage(bytes) => {
                ctrl.execute_see_phone(handle, bytes, ai_cfg, move |s| {
                    emit_ai_snapshot(&app_for_task, s);
                })
                .await;
            }
            LastInput::Transcript(t) => {
                ctrl.execute_listen(handle, Vec::new(), Some(t), ai_cfg, move |s| {
                    emit_ai_snapshot(&app_for_task, s);
                })
                .await;
            }
        }
    });
    Ok(())
}

#[tauri::command]
fn cancel_ai_cmd(app: AppHandle, ai: State<'_, Arc<AiController>>) {
    let snap = ai.cancel();
    emit_ai_snapshot(&app, snap);
}

#[tauri::command]
fn clear_history_cmd(app: AppHandle, ai: State<'_, Arc<AiController>>) {
    let snap = ai.clear_history();
    emit_ai_snapshot(&app, snap);
}

#[tauri::command]
fn new_topic_cmd(app: AppHandle, ai: State<'_, Arc<AiController>>) {
    let snap = ai.new_topic();
    emit_ai_snapshot(&app, snap);
    let _ = app.emit_to(
        OVERLAY_LABEL,
        "notice",
        serde_json::json!({ "text": "New topic started." }),
    );
}

#[tauri::command]
fn show_history_cmd(app: AppHandle, ai: State<'_, Arc<AiController>>) {
    let snap = ai.set_history_collapsed(false);
    emit_ai_snapshot(&app, snap);
}

#[tauri::command]
fn copy_text_cmd(text: String) -> Result<(), String> {
    clipboard::write_text(&text)
}

#[tauri::command]
fn hide_settings_cmd(app: AppHandle) {
    wally::overlay::hide_settings_window(&app);
}

#[tauri::command]
fn toggle_settings_cmd(app: AppHandle) {
    toggle_settings_window(&app);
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
    app: AppHandle,
    look: LookSettings,
    settings: State<'_, Arc<SettingsState>>,
) -> Result<Settings, String> {
    let saved = settings.update_and_save(|s| {
        s.look = look;
    })?;
    let _ = app.emit("settings_changed", saved.clone());
    Ok(saved)
}

#[tauri::command]
fn set_side_bar_side_cmd(
    app: AppHandle,
    side: String,
    settings: State<'_, Arc<SettingsState>>,
) -> Result<Settings, String> {
    let saved = settings.update_and_save(|s| {
        s.side_bar.side = side;
    })?;
    let _ = app.emit("settings_changed", saved.clone());
    Ok(saved)
}

#[tauri::command]
fn update_sidebar_settings_cmd(
    app: AppHandle,
    side_bar: SideBarSettings,
    settings: State<'_, Arc<SettingsState>>,
) -> Result<Settings, String> {
    let saved = settings.update_and_save(|s| {
        s.side_bar = side_bar;
    })?;
    let _ = app.emit("settings_changed", saved.clone());
    Ok(saved)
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
fn get_phone_status_cmd(phone: State<'_, Arc<SessionManager>>) -> PhoneStatus {
    phone.current_status()
}

#[tauri::command]
fn start_phone_stream_cmd(
    app: AppHandle,
    channel: Channel<InvokeResponseBody>,
    phone: State<'_, Arc<SessionManager>>,
) -> Result<u64, String> {
    phone.inner().start(app, channel)
}

#[tauri::command]
fn stop_phone_stream_cmd(phone: State<'_, Arc<SessionManager>>) {
    phone.stop();
}

#[tauri::command]
fn toggle_phone_freeze_cmd(phone: State<'_, Arc<SessionManager>>) -> bool {
    phone.toggle_freeze()
}

#[tauri::command]
fn select_phone_device_cmd(
    serial: String,
    phone: State<'_, Arc<SessionManager>>,
    settings: State<'_, Arc<SettingsState>>,
) -> Result<(), String> {
    let trimmed = serial.trim().to_string();
    let val = if trimmed.is_empty() {
        None
    } else {
        Some(trimmed)
    };
    phone.set_preferred_serial(val.clone());
    settings.update_and_save(|s| {
        s.phone.preferred_serial = val;
    })?;
    Ok(())
}

#[tauri::command]
fn report_decoder_unsupported_cmd(phone: State<'_, Arc<SessionManager>>) {
    phone.report_decoder_unsupported();
}

#[tauri::command]
fn update_phone_settings_cmd(
    payload: PhoneSettings,
    app: AppHandle,
    phone: State<'_, Arc<SessionManager>>,
    settings: State<'_, Arc<SettingsState>>,
) -> Result<Settings, String> {
    let saved = settings.update_and_save(|s| {
        s.phone = payload;
    })?;
    let quality_changed = phone.apply_phone_settings(&saved.phone);
    if quality_changed && phone.is_running() {
        phone.force_reconnect();
    }
    let _ = app.emit("settings_changed", saved.clone());
    Ok(saved)
}

#[tauri::command]
fn toggle_phone_control_cmd(phone: State<'_, Arc<SessionManager>>) -> bool {
    phone.toggle_control()
}

#[tauri::command]
fn toggle_phone_quality_cmd(
    app: AppHandle,
    phone: State<'_, Arc<SessionManager>>,
    settings: State<'_, Arc<SettingsState>>,
) -> Result<String, String> {
    let cur = settings.snapshot().phone.quality_mode;
    let next = toggle_fast_clear(&cur).to_string();
    let saved = settings.update_and_save(|s| {
        s.phone.quality_mode = next.clone();
    })?;
    let changed = phone.apply_phone_settings(&saved.phone);
    if changed && phone.is_running() {
        phone.force_reconnect();
    }
    let _ = app.emit("settings_changed", saved);
    Ok(next)
}

#[tauri::command]
fn phone_scroll_button_cmd(
    direction: f32,
    axis: Option<String>,
    phone: State<'_, Arc<SessionManager>>,
    settings: State<'_, Arc<SettingsState>>,
) -> Result<(), String> {
    let ps = settings.snapshot().phone;
    let delta = button_scroll_amount(
        &ps.scroll_step,
        ps.scroll_speed_percent,
        ps.scroll_reverse,
        direction,
    );
    if axis.as_deref() == Some("x") {
        phone.send_scroll(delta, 0.0)
    } else {
        phone.send_scroll(0.0, delta)
    }
}

#[tauri::command]
fn phone_scroll_analog_cmd(
    delta: f32,
    axis: Option<String>,
    phone: State<'_, Arc<SessionManager>>,
    settings: State<'_, Arc<SettingsState>>,
) -> Result<(), String> {
    let ps = settings.snapshot().phone;
    let v = analog_scroll_amount(delta, ps.scroll_speed_percent, ps.scroll_reverse);
    if axis.as_deref() == Some("x") {
        phone.send_scroll(v, 0.0)
    } else {
        phone.send_scroll(0.0, v)
    }
}

#[tauri::command]
fn phone_touch_event_cmd(
    action: u8,
    norm_x: f32,
    norm_y: f32,
    phone: State<'_, Arc<SessionManager>>,
) -> Result<(), String> {
    phone.send_touch(action, norm_x, norm_y)
}

#[tauri::command]
fn phone_release_touch_cmd(phone: State<'_, Arc<SessionManager>>) {
    phone.release_active_touch();
}

#[tauri::command]
fn phone_wifi_pair_cmd(
    addr: String,
    code: String,
    phone: State<'_, Arc<SessionManager>>,
) -> Result<String, String> {
    let info = match phone.folder_info() {
        Some(i) => i,
        None => phone.check_bundled_resources()?,
    };
    adb_pair(&info.adb_path, &addr, &code)
}

#[tauri::command]
fn phone_wifi_connect_cmd(
    addr: String,
    app: AppHandle,
    phone: State<'_, Arc<SessionManager>>,
    settings: State<'_, Arc<SettingsState>>,
) -> Result<String, String> {
    let info = match phone.folder_info() {
        Some(i) => i,
        None => phone.check_bundled_resources()?,
    };
    let trimmed = addr.trim().to_string();
    let msg = adb_connect(&info.adb_path, &trimmed)?;
    let saved = settings.update_and_save(|s| {
        s.phone.last_wifi_addr = Some(trimmed.clone());
        s.phone.preferred_serial = Some(trimmed);
    })?;
    phone.set_preferred_serial(saved.phone.preferred_serial.clone());
    let _ = app.emit("settings_changed", saved);
    Ok(msg)
}

fn main() {
    let settings = Arc::new(SettingsState::load(default_settings_path()));
    let snap_init = settings.snapshot();
    let overlay_state = Arc::new(OverlayState::new(snap_init.active_tab.clone()));
    let hk_state = Arc::new(HotkeyState::default());
    let ai_ctrl = Arc::new(AiController::new(Arc::new(WinCredentialStore::new())));
    let audio_ctrl = Arc::new(AudioControl::new(snap_init.ai.listen_seconds));
    let phone_mgr = Arc::new(SessionManager::default());
    phone_mgr.apply_phone_settings(&snap_init.phone);

    let ov_setup = Arc::clone(&overlay_state);
    let set_setup = Arc::clone(&settings);
    let audio_setup = Arc::clone(&audio_ctrl);
    let phone_setup = Arc::clone(&phone_mgr);
    let phone_exit = Arc::clone(&phone_mgr);

    let app = tauri::Builder::default()
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    match hotkeys::lookup_action(app, shortcut, &event) {
                        Some(HotkeyAction::Panic) => trigger_panic(app),
                        Some(HotkeyAction::Show) => restore_from_tray(app),
                        None => {}
                    }
                })
                .build(),
        )
        .on_window_event(|window, event| {
            if window.label() == SETTINGS_LABEL {
                if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .manage(settings)
        .manage(overlay_state)
        .manage(hk_state)
        .manage(ai_ctrl)
        .manage(audio_ctrl)
        .manage(phone_mgr)
        .invoke_handler(tauri::generate_handler![
            set_interactive_rects,
            get_diag,
            get_settings,
            get_hotkey_warning,
            get_ai_state,
            get_meeting_status,
            toggle_meeting_cmd,
            listen_cmd,
            get_key_statuses,
            save_and_test_key_cmd,
            remove_key_cmd,
            update_ai_settings_cmd,
            ask_question_cmd,
            see_screen_cmd,
            see_phone_cmd,
            retry_ai_cmd,
            cancel_ai_cmd,
            clear_history_cmd,
            new_topic_cmd,
            show_history_cmd,
            copy_text_cmd,
            toggle_settings_cmd,
            hide_settings_cmd,
            switch_tab_cmd,
            set_collapsed_cmd,
            hide_overlay_cmd,
            panic_cmd,
            update_look_cmd,
            set_side_bar_side_cmd,
            update_sidebar_settings_cmd,
            begin_text_input_cmd,
            end_text_input_cmd,
            get_phone_status_cmd,
            start_phone_stream_cmd,
            stop_phone_stream_cmd,
            toggle_phone_freeze_cmd,
            select_phone_device_cmd,
            report_decoder_unsupported_cmd,
            update_phone_settings_cmd,
            toggle_phone_control_cmd,
            toggle_phone_quality_cmd,
            phone_scroll_button_cmd,
            phone_scroll_analog_cmd,
            phone_touch_event_cmd,
            phone_release_touch_cmd,
            phone_wifi_pair_cmd,
            phone_wifi_connect_cmd
        ])
        .setup(move |app| {
            let handle = app.handle().clone();
            let window = app
                .get_webview_window(OVERLAY_LABEL)
                .expect("overlay window missing");
            if let Some(settings_win) = app.get_webview_window(SETTINGS_LABEL) {
                harden_settings_window(&settings_win);
            }
            let snap = set_setup.snapshot();
            apply_flags(&window, &ov_setup);
            apply_tab_geometry(&window, &ov_setup, snap.window_for_tab(&snap.active_tab));
            let res_dir = app.path().resource_dir().ok();
            phone_setup.attach_app(handle.clone(), res_dir);
            let _ = phone_setup.check_bundled_resources();
            let _ = hotkeys::register_hotkeys(&handle, &snap.panic_hotkey, &snap.show_hotkey);
            let _ = setup_tray(&handle);
            let audio_app = handle.clone();
            loopback::spawn(Arc::clone(&audio_setup), move |st| {
                emit_meeting_status(&audio_app, st);
            });
            spawn_hit_test(
                handle,
                window,
                Arc::clone(&ov_setup),
                Arc::clone(&set_setup),
                Arc::clone(&audio_setup),
            );
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("failed to build wally");

    app.run(move |_app_handle, event| {
        if let tauri::RunEvent::Exit = event {
            phone_exit.cleanup_on_exit();
        }
    });
}
