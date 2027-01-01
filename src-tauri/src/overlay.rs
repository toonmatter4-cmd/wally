//! Overlay window management for Step 1 shell.
//!
//! Sets and verifies `WDA_EXCLUDEFROMCAPTURE` (affinity == 17), `WS_EX_TOOLWINDOW` (no taskbar /
//! Alt+Tab), `WS_EX_NOACTIVATE` (never takes focus), and always-on-top. Uses `SW_SHOWNOACTIVATE`
//! when restoring Wally from tray/hide/expand so showing never takes focus, and re-applies and
//! verifies styles every time.
//!
//! While the temporary test text box on the AI tab holds focus, `WS_EX_NOACTIVATE` is cleared so
//! typing works, while `WS_EX_TOOLWINDOW` is STILL re-applied after every click-through toggle.

use crate::hit_test::{decide_interactive, has_see_through_gap, Rect};
use crate::settings_store::{
    SettingsState, WindowGeometry, MIN_WINDOW_H, MIN_WINDOW_W, PILL_H, PILL_W,
};
use serde::Serialize;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};
use tauri::{
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, PhysicalSize, WebviewWindow,
};

const TICK: Duration = Duration::from_millis(12);
const DIAG_EVERY: Duration = Duration::from_millis(200);
const SAVE_DEBOUNCE: Duration = Duration::from_millis(600);
const GEOMETRY_GUARD: Duration = Duration::from_millis(250);
const MARGIN_PX: i32 = 24;
const AFFINITY_EXCLUDE_FROM_CAPTURE: u32 = 17;
/// Wait briefly after `begin_text_input` before treating a different foreground window as a click
/// away, giving Windows time to complete `SetForegroundWindow`.
const FOCUS_GRACE_MS: u64 = 350;

fn now_wall_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() * 1000 + u64::from(d.subsec_millis()))
        .unwrap_or(0)
}

pub const OVERLAY_LABEL: &str = "overlay";
pub const SETTINGS_LABEL: &str = "settings";

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Pure state machine for the test text box focus mode (unit-testable without Win32).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextInputState {
    pub active: bool,
    pub prev_hwnd: Option<isize>,
    pub seen_own_foreground: bool,
    pub started_at_ms: u64,
}

impl TextInputState {
    pub fn begin(&mut self, candidate_prev_hwnd: Option<isize>, own_hwnd: isize, now_ms: u64) {
        if !self.active {
            self.prev_hwnd = candidate_prev_hwnd.filter(|&h| h != 0 && h != own_hwnd);
            self.seen_own_foreground = false;
            self.started_at_ms = now_ms;
            self.active = true;
        }
    }

    pub fn end(&mut self, restore_focus: bool) -> Option<isize> {
        if !self.active {
            return None;
        }
        self.active = false;
        self.seen_own_foreground = false;
        let prev = self.prev_hwnd.take();
        if restore_focus {
            prev
        } else {
            None
        }
    }

    pub fn check_external_foreground(&mut self, is_own_foreground: bool, now_ms: u64) -> bool {
        if !self.active {
            return false;
        }
        if is_own_foreground {
            self.seen_own_foreground = true;
            return false;
        }
        let elapsed = now_ms.saturating_sub(self.started_at_ms);
        if self.seen_own_foreground || elapsed >= FOCUS_GRACE_MS {
            self.end(false);
            return true;
        }
        false
    }
}

/// Pure shell visibility / collapse / tab / Panic state (unit-testable without Tauri/Win32).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShellState {
    pub visible: bool,
    pub collapsed: bool,
    pub active_tab: String,
    /// Always `false` in Step 1 (real Meeting buffering arrives in Step 2).
    pub meeting_on: bool,
    pub panic_count: u64,
}

impl ShellState {
    pub fn new(active_tab: String) -> Self {
        let tab = if active_tab == "phone" {
            "phone".to_string()
        } else {
            "ai".to_string()
        };
        Self {
            visible: true,
            collapsed: false,
            active_tab: tab,
            meeting_on: false,
            panic_count: 0,
        }
    }

    pub fn hide(&mut self) {
        self.visible = false;
    }

    /// Restores visibility while preserving `collapsed` (pill or window).
    pub fn show(&mut self) -> bool {
        let was_hidden = !self.visible;
        self.visible = true;
        was_hidden
    }

    pub fn set_collapsed(&mut self, collapsed: bool) {
        self.collapsed = collapsed;
    }

    pub fn switch_tab(&mut self, tab: &str) -> String {
        self.active_tab = if tab == "phone" {
            "phone".to_string()
        } else {
            "ai".to_string()
        };
        self.active_tab.clone()
    }

    /// Single Panic state transition. Never sets `visible = true` — if Wally is already hidden,
    /// it stays hidden. Preserves `collapsed` so tray restore brings it back as pill or window.
    /// Resets `meeting_on` to `false` (Step 2 will also stop audio capture and wipe the buffer
    /// inside `trigger_panic`).
    pub fn on_panic(&mut self) -> (bool, bool) {
        let was_visible = self.visible;
        let was_collapsed = self.collapsed;
        self.visible = false;
        self.meeting_on = false;
        self.panic_count += 1;
        (was_visible, was_collapsed)
    }
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayDiag {
    pub protected: bool,
    pub affinity: u32,
    pub no_activate: bool,
    pub tool_window: bool,
    pub ex_transparent: bool,
    pub hit_running: bool,
    pub ignoring: bool,
    pub see_through_gap: bool,
    pub text_input_active: bool,
    pub visible: bool,
    pub collapsed: bool,
    pub active_tab: String,
    pub outer_size: [u32; 2],
    pub scale_factor: f64,
    pub error: String,
}

pub struct OverlayState {
    pub rects: Mutex<Vec<Rect>>,
    pub diag: Mutex<OverlayDiag>,
    pub text_input: Mutex<TextInputState>,
    pub shell: Mutex<ShellState>,
    pub ignore_geometry_until: Mutex<Instant>,
    pub needs_hit_reset: std::sync::atomic::AtomicBool,
    start_instant: Instant,
}

impl OverlayState {
    pub fn new(initial_tab: String) -> Self {
        Self {
            rects: Mutex::new(Vec::new()),
            diag: Mutex::new(OverlayDiag::default()),
            text_input: Mutex::new(TextInputState::default()),
            shell: Mutex::new(ShellState::new(initial_tab)),
            ignore_geometry_until: Mutex::new(Instant::now()),
            needs_hit_reset: std::sync::atomic::AtomicBool::new(false),
            start_instant: Instant::now(),
        }
    }

