//! Bundled scrcpy resources lookup, pinned scrcpy-server v5.2 SHA-256 check, and adb helpers.
//! Ported from `reference/sally/src-tauri/src/adb.rs`.
//!
//! No hard-coded drive paths and no user-editable scrcpy folder setting: Wally uses only its own
//! `resources/scrcpy` directory.

use crate::phone::status::{msg, DeviceChoice};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Pinned official Genymobile scrcpy release.
pub const PINNED_SCRCPY_VERSION: &str = "5.2";
/// Official SHA-256 of `scrcpy-server` from `Genymobile/scrcpy` release `v5.2`.
pub const PINNED_SERVER_SHA256: &str =
    "24c077cb675b72adfa759e9d46a561585201a999fba172e196de85c71aae7e56";

/// Validated paths and metadata for Wally's bundled `resources/scrcpy` folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScrcpyFolderInfo {
    pub folder: PathBuf,
    pub adb_path: PathBuf,
    pub server_path: PathBuf,
    pub adb_version: String,
    pub server_sha256: String,
}

/// Returns candidate paths for Wally's own `resources/scrcpy` directory (no hard-coded drives).
pub fn candidate_scrcpy_folders(
    exe_dir: Option<&Path>,
    app_resource_dir: Option<&Path>,
) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(dir) = exe_dir {
        out.push(dir.join("resources").join("scrcpy"));
    }
    if let Some(dir) = app_resource_dir {
        out.push(dir.join("resources").join("scrcpy"));
        out.push(dir.join("scrcpy"));
    }
    #[cfg(debug_assertions)]
    {
        out.push(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("resources")
                .join("scrcpy"),
        );
    }
    out
}

/// Picks the first candidate directory that contains both `adb.exe` and `scrcpy-server`,
/// or falls back to the first candidate so errors point to Wally's expected location.
pub fn resolve_scrcpy_folder_from(candidates: &[PathBuf]) -> Option<PathBuf> {
    for dir in candidates {
        if dir.join("adb.exe").is_file() && dir.join("scrcpy-server").is_file() {
            return Some(dir.clone());
        }
    }
    for dir in candidates {
        if dir.exists() {
            return Some(dir.clone());
        }
    }
    candidates.first().cloned()
}

pub fn resolve_scrcpy_folder(app_resource_dir: Option<&Path>) -> Option<PathBuf> {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf));
    let candidates = candidate_scrcpy_folders(exe_dir.as_deref(), app_resource_dir);
    resolve_scrcpy_folder_from(&candidates)
}

/// Computes the lowercase hex SHA-256 of a file.
pub fn file_sha256(path: &Path) -> Result<String, String> {
    let bytes = fs::read(path).map_err(|e| format!("could not read file: {e}"))?;
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    let digest = hasher.finalize();
    let mut out = String::with_capacity(digest.len() * 2);
    for b in digest {
        out.push_str(&format!("{b:02x}"));
    }
    Ok(out)
}

/// Verifies `scrcpy-server` hash against the pinned official v5.2 hash.
pub fn check_server_hash(server_path: &Path, expected_sha256: &str) -> Result<String, String> {
    let actual = file_sha256(server_path)?;
    if !actual.eq_ignore_ascii_case(expected_sha256) {
        return Err(msg::SERVER_VERSION_MISMATCH.to_string());
    }
    Ok(actual)
}

/// Checks that Wally's resources folder contains `adb.exe` and the pinned `scrcpy-server` (v5.2).
pub fn validate_scrcpy_folder(folder: &Path) -> Result<ScrcpyFolderInfo, String> {
    if !folder.exists() || !folder.is_dir() {
        return Err(msg::RESOURCES_MISSING.to_string());
    }
    let adb_path = folder.join("adb.exe");
    let server_path = folder.join("scrcpy-server");
    if !adb_path.is_file() || !server_path.is_file() {
        return Err(msg::RESOURCES_MISSING.to_string());
    }
    let server_sha256 = check_server_hash(&server_path, PINNED_SERVER_SHA256)?;
    let adb_version = read_adb_version(&adb_path)?;
    Ok(ScrcpyFolderInfo {
        folder: folder.to_path_buf(),
        adb_path,
        server_path,
        adb_version,
        server_sha256,
    })
}

