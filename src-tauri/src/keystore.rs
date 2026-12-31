//! Secure API key storage backed by Windows Credential Manager (`keyring` v4) behind a
//! `KeyStore` trait so unit tests use `FakeKeyStore`.
//!
//! Security rules:
//! - No plaintext fallback: if Windows Credential Manager fails, return an error.
//! - Saved keys never return to the frontend, never go into `wally-settings.json`, and never
//!   appear in logs or error messages.
//! - Only `hasKey` + masked tail (`••••abcd`) leave Rust.

use crate::errors::WallyError;

pub const KEYRING_SERVICE: &str = "dev.wally.overlay";
pub const MAX_SLOTS_PER_PROVIDER: u8 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum KeyProvider {
    Groq,
    Gemini,
}

impl KeyProvider {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Groq => "groq",
            Self::Gemini => "gemini",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Groq => "Groq",
            Self::Gemini => "Gemini",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "groq" => Some(Self::Groq),
            "gemini" => Some(Self::Gemini),
            _ => None,
        }
    }
}

pub fn validate_slot(slot: u8) -> Result<(), WallyError> {
    if (1..=MAX_SLOTS_PER_PROVIDER).contains(&slot) {
        Ok(())
    } else {
        Err(WallyError::BadRequest {
            detail: format!("Invalid key slot {slot} (use 1, 2, or 3)."),
        })
    }
}

fn slot_account(provider: KeyProvider, slot: u8) -> String {
    format!("{}-key-slot-{slot}", provider.as_str())
}

pub fn mask_key_tail(secret: &str) -> String {
    let trimmed = secret.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() <= 6 {
        return "••••".to_string();
    }
    let tail: String = chars[chars.len() - 4..].iter().collect();
    format!("••••{tail}")
}

pub fn scrub_secret(text: &str, secret: &str) -> String {
    let s = secret.trim();
    if s.is_empty() {
        return text.to_string();
    }
    text.replace(s, "[redacted]")
}

pub trait KeyStore: Send + Sync {
    fn get(&self, provider: KeyProvider, slot: u8) -> Result<Option<String>, WallyError>;
    fn set(&self, provider: KeyProvider, slot: u8, secret: &str) -> Result<(), WallyError>;
    fn delete(&self, provider: KeyProvider, slot: u8) -> Result<(), WallyError>;
}

pub struct WinCredentialStore;

impl WinCredentialStore {
    pub fn new() -> Self {
        Self
    }

    fn entry(&self, provider: KeyProvider, slot: u8) -> Result<keyring::Entry, WallyError> {
        validate_slot(slot)?;
        keyring::Entry::new(KEYRING_SERVICE, &slot_account(provider, slot))
            .map_err(|_| WallyError::CredentialStore)
    }
}

impl Default for WinCredentialStore {
    fn default() -> Self {
        Self::new()
    }
}

impl KeyStore for WinCredentialStore {
    fn get(&self, provider: KeyProvider, slot: u8) -> Result<Option<String>, WallyError> {
        let entry = self.entry(provider, slot)?;
        match entry.get_password() {
            Ok(secret) => {
                let trimmed = secret.trim().to_string();
                if trimmed.is_empty() {
                    Ok(None)
                } else {
                    Ok(Some(trimmed))
                }
            }
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(_) => Err(WallyError::CredentialStore),
        }
    }

    fn set(&self, provider: KeyProvider, slot: u8, secret: &str) -> Result<(), WallyError> {
        let trimmed = secret.trim();
        if trimmed.is_empty() {
            return Err(WallyError::BadRequest {
                detail: "API key cannot be empty.".to_string(),
            });
        }
        let entry = self.entry(provider, slot)?;
        entry
            .set_password(trimmed)
            .map_err(|_| WallyError::CredentialStore)
    }

    fn delete(&self, provider: KeyProvider, slot: u8) -> Result<(), WallyError> {
        let entry = self.entry(provider, slot)?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(_) => Err(WallyError::CredentialStore),
        }
    }
}

#[cfg(test)]
pub struct FakeKeyStore {
    entries: std::sync::Mutex<std::collections::BTreeMap<(KeyProvider, u8), String>>,
}

#[cfg(test)]
impl Default for FakeKeyStore {
    fn default() -> Self {
        Self {
            entries: std::sync::Mutex::new(std::collections::BTreeMap::new()),
        }
    }
}

#[cfg(test)]
impl KeyStore for FakeKeyStore {
    fn get(&self, provider: KeyProvider, slot: u8) -> Result<Option<String>, WallyError> {
        validate_slot(slot)?;
        Ok(self
            .entries
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&(provider, slot))
            .cloned())
    }

    fn set(&self, provider: KeyProvider, slot: u8, secret: &str) -> Result<(), WallyError> {
        validate_slot(slot)?;
        let trimmed = secret.trim();
        if trimmed.is_empty() {
            return Err(WallyError::BadRequest {
                detail: "API key cannot be empty.".to_string(),
            });
        }
        self.entries
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert((provider, slot), trimmed.to_string());
        Ok(())
    }

    fn delete(&self, provider: KeyProvider, slot: u8) -> Result<(), WallyError> {
        validate_slot(slot)?;
        self.entries
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&(provider, slot));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_mask_tail() {
        let ks = FakeKeyStore::default();
        assert_eq!(ks.get(KeyProvider::Groq, 1).unwrap(), None);
        ks.set(KeyProvider::Groq, 1, "gsk_TEST_SECRET_9876")
            .unwrap();
        assert_eq!(
            ks.get(KeyProvider::Groq, 1).unwrap().as_deref(),
            Some("gsk_TEST_SECRET_9876")
        );
        assert_eq!(mask_key_tail("gsk_TEST_SECRET_9876"), "••••9876");
        assert_eq!(mask_key_tail("short"), "••••");
        assert!(
            !scrub_secret("err gsk_TEST_SECRET_9876", "gsk_TEST_SECRET_9876")
                .contains("gsk_TEST_SECRET_9876")
        );
        ks.delete(KeyProvider::Groq, 1).unwrap();
        assert_eq!(ks.get(KeyProvider::Groq, 1).unwrap(), None);
    }

    #[test]
    fn api_key_marker_never_appears_in_settings_json_or_errors() {
        let marker = "gsk_UNIQUE_KEY_LEAK_MARKER_88317";
        let json =
            serde_json::to_string_pretty(&crate::settings_store::Settings::default()).unwrap();
        assert!(!json.contains(marker));
        assert!(!json.contains("apiKey"));
        assert!(!json.contains("api_key"));
        assert!(!scrub_secret(&format!("provider rejected {marker}"), marker).contains(marker));
    }
}
