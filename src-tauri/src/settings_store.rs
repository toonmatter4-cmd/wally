//! Non-secret settings persistence (`wally-settings.json`) with atomic write and safe fallback.
//! Ported from `reference/sally/src-tauri/src/settings_store.rs`.
//! Never stores API keys, pairing codes, audio, images, transcripts, questions, or answers.

use crate::audio::loopback::{DEFAULT_BUFFER_SECS, MAX_BUFFER_SECS, MIN_BUFFER_SECS};
use crate::hotkeys::DEFAULT_PANIC_HOTKEY;
use crate::profiles::{default_profiles, sanitize_profiles, Profile};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub const MIN_WINDOW_W: u32 = 370;
pub const MAX_WINDOW_W: u32 = 1920;
pub const MIN_WINDOW_H: u32 = 340;
pub const MAX_WINDOW_H: u32 = 1440;
pub const DEFAULT_AI_W: u32 = 420;
pub const DEFAULT_AI_H: u32 = 480;
pub const DEFAULT_PHONE_W: u32 = 380;
pub const DEFAULT_PHONE_H: u32 = 560;

pub const PILL_W: u32 = 240;
pub const PILL_H: u32 = 42;

pub const MIN_OPACITY_PERCENT: u32 = 20;
pub const MAX_OPACITY_PERCENT: u32 = 100;
pub const DEFAULT_OPACITY_PERCENT: u32 = 88;

pub const MIN_TEXT_SIZE_PERCENT: u32 = 85;
pub const MAX_TEXT_SIZE_PERCENT: u32 = 135;
pub const DEFAULT_TEXT_SIZE_PERCENT: u32 = 100;