    pub fn now_ms(&self) -> u64 {
        self.start_instant.elapsed().as_millis() as u64
    }

    pub fn is_text_input_active(&self) -> bool {
        lock(&self.text_input).active
    }

    pub fn mark_programmatic_geometry(&self) {
        *lock(&self.ignore_geometry_until) = Instant::now() + GEOMETRY_GUARD;
    }

    pub fn is_geometry_guarded(&self) -> bool {
        Instant::now() < *lock(&self.ignore_geometry_until)
    }
}

/// Applies non-focus, skip-taskbar, no-Alt+Tab, always-on-top, and capture-exclusion flags.
/// Reads back real Windows state and NEVER claims hidden unless affinity == 17.
pub fn apply_flags(window: &WebviewWindow, state: &OverlayState) {
    let mut errors = Vec::new();
    let mut note = |what: &str, r: tauri::Result<()>| {
        if let Err(e) = r {
            errors.push(format!("{what}: {e}"));
        }
    };
    note("content protection", window.set_content_protected(true));
    note("non-focusable", window.set_focusable(false));
    note("skip taskbar", window.set_skip_taskbar(true));
    note("always on top", window.set_always_on_top(true));
    note("accept mouse", window.set_ignore_cursor_events(false));
    win32::harden(window, state.is_text_input_active(), &mut errors);

    lock(&state.diag).error = errors.join("; ");
    refresh_diag(window, state);
}

/// Reads back and verifies real Windows style flags into `state.diag`.
pub fn refresh_diag(window: &WebviewWindow, state: &OverlayState) {
    let outer_size = window
        .outer_size()
        .map(|s| [s.width, s.height])
        .unwrap_or([0, 0]);
    let scale_factor = window.scale_factor().unwrap_or(1.0);
    let text_active = state.is_text_input_active();
    let (visible, collapsed, active_tab) = {
        let sh = lock(&state.shell);
        (sh.visible, sh.collapsed, sh.active_tab.clone())
    };
    let style = win32::read_style(window);
    let mut d = lock(&state.diag);
    d.outer_size = outer_size;
    d.scale_factor = scale_factor;
    d.text_input_active = text_active;
    d.visible = visible;
    d.collapsed = collapsed;
    d.active_tab = active_tab;
    match style {
        Ok(s) => {
            d.affinity = s.affinity;
            d.protected = s.affinity == AFFINITY_EXCLUDE_FROM_CAPTURE;
            d.no_activate = s.no_activate;
            d.tool_window = s.tool_window;
            d.ex_transparent = s.ex_transparent;
            let mut warnings = Vec::new();
            if s.affinity != AFFINITY_EXCLUDE_FROM_CAPTURE {
                warnings.push(format!("capture affinity is {} (expected 17)", s.affinity));
            }
            if !s.tool_window {
                warnings.push("WS_EX_TOOLWINDOW missing".to_string());
            }
            if !text_active && !s.no_activate {
                warnings.push("WS_EX_NOACTIVATE missing".to_string());
            }
            if !warnings.is_empty() {
                d.error = warnings.join("; ");
            }
        }
        Err(e) => {
            d.protected = false;
            d.affinity = 0;
            if d.error.is_empty() {
                d.error = e;
            }
        }
    }
}

/// Shows Wally WITHOUT stealing keyboard focus, keeping `tao`'s internal `WindowFlags::VISIBLE`
/// in sync so `set_ignore_cursor_events` on mouse move NEVER re-hides the window!
pub fn show_no_activate(window: &WebviewWindow, state: &OverlayState) {
    let mut errors = Vec::new();
    // Ensure non-focusable (`MARKER_DONT_FOCUS`) is set BEFORE `window.show()` so tao uses
    // `ShowWindow(SW_SHOWNOACTIVATE)` AND updates `WindowFlags::VISIBLE = true`.
    if let Err(e) = window.set_content_protected(true) {
        errors.push(format!("content protection: {e}"));
    }
    if let Err(e) = window.set_focusable(false) {
        errors.push(format!("non-focusable: {e}"));
    }
    if let Err(e) = window.set_skip_taskbar(true) {
        errors.push(format!("skip taskbar: {e}"));
    }
    if let Err(e) = window.set_always_on_top(true) {
        errors.push(format!("always on top: {e}"));
    }
    win32::harden(window, false, &mut errors);
    if let Err(e) = window.show() {
        errors.push(format!("show: {e}"));
    }
    if let Err(e) = window.set_ignore_cursor_events(false) {
        errors.push(format!("accept mouse: {e}"));
    }
    win32::harden(window, false, &mut errors);
    win32::ensure_topmost_no_activate(window);
    state
        .needs_hit_reset
        .store(true, std::sync::atomic::Ordering::SeqCst);

    lock(&state.shell).show();
    lock(&state.diag).error = errors.join("; ");
    refresh_diag(window, state);
    let snap = lock(&state.diag).clone();
    let _ = window.emit("diag", snap);
}

fn default_position_for(window: &WebviewWindow, width_px: u32) -> (i32, i32) {
    let Ok(Some(monitor)) = window.primary_monitor() else {
        return (400, MARGIN_PX);
    };
    let area = monitor.work_area();
    let work_w = i32::try_from(area.size.width).unwrap_or(1366);
    let own_w = i32::try_from(width_px).unwrap_or(420);
    let x = area.position.x + (work_w - own_w - MARGIN_PX).max(0);
    let y = area.position.y + MARGIN_PX;
    (x, y)
}

pub fn apply_tab_geometry(window: &WebviewWindow, state: &OverlayState, geom: &WindowGeometry) {
    state.mark_programmatic_geometry();
    let _ = window.set_resizable(true);
    let _ = window.set_min_size(Some(LogicalSize::new(
        f64::from(MIN_WINDOW_W),
        f64::from(MIN_WINDOW_H),
    )));
    let w = geom.width.unwrap_or(420).max(MIN_WINDOW_W);
    let h = geom.height.unwrap_or(480).max(MIN_WINDOW_H);
    let _ = window.set_size(LogicalSize::new(f64::from(w), f64::from(h)));
    let scale = window.scale_factor().unwrap_or(1.0);
    let fallback_w = (f64::from(w) * scale).round() as u32;
    let (dx, dy) = default_position_for(window, fallback_w);
    let (x, y) = clamp_position_to_screen(window, geom.x, geom.y, dx, dy, fallback_w);
    let _ = window.set_position(PhysicalPosition::new(x, y));
    win32::reapply_window_styles(window, state.is_text_input_active());
    refresh_diag(window, state);
}

fn clamp_position_to_screen(
    window: &WebviewWindow,
    saved_x: Option<i32>,
    saved_y: Option<i32>,
    fallback_x: i32,
    fallback_y: i32,
    width_px: u32,
) -> (i32, i32) {
    let (Some(x), Some(y)) = (saved_x, saved_y) else {
        return (fallback_x, fallback_y);
    };
    let Ok(monitors) = window.available_monitors() else {
        return (x, y);
    };
    if monitors.is_empty() {
        return (x, y);
    }
    let w = i32::try_from(width_px).unwrap_or(370);
    let on_any = monitors.iter().any(|m| {
        let a = m.work_area();
        let left = a.position.x;
        let top = a.position.y;
        let right = left + i32::try_from(a.size.width).unwrap_or(1366);
        let bottom = top + i32::try_from(a.size.height).unwrap_or(768);
        x + w > left + 40 && x < right - 40 && y >= top - 10 && y < bottom - 40
    });
    if on_any {
        (x, y)
    } else {
        (fallback_x, fallback_y)
    }
}

pub fn apply_pill_geometry(
    window: &WebviewWindow,
    state: &OverlayState,
    px: Option<i32>,
    py: Option<i32>,
) {
    state.mark_programmatic_geometry();
    let _ = window.set_min_size(None::<LogicalSize<f64>>);
    let _ = window.set_resizable(false);
    let _ = window.set_size(LogicalSize::new(f64::from(PILL_W), f64::from(PILL_H)));
    let scale = window.scale_factor().unwrap_or(1.0);
    let fallback_w = (f64::from(PILL_W) * scale).round() as u32;
    let (dx, dy) = default_position_for(window, fallback_w);
    let _ = window.set_position(PhysicalPosition::new(px.unwrap_or(dx), py.unwrap_or(dy)));
    win32::reapply_window_styles(window, state.is_text_input_active());
    refresh_diag(window, state);
}

/// Switches between `"ai"` and `"phone"` tabs, saving the current tab's geometry and restoring
/// the target tab's saved geometry.
pub fn switch_tab(
    window: &WebviewWindow,
    state: &OverlayState,
    settings: &SettingsState,
    next_tab: &str,
) -> String {
    let target = if next_tab == "phone" { "phone" } else { "ai" };
    let (old_tab, was_collapsed) = {
        let mut sh = lock(&state.shell);
        let old = sh.active_tab.clone();
        sh.switch_tab(target);
        (old, sh.collapsed)
    };

    if old_tab != target && !was_collapsed {
        save_current_window_geometry(window, settings, &old_tab);
    }
    if old_tab == "phone" && target != "phone" {
        if let Some(phone) = window
            .app_handle()
            .try_state::<Arc<crate::phone::session::SessionManager>>()
        {
            phone.release_active_touch();
        }
    }

    let snap = settings.update_and_save(|s| {
        s.active_tab = target.to_string();
    });
    let saved = snap.unwrap_or_else(|_| settings.snapshot());

    if !was_collapsed {
        apply_tab_geometry(window, state, saved.window_for_tab(target));
    }
    let _ = window.emit(
        "shell_state",
        serde_json::json!({
            "activeTab": target,
            "collapsed": was_collapsed,
            "meetingOn": false,
        }),
    );
    target.to_string()
}

pub fn set_collapsed(
    window: &WebviewWindow,
    state: &OverlayState,
    settings: &SettingsState,
    collapse: bool,
) {
    // End text-input mode safely if collapsing while typing.
    if collapse && state.is_text_input_active() {
        end_text_input(window, state, false);
    }

    let (was_collapsed, active_tab) = {
        let mut sh = lock(&state.shell);
        let prev = sh.collapsed;
        sh.set_collapsed(collapse);
        (prev, sh.active_tab.clone())
    };

    if collapse && !was_collapsed {
        if let Some(phone) = window
            .app_handle()
            .try_state::<Arc<crate::phone::session::SessionManager>>()
        {
            phone.release_active_touch();
        }
        save_current_window_geometry(window, settings, &active_tab);
        let snap = settings.snapshot();
        apply_pill_geometry(window, state, snap.pill_position.x, snap.pill_position.y);
    } else if !collapse && was_collapsed {
        save_current_pill_position(window, settings);
        let snap = settings.snapshot();
        apply_tab_geometry(window, state, snap.window_for_tab(&active_tab));
    }

    // Re-apply and verify window flags after collapse/expand (never steals focus).
    let mut errors = Vec::new();
    let _ = window.set_content_protected(true);
    let _ = window.set_always_on_top(true);
    let _ = window.set_skip_taskbar(true);
    win32::harden(window, false, &mut errors);
    if !errors.is_empty() {
        lock(&state.diag).error = errors.join("; ");
    }
    refresh_diag(window, state);

    let _ = window.emit(
        "shell_state",
        serde_json::json!({
            "activeTab": active_tab,
            "collapsed": collapse,
            "meetingOn": false,
        }),
    );
}

pub fn hide_overlay(window: &WebviewWindow, state: &OverlayState) {
    if state.is_text_input_active() {
        end_text_input(window, state, false);
    }
    if let Some(phone) = window
        .app_handle()
        .try_state::<Arc<crate::phone::session::SessionManager>>()
    {
        phone.release_active_touch();
    }
    lock(&state.shell).hide();
    let _ = window.hide();
    refresh_diag(window, state);
}

pub fn restore_from_tray(app: &AppHandle) {
    let Some(window) = app.get_webview_window(OVERLAY_LABEL) else {
        return;
    };
    let state = app.state::<Arc<OverlayState>>();
    let settings = app.state::<Arc<SettingsState>>();
    let (collapsed, active_tab) = {
        let sh = lock(&state.shell);
        (sh.collapsed, sh.active_tab.clone())
    };
    let snap = settings.snapshot();
    // Always re-show and raise to topmost without stealing focus or restarting anything.
    // Never lock the user out if DWM dropped Z-order or visibility fell out of sync.
    if collapsed {
        apply_pill_geometry(
            &window,
            state.inner(),
            snap.pill_position.x,
            snap.pill_position.y,
        );
    } else {
        apply_tab_geometry(&window, state.inner(), snap.window_for_tab(&active_tab));
    }
    show_no_activate(&window, state.inner());
    let _ = window.emit(
        "shell_state",
        serde_json::json!({
            "activeTab": active_tab,
            "collapsed": collapsed,
            "meetingOn": lock(&state.shell).meeting_on,
        }),
    );
}

/// Applies `WDA_EXCLUDEFROMCAPTURE` and `WS_EX_TOOLWINDOW` to the Settings window while keeping
/// it focusable (`WS_EX_NOACTIVATE` and `WS_EX_TRANSPARENT` cleared) so keys/inputs work.
pub fn harden_settings_window(window: &WebviewWindow) {
    let _ = window.set_content_protected(true);
    let _ = window.set_focusable(true);
    let _ = window.set_skip_taskbar(true);
    let _ = window.set_ignore_cursor_events(false);
    win32::harden_focusable_tool_window(window);
}

pub fn toggle_settings_window(app: &AppHandle) {
    let Some(w) = app.get_webview_window(SETTINGS_LABEL) else {
        return;
    };
    let visible = w.is_visible().unwrap_or(false);
    let focused = w.is_focused().unwrap_or(false);
    if visible && focused {
        let _ = w.hide();
    } else {
        let _ = w.unminimize();
        harden_settings_window(&w);
        let _ = w.show();
        let _ = w.set_focus();
        if !visible {
            let _ = w.emit("settings_opened", serde_json::json!({}));
        }
    }
}

pub fn open_settings_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(SETTINGS_LABEL) {
        harden_settings_window(&w);
        let _ = w.show();
        let _ = w.set_focus();
        let _ = w.emit("settings_opened", serde_json::json!({}));
    }
}