/// Formats an `adb` error safely (never prints pairing codes and explains version conflicts).
pub fn format_adb_error(args: &[&str], raw_err: &str) -> String {
    let lower = raw_err.to_ascii_lowercase();
    if lower.contains("adb server version") && lower.contains("doesn't match") {
        return msg::ADB_SERVER_CONFLICT.to_string();
    }
    let subcmd = args
        .iter()
        .copied()
        .find(|a| !a.starts_with('-'))
        .unwrap_or("command");
    if subcmd == "pair" {
        return "Wi-Fi pairing failed. Check the address and code.".to_string();
    }
    let compact = raw_err.lines().next().unwrap_or("failed").trim();
    format!("adb {subcmd} failed: {compact}")
}

/// Runs `adb.exe` without opening a console window. Never calls `adb kill-server`.
pub fn run_adb(adb_path: &Path, args: &[&str]) -> Result<String, String> {
    let mut cmd = Command::new(adb_path);
    cmd.args(args);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let out = cmd
        .output()
        .map_err(|e| format!("failed to run adb.exe: {e}"))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let raw_err = if !stderr.is_empty() { stderr } else { stdout };
        return Err(format_adb_error(args, &raw_err));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

pub fn read_adb_version(adb_path: &Path) -> Result<String, String> {
    let raw = run_adb(adb_path, &["version"])?;
    let first = raw.lines().next().unwrap_or("unknown").trim();
    Ok(first.to_string())
}

/// Pairs an Android 11+ phone using wireless debugging (`adb pair`).
/// Never logs or returns the pairing code.
pub fn adb_pair(adb_path: &Path, addr: &str, code: &str) -> Result<String, String> {
    let a = addr.trim();
    let c = code.trim();
    if a.is_empty() || c.is_empty() {
        return Err("Enter both pairing address and 6-digit code.".to_string());
    }
    let out = run_adb(adb_path, &["pair", a, c]).map_err(|e| {
        if e == msg::ADB_SERVER_CONFLICT {
            e
        } else {
            "Wi-Fi address unreachable. Check the code/address, hotspot isolation, or use USB."
                .to_string()
        }
    })?;
    if out.to_ascii_lowercase().contains("failed") {
        return Err("Pairing failed. Check the address and 6-digit code.".to_string());
    }
    Ok("Paired successfully. Now enter the Connect address.".to_string())
}

/// Connects to an Android 11+ phone over Wi-Fi (`adb connect`).
pub fn adb_connect(adb_path: &Path, addr: &str) -> Result<String, String> {
    let a = addr.trim();
    if a.is_empty() {
        return Err("Enter the Wi-Fi connect address.".to_string());
    }
    let out = run_adb(adb_path, &["connect", a]).map_err(|e| {
        if e == msg::ADB_SERVER_CONFLICT {
            e
        } else {
            "Wi-Fi address unreachable. Enter the new address or use USB.".to_string()
        }
    })?;
    let lower = out.to_ascii_lowercase();
    if lower.contains("failed") || lower.contains("cannot connect") || lower.contains("unable") {
        return Err(
            "Wi-Fi address unreachable. If the port changed, enter the new address — some hotspots block peer devices (use USB)."
                .to_string(),
        );
    }
    Ok(out)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeviceSelection {
    Ready { serial: String, label: String },
    Unauthorized,
    NoneFound,
    Multiple(Vec<DeviceChoice>),
}

/// Parses `adb devices -l` output into a clear single-device / error / chooser result.
pub fn parse_adb_devices(output: &str, preferred_serial: Option<&str>) -> DeviceSelection {
    let mut ready = Vec::<DeviceChoice>::new();
    let mut unauthorized = 0usize;

    for line in output.lines().skip(1) {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let Some(serial) = parts.next() else { continue };
        let Some(state) = parts.next() else { continue };
        match state {
            "device" => {
                let model = trimmed
                    .split_whitespace()
                    .find_map(|tok| tok.strip_prefix("model:"))
                    .unwrap_or(serial);
                ready.push(DeviceChoice {
                    serial: serial.to_string(),
                    label: format!("{model} ({serial})"),
                });
            }
            "unauthorized" => unauthorized += 1,
            _ => {}
        }
    }

    if let Some(pref) = preferred_serial {
        if let Some(found) = ready.iter().find(|d| d.serial == pref) {
            return DeviceSelection::Ready {
                serial: found.serial.clone(),
                label: found.label.clone(),
            };
        }
    }

    match ready.len() {
        1 => DeviceSelection::Ready {
            serial: ready[0].serial.clone(),
            label: ready[0].label.clone(),
        },
        n if n > 1 => DeviceSelection::Multiple(ready),
        _ if unauthorized > 0 => DeviceSelection::Unauthorized,
        _ => DeviceSelection::NoneFound,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_no_device_unauthorized_single_and_multiple() {
        let none = "List of devices attached\n\n";
        assert_eq!(parse_adb_devices(none, None), DeviceSelection::NoneFound);

        let unauth = "List of devices attached\nABC123\tunauthorized\n";
        assert_eq!(
            parse_adb_devices(unauth, None),
            DeviceSelection::Unauthorized
        );

        let single =
            "List of devices attached\nV2502i\tdevice product:V2502 model:V2502 device:V2502\n";
        assert_eq!(
            parse_adb_devices(single, None),
            DeviceSelection::Ready {
                serial: "V2502i".to_string(),
                label: "V2502 (V2502i)".to_string(),
            }
        );

        let multi =
            "List of devices attached\nDEV1\tdevice model:PhoneA\nDEV2\tdevice model:PhoneB\n";
        assert!(matches!(
            parse_adb_devices(multi, None),
            DeviceSelection::Multiple(v) if v.len() == 2
        ));
        assert_eq!(
            parse_adb_devices(multi, Some("DEV2")),
            DeviceSelection::Ready {
                serial: "DEV2".to_string(),
                label: "PhoneB (DEV2)".to_string(),
            }
        );
    }

    #[test]
    fn server_hash_mismatch_returns_spec_message() {
        let dir = std::env::temp_dir().join(format!("wally-adb-test-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let p = dir.join("scrcpy-server");
        fs::write(&p, b"wrong server version").unwrap();
        assert_eq!(
            check_server_hash(&p, PINNED_SERVER_SHA256).unwrap_err(),
            msg::SERVER_VERSION_MISMATCH
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn adb_server_mismatch_gives_plain_english_error_and_pair_never_leaks_code() {
        let err = format_adb_error(
            &["devices", "-l"],
            "adb server version (40) doesn't match this client (41); killing...",
        );
        assert_eq!(err, msg::ADB_SERVER_CONFLICT);

        let pair_err = format_adb_error(&["pair", "192.168.1.5:37000", "123456"], "Failed: 123456");
        assert!(!pair_err.contains("123456"));
    }

    #[test]
    fn resolve_scrcpy_folder_prefers_valid_candidate() {
        let base = std::env::temp_dir().join(format!("wally-res-test-{}", std::process::id()));
        let empty = base.join("empty");
        let valid = base.join("valid");
        let _ = fs::create_dir_all(&empty);
        let _ = fs::create_dir_all(&valid);
        fs::write(valid.join("adb.exe"), b"").unwrap();
        fs::write(valid.join("scrcpy-server"), b"").unwrap();

        let chosen = resolve_scrcpy_folder_from(&[empty, valid.clone()]).unwrap();
        assert_eq!(chosen, valid);
        let _ = fs::remove_dir_all(&base);
    }
}
