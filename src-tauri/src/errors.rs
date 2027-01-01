//! Plain-English user-facing errors for Wally Step 2A.
//! Never includes stack traces, API keys, audio, or screenshots.

use thiserror::Error;

#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum WallyError {
    #[error("no keys configured")]
    NoKeysConfigured,
    #[error("meeting mode off")]
    MeetingModeOff,
    #[error("nothing heard recently")]
    NothingHeardRecently,
    #[error("empty transcript")]
    EmptyTranscript,
    #[error("listen needs a Groq key")]
    ListenNeedsGroqKey,
    #[error("no key available for {task}")]
    NoKeyForTask { task: String },
    #[error("key in {provider} slot {slot} is invalid")]
    KeyInvalid { provider: String, slot: u8 },
    #[error("all keys rate-limited; retry in {retry_after_secs}s")]
    AllKeysExhausted { retry_after_secs: u64 },
    #[error("model {model_id} is unavailable")]
    ModelRetired { model_id: String },
    #[error("model {model_id} lacks capability for {task}")]
    ModelLacksCapability { model_id: String, task: String },
    #[error("bad request: {detail}")]
    BadRequest { detail: String },
    #[error("nothing to retry")]
    NothingToRetry,
    #[error("busy")]
    Busy,
    #[error("timed out")]
    TimedOut,
    #[error("network down")]
    NetworkDown,
    #[error("credential store error")]
    CredentialStore,
    #[error("capture failed")]
    CaptureFailed,
    #[error("no phone picture available")]
    NoPhonePicture,
    #[error("empty question")]
    EmptyQuestion,
    #[error("cancelled")]
    Cancelled,
}

impl WallyError {
    pub fn user_message(&self) -> String {
        match self {
            Self::NoKeysConfigured => "Add a Groq or Gemini key in Settings.".to_string(),
            Self::MeetingModeOff => "Turn on Meeting mode first.".to_string(),
            Self::NothingHeardRecently => "Nothing heard recently.".to_string(),
            Self::EmptyTranscript => "Didn't catch anything.".to_string(),
            Self::ListenNeedsGroqKey => "Listen needs a Groq key. Add one in Settings.".to_string(),
            Self::NoKeyForTask { task } => {
                format!("No key available for {task}. Add one in Settings.")
            }
            Self::KeyInvalid { provider, slot } => {
                format!("{provider} key #{slot} was rejected. Update it in Settings.")
            }
            Self::AllKeysExhausted { retry_after_secs } => {
                format!("All keys rate-limited. Retry in {retry_after_secs}s.")
            }
            Self::ModelRetired { model_id } => {
                format!("Model {model_id} is no longer available. Change it in Settings.")
            }
            Self::ModelLacksCapability { model_id, task } => {
                format!("{model_id} can't do {task}. Change it in Settings.")
            }
            Self::BadRequest { detail } => format!("Provider rejected request: {detail}"),
            Self::NothingToRetry => "Nothing to retry.".to_string(),
            Self::Busy => "Already answering. Click Cancel first.".to_string(),
            Self::TimedOut => "Timed out. Click Retry to try again.".to_string(),
            Self::NetworkDown => "Could not reach the AI provider.".to_string(),
            Self::CredentialStore => {
                "Could not access Windows Credential Manager. Re-enter keys in Settings."
                    .to_string()
            }
            Self::CaptureFailed => "Could not capture the screen.".to_string(),
            Self::NoPhonePicture => {
                "No phone picture available. Start mirroring first.".to_string()
            }
            Self::EmptyQuestion => "Type a question first.".to_string(),
            Self::Cancelled => String::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_clear_plain_english_messages() {
        assert_eq!(
            WallyError::ModelRetired {
                model_id: "old-model".to_string()
            }
            .user_message(),
            "Model old-model is no longer available. Change it in Settings."
        );
        assert_eq!(
            WallyError::NothingToRetry.user_message(),
            "Nothing to retry."
        );
        assert_eq!(WallyError::Cancelled.user_message(), "");
    }
}