pub const AI_DEFAULT_BUTTONS: [&str; 5] = ["meeting", "listen", "see", "seePhone", "retry"];
pub const AI_ALLOWED_BUTTONS: [&str; 7] = [
    "meeting",
    "listen",
    "see",
    "seePhone",
    "retry",
    "clearHistory",
    "newTopic",
];
pub const PHONE_DEFAULT_BUTTONS: [&str; 5] = [
    "startStop",
    "freeze",
    "scrollUp",
    "scrollDown",
    "controlPhone",
];
pub const PHONE_ALLOWED_BUTTONS: [&str; 9] = [
    "startStop",
    "freeze",
    "scrollUp",
    "scrollDown",
    "controlPhone",
    "fastClear",
    "scrollLeft",
    "scrollRight",
    "seePhone",
];

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WindowGeometry {
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

impl WindowGeometry {
    pub fn clamp(&mut self) {
        self.width = self.width.map(|w| w.clamp(MIN_WINDOW_W, MAX_WINDOW_W));
        self.height = self.height.map(|h| h.clamp(MIN_WINDOW_H, MAX_WINDOW_H));
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Point {
    pub x: Option<i32>,
    pub y: Option<i32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LookSettings {
    /// `"seethrough"` (default) or `"solid"` (100% opaque background).
    pub mode: String,
    /// Applies to `"seethrough"` mode (`20..=100`).
    pub opacity_percent: u32,
    /// UI text scale (`85..=135`).
    pub text_size_percent: u32,
}

impl Default for LookSettings {
    fn default() -> Self {
        Self {
            mode: "seethrough".to_string(),
            opacity_percent: DEFAULT_OPACITY_PERCENT,
            text_size_percent: DEFAULT_TEXT_SIZE_PERCENT,
        }
    }
}

impl LookSettings {
    pub fn sanitize(&mut self) {
        if !matches!(self.mode.as_str(), "seethrough" | "solid") {
            self.mode = "seethrough".to_string();
        }
        self.opacity_percent = self
            .opacity_percent
            .clamp(MIN_OPACITY_PERCENT, MAX_OPACITY_PERCENT);
        self.text_size_percent = self
            .text_size_percent
            .clamp(MIN_TEXT_SIZE_PERCENT, MAX_TEXT_SIZE_PERCENT);
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SideBarSettings {
    /// `"left"` or `"right"` (default).
    pub side: String,
    pub ai_buttons: Vec<String>,
    pub phone_buttons: Vec<String>,
}

impl Default for SideBarSettings {
    fn default() -> Self {
        Self {
            side: "right".to_string(),
            ai_buttons: AI_DEFAULT_BUTTONS
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
            phone_buttons: PHONE_DEFAULT_BUTTONS
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
        }
    }
}

fn sanitize_button_list(list: &mut Vec<String>, allowed: &[&str], defaults: &[&str]) {
    let mut cleaned = Vec::new();
    for item in list.iter() {
        if allowed.contains(&item.as_str()) && !cleaned.contains(item) {
            cleaned.push(item.clone());
        }
    }
    if cleaned.is_empty() {
        cleaned = defaults.iter().map(|s| (*s).to_string()).collect();
    }
    *list = cleaned;
}

impl SideBarSettings {
    pub fn sanitize(&mut self) {
        if !matches!(self.side.as_str(), "left" | "right") {
            self.side = "right".to_string();
        }
        sanitize_button_list(
            &mut self.ai_buttons,
            &AI_ALLOWED_BUTTONS,
            &AI_DEFAULT_BUTTONS,
        );
        sanitize_button_list(
            &mut self.phone_buttons,
            &PHONE_ALLOWED_BUTTONS,
            &PHONE_DEFAULT_BUTTONS,
        );
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ModelSettings {
    /// Active Groq production chat model (verified against Groq docs).
    pub groq_chat: String,
    /// Active Groq production model supporting built-in browser search.
    pub groq_web: String,
    /// Active Groq multimodal vision model.
    pub groq_vision: String,
    /// Active Groq production speech-to-text model.
    pub groq_stt: String,
    /// Optional Gemini fallback model ID (blank until configured in Settings).
    pub gemini_fallback: String,
}

impl Default for ModelSettings {
    fn default() -> Self {
        Self {
            groq_chat: "openai/gpt-oss-20b".to_string(),
            groq_web: "openai/gpt-oss-120b".to_string(),
            groq_vision: "qwen/qwen3.8-27b".to_string(),
            groq_stt: "whisper-large-v3-turbo".to_string(),
            gemini_fallback: String::new(),
        }
    }
}

impl ModelSettings {
    pub fn sanitize(&mut self) {
        self.groq_chat = self.groq_chat.trim().to_string();
        self.groq_web = self.groq_web.trim().to_string();
        self.groq_vision = self.groq_vision.trim().to_string();
        self.groq_stt = self.groq_stt.trim().to_string();
        self.gemini_fallback = self.gemini_fallback.trim().to_string();
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AiSettings {
    pub follow_ups: bool,
    /// Rolling system audio buffer length for Listen (`15..=120` s, default `45`).
    pub listen_seconds: u32,
    pub active_profile: String,
    pub profiles: Vec<Profile>,
    pub models: ModelSettings,
}

impl Default for AiSettings {
    fn default() -> Self {
        Self {
            follow_ups: false,
            listen_seconds: DEFAULT_BUFFER_SECS,
            active_profile: "Default".to_string(),
            profiles: default_profiles(),
            models: ModelSettings::default(),
        }
    }
}

impl AiSettings {
    pub fn sanitize(&mut self) {
        self.listen_seconds = self.listen_seconds.clamp(MIN_BUFFER_SECS, MAX_BUFFER_SECS);
        sanitize_profiles(&mut self.profiles, &mut self.active_profile);
        self.models.sanitize();
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// `"ai"` (default) or `"phone"`.
    pub active_tab: String,
    pub ai_window: WindowGeometry,
    pub phone_window: WindowGeometry,
    pub pill_position: Point,
    pub look: LookSettings,
    pub side_bar: SideBarSettings,
    pub ai: AiSettings,
    /// Only Panic is on by default in Wally.
    pub panic_hotkey: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            active_tab: "ai".to_string(),
            ai_window: WindowGeometry {
                x: None,
                y: None,
                width: Some(DEFAULT_AI_W),
                height: Some(DEFAULT_AI_H),
            },
            phone_window: WindowGeometry {
                x: None,
                y: None,
                width: Some(DEFAULT_PHONE_W),
                height: Some(DEFAULT_PHONE_H),
            },
            pill_position: Point::default(),
            look: LookSettings::default(),
            side_bar: SideBarSettings::default(),
            ai: AiSettings::default(),
            panic_hotkey: DEFAULT_PANIC_HOTKEY.to_string(),
        }
    }
}

impl Settings {
    pub fn sanitize(&mut self) {
        if !matches!(self.active_tab.as_str(), "ai" | "phone") {
            self.active_tab = "ai".to_string();
        }
        self.ai_window.clamp();
        self.phone_window.clamp();
        if self.ai_window.width.is_none() {
            self.ai_window.width = Some(DEFAULT_AI_W);
        }
        if self.ai_window.height.is_none() {
            self.ai_window.height = Some(DEFAULT_AI_H);
        }
        if self.phone_window.width.is_none() {
            self.phone_window.width = Some(DEFAULT_PHONE_W);
        }
        if self.phone_window.height.is_none() {
            self.phone_window.height = Some(DEFAULT_PHONE_H);
        }
        self.look.sanitize();
        self.side_bar.sanitize();
        self.ai.sanitize();
        let trimmed = self.panic_hotkey.trim();
        self.panic_hotkey = if trimmed.is_empty() {
            DEFAULT_PANIC_HOTKEY.to_string()
        } else {
            trimmed.to_string()
        };
    }

    pub fn window_for_tab(&self, tab: &str) -> &WindowGeometry {
        if tab == "phone" {
            &self.phone_window
        } else {
            &self.ai_window
        }
    }

    pub fn window_for_tab_mut(&mut self, tab: &str) -> &mut WindowGeometry {
        if tab == "phone" {
            &mut self.phone_window
        } else {
            &mut self.ai_window
        }
    }
}

pub struct SettingsState {
    pub path: PathBuf,
    pub settings: Mutex<Settings>,
}

impl SettingsState {
    pub fn load(path: PathBuf) -> Self {
        let settings = load_from(&path);
        Self {
            path,
            settings: Mutex::new(settings),
        }
    }

    pub fn snapshot(&self) -> Settings {
        self.settings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn update_and_save<F: FnOnce(&mut Settings)>(&self, f: F) -> Result<Settings, String> {
        let saved = {
            let mut s = self.settings.lock().unwrap_or_else(|e| e.into_inner());
            f(&mut s);
            s.sanitize();
            s.clone()
        };
        save_to(&self.path, &saved)?;
        Ok(saved)
    }
}

pub fn default_settings_path() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("wally")
        .join("wally-settings.json")
}

/// Loads settings from `path`, falling back safely to defaults on missing or invalid JSON.
pub fn load_from(path: &Path) -> Settings {
    let raw = match fs::read_to_string(path) {
        Ok(s) => s,
        Err(_) => return Settings::default(),
    };
    match serde_json::from_str::<Settings>(&raw) {
        Ok(mut s) => {
            s.sanitize();
            s
        }
        Err(_) => Settings::default(),
    }
}

/// Atomically writes `settings` to `path` via a sibling `.tmp` file and rename.
pub fn save_to(path: &Path, settings: &Settings) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create settings dir: {e}"))?;
    }
    let json =
        serde_json::to_string_pretty(settings).map_err(|e| format!("serialize settings: {e}"))?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, json).map_err(|e| format!("write temp settings: {e}"))?;
    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(path);
        if let Err(e2) = fs::rename(&tmp, path) {
            let _ = fs::remove_file(&tmp);
            return Err(format!("replace settings file: {e} / {e2}"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_path(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir()
            .join(format!("wally-settings-test-{nanos}"))
            .join(name)
    }

    #[test]
    fn round_trip_save_and_load_keeps_separate_tab_and_pill_geometry() {
        let path = temp_path("settings.json");
        let s = Settings {
            active_tab: "phone".to_string(),
            ai_window: WindowGeometry {
                x: Some(100),
                y: Some(50),
                width: Some(460),
                height: Some(520),
            },
            phone_window: WindowGeometry {
                x: Some(900),
                y: Some(24),
                width: Some(380),
                height: Some(600),
            },
            pill_position: Point {
                x: Some(550),
                y: Some(20),
            },
            look: LookSettings {
                mode: "solid".to_string(),
                opacity_percent: 65,
                text_size_percent: 120,
            },
            side_bar: SideBarSettings {
                side: "left".to_string(),
                ai_buttons: vec!["meeting".to_string(), "listen".to_string()],
                phone_buttons: PHONE_ALLOWED_BUTTONS
                    .iter()
                    .map(|b| (*b).to_string())
                    .collect(),
            },
            ai: AiSettings::default(),
            panic_hotkey: "Ctrl+Alt+B".to_string(),
        };
        save_to(&path, &s).unwrap();
        let loaded = load_from(&path);
        assert_eq!(loaded, s);
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn corrupt_settings_fall_back_and_sanitize_clamps_all_fields() {
        let path = temp_path("bad.json");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "{ invalid").unwrap();
        assert_eq!(load_from(&path), Settings::default());

        let mut s = Settings {
            active_tab: "unknown".to_string(),
            ai_window: WindowGeometry {
                x: None,
                y: None,
                width: Some(10),
                height: Some(99999),
            },
            look: LookSettings {
                mode: "glass".to_string(),
                opacity_percent: 1,
                text_size_percent: 500,
            },
            side_bar: SideBarSettings {
                side: "top".to_string(),
                ai_buttons: vec!["bogus".to_string()],
                phone_buttons: vec![
                    "freeze".to_string(),
                    "freeze".to_string(),
                    "nope".to_string(),
                ],
            },
            panic_hotkey: "  ".to_string(),
            ..Default::default()
        };
        s.sanitize();
        assert_eq!(s.active_tab, "ai");
        assert_eq!(s.ai_window.width, Some(MIN_WINDOW_W));
        assert_eq!(s.ai_window.height, Some(MAX_WINDOW_H));
        assert_eq!(s.look.mode, "seethrough");
        assert_eq!(s.look.opacity_percent, MIN_OPACITY_PERCENT);
        assert_eq!(s.look.text_size_percent, MAX_TEXT_SIZE_PERCENT);
        assert_eq!(s.side_bar.side, "right");
        assert_eq!(s.side_bar.ai_buttons.len(), AI_DEFAULT_BUTTONS.len());
        assert_eq!(s.side_bar.phone_buttons, vec!["freeze".to_string()]);
        assert_eq!(s.panic_hotkey, DEFAULT_PANIC_HOTKEY);
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn atomic_save_overwrites_without_leaving_tmp_and_defaults_gemini_blank() {
        let path = temp_path("atomic.json");
        let s1 = Settings::default();
        assert!(s1.ai.models.gemini_fallback.is_empty());
        assert!(!s1.ai.follow_ups);
        assert_eq!(s1.side_bar.side, "right");
        save_to(&path, &s1).unwrap();

        let mut s2 = s1;
        s2.ai.follow_ups = true;
        save_to(&path, &s2).unwrap();
        assert!(!path.with_extension("json.tmp").exists());
        assert!(load_from(&path).ai.follow_ups);
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }
}