pub fn hide_settings_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(SETTINGS_LABEL) {
        let _ = w.hide();
    }
}

/// Core Panic routine invoked directly by `trigger_panic` (the same function called by both the
/// Panic button and the `Ctrl+Alt+B` hotkey).
///
/// Atomically:
/// 1. Marks overlay hidden, keeps `collapsed` (pill vs window) for tray restore, resets `meeting_on`.
/// 2. Stops audio capture AND wipes the ring buffer directly inside this single function.
/// 3. Cancels any active AI request, discards partial answer & late results, clears Retry,
///    Held screenshot, Heard line, follow-up context, and collapses completed history.
/// 4. Immediately stops the phone session (non-blocking), blocks late video frames, clears
///    Freeze & Control, and never auto-reconnects.
pub fn panic_core(
    state: &OverlayState,
    ai: &crate::ai::AiController,
    audio: &crate::audio::loopback::AudioControl,
    phone: &crate::phone::session::SessionManager,
) -> (
    bool,
    bool,
    crate::ai::AiSnapshot,
    crate::phone::status::StatusSnapshot,
) {
    let (was_visible, was_collapsed) = lock(&state.shell).on_panic();
    audio.stop_and_wipe();
    let ai_snap = ai.panic_reset();
    let phone_snap = phone.panic_stop_async();
    (was_visible, was_collapsed, ai_snap, phone_snap)
}

