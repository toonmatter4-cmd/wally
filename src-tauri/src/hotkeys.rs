//! Global hotkeys for Step 1 (only Panic `Ctrl+Alt+B` is registered by default).
//! Adapted from `reference/sally/src-tauri/src/hotkeys.rs` and `reference/tally/src-tauri/src/hotkeys.rs`.

use std::collections::HashMap;
use std::str::FromStr;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutEvent, ShortcutState};

pub const DEFAULT_PANIC_HOTKEY: &str = "Ctrl+Alt+B";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HotkeyAction {
    Panic,
}

impl HotkeyAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::Panic => "Panic",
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

/// Registers the Panic hotkey (`Ctrl+Alt+B` by default). Records a user-visible warning if
/// Windows refuses to register it (for example, when another app already uses that combo).
pub fn register_panic(app: &AppHandle, combo: &str) -> Option<String> {
    let state = app.state::<Arc<HotkeyState>>();
    let gs = app.global_shortcut();
    let _ = gs.unregister_all();

    let mut map = HashMap::new();
    let normalized = normalize_combo(combo);
    let warning = match Shortcut::from_str(&normalized) {
        Ok(shortcut) => match gs.register(shortcut) {
            Ok(()) => {
                map.insert(shortcut, HotkeyAction::Panic);
                None
            }
            Err(_) => Some(format!(
                "Panic hotkey {combo} is taken by another app. Use the Panic button instead."
            )),
        },
        Err(_) => Some(format!(
            "Panic hotkey {combo} could not be understood. Use the Panic button instead."
        )),
    };

    *state.shortcut_map.lock().unwrap_or_else(|e| e.into_inner()) = map;
    *state.warning.lock().unwrap_or_else(|e| e.into_inner()) = warning.clone();
    warning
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
    fn default_panic_hotkey_parses() {
        let norm = normalize_combo(DEFAULT_PANIC_HOTKEY);
        assert_eq!(norm, "Control+Alt+B");
        assert!(Shortcut::from_str(&norm).is_ok());
    }

    #[test]
    fn normalize_maps_punctuation_and_modifiers() {
        assert_eq!(normalize_combo("Ctrl+Alt+="), "Control+Alt+Equal");
        assert_eq!(normalize_combo("Ctrl+Alt+-"), "Control+Alt+Minus");
        assert_eq!(normalize_combo("Ctrl+Alt+."), "Control+Alt+Period");
        assert_eq!(normalize_combo("Win+Alt+B"), "Super+Alt+B");
    }
}
