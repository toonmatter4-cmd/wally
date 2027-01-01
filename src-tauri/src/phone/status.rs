//! Rust-owned UI status model for the Phone tab.
//! Ported from `reference/sally/src-tauri/src/status.rs`.

use serde::{Deserialize, Serialize};

/// High-level dot color & connection state shown on the Phone tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionState {
    Idle,
    Connecting,
    Live,
    Reconnecting,
    Disconnected,
}

/// Clear one-line user messages for the Phone tab.
pub mod msg {
    pub const RESOURCES_MISSING: &str =
        "Phone tools missing. Copy adb.exe, DLLs, and scrcpy-server into resources/scrcpy.";
    pub const NO_PHONE_FOUND: &str = "no phone found";
    pub const TAP_ALLOW: &str = "tap Allow on the phone";
    pub const SEVERAL_PHONES: &str = "several phones, choose one";
    pub const SERVER_VERSION_MISMATCH: &str = "server version mismatch";
    pub const DECODER_NOT_SUPPORTED: &str = "decoder not supported";
    pub const ADB_SERVER_CONFLICT: &str =
        "Another app (like Sally or Android Studio) is running a different adb version.";
}

/// Device entry shown when adb lists more than one phone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceChoice {
    pub serial: String,
    pub label: String,
}

/// Snapshot emitted to the overlay window whenever Phone state changes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusSnapshot {
    pub state: ConnectionState,
    pub message: String,
    pub device_name: String,
    pub adb_version: String,
    pub devices: Vec<DeviceChoice>,
    pub attempt: u32,
    pub running: bool,
    pub frozen: bool,
    /// Always `false` in Step 3A (Control phone arrives in Step 3B).
    pub control_on: bool,
    /// Active quality mode (`"fast"`, `"balanced"`, `"clear"`).
    pub quality_mode: String,
    /// Active decoded phone video size `[width, height]`.
    pub video_size: [u32; 2],
    /// Active monotonic stream generation. JS drops any frame from an older generation.
    pub stream_gen: u64,
}

impl Default for StatusSnapshot {
    fn default() -> Self {
        Self {
            state: ConnectionState::Disconnected,
            message: msg::RESOURCES_MISSING.to_string(),
            device_name: String::new(),
            adb_version: String::new(),
            devices: Vec::new(),
            attempt: 0,
            running: false,
            frozen: false,
            control_on: false,
            quality_mode: "balanced".to_string(),
            video_size: [0, 0],
            stream_gen: 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_status_reports_resources_missing_and_control_off() {
        let s = StatusSnapshot::default();
        assert_eq!(s.state, ConnectionState::Disconnected);
        assert_eq!(s.message, msg::RESOURCES_MISSING);
        assert!(!s.running);
        assert!(!s.frozen);
        assert!(!s.control_on);
    }

    #[test]
    fn status_serializes_camel_case() {
        let s = StatusSnapshot {
            state: ConnectionState::Live,
            message: String::new(),
            device_name: "Pixel".to_string(),
            adb_version: "1.0.41".to_string(),
            devices: vec![],
            attempt: 0,
            running: true,
            frozen: true,
            control_on: false,
            quality_mode: "clear".to_string(),
            video_size: [1260, 2800],
            stream_gen: 3,
        };
        let v = serde_json::to_value(&s).unwrap();
        assert_eq!(v["state"], "live");
        assert_eq!(v["deviceName"], "Pixel");
        assert_eq!(v["adbVersion"], "1.0.41");
        assert_eq!(v["running"], true);
        assert_eq!(v["frozen"], true);
        assert_eq!(v["controlOn"], false);
        assert_eq!(v["qualityMode"], "clear");
        assert_eq!(v["videoSize"], serde_json::json!([1260, 2800]));
        assert_eq!(v["streamGen"], 3);
    }
}