/// Single Panic entry point called by the Panic button (top bar & pill) and `Ctrl+Alt+B`.
pub fn trigger_panic(app: &AppHandle) {
    let state = app.state::<Arc<OverlayState>>();
    let ai = app.state::<Arc<crate::ai::AiController>>();
    let audio = app.state::<Arc<crate::audio::loopback::AudioControl>>();
    let phone = app.state::<Arc<crate::phone::session::SessionManager>>();
    let (_was_visible, was_collapsed, ai_snap, phone_snap) =
        panic_core(state.inner(), ai.inner(), audio.inner(), phone.inner());

    // Close Settings immediately and discard any unsaved text inside it.
    if let Some(settings_win) = app.get_webview_window(SETTINGS_LABEL) {
        let _ = settings_win.emit("panic", serde_json::json!({}));
        let _ = settings_win.hide();
    }

    if let Some(window) = app.get_webview_window(OVERLAY_LABEL) {
        if state.is_text_input_active() {
            end_text_input(&window, state.inner(), true);
        } else {
            win32::set_focus_mode_styles(&window, false);
        }
        let _ = window.hide();
        refresh_diag(&window, state.inner());
        let _ = window.emit("meeting_status", audio.status());
        let _ = window.emit("ai_state", ai_snap);
        let _ = window.emit("phone_status", phone_snap);
        let _ = window.emit("phone_panic_clear", serde_json::json!({}));
        let _ = window.emit(
            "panic",
            serde_json::json!({
                "collapsed": was_collapsed,
            }),
        );
    }
}

