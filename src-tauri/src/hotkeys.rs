//! Global hotkeys for Wally (`Ctrl+Alt+B` Panic and `Ctrl+Alt+I` Show are registered by default).
//! Adapted from `reference/sally/src-tauri/src/hotkeys.rs` and `reference/tally/src-tauri/src/hotkeys.rs`.

use std::collections::HashMap;
use std::str::FromStr;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutEvent, ShortcutState};

pub const DEFAULT_PANIC_HOTKEY: &str = "Ctrl+Alt+B";
pub const DEFAULT_SHOW_HOTKEY: &str = "Ctrl+Alt+I";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HotkeyAction {
    Panic,
    Show,
}

impl HotkeyAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::Panic => "Panic",
            Self::Show => "Show",
        }
    }
}

/// Normalizes user-facing combos (including `=`, `-`, `,`, `.`) for `Shortcut::from_str`.
pub fn normalize_combo(combo: &str) -> String {
    combo
        .split('+')
        .map(|part| match part.trim() {
            "," => "Comma".to_string(),
            "." => "Period".to_string(),
            "=" => "Equal".to_string(),
            "-" => "Minus".to_string(),
            "Win" | "Meta" | "Cmd" => "Super".to_string(),
            "Ctrl" => "Control".to_string(),
            other => other.to_string(),
        })
        .collect::<Vec<_>>()
        .join("+")
}

#[derive(Default)]
pub struct HotkeyState {
    pub shortcut_map: Mutex<HashMap<Shortcut, HotkeyAction>>,
    pub warning: Mutex<Option<String>>,
}

impl HotkeyState {
    pub fn current_warning(&self) -> Option<String> {
        self.warning
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
}

/// Registers the default Panic (`Ctrl+Alt+B`) and Show (`Ctrl+Alt+I`) hotkeys.
/// Records a user-visible warning if Windows refuses to register either combo.
pub fn register_hotkeys(app: &AppHandle, panic_combo: &str, show_combo: &str) -> Option<String> {
    let state = app.state::<Arc<HotkeyState>>();
    let gs = app.global_shortcut();
    let _ = gs.unregister_all();

    let mut map = HashMap::new();
    let mut warnings = Vec::new();

    for (action, combo, fallback_hint) in [
        (
            HotkeyAction::Panic,
            panic_combo,
            "Use the Panic button instead.",
        ),
        (HotkeyAction::Show, show_combo, "Use the tray icon instead."),
    ] {
        let normalized = normalize_combo(combo);
        match Shortcut::from_str(&normalized) {
            Ok(shortcut) => {
                if gs.register(shortcut).is_ok() {
                    map.insert(shortcut, action);
                } else {
                    warnings.push(format!(
                        "{} hotkey {combo} is taken by another app. {fallback_hint}",
                        action.label()
                    ));
                }
            }
            Err(_) => {
                warnings.push(format!(
                    "{} hotkey {combo} could not be understood. {fallback_hint}",
                    action.label()
                ));
            }
        }
    }

    let warning = if warnings.is_empty() {
        None
    } else {
        Some(warnings.join(" "))
    };

    *state.shortcut_map.lock().unwrap_or_else(|e| e.into_inner()) = map;
    *state.warning.lock().unwrap_or_else(|e| e.into_inner()) = warning.clone();
    warning
}

/// Kept as a thin wrapper for registering both default hotkeys.
pub fn register_panic(app: &AppHandle, combo: &str) -> Option<String> {
    register_hotkeys(app, combo, DEFAULT_SHOW_HOTKEY)
}

pub fn lookup_action(
    app: &AppHandle,
    shortcut: &Shortcut,
    event: &ShortcutEvent,
) -> Option<HotkeyAction> {
    if event.state != ShortcutState::Pressed {
        return None;
    }
    let state = app.state::<Arc<HotkeyState>>();
    let action = state
        .shortcut_map
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(shortcut)
        .copied();
    action
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_panic_and_show_hotkeys_parse() {
        let norm_panic = normalize_combo(DEFAULT_PANIC_HOTKEY);
        assert_eq!(norm_panic, "Control+Alt+B");
        assert!(Shortcut::from_str(&norm_panic).is_ok());

        let norm_show = normalize_combo(DEFAULT_SHOW_HOTKEY);
        assert_eq!(norm_show, "Control+Alt+I");
        assert!(Shortcut::from_str(&norm_show).is_ok());
    }

    #[test]
    fn normalize_maps_punctuation_and_modifiers() {
        assert_eq!(normalize_combo("Ctrl+Alt+="), "Control+Alt+Equal");
        assert_eq!(normalize_combo("Ctrl+Alt+-"), "Control+Alt+Minus");
        assert_eq!(normalize_combo("Ctrl+Alt+."), "Control+Alt+Period");
        assert_eq!(normalize_combo("Win+Alt+B"), "Super+Alt+B");
    }
}
