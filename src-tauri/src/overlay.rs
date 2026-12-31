//! Overlay window management for Step 0 prototype.
//!
//! Sets `WDA_EXCLUDEFROMCAPTURE`, `WS_EX_TOOLWINDOW` (no taskbar / Alt+Tab), `WS_EX_NOACTIVATE`
//! (never takes focus), and always-on-top. Runs the supervised click-through loop adapted from
//! Tally and Sally, and re-applies window styles after every click-through toggle.
//!
//! While the test text box holds focus, `WS_EX_NOACTIVATE` is temporarily cleared so the user can
//! type, while `WS_EX_TOOLWINDOW` is STILL re-applied after every click-through toggle so Wally
//! stays out of Alt+Tab. Pressing Enter or Esc returns focus to the previous app; clicking another
//! window leaves focus there and only turns `WS_EX_NOACTIVATE` back on.

use crate::hit_test::{decide_interactive, has_see_through_gap, Rect};
use serde::Serialize;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};
use tauri::{Emitter, PhysicalPosition, WebviewWindow};

const TICK: Duration = Duration::from_millis(25);
const DIAG_EVERY: Duration = Duration::from_millis(200);
const MARGIN_PX: i32 = 24;
const AFFINITY_EXCLUDE_FROM_CAPTURE: u32 = 17;
/// Wait briefly after `begin_text_input` before treating a different foreground window as a click
/// away, giving Windows time to complete `SetForegroundWindow`.
const FOCUS_GRACE_MS: u64 = 350;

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
    /// Starts text-input mode. Saves `candidate_prev_hwnd` only when transitioning from inactive
    /// and the handle is valid and not Wally itself.
    pub fn begin(&mut self, candidate_prev_hwnd: Option<isize>, own_hwnd: isize, now_ms: u64) {
        if !self.active {
            self.prev_hwnd = candidate_prev_hwnd.filter(|&h| h != 0 && h != own_hwnd);
            self.seen_own_foreground = false;
            self.started_at_ms = now_ms;
            self.active = true;
        }
    }

    /// Ends text-input mode. Returns the saved previous window handle only when `restore_focus` is
    /// true (Enter or Esc). Clicking another window passes `false`, clearing the handle and
    /// leaving focus where the user clicked.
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

    /// Called by the 25 ms hit-test loop while text-input mode may be active.
    /// Returns `true` when another window took foreground and Wally should silently turn
    /// `WS_EX_NOACTIVATE` back on without restoring focus to the previous app.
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
    pub outer_size: [u32; 2],
    pub scale_factor: f64,
    pub error: String,
}

pub struct OverlayState {
    pub rects: Mutex<Vec<Rect>>,
    pub diag: Mutex<OverlayDiag>,
    pub text_input: Mutex<TextInputState>,
    start_instant: Instant,
}

impl Default for OverlayState {
    fn default() -> Self {
        Self {
            rects: Mutex::new(Vec::new()),
            diag: Mutex::new(OverlayDiag::default()),
            text_input: Mutex::new(TextInputState::default()),
            start_instant: Instant::now(),
        }
    }
}

impl OverlayState {
    pub fn now_ms(&self) -> u64 {
        self.start_instant.elapsed().as_millis() as u64
    }