fn save_current_window_geometry(window: &WebviewWindow, settings: &SettingsState, tab: &str) {
    let Ok(pos) = window.outer_position() else {
        return;
    };
    let Ok(size) = window.outer_size() else {
        return;
    };
    let scale = window.scale_factor().unwrap_or(1.0);
    let lw = (f64::from(size.width) / scale).round() as u32;
    let lh = (f64::from(size.height) / scale).round() as u32;
    let _ = settings.update_and_save(|s| {
        let g = s.window_for_tab_mut(tab);
        g.x = Some(pos.x);
        g.y = Some(pos.y);
        g.width = Some(lw);
        g.height = Some(lh);
    });
}

fn save_current_pill_position(window: &WebviewWindow, settings: &SettingsState) {
    let Ok(pos) = window.outer_position() else {
        return;
    };
    let _ = settings.update_and_save(|s| {
        s.pill_position.x = Some(pos.x);
        s.pill_position.y = Some(pos.y);
    });
}

pub fn begin_text_input(window: &WebviewWindow, state: &OverlayState) {
    let now_ms = state.now_ms();
    let (own_hwnd, fg_hwnd) = win32::foreground_and_self(window);
    {
        let mut ti = lock(&state.text_input);
        ti.begin(fg_hwnd, own_hwnd, now_ms);
    }
    win32::set_focus_mode_styles(window, true);
    refresh_diag(window, state);
}

pub fn end_text_input(window: &WebviewWindow, state: &OverlayState, restore_focus: bool) {
    let restore_target = {
        let mut ti = lock(&state.text_input);
        ti.end(restore_focus)
    };
    win32::set_focus_mode_styles(window, false);
    if let Some(prev) = restore_target {
        win32::restore_foreground(prev);
    }
    refresh_diag(window, state);
}

pub fn spawn_hit_test(
    app: AppHandle,
    window: WebviewWindow,
    state: Arc<OverlayState>,
    settings: Arc<SettingsState>,
    audio: Arc<crate::audio::loopback::AudioControl>,
) {
    let _ = thread::Builder::new()
        .name("wally-hit-test".to_string())
        .spawn(move || loop {
            let _ = catch_unwind(AssertUnwindSafe(|| {
                hit_loop(&app, &window, &state, &settings, &audio)
            }));
            let _ = window.set_ignore_cursor_events(false);
            win32::reapply_window_styles(&window, state.is_text_input_active());
            {
                let mut d = lock(&state.diag);
                d.hit_running = false;
                d.ignoring = false;
            }
            thread::sleep(Duration::from_millis(500));
        });
}

fn hit_loop(
    app: &AppHandle,
    window: &WebviewWindow,
    state: &OverlayState,
    settings: &SettingsState,
    audio: &crate::audio::loopback::AudioControl,
) {
    let mut interactive = true;
    let mut last_emit = Instant::now();
    let mut last_geom: Option<(PhysicalPosition<i32>, PhysicalSize<u32>)> = None;
    let mut dirty_since: Option<Instant> = None;
    let mono_start = Instant::now();
    let mut prev_wall = now_wall_ms();
    let mut prev_mono = 0u64;
    lock(&state.diag).hit_running = true;

    loop {
        let started = Instant::now();

        let cur_wall = now_wall_ms();
        let cur_mono = mono_start.elapsed().as_millis() as u64;
        if audio.handle_sleep_wake(prev_wall, prev_mono, cur_wall, cur_mono) {
            lock(&state.shell).meeting_on = false;
            let _ = window.emit("meeting_status", audio.status());
            let _ = window.emit(
                "notice",
                serde_json::json!({
                    "text": "Meeting turned off after sleep. Audio buffer wiped."
                }),
            );
            apply_flags(window, state);
            let snap = settings.snapshot();
            let _ = crate::hotkeys::register_hotkeys(app, &snap.panic_hotkey, &snap.show_hotkey);
        } else if crate::audio::loopback::detect_sleep_wake(
            prev_wall, prev_mono, cur_wall, cur_mono,
        ) {
            apply_flags(window, state);
            let snap = settings.snapshot();
            let _ = crate::hotkeys::register_hotkeys(app, &snap.panic_hotkey, &snap.show_hotkey);
        }
        prev_wall = cur_wall;
        prev_mono = cur_mono;

        let lost_focus_to_other = if state.is_text_input_active() {
            let is_own_fg = win32::is_own_window_foreground(window);
            lock(&state.text_input).check_external_foreground(is_own_fg, state.now_ms())
        } else {
            false
        };
        if lost_focus_to_other {
            win32::set_focus_mode_styles(window, false);
            let _ = window.emit("text_input_ended", serde_json::json!({ "restored": false }));
        }

        // Debounced save of manual drag/resize separately for AI, Phone, and collapsed pill.
        let (is_visible, is_collapsed, active_tab) = {
            let sh = lock(&state.shell);
            (sh.visible, sh.collapsed, sh.active_tab.clone())
        };
        if is_visible && !state.is_geometry_guarded() {
            if let (Ok(pos), Ok(size)) = (window.outer_position(), window.outer_size()) {
                let cur = (pos, size);
                if last_geom.is_some() && last_geom != Some(cur) {
                    dirty_since = Some(Instant::now());
                }
                last_geom = Some(cur);
                if let Some(since) = dirty_since {
                    if since.elapsed() >= SAVE_DEBOUNCE && !win32::left_button_down() {
                        dirty_since = None;
                        if is_collapsed {
                            save_current_pill_position(window, settings);
                        } else {
                            save_current_window_geometry(window, settings, &active_tab);
                        }
                    }
                }
            }
        } else {
            last_geom = None;
            dirty_since = None;
        }

        // Skip hit-test / style toggles while Wally is hidden so DWM and tao stay in sync.
        if !is_visible {
            last_geom = None;
            dirty_since = None;
            thread::sleep(Duration::from_millis(50));
            continue;
        }

        if state
            .needs_hit_reset
            .swap(false, std::sync::atomic::Ordering::SeqCst)
        {
            interactive = true;
            let _ = window.set_ignore_cursor_events(false);
            win32::ensure_topmost_no_activate(window);
        }

        let res = (|| -> Result<bool, String> {
            let rects = lock(&state.rects).clone();
            let cursor = window.cursor_position().map_err(|e| e.to_string())?;
            let origin = window.inner_position().map_err(|e| e.to_string())?;
            let rel = (
                cursor.x - f64::from(origin.x),
                cursor.y - f64::from(origin.y),
            );
            Ok(decide_interactive(
                &rects,
                rel,
                win32::left_button_down(),
                interactive,
            ))
        })();

        match res {
            Ok(want) => {
                if want != interactive && window.set_ignore_cursor_events(!want).is_ok() {
                    interactive = want;
                    win32::reapply_window_styles(window, state.is_text_input_active());
                    win32::ensure_topmost_no_activate(window);
                }
            }
            Err(_) => {
                if !interactive && window.set_ignore_cursor_events(false).is_ok() {
                    interactive = true;
                    win32::reapply_window_styles(window, state.is_text_input_active());
                    win32::ensure_topmost_no_activate(window);
                }
            }
        }

        {
            let rects = lock(&state.rects).clone();
            let outer = window
                .outer_size()
                .map(|s| [s.width, s.height])
                .unwrap_or([0, 0]);
            let gap = has_see_through_gap(&rects, f64::from(outer[0]), f64::from(outer[1]));
            let mut d = lock(&state.diag);
            d.ignoring = !interactive;
            d.see_through_gap = gap;
            d.outer_size = outer;
        }

        if last_emit.elapsed() >= DIAG_EVERY {
            last_emit = Instant::now();
            refresh_diag(window, state);
            let snap = lock(&state.diag).clone();
            let _ = window.emit("diag", snap);
        }

        thread::sleep(TICK.saturating_sub(started.elapsed()));
    }
}