    pub fn is_text_input_active(&self) -> bool {
        lock(&self.text_input).active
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

pub fn refresh_diag(window: &WebviewWindow, state: &OverlayState) {
    let outer_size = window
        .outer_size()
        .map(|s| [s.width, s.height])
        .unwrap_or([0, 0]);
    let scale_factor = window.scale_factor().unwrap_or(1.0);
    let text_active = state.is_text_input_active();
    let style = win32::read_style(window);
    let mut d = lock(&state.diag);
    d.outer_size = outer_size;
    d.scale_factor = scale_factor;
    d.text_input_active = text_active;
    match style {
        Ok(s) => {
            d.affinity = s.affinity;
            d.protected = s.affinity == AFFINITY_EXCLUDE_FROM_CAPTURE;
            d.no_activate = s.no_activate;
            d.tool_window = s.tool_window;
            d.ex_transparent = s.ex_transparent;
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

pub fn place_top_right(window: &WebviewWindow) {
    let Ok(Some(monitor)) = window.primary_monitor() else {
        return;
    };
    let Ok(size) = window.outer_size() else {
        return;
    };
    let area = monitor.work_area();
    let width = i32::try_from(area.size.width).unwrap_or(i32::MAX);
    let own = i32::try_from(size.width).unwrap_or(0);
    let x = area.position.x + width - own - MARGIN_PX;
    let y = area.position.y + MARGIN_PX;
    let _ = window.set_position(PhysicalPosition::new(x, y));
}

/// Enters text-input focus mode: saves the current foreground window (if not Wally), clears
/// `WS_EX_NOACTIVATE` while keeping `WS_EX_TOOLWINDOW` and `WDA_EXCLUDEFROMCAPTURE`, and activates
/// Wally so the test text box can receive keyboard input.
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

/// Leaves text-input focus mode: re-enables `WS_EX_NOACTIVATE` while keeping `WS_EX_TOOLWINDOW` and
/// `WDA_EXCLUDEFROMCAPTURE`. Only returns focus to the previously active app when `restore_focus`
/// is true (Enter or Esc). When the user clicked another window, pass `false` so focus stays
/// where they clicked.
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

pub fn spawn_hit_test(window: WebviewWindow, state: Arc<OverlayState>) {
    let _ = thread::Builder::new()
        .name("wally-hit-test".to_string())
        .spawn(move || loop {
            let _ = catch_unwind(AssertUnwindSafe(|| hit_loop(&window, &state)));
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

fn hit_loop(window: &WebviewWindow, state: &OverlayState) {
    let mut interactive = true;
    let mut last_emit = Instant::now();
    lock(&state.diag).hit_running = true;

    loop {
        let started = Instant::now();

        // If the user clicked another window while typing in the test box, turn WS_EX_NOACTIVATE
        // back on and leave focus on the window they clicked.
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
                    // Re-apply WS_EX_TOOLWINDOW always; re-apply WS_EX_NOACTIVATE unless the
                    // test text box currently holds focus.
                    win32::reapply_window_styles(window, state.is_text_input_active());
                }
            }
            Err(_) => {
                if !interactive && window.set_ignore_cursor_events(false).is_ok() {
                    interactive = true;
                    win32::reapply_window_styles(window, state.is_text_input_active());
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
        SetForegroundWindow, SetWindowDisplayAffinity, SetWindowLongPtrW, GWL_EXSTYLE,
        WDA_EXCLUDEFROMCAPTURE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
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

    /// Re-applies `WS_EX_TOOLWINDOW` (always) and `WS_EX_NOACTIVATE` (only when the test text box
    /// is not active) on the UI thread after `tao`'s `set_ignore_cursor_events`, because `tao`
    /// overwrites `GWL_EXSTYLE` from scratch on every click-through toggle.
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
            // Ignore child WebView2 windows owned by our own overlay window.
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
    pub fn reapply_window_styles(_: &WebviewWindow, _: bool) {}
    pub fn set_focus_mode_styles(_: &WebviewWindow, _: bool) {}
    pub fn foreground_and_self(_: &WebviewWindow) -> (isize, Option<isize>) {
        (0, None)
    }
    pub fn is_own_window_foreground(_: &WebviewWindow) -> bool {
        false
    }
    pub fn restore_foreground(_: isize) {}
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
        // Repeated begin while already active keeps original previous window.
        st.begin(Some(99), 10, 200);
        assert_eq!(st.prev_hwnd, Some(42));
        // Enter / Esc restores previous window.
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
        // Inside grace window before Wally becomes foreground: do not cancel yet.
        assert!(!st.check_external_foreground(false, 200));
        assert!(st.active);
        // Wally acquires foreground.
        assert!(!st.check_external_foreground(true, 250));
        assert!(st.seen_own_foreground);
        // User clicks another window: exits text-input mode and discards prev_hwnd.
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
}