#[cfg(windows)]
mod win32 {
    use tauri::WebviewWindow;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowDisplayAffinity, GetWindowLongPtrW, IsChild, IsWindow,
        SetForegroundWindow, SetWindowDisplayAffinity, SetWindowLongPtrW, SetWindowPos,
        GWL_EXSTYLE, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, WDA_EXCLUDEFROMCAPTURE,
        WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
    };

    pub struct StyleReport {
        pub affinity: u32,
        pub no_activate: bool,
        pub tool_window: bool,
        pub ex_transparent: bool,
    }

    pub fn left_button_down() -> bool {
        // SAFETY: GetAsyncKeyState has no preconditions; the high bit means "currently down".
        let state = unsafe { GetAsyncKeyState(i32::from(VK_LBUTTON.0)) };
        (state as u16 & 0x8000) != 0
    }

    fn apply_ex_styles(hwnd: HWND, text_input_active: bool) -> Result<(), String> {
        // SAFETY: `hwnd` is a live window handle owned by this process.
        unsafe {
            let current = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let wanted = if text_input_active {
                // Keep WS_EX_TOOLWINDOW so Wally stays out of Alt+Tab; skip WS_EX_NOACTIVATE only.
                (current | WS_EX_TOOLWINDOW.0 as isize) & !(WS_EX_NOACTIVATE.0 as isize)
            } else {
                current | WS_EX_TOOLWINDOW.0 as isize | WS_EX_NOACTIVATE.0 as isize
            };
            if wanted != current {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, wanted);
            }
            let mut affinity = 0u32;
            if GetWindowDisplayAffinity(hwnd, &mut affinity).is_ok()
                && affinity != WDA_EXCLUDEFROMCAPTURE.0
            {
                SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE)
                    .map_err(|e| format!("display affinity: {e}"))?;
            }
        }
        Ok(())
    }

    pub fn harden(window: &WebviewWindow, text_input_active: bool, errors: &mut Vec<String>) {
        let Ok(hwnd) = window.hwnd() else {
            errors.push("could not get window handle".to_string());
            return;
        };
        if let Err(e) = apply_ex_styles(hwnd, text_input_active) {
            errors.push(e);
        }
    }

    pub fn ensure_topmost_no_activate(window: &WebviewWindow) {
        let w = window.clone();
        let _ = window.run_on_main_thread(move || {
            let Ok(hwnd) = w.hwnd() else { return };
            // SAFETY: `hwnd` is a live window handle owned by this process.
            unsafe {
                let _ = SetWindowPos(
                    hwnd,
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
        });
    }

    pub fn reapply_window_styles(window: &WebviewWindow, text_input_active: bool) {
        let w = window.clone();
        let _ = window.run_on_main_thread(move || {
            let Ok(hwnd) = w.hwnd() else { return };
            let _ = apply_ex_styles(hwnd, text_input_active);
        });
    }

    pub fn set_focus_mode_styles(window: &WebviewWindow, text_input_active: bool) {
        let w = window.clone();
        let _ = window.run_on_main_thread(move || {
            let Ok(hwnd) = w.hwnd() else { return };
            let _ = apply_ex_styles(hwnd, text_input_active);
            if text_input_active {
                // SAFETY: `hwnd` is our own live window and the user just clicked inside it.
                unsafe {
                    let _ = SetForegroundWindow(hwnd);
                }
            }
        });
    }

    pub fn foreground_and_self(window: &WebviewWindow) -> (isize, Option<isize>) {
        let own = window.hwnd().map(|h| h.0 as isize).unwrap_or(0);
        // SAFETY: GetForegroundWindow has no preconditions.
        let fg = unsafe { GetForegroundWindow().0 as isize };
        let candidate = if fg != 0 && fg != own {
            let is_own_child = window
                .hwnd()
                .map(|own_h| unsafe { IsChild(own_h, HWND(fg as *mut _)).as_bool() })
                .unwrap_or(false);
            if is_own_child {
                None
            } else {
                Some(fg)
            }
        } else {
            None
        };
        (own, candidate)
    }

    pub fn is_own_window_foreground(window: &WebviewWindow) -> bool {
        let Ok(own) = window.hwnd() else {
            return false;
        };
        // SAFETY: `own` is a live window handle owned by this process.
        unsafe {
            let fg = GetForegroundWindow();
            if fg.0.is_null() {
                return false;
            }
            fg == own || IsChild(own, fg).as_bool()
        }
    }

    pub fn restore_foreground(target_raw: isize) {
        if target_raw == 0 {
            return;
        }
        let target = HWND(target_raw as *mut _);
        // SAFETY: We verify `IsWindow` before calling `SetForegroundWindow`.
        unsafe {
            if IsWindow(Some(target)).as_bool() {
                let _ = SetForegroundWindow(target);
            }
        }
    }

    pub fn harden_focusable_tool_window(window: &WebviewWindow) {
        let Ok(hwnd) = window.hwnd() else {
            return;
        };
        // SAFETY: `hwnd` is a live window handle owned by this process.
        unsafe {
            let current = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let wanted = (current | WS_EX_TOOLWINDOW.0 as isize)
                & !(WS_EX_NOACTIVATE.0 as isize | WS_EX_TRANSPARENT.0 as isize);
            if wanted != current {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, wanted);
            }
            let mut affinity = 0u32;
            if GetWindowDisplayAffinity(hwnd, &mut affinity).is_ok()
                && affinity != WDA_EXCLUDEFROMCAPTURE.0
            {
                let _ = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
            }
        }
    }

    pub fn read_style(window: &WebviewWindow) -> Result<StyleReport, String> {
        let hwnd = window.hwnd().map_err(|e| e.to_string())?;
        let mut affinity = 0u32;
        // SAFETY: `hwnd` is a live window handle owned by this process.
        let ex_style = unsafe {
            GetWindowDisplayAffinity(hwnd, &mut affinity).map_err(|e| e.to_string())?;
            GetWindowLongPtrW(hwnd, GWL_EXSTYLE)
        };
        Ok(StyleReport {
            affinity,
            no_activate: ex_style & WS_EX_NOACTIVATE.0 as isize != 0,
            tool_window: ex_style & WS_EX_TOOLWINDOW.0 as isize != 0,
            ex_transparent: ex_style & WS_EX_TRANSPARENT.0 as isize != 0,
        })
    }
}

#[cfg(not(windows))]
mod win32 {
    use tauri::WebviewWindow;

    pub struct StyleReport {
        pub affinity: u32,
        pub no_activate: bool,
        pub tool_window: bool,
        pub ex_transparent: bool,
    }

    pub fn left_button_down() -> bool {
        false
    }
    pub fn harden(_: &WebviewWindow, _: bool, _: &mut Vec<String>) {}
    pub fn ensure_topmost_no_activate(_: &WebviewWindow) {}
    pub fn reapply_window_styles(_: &WebviewWindow, _: bool) {}
    pub fn set_focus_mode_styles(_: &WebviewWindow, _: bool) {}
    pub fn foreground_and_self(_: &WebviewWindow) -> (isize, Option<isize>) {
        (0, None)
    }
    pub fn is_own_window_foreground(_: &WebviewWindow) -> bool {
        false
    }
    pub fn restore_foreground(_: isize) {}
    pub fn harden_focusable_tool_window(_: &WebviewWindow) {}
    pub fn read_style(_: &WebviewWindow) -> Result<StyleReport, String> {
        Err("Windows only".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn begin_saves_external_window_and_end_restore_returns_it() {
        let mut st = TextInputState::default();
        st.begin(Some(42), 10, 100);
        assert!(st.active);
        assert_eq!(st.prev_hwnd, Some(42));
        st.begin(Some(99), 10, 200);
        assert_eq!(st.prev_hwnd, Some(42));
        assert_eq!(st.end(true), Some(42));
        assert!(!st.active);
        assert_eq!(st.prev_hwnd, None);
    }

    #[test]
    fn begin_ignores_null_or_self_handle() {
        let mut st = TextInputState::default();
        st.begin(Some(10), 10, 100);
        assert_eq!(st.prev_hwnd, None);
        st.end(false);
        st.begin(Some(0), 10, 100);
        assert_eq!(st.prev_hwnd, None);
    }

    #[test]
    fn end_without_restore_clears_handle_and_leaves_focus_alone() {
        let mut st = TextInputState::default();
        st.begin(Some(42), 10, 100);
        assert_eq!(st.end(false), None);
        assert!(!st.active);
        assert_eq!(st.prev_hwnd, None);
    }

    #[test]
    fn clicking_another_window_ends_mode_without_restoring_focus() {
        let mut st = TextInputState::default();
        st.begin(Some(42), 10, 100);
        assert!(!st.check_external_foreground(false, 200));
        assert!(st.active);
        assert!(!st.check_external_foreground(true, 250));
        assert!(st.seen_own_foreground);
        assert!(st.check_external_foreground(false, 280));
        assert!(!st.active);
        assert_eq!(st.prev_hwnd, None);
    }

    #[test]
    fn grace_timeout_ends_mode_if_wally_never_became_foreground() {
        let mut st = TextInputState::default();
        st.begin(Some(42), 10, 100);
        assert!(!st.check_external_foreground(false, 100 + FOCUS_GRACE_MS - 1));
        assert!(st.active);
        assert!(st.check_external_foreground(false, 100 + FOCUS_GRACE_MS));
        assert!(!st.active);
        assert_eq!(st.prev_hwnd, None);
    }

    #[test]
    fn panic_preserves_collapsed_state_and_never_shows_hidden_window() {
        let mut sh = ShellState::new("ai".to_string());
        assert!(sh.visible);
        assert!(!sh.collapsed);
        sh.set_collapsed(true);

        // Panic while visible & collapsed.
        let (was_vis, was_col) = sh.on_panic();
        assert!(was_vis);
        assert!(was_col);
        assert!(!sh.visible);
        assert!(sh.collapsed);
        assert!(!sh.meeting_on);

        // Panic again while already hidden must keep visible == false.
        let (was_vis_2, was_col_2) = sh.on_panic();
        assert!(!was_vis_2);
        assert!(was_col_2);
        assert!(!sh.visible);
        assert!(sh.collapsed);

        // Restore from tray brings it back in collapsed pill state.
        assert!(sh.show());
        assert!(sh.visible);
        assert!(sh.collapsed);
    }

    #[test]
    fn panic_while_expanded_restores_expanded_and_meeting_stays_off() {
        let mut sh = ShellState::new("phone".to_string());
        assert_eq!(sh.active_tab, "phone");
        sh.on_panic();
        assert!(!sh.visible);
        assert!(!sh.collapsed);
        assert!(!sh.meeting_on);
        sh.show();
        assert!(sh.visible);
        assert!(!sh.collapsed);
        assert_eq!(sh.active_tab, "phone");
    }

    #[test]
    fn panic_core_wipes_audio_buffer_and_stops_capture() {
        let ov = OverlayState::new("ai".to_string());
        let ai = crate::ai::AiController::new(Arc::new(crate::keystore::FakeKeyStore::default()));
        let audio = crate::audio::loopback::AudioControl::new(15);

        // Turn Meeting on and buffer real non-zero audio samples.
        let epoch = audio.enable();
        lock(&ov.shell).meeting_on = true;
        audio.push_if_active(epoch, &[2500i16; 8_000]).unwrap();
        assert!(audio.is_enabled());
        assert_eq!(audio.snapshot().len(), 8_000);

        // Start a Listen request and set Heard line.
        let (h, _) = ai.start_listen(true).unwrap();
        ai.try_set_heard(&h, "secret spoken question".to_string());

        // Call the EXACT Panic core function used by the Panic button and Ctrl+Alt+B hotkey.
        let phone = crate::phone::session::SessionManager::default();
        let (was_visible, _was_collapsed, ai_snap, _phone_snap) =
            panic_core(&ov, &ai, &audio, &phone);
        assert!(was_visible);
        assert!(!lock(&ov.shell).visible);
        assert!(!lock(&ov.shell).meeting_on);
        assert!(!audio.is_enabled());
        assert!(audio.snapshot().is_empty());
        assert!(ai_snap.current_heard.is_none());
        assert!(!ai_snap.can_retry);
        // Any late audio write from the old epoch is rejected.
        assert!(audio.push_if_active(epoch, &[999i16; 100]).is_none());
        assert!(audio.snapshot().is_empty());
    }

    #[test]
    fn panic_core_stops_phone_blocks_late_frames_and_allows_restart() {
        let ov = OverlayState::new("phone".to_string());
        let ai = crate::ai::AiController::new(Arc::new(crate::keystore::FakeKeyStore::default()));
        let audio = crate::audio::loopback::AudioControl::new(15);
        let phone = crate::phone::session::SessionManager::default();

        // Start a phone session and turn Freeze on.
        let g1 = phone.begin_test_session();
        assert!(phone.is_running());
        assert!(phone.should_emit_frame(g1));
        assert!(phone.toggle_freeze());
        assert!(phone.is_frozen());

        // Trigger the exact Panic routine used by button & Ctrl+Alt+B.
        let (_was_visible, _was_collapsed, _ai_snap, phone_snap) =
            panic_core(&ov, &ai, &audio, &phone);

        // Phone must be disconnected, unfrozen, control off, and late frames strictly rejected.
        assert!(!phone.is_running());
        assert!(!phone.is_frozen());
        assert!(!phone.is_control_on());
        assert!(!phone_snap.running);
        assert!(!phone_snap.frozen);
        assert!(!phone_snap.control_on);
        assert!(!phone.should_emit_frame(g1));

        // Start still works cleanly afterwards with a brand new generation.
        let g2 = phone.begin_test_session();
        assert!(g2 > g1);
        assert!(phone.is_running());
        assert!(!phone.should_emit_frame(g1));
        assert!(phone.should_emit_frame(g2));
    }
}
