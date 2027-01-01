//! Step 2A AI controller: serialized operations, Ask (typed question), See (screen capture),
//! Retry, Cancel, Follow-ups (last 3 turns), memory-only History, and Panic reset.
//!
//! All state writes from async tasks are guarded by `epoch` + `op_id` + `CancellationToken` so
//! cancelled or panicked requests can never leak partial or late results onto the UI.

use crate::audio::wav::{
    encode_wav_pcm16_mono, has_enough_speech, is_whisper_hallucination, trim_silence,
    SILENCE_RMS_THRESHOLD, TARGET_SAMPLE_RATE,
};
use crate::errors::WallyError;
use crate::keystore::{KeyProvider, KeyStore, MAX_SLOTS_PER_PROVIDER};
use crate::prompt_builder::{build_system_prompt, build_user_prompt_with_follow_ups, FollowUpTurn};
use crate::providers::{CallContext, ChatRequest, ImagePart, ProviderClient, ProviderError};
use crate::settings_store::AiSettings;
use crate::web_routing::{format_web_tags, MarkerDecision, NeedsWebDetector, WebMode};
use serde::Serialize;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tokio_util::sync::CancellationToken;

const FIRST_TOKEN_TIMEOUT: Duration = Duration::from_secs(20);
const OPERATION_DEADLINE: Duration = Duration::from_secs(90);
const SEE_USER_PROMPT: &str =
    "This is my screen. Answer what is being asked or shown, following the rules.";
const SEE_PHONE_USER_PROMPT: &str =
    "This is my phone screen. Answer what is being asked or shown, following the rules.";

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryItem {
    pub id: u64,
    pub kind: String,
    pub prompt_label: String,
    pub heard: Option<String>,
    pub answer: String,
    pub sources: Vec<String>,
    pub tags: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LastInput {
    Question(String),
    Screenshot(Vec<u8>),
    PhoneImage(Vec<u8>),
    Transcript(String),
}

struct ActiveOp {
    op_id: u64,
    epoch: u64,
    token: CancellationToken,
}

#[derive(Clone, Debug)]
pub struct OpHandle {
    pub op_id: u64,
    pub epoch: u64,
    pub kind: String,
    pub prompt_label: String,
    pub token: CancellationToken,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiSnapshot {
    pub busy: bool,
    pub stage: String,
    pub streaming_text: String,
    pub streaming_label: String,
    pub error: Option<String>,
    pub current_heard: Option<String>,
    pub history: Vec<HistoryItem>,
    pub history_collapsed: bool,
    pub can_retry: bool,
    pub follow_up_count: usize,
}

struct AiInner {
    epoch: u64,
    next_op_id: u64,
    next_history_id: u64,
    active: Option<ActiveOp>,
    stage: String,
    streaming_text: String,
    streaming_label: String,
    error: Option<String>,
    current_heard: Option<String>,
    last_input: Option<LastInput>,
    history: Vec<HistoryItem>,
    history_collapsed: bool,
    follow_ups: Vec<FollowUpTurn>,
}

impl Default for AiInner {
    fn default() -> Self {
        Self {
            epoch: 0,
            next_op_id: 0,
            next_history_id: 0,
            active: None,
            stage: "idle".to_string(),
            streaming_text: String::new(),
            streaming_label: String::new(),
            error: None,
            current_heard: None,
            last_input: None,
            history: Vec::new(),
            history_collapsed: false,
            follow_ups: Vec::new(),
        }
    }
}

impl AiInner {
    fn is_current(&self, h: &OpHandle) -> bool {
        if h.epoch != self.epoch || h.token.is_cancelled() {
            return false;
        }
        matches!(&self.active, Some(a) if a.op_id == h.op_id && a.epoch == h.epoch)
    }

    fn snapshot(&self) -> AiSnapshot {
        AiSnapshot {
            busy: self.active.is_some(),
            stage: self.stage.clone(),
            streaming_text: self.streaming_text.clone(),
            streaming_label: self.streaming_label.clone(),
            error: self.error.clone(),
            current_heard: self.current_heard.clone(),
            history: self.history.clone(),
            history_collapsed: self.history_collapsed,
            can_retry: self.last_input.is_some(),
            follow_up_count: self.follow_ups.len(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct ProviderEndpoints {
    pub groq_base_url: Option<String>,
    pub gemini_base_url: Option<String>,
    pub first_token_timeout: Duration,
    pub operation_deadline: Duration,
}

impl Default for ProviderEndpoints {
    fn default() -> Self {
        Self {
            groq_base_url: None,
            gemini_base_url: None,
            first_token_timeout: FIRST_TOKEN_TIMEOUT,
            operation_deadline: OPERATION_DEADLINE,
        }
    }
}

pub struct AiController {
    inner: Mutex<AiInner>,
    pub keystore: Arc<dyn KeyStore>,
    pub client: Option<ProviderClient>,
    pub endpoints: Mutex<ProviderEndpoints>,
    runtime: tokio::runtime::Runtime,
}

impl AiController {
    pub fn new(keystore: Arc<dyn KeyStore>) -> Self {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("failed to start async runtime");
        Self {
            inner: Mutex::new(AiInner::default()),
            keystore,
            client: ProviderClient::new().ok(),
            endpoints: Mutex::new(ProviderEndpoints::default()),
            runtime,
        }
    }

    pub fn endpoints(&self) -> ProviderEndpoints {
        lock(&self.endpoints).clone()
    }

    #[cfg(test)]
    pub fn set_endpoints(&self, ep: ProviderEndpoints) {
        *lock(&self.endpoints) = ep;
    }

    pub fn runtime_handle(&self) -> tokio::runtime::Handle {
        self.runtime.handle().clone()
    }

    pub fn snapshot(&self) -> AiSnapshot {
        lock(&self.inner).snapshot()
    }

    pub fn set_history_collapsed(&self, collapsed: bool) -> AiSnapshot {
        let mut s = lock(&self.inner);
        s.history_collapsed = collapsed;
        s.snapshot()
    }

    pub fn clear_history(&self) -> AiSnapshot {
        let mut s = lock(&self.inner);
        s.history.clear();
        s.follow_ups.clear();
        s.history_collapsed = false;
        s.error = None;
        s.snapshot()
    }

    pub fn new_topic(&self) -> AiSnapshot {
        let mut s = lock(&self.inner);
        s.follow_ups.clear();
        s.snapshot()
    }

    pub fn cancel(&self) -> AiSnapshot {
        let mut s = lock(&self.inner);
        if let Some(active) = s.active.take() {
            active.token.cancel();
        }
        s.stage = "idle".to_string();
        s.streaming_text.clear();
        s.streaming_label.clear();
        s.error = None;
        s.snapshot()
    }

    /// Panic reset for Step 2A:
    /// - Bumps epoch and cancels any active AI request.
    /// - Discards partial streaming answer and rejects late results.
    /// - Clears Retry input and any held screenshot.
    /// - Resets follow-up context.
    /// - Keeps completed answers in memory, **collapsed** until "Show history" is clicked.
    pub fn panic_reset(&self) -> AiSnapshot {
        let mut s = lock(&self.inner);
        s.epoch += 1;
        if let Some(active) = s.active.take() {
            active.token.cancel();
        }
        s.stage = "idle".to_string();
        s.streaming_text.clear();
        s.streaming_label.clear();
        s.error = None;
        s.current_heard = None;
        s.last_input = None;
        s.follow_ups.clear();
        if !s.history.is_empty() {
            s.history_collapsed = true;
        }
        s.snapshot()
    }

    pub fn start_question(&self, question: String) -> Result<(OpHandle, AiSnapshot), WallyError> {
        let trimmed = question.trim().to_string();
        if trimmed.is_empty() {
            return Err(WallyError::EmptyQuestion);
        }
        let mut s = lock(&self.inner);
        if s.active.is_some() {
            return Err(WallyError::Busy);
        }
        s.next_op_id += 1;
        let op_id = s.next_op_id;
        let token = CancellationToken::new();
        s.active = Some(ActiveOp {
            op_id,
            epoch: s.epoch,
            token: token.clone(),
        });
        s.last_input = Some(LastInput::Question(trimmed.clone()));
        s.stage = "thinking".to_string();
        s.streaming_text.clear();
        s.streaming_label = trimmed.clone();
        s.error = None;
        let handle = OpHandle {
            op_id,
            epoch: s.epoch,
            kind: "ask".to_string(),
            prompt_label: trimmed,
            token,
        };
        Ok((handle, s.snapshot()))
    }

    pub fn start_see(&self) -> Result<(OpHandle, AiSnapshot), WallyError> {
        let mut s = lock(&self.inner);
        if s.active.is_some() {
            return Err(WallyError::Busy);
        }
        s.next_op_id += 1;
        let op_id = s.next_op_id;
        let token = CancellationToken::new();
        s.active = Some(ActiveOp {
            op_id,
            epoch: s.epoch,
            token: token.clone(),
        });
        s.stage = "capturing".to_string();
        s.streaming_text.clear();
        s.streaming_label = "Screen capture".to_string();
        s.current_heard = None;
        s.error = None;
        let handle = OpHandle {
            op_id,
            epoch: s.epoch,
            kind: "see".to_string(),
            prompt_label: "Screen capture".to_string(),
            token,
        };
        Ok((handle, s.snapshot()))
    }

    pub fn start_see_phone(
        &self,
        jpeg_bytes: Vec<u8>,
    ) -> Result<(OpHandle, AiSnapshot), WallyError> {
        if jpeg_bytes.is_empty() {
            return Err(WallyError::NoPhonePicture);
        }
        let mut s = lock(&self.inner);
        if s.active.is_some() {
            return Err(WallyError::Busy);
        }
        s.next_op_id += 1;
        let op_id = s.next_op_id;
        let token = CancellationToken::new();
        s.active = Some(ActiveOp {
            op_id,
            epoch: s.epoch,
            token: token.clone(),
        });
        s.last_input = Some(LastInput::PhoneImage(jpeg_bytes));
        s.stage = "thinking".to_string();
        s.streaming_text.clear();
        s.streaming_label = "Phone picture".to_string();
        s.current_heard = None;
        s.error = None;
        let handle = OpHandle {
            op_id,
            epoch: s.epoch,
            kind: "phone".to_string(),
            prompt_label: "Phone picture".to_string(),
            token,
        };
        Ok((handle, s.snapshot()))
    }

    pub fn start_listen(&self, meeting_on: bool) -> Result<(OpHandle, AiSnapshot), WallyError> {
        if !meeting_on {
            return Err(WallyError::MeetingModeOff);
        }
        let mut s = lock(&self.inner);
        if s.active.is_some() {
            return Err(WallyError::Busy);
        }
        s.next_op_id += 1;
        let op_id = s.next_op_id;
        let token = CancellationToken::new();
        s.active = Some(ActiveOp {
            op_id,
            epoch: s.epoch,
            token: token.clone(),
        });
        s.stage = "transcribing".to_string();
        s.streaming_text.clear();
        s.streaming_label = "Meeting audio".to_string();
        s.current_heard = None;
        s.error = None;
        let handle = OpHandle {
            op_id,
            epoch: s.epoch,
            kind: "listen".to_string(),
            prompt_label: "Meeting audio".to_string(),
            token,
        };
        Ok((handle, s.snapshot()))
    }

    pub fn start_retry(&self) -> Result<(OpHandle, LastInput, AiSnapshot), WallyError> {
        let mut s = lock(&self.inner);
        let Some(last) = s.last_input.clone() else {
            return Err(WallyError::NothingToRetry);
        };
        if let Some(old) = s.active.take() {
            old.token.cancel();
        }
        s.next_op_id += 1;
        let op_id = s.next_op_id;
        let token = CancellationToken::new();
        s.active = Some(ActiveOp {
            op_id,
            epoch: s.epoch,
            token: token.clone(),
        });
        let (kind, label, heard) = match &last {
            LastInput::Question(q) => ("ask".to_string(), q.clone(), None),
            LastInput::Screenshot(_) => ("see".to_string(), "Screen capture".to_string(), None),
            LastInput::PhoneImage(_) => ("phone".to_string(), "Phone picture".to_string(), None),
            LastInput::Transcript(t) => (
                "listen".to_string(),
                "Meeting audio".to_string(),
                Some(t.clone()),
            ),
        };
        s.stage = "thinking".to_string();
        s.streaming_text.clear();
        s.streaming_label = label.clone();
        s.current_heard = heard;
        s.error = None;
        let handle = OpHandle {
            op_id,
            epoch: s.epoch,
            kind,
            prompt_label: label,
            token,
        };
        Ok((handle, last, s.snapshot()))
    }

    pub fn try_set_heard(&self, h: &OpHandle, transcript: String) -> Option<AiSnapshot> {
        let mut s = lock(&self.inner);
        if !s.is_current(h) {
            return None;
        }
        s.current_heard = Some(transcript.clone());
        s.last_input = Some(LastInput::Transcript(transcript));
        Some(s.snapshot())
    }

    pub fn try_set_see_image(&self, h: &OpHandle, jpeg_bytes: Vec<u8>) -> bool {
        let mut s = lock(&self.inner);
        if !s.is_current(h) {
            return false;
        }
        s.last_input = Some(LastInput::Screenshot(jpeg_bytes));
        true
    }

    pub fn try_set_stage(&self, h: &OpHandle, stage: &str) -> Option<AiSnapshot> {
        let mut s = lock(&self.inner);
        if !s.is_current(h) {
            return None;
        }
        s.stage = stage.to_string();
        Some(s.snapshot())
    }

    pub fn try_clear_partial(&self, h: &OpHandle, stage: &str) -> Option<AiSnapshot> {
        let mut s = lock(&self.inner);
        if !s.is_current(h) {
            return None;
        }
        s.streaming_text.clear();
        s.stage = stage.to_string();
        Some(s.snapshot())
    }

    pub fn try_append_delta(&self, h: &OpHandle, delta: &str) -> Option<AiSnapshot> {
        let mut s = lock(&self.inner);
        if !s.is_current(h) {
            return None;
        }
        s.stage = "streaming".to_string();
        s.streaming_text.push_str(delta);
        Some(s.snapshot())
    }

    pub fn try_finish(
        &self,
        h: &OpHandle,
        answer_text: String,
        sources: Vec<String>,
        tags: Vec<String>,
        record_follow_up: bool,
    ) -> Option<AiSnapshot> {
        let mut s = lock(&self.inner);
        if !s.is_current(h) {
            return None;
        }
        s.active = None;
        s.next_history_id += 1;
        let id = s.next_history_id;
        let final_text = if answer_text.trim().is_empty() {
            s.streaming_text.clone()
        } else {
            answer_text
        };
        let heard = s.current_heard.clone();
        s.history.insert(
            0,
            HistoryItem {
                id,
                kind: h.kind.clone(),
                prompt_label: h.prompt_label.clone(),
                heard,
                answer: final_text.clone(),
                sources,
                tags,
            },
        );
        if record_follow_up && !final_text.trim().is_empty() {
            s.follow_ups.push(FollowUpTurn {
                question: h.prompt_label.clone(),
                answer: final_text,
            });
            if s.follow_ups.len() > 3 {
                let drop_n = s.follow_ups.len() - 3;
                s.follow_ups.drain(0..drop_n);
            }
        }
        s.history_collapsed = false;
        s.stage = "idle".to_string();
        s.streaming_text.clear();
        s.streaming_label.clear();
        s.error = None;
        Some(s.snapshot())
    }

    pub fn try_fail(&self, h: &OpHandle, err: WallyError) -> Option<AiSnapshot> {
        if err == WallyError::Cancelled {
            return None;
        }
        let mut s = lock(&self.inner);
        if !s.is_current(h) {
            return None;
        }
        s.active = None;
        s.stage = "error".to_string();
        s.streaming_text.clear();
        s.error = Some(err.user_message());
        Some(s.snapshot())
    }

    pub fn follow_ups_snapshot(&self, enabled: bool) -> Vec<FollowUpTurn> {
        if !enabled {
            return Vec::new();
        }
        lock(&self.inner).follow_ups.clone()
    }

    pub fn collect_candidates(
        &self,
        provider: KeyProvider,
    ) -> Result<Vec<(u8, String)>, WallyError> {
        let mut out = Vec::new();
        let mut saw_store_err = false;
        for slot in 1..=MAX_SLOTS_PER_PROVIDER {
            match self.keystore.get(provider, slot) {
                Ok(Some(secret)) => out.push((slot, secret)),
                Ok(None) => {}
                Err(_) => saw_store_err = true,
            }
        }
        if out.is_empty() && saw_store_err {
            return Err(WallyError::CredentialStore);
        }
        Ok(out)
    }

    pub async fn run_chat_request<F>(
        &self,
        ai_cfg: &AiSettings,
        handle: &OpHandle,
        base_req: &ChatRequest,
        model_groq: &str,
        task_name: &str,
        on_emit: &F,
    ) -> Result<crate::providers::ChatResponse, WallyError>
    where
        F: Fn(AiSnapshot) + Send + Sync,
    {
        let Some(client) = &self.client else {
            return Err(WallyError::NetworkDown);
        };
        let ep = self.endpoints();
        let deadline = tokio::time::Instant::now() + ep.operation_deadline;
        let groq_keys = self.collect_candidates(KeyProvider::Groq)?;
        let gemini_keys = self.collect_candidates(KeyProvider::Gemini)?;
        let gemini_model = ai_cfg.models.gemini_fallback.trim();

        let mut plan: Vec<(KeyProvider, u8, String, String)> = Vec::new();
        if !model_groq.trim().is_empty() {
            for (slot, secret) in groq_keys {
                plan.push((
                    KeyProvider::Groq,
                    slot,
                    secret,
                    model_groq.trim().to_string(),
                ));
            }
        }
        if !base_req.enable_browser_search && !gemini_model.is_empty() {
            for (slot, secret) in gemini_keys {
                plan.push((KeyProvider::Gemini, slot, secret, gemini_model.to_string()));
            }
        }

        if plan.is_empty() {
            return Err(if task_name == "vision" {
                WallyError::NoKeyForTask {
                    task: "vision".to_string(),
                }
            } else {
                WallyError::NoKeysConfigured
            });
        }

        let mut last_err = WallyError::NetworkDown;
        for (provider, slot, api_key, model) in plan {
            if handle.token.is_cancelled() {
                return Err(WallyError::Cancelled);
            }
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            if remaining.is_zero() {
                return Err(WallyError::TimedOut);
            }
            let base_url = match provider {
                KeyProvider::Groq => ep.groq_base_url.clone(),
                KeyProvider::Gemini => ep.gemini_base_url.clone(),
            };
            let ctx = CallContext {
                api_key,
                base_url,
                timeout: ep.first_token_timeout.min(remaining),
                cancel: handle.token.clone(),
            };
            let mut req = base_req.clone();
            req.model = model.clone();
            let res = client
                .chat_stream(provider, &ctx, &req, |delta| {
                    if let Some(snap) = self.try_append_delta(handle, delta) {
                        on_emit(snap);
                    }
                })
                .await;
            match res {
                Ok(resp) => return Ok(resp),
                Err(ProviderError::Cancelled) => return Err(WallyError::Cancelled),
                Err(ProviderError::ToolUseFailed) if req.enable_browser_search => {
                    return Err(WallyError::BadRequest {
                        detail: "Web search tool declined. Switch web mode or model in Settings."
                            .to_string(),
                    });
                }
                Err(err) => {
                    last_err = err.to_wally_error(provider, slot, task_name, &model);
                    if let Some(snap) = self.try_clear_partial(handle, "thinking") {
                        on_emit(snap);
                    }
                }
            }
        }
        Err(last_err)
    }

    pub async fn execute_question<F>(
        self: Arc<Self>,
        handle: OpHandle,
        question: String,
        ai_cfg: AiSettings,
        on_emit: F,
    ) where
        F: Fn(AiSnapshot) + Send + Sync + 'static,
    {
        let profile = crate::profiles::active_profile(&ai_cfg.profiles, &ai_cfg.active_profile);
        let follow_ups = self.follow_ups_snapshot(ai_cfg.follow_ups);
        let user_prompt = build_user_prompt_with_follow_ups(&question, &follow_ups);
        let plain_sys = build_system_prompt(&profile, false);
        let auto_sys = build_system_prompt(&profile, true);

        let plain_req = ChatRequest {
            model: ai_cfg.models.groq_chat.clone(),
            system_prompt: Some(plain_sys.clone()),
            user_text: user_prompt.clone(),
            image: None,
            stream: true,
            enable_browser_search: false,
        };
        let web_req = ChatRequest {
            model: ai_cfg.models.groq_web.clone(),
            system_prompt: Some(format!(
                "{plain_sys}\nIf you cannot find the answer online, reply exactly: Not found online."
            )),
            user_text: user_prompt,
            image: None,
            stream: true,
            enable_browser_search: true,
        };

        let result = match profile.web.mode {
            WebMode::Never => {
                self.run_chat_request(
                    &ai_cfg,
                    &handle,
                    &plain_req,
                    &ai_cfg.models.groq_chat,
                    "chat",
                    &on_emit,
                )
                .await
            }
            WebMode::Always => {
                if let Some(snap) = self.try_set_stage(&handle, "searching") {
                    on_emit(snap);
                }
                self.run_chat_request(
                    &ai_cfg,
                    &handle,
                    &web_req,
                    &ai_cfg.models.groq_web,
                    "web search",
                    &on_emit,
                )
                .await
            }
            WebMode::Auto => {
                let mut auto_req = plain_req.clone();
                auto_req.system_prompt = Some(auto_sys);
                let first = self
                    .try_auto_first_pass(&ai_cfg, &handle, &auto_req, &on_emit)
                    .await;
                match first {
                    AutoOutcome::Answered(resp) => Ok(resp),
                    AutoOutcome::Cancelled => Err(WallyError::Cancelled),
                    AutoOutcome::NeedsWeb => {
                        if let Some(snap) = self.try_clear_partial(&handle, "searching") {
                            on_emit(snap);
                        }
                        let web_res = self
                            .run_chat_request(
                                &ai_cfg,
                                &handle,
                                &web_req,
                                &ai_cfg.models.groq_web,
                                "web search",
                                &on_emit,
                            )
                            .await;
                        match web_res {
                            Ok(resp) => Ok(resp),
                            Err(WallyError::Cancelled) => Err(WallyError::Cancelled),
                            // Tally's web search fallback: if web search fails in Auto mode,
                            // still answer without it and clearly tag it "no web".
                            Err(_) => {
                                if let Some(snap) = self.try_clear_partial(&handle, "thinking") {
                                    on_emit(snap);
                                }
                                match self
                                    .run_chat_request(
                                        &ai_cfg,
                                        &handle,
                                        &plain_req,
                                        &ai_cfg.models.groq_chat,
                                        "chat",
                                        &on_emit,
                                    )
                                    .await
                                {
                                    Ok(mut fallback) => {
                                        fallback.executed_browser_search = false;
                                        fallback.fallback_no_web = true;
                                        fallback.sources.clear();
                                        Ok(fallback)
                                    }
                                    Err(e) => Err(e),
                                }
                            }
                        }
                    }
                    AutoOutcome::Failed(err) => Err(err),
                }
            }
        };

        match result {
            Ok(resp) => {
                let tags = format_web_tags(resp.executed_browser_search, resp.fallback_no_web);
                let sources = if profile.web.show_sources {
                    resp.sources
                } else {
                    Vec::new()
                };
                if let Some(snap) =
                    self.try_finish(&handle, resp.text, sources, tags, ai_cfg.follow_ups)
                {
                    on_emit(snap);
                }
            }
            Err(WallyError::Cancelled) => {}
            Err(err) => {
                if let Some(snap) = self.try_fail(&handle, err) {
                    on_emit(snap);
                }
            }
        }
    }

    async fn try_auto_first_pass<F>(
        &self,
        ai_cfg: &AiSettings,
        handle: &OpHandle,
        auto_req: &ChatRequest,
        on_emit: &F,
    ) -> AutoOutcome
    where
        F: Fn(AiSnapshot) + Send + Sync,
    {
        let Some(client) = &self.client else {
            return AutoOutcome::Failed(WallyError::NetworkDown);
        };
        let ep = self.endpoints();
        let deadline = tokio::time::Instant::now() + ep.operation_deadline;
        let groq_keys = match self.collect_candidates(KeyProvider::Groq) {
            Ok(k) => k,
            Err(e) => return AutoOutcome::Failed(e),
        };
        let gemini_keys = match self.collect_candidates(KeyProvider::Gemini) {
            Ok(k) => k,
            Err(e) => return AutoOutcome::Failed(e),
        };

        let mut plan: Vec<(KeyProvider, u8, String, String)> = Vec::new();
        if !ai_cfg.models.groq_chat.trim().is_empty() {
            for (slot, secret) in groq_keys {
                plan.push((
                    KeyProvider::Groq,
                    slot,
                    secret,
                    ai_cfg.models.groq_chat.trim().to_string(),
                ));
            }
        }
        let gem_model = ai_cfg.models.gemini_fallback.trim();
        if !gem_model.is_empty() {
            for (slot, secret) in gemini_keys {
                plan.push((KeyProvider::Gemini, slot, secret, gem_model.to_string()));
            }
        }
        if plan.is_empty() {
            return AutoOutcome::Failed(WallyError::NoKeysConfigured);
        }

        let mut last_err = WallyError::NetworkDown;
        for (provider, slot, api_key, model) in plan {
            if handle.token.is_cancelled() {
                return AutoOutcome::Cancelled;
            }
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            if remaining.is_zero() {
                return AutoOutcome::Failed(WallyError::TimedOut);
            }
            let base_url = match provider {
                KeyProvider::Groq => ep.groq_base_url.clone(),
                KeyProvider::Gemini => ep.gemini_base_url.clone(),
            };
            let ctx = CallContext {
                api_key,
                base_url,
                timeout: ep.first_token_timeout.min(remaining),
                cancel: handle.token.clone(),
            };
            let mut req = auto_req.clone();
            req.model = model.clone();
            let mut detector = NeedsWebDetector::new();
            let mut escalated = false;
            let res = client
                .chat_stream(provider, &ctx, &req, |delta| match detector.feed(delta) {
                    MarkerDecision::Hold => {}
                    MarkerDecision::Recognized => escalated = true,
                    MarkerDecision::Release(text) => {
                        if !text.is_empty() {
                            if let Some(snap) = self.try_append_delta(handle, &text) {
                                on_emit(snap);
                            }
                        }
                    }
                })
                .await;
            match detector.finish() {
                MarkerDecision::Recognized => escalated = true,
                MarkerDecision::Release(text) => {
                    if !text.is_empty() {
                        if let Some(snap) = self.try_append_delta(handle, &text) {
                            on_emit(snap);
                        }
                    }
                }
                MarkerDecision::Hold => {}
            }
            if handle.token.is_cancelled() {
                return AutoOutcome::Cancelled;
            }
            if escalated {
                return AutoOutcome::NeedsWeb;
            }
            match res {
                Ok(resp) => return AutoOutcome::Answered(resp),
                Err(ProviderError::Cancelled) => return AutoOutcome::Cancelled,
                Err(err) => {
                    last_err = err.to_wally_error(provider, slot, "chat", &model);
                    if let Some(snap) = self.try_clear_partial(handle, "thinking") {
                        on_emit(snap);
                    }
                }
            }
        }
        AutoOutcome::Failed(last_err)
    }

    /// Transcribes in-memory system audio across **Groq keys only** (NEVER Gemini), then runs
    /// the standard question/web-routing pipeline with `Heard` set.
    pub async fn execute_listen<F>(
        self: Arc<Self>,
        handle: OpHandle,
        samples: Vec<i16>,
        reused_transcript: Option<String>,
        ai_cfg: AiSettings,
        on_emit: F,
    ) where
        F: Fn(AiSnapshot) + Send + Sync + 'static,
    {
        let transcript = match reused_transcript {
            Some(t) if !t.trim().is_empty() => t.trim().to_string(),
            _ => {
                let trimmed = trim_silence(&samples, TARGET_SAMPLE_RATE, SILENCE_RMS_THRESHOLD);
                if !has_enough_speech(trimmed, TARGET_SAMPLE_RATE) {
                    if let Some(snap) = self.try_fail(&handle, WallyError::NothingHeardRecently) {
                        on_emit(snap);
                    }
                    return;
                }
                let wav = encode_wav_pcm16_mono(trimmed, TARGET_SAMPLE_RATE);
                let groq_keys = match self.collect_candidates(KeyProvider::Groq) {
                    Ok(k) => k,
                    Err(e) => {
                        if let Some(snap) = self.try_fail(&handle, e) {
                            on_emit(snap);
                        }
                        return;
                    }
                };
                if groq_keys.is_empty() {
                    if let Some(snap) = self.try_fail(&handle, WallyError::ListenNeedsGroqKey) {
                        on_emit(snap);
                    }
                    return;
                }
                let Some(client) = &self.client else {
                    if let Some(snap) = self.try_fail(&handle, WallyError::NetworkDown) {
                        on_emit(snap);
                    }
                    return;
                };
                let ep = self.endpoints();
                let stt_model = if ai_cfg.models.groq_stt.trim().is_empty() {
                    "whisper-large-v3-turbo"
                } else {
                    ai_cfg.models.groq_stt.trim()
                };
                let mut got: Option<String> = None;
                let mut last_err = WallyError::NetworkDown;
                for (slot, api_key) in groq_keys {
                    if handle.token.is_cancelled() {
                        return;
                    }
                    let ctx = CallContext {
                        api_key,
                        base_url: ep.groq_base_url.clone(),
                        timeout: Duration::from_secs(15),
                        cancel: handle.token.clone(),
                    };
                    match client.transcribe_groq(&ctx, stt_model, wav.clone()).await {
                        Ok(text) => {
                            got = Some(text);
                            break;
                        }
                        Err(ProviderError::Cancelled) => return,
                        Err(err) => {
                            last_err =
                                err.to_wally_error(KeyProvider::Groq, slot, "stt", stt_model);
                        }
                    }
                }
                let Some(raw_text) = got else {
                    if let Some(snap) = self.try_fail(&handle, last_err) {
                        on_emit(snap);
                    }
                    return;
                };
                if is_whisper_hallucination(&raw_text) {
                    if let Some(snap) = self.try_fail(&handle, WallyError::EmptyTranscript) {
                        on_emit(snap);
                    }
                    return;
                }
                raw_text.trim().to_string()
            }
        };

        if let Some(snap) = self.try_set_heard(&handle, transcript.clone()) {
            on_emit(snap);
        }
        let prompt = format!(
            "This is audio that was just playing on my computer (usually a meeting): \"{transcript}\". \
             If it contains a question or request, answer the most recent one. \
             Ignore anything that is not a question or request."
        );
        self.execute_question(handle, prompt, ai_cfg, on_emit).await;
    }

    pub async fn execute_see<F>(
        self: Arc<Self>,
        handle: OpHandle,
        reused_jpeg: Option<Vec<u8>>,
        ai_cfg: AiSettings,
        on_emit: F,
    ) where
        F: Fn(AiSnapshot) + Send + Sync + 'static,
    {
        let jpeg_bytes = match reused_jpeg {
            Some(bytes) if !bytes.is_empty() => bytes,
            _ => {
                let cap = tokio::task::spawn_blocking(crate::capture::capture_cursor_monitor).await;
                if handle.token.is_cancelled() {
                    return;
                }
                match cap {
                    Ok(Ok(img)) => {
                        if !self.try_set_see_image(&handle, img.jpeg_bytes.clone()) {
                            return;
                        }
                        img.jpeg_bytes
                    }
                    _ => {
                        if let Some(snap) = self.try_fail(&handle, WallyError::CaptureFailed) {
                            on_emit(snap);
                        }
                        return;
                    }
                }
            }
        };
        self.execute_image_request(
            handle,
            jpeg_bytes,
            SEE_USER_PROMPT,
            "from screen",
            ai_cfg,
            on_emit,
        )
        .await;
    }

    pub async fn execute_see_phone<F>(
        self: Arc<Self>,
        handle: OpHandle,
        jpeg_bytes: Vec<u8>,
        ai_cfg: AiSettings,
        on_emit: F,
    ) where
        F: Fn(AiSnapshot) + Send + Sync + 'static,
    {
        if jpeg_bytes.is_empty() {
            if let Some(snap) = self.try_fail(&handle, WallyError::NoPhonePicture) {
                on_emit(snap);
            }
            return;
        }
        self.execute_image_request(
            handle,
            jpeg_bytes,
            SEE_PHONE_USER_PROMPT,
            "Phone",
            ai_cfg,
            on_emit,
        )
        .await;
    }

    async fn execute_image_request<F>(
        self: Arc<Self>,
        handle: OpHandle,
        jpeg_bytes: Vec<u8>,
        user_prompt: &str,
        tag: &str,
        ai_cfg: AiSettings,
        on_emit: F,
    ) where
        F: Fn(AiSnapshot) + Send + Sync + 'static,
    {
        if let Some(snap) = self.try_set_stage(&handle, "thinking") {
            on_emit(snap);
        }
        let profile = crate::profiles::active_profile(&ai_cfg.profiles, &ai_cfg.active_profile);
        let req = ChatRequest {
            model: ai_cfg.models.groq_vision.clone(),
            system_prompt: Some(build_system_prompt(&profile, false)),
            user_text: user_prompt.to_string(),
            image: Some(ImagePart {
                mime_type: "image/jpeg".to_string(),
                bytes: jpeg_bytes,
            }),
            stream: true,
            enable_browser_search: false,
        };
        let res = self
            .run_chat_request(
                &ai_cfg,
                &handle,
                &req,
                &ai_cfg.models.groq_vision,
                "vision",
                &on_emit,
            )
            .await;
        match res {
            Ok(resp) => {
                if let Some(snap) = self.try_finish(
                    &handle,
                    resp.text,
                    Vec::new(),
                    vec![tag.to_string()],
                    ai_cfg.follow_ups,
                ) {
                    on_emit(snap);
                }
            }
            Err(WallyError::Cancelled) => {}
            Err(err) => {
                if let Some(snap) = self.try_fail(&handle, err) {
                    on_emit(snap);
                }
            }
        }
    }
}

enum AutoOutcome {
    Answered(crate::providers::ChatResponse),
    NeedsWeb,
    Cancelled,
    Failed(WallyError),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keystore::FakeKeyStore;

    #[test]
    fn panic_cancels_request_clears_retry_and_followups_and_collapses_history() {
        let ctrl = AiController::new(Arc::new(FakeKeyStore::default()));

        // Complete one question first (should survive Panic, collapsed).
        let (h1, _) = ctrl.start_question("First Q".to_string()).unwrap();
        let snap1 = ctrl
            .try_finish(&h1, "First A".to_string(), vec![], vec![], true)
            .unwrap();
        assert_eq!(snap1.history.len(), 1);
        assert!(!snap1.history_collapsed);
        assert_eq!(snap1.follow_up_count, 1);

        // Start a second request and stream a partial answer.
        let (h2, _) = ctrl.start_question("Second Q".to_string()).unwrap();
        ctrl.try_append_delta(&h2, "PARTIAL").unwrap();

        // Trigger Panic.
        let after = ctrl.panic_reset();
        assert!(!after.busy);
        assert!(h2.token.is_cancelled());
        assert_eq!(after.streaming_text, "");
        assert!(!after.can_retry);
        assert_eq!(after.follow_up_count, 0);
        // Completed history stays in memory, collapsed.
        assert_eq!(after.history.len(), 1);
        assert_eq!(after.history[0].answer, "First A");
        assert!(after.history_collapsed);

        // Late writes from the panicked request are rejected.
        assert!(ctrl.try_append_delta(&h2, "LATE").is_none());
        assert!(ctrl
            .try_finish(&h2, "LATE FINAL".to_string(), vec![], vec![], true)
            .is_none());
        assert!(ctrl.try_fail(&h2, WallyError::TimedOut).is_none());
        assert_eq!(ctrl.snapshot().history.len(), 1);
    }

    #[test]
    fn clear_history_and_new_topic_behave_per_spec() {
        let ctrl = AiController::new(Arc::new(FakeKeyStore::default()));
        let (h1, _) = ctrl.start_question("Q1".to_string()).unwrap();
        ctrl.try_finish(&h1, "A1".to_string(), vec![], vec![], true)
            .unwrap();
        assert_eq!(ctrl.snapshot().follow_up_count, 1);

        let after_topic = ctrl.new_topic();
        assert_eq!(after_topic.follow_up_count, 0);
        assert_eq!(after_topic.history.len(), 1);

        let after_clear = ctrl.clear_history();
        assert!(after_clear.history.is_empty());
        assert_eq!(after_clear.follow_up_count, 0);
    }

    #[test]
    fn panic_while_idle_twice_and_retry_after_panic_are_safe() {
        let ctrl = AiController::new(Arc::new(FakeKeyStore::default()));
        let s1 = ctrl.panic_reset();
        assert!(!s1.busy);
        assert!(s1.history.is_empty());
        assert!(!s1.can_retry);

        let s2 = ctrl.panic_reset();
        assert!(!s2.busy);
        assert_eq!(ctrl.start_retry().unwrap_err(), WallyError::NothingToRetry);
    }

    #[derive(Clone)]
    enum FakeReply {
        RateLimited,
        SseChunks(Vec<String>, Duration),
        Hang(Duration),
    }

    async fn spawn_fake_server(
        replies: std::collections::HashMap<String, FakeReply>,
    ) -> (String, Arc<Mutex<Vec<String>>>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let seen_auth = Arc::new(Mutex::new(Vec::new()));
        let seen_clone = Arc::clone(&seen_auth);

        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let replies = replies.clone();
                let seen = Arc::clone(&seen_clone);
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 8192];
                    let n = match sock.read(&mut buf).await {
                        Ok(n) if n > 0 => n,
                        _ => return,
                    };
                    let req_text = String::from_utf8_lossy(&buf[..n]).to_string();
                    let mut auth_key = String::new();
                    for line in req_text.lines() {
                        let lc = line.to_ascii_lowercase();
                        if let Some(rest) = lc.strip_prefix("authorization: bearer ") {
                            auth_key = line[line.len() - rest.len()..].trim().to_string();
                        } else if let Some(rest) = lc.strip_prefix("x-goog-api-key:") {
                            auth_key = line[line.len() - rest.len()..].trim().to_string();
                        }
                    }
                    seen.lock().unwrap().push(auth_key.clone());

                    let reply = replies
                        .get(&auth_key)
                        .or_else(|| replies.get("*"))
                        .cloned()
                        .unwrap_or(FakeReply::RateLimited);

                    match reply {
                        FakeReply::RateLimited => {
                            let resp = "HTTP/1.1 429 Too Many Requests\r\nRetry-After: 5\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}";
                            let _ = sock.write_all(resp.as_bytes()).await;
                        }
                        FakeReply::Hang(dur) => {
                            tokio::time::sleep(dur).await;
                        }
                        FakeReply::SseChunks(chunks, delay) => {
                            let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n";
                            let _ = sock.write_all(head.as_bytes()).await;
                            for ch in chunks {
                                if !delay.is_zero() {
                                    tokio::time::sleep(delay).await;
                                }
                                if sock.write_all(ch.as_bytes()).await.is_err() {
                                    break;
                                }
                            }
                        }
                    }
                });
            }
        });

        (format!("http://{addr}"), seen_auth)
    }

    fn groq_sse(text: &str) -> String {
        format!(
            "data: {{\"choices\":[{{\"delta\":{{\"content\":{:?}}}}}]}}\n\n",
            text
        )
    }

    fn gemini_sse(text: &str, thought: bool, finish: bool) -> String {
        let fin = if finish {
            ",\"finishReason\":\"STOP\""
        } else {
            ""
        };
        format!(
            "data: {{\"candidates\":[{{\"content\":{{\"parts\":[{{\"text\":{:?},\"thought\":{thought}}}]}}{fin}}}]}}\n\n",
            text
        )
    }

    fn ai_cfg(web_mode: WebMode, gemini_model: &str) -> AiSettings {
        let mut cfg = AiSettings::default();
        cfg.models.gemini_fallback = gemini_model.to_string();
        if let Some(p) = cfg.profiles.first_mut() {
            p.web.mode = web_mode;
        }
        cfg
    }

    #[test]
    fn fake_server_rate_limit_switches_to_second_groq_key() {
        let ks = Arc::new(FakeKeyStore::default());
        ks.set(KeyProvider::Groq, 1, "groq-rl").unwrap();
        ks.set(KeyProvider::Groq, 2, "groq-ok").unwrap();
        let ctrl = Arc::new(AiController::new(ks));

        let rt = ctrl.runtime_handle();
        let (url, seen) = rt.block_on(async {
            let mut map = std::collections::HashMap::new();
            map.insert("groq-rl".to_string(), FakeReply::RateLimited);
            map.insert(
                "groq-ok".to_string(),
                FakeReply::SseChunks(
                    vec![
                        groq_sse("Answer from slot 2"),
                        "data: [DONE]\n\n".to_string(),
                    ],
                    Duration::ZERO,
                ),
            );
            spawn_fake_server(map).await
        });
        ctrl.set_endpoints(ProviderEndpoints {
            groq_base_url: Some(url),
            gemini_base_url: None,
            first_token_timeout: Duration::from_secs(5),
            operation_deadline: Duration::from_secs(10),
        });

        let (h, _) = ctrl.start_question("Test failover".to_string()).unwrap();
        rt.block_on(Arc::clone(&ctrl).execute_question(
            h,
            "Test failover".to_string(),
            ai_cfg(WebMode::Auto, ""),
            |_| {},
        ));

        let snap = ctrl.snapshot();
        assert!(!snap.busy);
        assert_eq!(snap.error, None);
        assert_eq!(snap.history.len(), 1);
        assert_eq!(snap.history[0].answer, "Answer from slot 2");
        assert_eq!(
            *seen.lock().unwrap(),
            vec!["groq-rl".to_string(), "groq-ok".to_string()]
        );
    }

    #[test]
    fn fake_server_falls_back_to_gemini_and_skips_thought_parts() {
        let ks = Arc::new(FakeKeyStore::default());
        ks.set(KeyProvider::Groq, 1, "groq-rl").unwrap();
        ks.set(KeyProvider::Gemini, 1, "gem-ok").unwrap();
        let ctrl = Arc::new(AiController::new(ks));

        let rt = ctrl.runtime_handle();
        let (url, seen) = rt.block_on(async {
            let mut map = std::collections::HashMap::new();
            map.insert("groq-rl".to_string(), FakeReply::RateLimited);
            map.insert(
                "gem-ok".to_string(),
                FakeReply::SseChunks(
                    vec![
                        gemini_sse("HIDDEN_THOUGHT", true, false),
                        gemini_sse("Gemini final answer.", false, true),
                    ],
                    Duration::ZERO,
                ),
            );
            spawn_fake_server(map).await
        });
        ctrl.set_endpoints(ProviderEndpoints {
            groq_base_url: Some(url.clone()),
            gemini_base_url: Some(url),
            first_token_timeout: Duration::from_secs(5),
            operation_deadline: Duration::from_secs(10),
        });

        let (h, _) = ctrl.start_question("Need fallback".to_string()).unwrap();
        rt.block_on(Arc::clone(&ctrl).execute_question(
            h,
            "Need fallback".to_string(),
            ai_cfg(WebMode::Auto, "fake-gemini-model"),
            |_| {},
        ));

        let snap = ctrl.snapshot();
        assert_eq!(snap.error, None);
        assert_eq!(snap.history.len(), 1);
        assert_eq!(snap.history[0].answer, "Gemini final answer.");
        assert!(!snap.history[0].answer.contains("HIDDEN_THOUGHT"));
        assert_eq!(
            *seen.lock().unwrap(),
            vec!["groq-rl".to_string(), "gem-ok".to_string()]
        );
    }

    #[test]
    fn fake_server_auto_mode_escalates_needs_web_and_returns_full_url() {
        let ks = Arc::new(FakeKeyStore::default());
        ks.set(KeyProvider::Groq, 1, "groq-web").unwrap();
        let ctrl = Arc::new(AiController::new(ks));
        let calls = Arc::new(Mutex::new(0usize));
        let calls_ref = Arc::clone(&calls);

        let rt = ctrl.runtime_handle();
        let url = rt.block_on(async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            tokio::spawn(async move {
                loop {
                    let Ok((mut sock, _)) = listener.accept().await else {
                        break;
                    };
                    let c = Arc::clone(&calls_ref);
                    tokio::spawn(async move {
                        let mut buf = vec![0u8; 8192];
                        let _ = sock.read(&mut buf).await;
                        let n = {
                            let mut g = c.lock().unwrap();
                            *g += 1;
                            *g
                        };
                        let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n";
                        let _ = sock.write_all(head.as_bytes()).await;
                        if n == 1 {
                            let _ = sock.write_all(groq_sse("NEEDS_").as_bytes()).await;
                            let _ = sock.write_all(groq_sse("WEB").as_bytes()).await;
                            let _ = sock.write_all(b"data: [DONE]\n\n").await;
                        } else {
                            let chunk = "data: {\"choices\":[{\"delta\":{\"content\":\"42 USD\",\"executed_tools\":[{\"name\":\"browser.search\",\"search_results\":{\"results\":[{\"url\":\"https://example.com/price\"}]}}]}}]}\n\n";
                            let _ = sock.write_all(chunk.as_bytes()).await;
                            let _ = sock.write_all(b"data: [DONE]\n\n").await;
                        }
                    });
                }
            });
            format!("http://{addr}")
        });
        ctrl.set_endpoints(ProviderEndpoints {
            groq_base_url: Some(url),
            gemini_base_url: None,
            first_token_timeout: Duration::from_secs(5),
            operation_deadline: Duration::from_secs(10),
        });

        let (h, _) = ctrl.start_question("Latest price?".to_string()).unwrap();
        rt.block_on(Arc::clone(&ctrl).execute_question(
            h,
            "Latest price?".to_string(),
            ai_cfg(WebMode::Auto, ""),
            |_| {},
        ));

        let snap = ctrl.snapshot();
        assert_eq!(snap.history.len(), 1);
        assert_eq!(snap.history[0].answer, "42 USD");
        assert_eq!(snap.history[0].sources, vec!["https://example.com/price"]);
        assert_eq!(snap.history[0].tags, vec!["from web"]);
    }

    #[test]
    fn fake_server_timeout_reports_timed_out() {
        let ks = Arc::new(FakeKeyStore::default());
        ks.set(KeyProvider::Groq, 1, "hang").unwrap();
        let ctrl = Arc::new(AiController::new(ks));

        let rt = ctrl.runtime_handle();
        let (url, _) = rt.block_on(async {
            let mut map = std::collections::HashMap::new();
            map.insert("hang".to_string(), FakeReply::Hang(Duration::from_secs(5)));
            spawn_fake_server(map).await
        });
        ctrl.set_endpoints(ProviderEndpoints {
            groq_base_url: Some(url),
            gemini_base_url: None,
            first_token_timeout: Duration::from_millis(120),
            operation_deadline: Duration::from_secs(2),
        });

        let (h, _) = ctrl.start_question("Will timeout".to_string()).unwrap();
        rt.block_on(Arc::clone(&ctrl).execute_question(
            h,
            "Will timeout".to_string(),
            ai_cfg(WebMode::Never, ""),
            |_| {},
        ));

        let snap = ctrl.snapshot();
        assert!(!snap.busy);
        assert_eq!(snap.stage, "error");
        assert_eq!(
            snap.error.as_deref(),
            Some("Timed out. Click Retry to try again.")
        );
        assert!(snap.history.is_empty());
    }

    #[test]
    fn fake_server_cancel_stops_active_stream_cleanly() {
        let ks = Arc::new(FakeKeyStore::default());
        ks.set(KeyProvider::Groq, 1, "slow").unwrap();
        let ctrl = Arc::new(AiController::new(ks));

        let rt = ctrl.runtime_handle();
        let (url, _) = rt.block_on(async {
            let mut map = std::collections::HashMap::new();
            map.insert(
                "slow".to_string(),
                FakeReply::SseChunks(
                    vec![
                        groq_sse("First chunk "),
                        groq_sse("SHOULD_NOT_APPEAR"),
                        "data: [DONE]\n\n".to_string(),
                    ],
                    Duration::from_millis(250),
                ),
            );
            spawn_fake_server(map).await
        });
        ctrl.set_endpoints(ProviderEndpoints {
            groq_base_url: Some(url),
            gemini_base_url: None,
            first_token_timeout: Duration::from_secs(5),
            operation_deadline: Duration::from_secs(10),
        });

        let (h, _) = ctrl.start_question("Cancel me".to_string()).unwrap();
        let ctrl_task = Arc::clone(&ctrl);
        let task = rt.spawn(ctrl_task.execute_question(
            h,
            "Cancel me".to_string(),
            ai_cfg(WebMode::Never, ""),
            |_| {},
        ));
        rt.block_on(async {
            tokio::time::sleep(Duration::from_millis(60)).await;
            let after_cancel = ctrl.cancel();
            assert!(!after_cancel.busy);
            assert_eq!(after_cancel.error, None);
            let _ = task.await;
        });

        let snap = ctrl.snapshot();
        assert!(!snap.busy);
        assert_eq!(snap.error, None);
        assert_eq!(snap.streaming_text, "");
        assert!(snap.history.is_empty());
    }

    #[test]
    fn fake_server_panic_ignores_late_chunks_and_collapses_completed_history() {
        let ks = Arc::new(FakeKeyStore::default());
        ks.set(KeyProvider::Groq, 1, "slow").unwrap();
        let ctrl = Arc::new(AiController::new(ks));

        let (done_h, _) = ctrl.start_question("Earlier Q".to_string()).unwrap();
        ctrl.try_finish(&done_h, "Earlier A".to_string(), vec![], vec![], true)
            .unwrap();

        let rt = ctrl.runtime_handle();
        let (url, _) = rt.block_on(async {
            let mut map = std::collections::HashMap::new();
            map.insert(
                "slow".to_string(),
                FakeReply::SseChunks(
                    vec![
                        groq_sse("PARTIAL_TEXT "),
                        groq_sse("LATE_AFTER_PANIC"),
                        "data: [DONE]\n\n".to_string(),
                    ],
                    Duration::from_millis(120),
                ),
            );
            spawn_fake_server(map).await
        });
        ctrl.set_endpoints(ProviderEndpoints {
            groq_base_url: Some(url),
            gemini_base_url: None,
            first_token_timeout: Duration::from_secs(5),
            operation_deadline: Duration::from_secs(10),
        });

        let (h, _) = ctrl.start_question("In flight".to_string()).unwrap();
        let ctrl_task = Arc::clone(&ctrl);
        let task = rt.spawn(ctrl_task.execute_question(
            h.clone(),
            "In flight".to_string(),
            ai_cfg(WebMode::Never, ""),
            |_| {},
        ));
        rt.block_on(async {
            tokio::time::sleep(Duration::from_millis(180)).await;
            let panicked = ctrl.panic_reset();
            assert!(!panicked.busy);
            assert!(h.token.is_cancelled());
            assert_eq!(panicked.streaming_text, "");
            assert!(!panicked.can_retry);
            assert_eq!(panicked.follow_up_count, 0);
            assert!(panicked.history_collapsed);
            let _ = task.await;
            tokio::time::sleep(Duration::from_millis(180)).await;
        });

        let final_snap = ctrl.snapshot();
        assert_eq!(final_snap.history.len(), 1);
        assert_eq!(final_snap.history[0].answer, "Earlier A");
        assert!(final_snap.history_collapsed);
        assert_eq!(final_snap.streaming_text, "");
        assert!(!final_snap.can_retry);
    }

    #[test]
    fn fake_server_auto_mode_web_search_failure_falls_back_to_no_web() {
        let ks = Arc::new(FakeKeyStore::default());
        ks.set(KeyProvider::Groq, 1, "groq-fb").unwrap();
        let ctrl = Arc::new(AiController::new(ks));
        let calls = Arc::new(Mutex::new(0usize));
        let calls_ref = Arc::clone(&calls);

        let rt = ctrl.runtime_handle();
        let url = rt.block_on(async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            tokio::spawn(async move {
                loop {
                    let Ok((mut sock, _)) = listener.accept().await else {
                        break;
                    };
                    let c = Arc::clone(&calls_ref);
                    tokio::spawn(async move {
                        let mut buf = vec![0u8; 8192];
                        let _ = sock.read(&mut buf).await;
                        let n = {
                            let mut g = c.lock().unwrap();
                            *g += 1;
                            *g
                        };
                        if n == 1 {
                            let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n";
                            let _ = sock.write_all(head.as_bytes()).await;
                            let _ = sock.write_all(groq_sse("NEEDS_WEB").as_bytes()).await;
                            let _ = sock.write_all(b"data: [DONE]\n\n").await;
                        } else if n == 2 {
                            // Web search attempt fails with tool_use_failed.
                            let body = r#"{"error":{"code":"tool_use_failed"}}"#;
                            let resp = format!(
                                "HTTP/1.1 400 Bad Request\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                                body.len(),
                                body
                            );
                            let _ = sock.write_all(resp.as_bytes()).await;
                        } else {
                            // Plain fallback succeeds!
                            let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n";
                            let _ = sock.write_all(head.as_bytes()).await;
                            let _ = sock
                                .write_all(groq_sse("Fallback answer without web.").as_bytes())
                                .await;
                            let _ = sock.write_all(b"data: [DONE]\n\n").await;
                        }
                    });
                }
            });
            format!("http://{addr}")
        });
        ctrl.set_endpoints(ProviderEndpoints {
            groq_base_url: Some(url),
            gemini_base_url: None,
            first_token_timeout: Duration::from_secs(5),
            operation_deadline: Duration::from_secs(10),
        });

        let (h, _) = ctrl.start_question("Need latest info".to_string()).unwrap();
        rt.block_on(Arc::clone(&ctrl).execute_question(
            h,
            "Need latest info".to_string(),
            ai_cfg(WebMode::Auto, ""),
            |_| {},
        ));

        let snap = ctrl.snapshot();
        assert_eq!(snap.error, None);
        assert_eq!(snap.history.len(), 1);
        assert_eq!(snap.history[0].answer, "Fallback answer without web.");
        assert_eq!(snap.history[0].tags, vec!["no web"]);
        assert!(snap.history[0].sources.is_empty());
    }

    #[test]
    fn listen_rejects_meeting_off_silence_and_gemini_only_keys() {
        let ks = Arc::new(FakeKeyStore::default());
        ks.set(KeyProvider::Gemini, 1, "only-gemini").unwrap();
        let ctrl = Arc::new(AiController::new(ks));

        // Meeting off -> MeetingModeOff.
        assert_eq!(
            ctrl.start_listen(false).unwrap_err(),
            WallyError::MeetingModeOff
        );

        // Silent buffer -> NothingHeardRecently.
        let (h1, _) = ctrl.start_listen(true).unwrap();
        let rt = ctrl.runtime_handle();
        rt.block_on(Arc::clone(&ctrl).execute_listen(
            h1,
            vec![0i16; TARGET_SAMPLE_RATE as usize * 2],
            None,
            ai_cfg(WebMode::Never, "gem"),
            |_| {},
        ));
        assert_eq!(
            ctrl.snapshot().error.as_deref(),
            Some("Nothing heard recently.")
        );

        // Loud audio with only a Gemini key -> ListenNeedsGroqKey (never sends audio to Gemini!).
        let (h2, _) = ctrl.start_listen(true).unwrap();
        rt.block_on(Arc::clone(&ctrl).execute_listen(
            h2,
            vec![4000i16; TARGET_SAMPLE_RATE as usize * 2],
            None,
            ai_cfg(WebMode::Never, "gem"),
            |_| {},
        ));
        assert_eq!(
            ctrl.snapshot().error.as_deref(),
            Some("Listen needs a Groq key. Add one in Settings.")
        );
    }

    #[test]
    fn fake_server_listen_stt_fails_over_between_groq_keys_and_sets_heard() {
        let ks = Arc::new(FakeKeyStore::default());
        ks.set(KeyProvider::Groq, 1, "stt-rl").unwrap();
        ks.set(KeyProvider::Groq, 2, "stt-ok").unwrap();
        let ctrl = Arc::new(AiController::new(ks));
        let seen = Arc::new(Mutex::new(Vec::<(String, String)>::new()));
        let seen_ref = Arc::clone(&seen);

        let rt = ctrl.runtime_handle();
        let url = rt.block_on(async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            tokio::spawn(async move {
                loop {
                    let Ok((mut sock, _)) = listener.accept().await else {
                        break;
                    };
                    let s = Arc::clone(&seen_ref);
                    tokio::spawn(async move {
                        let mut buf = vec![0u8; 65536];
                        let n = match sock.read(&mut buf).await {
                            Ok(n) if n > 0 => n,
                            _ => return,
                        };
                        let head_text = String::from_utf8_lossy(&buf[..n]).to_string();
                        let first_line = head_text.lines().next().unwrap_or("").to_string();
                        let mut auth = String::new();
                        for line in head_text.lines() {
                            if let Some(rest) = line
                                .to_ascii_lowercase()
                                .strip_prefix("authorization: bearer ")
                            {
                                auth = line[line.len() - rest.len()..].trim().to_string();
                            }
                        }
                        s.lock().unwrap().push((first_line.clone(), auth.clone()));
                        if first_line.contains("/audio/transcriptions") {
                            if auth == "stt-rl" {
                                let resp = "HTTP/1.1 429 Too Many Requests\r\nRetry-After: 2\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}";
                                let _ = sock.write_all(resp.as_bytes()).await;
                            } else {
                                let body = r#"{"text":"What is our renewal date?"}"#;
                                let resp = format!(
                                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                                    body.len(),
                                    body
                                );
                                let _ = sock.write_all(resp.as_bytes()).await;
                            }
                        } else {
                            let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n";
                            let _ = sock.write_all(head.as_bytes()).await;
                            let _ = sock
                                .write_all(groq_sse("March 15.").as_bytes())
                                .await;
                            let _ = sock.write_all(b"data: [DONE]\n\n").await;
                        }
                    });
                }
            });
            format!("http://{addr}")
        });

        ctrl.set_endpoints(ProviderEndpoints {
            groq_base_url: Some(url),
            gemini_base_url: None,
            first_token_timeout: Duration::from_secs(5),
            operation_deadline: Duration::from_secs(10),
        });

        let (h, _) = ctrl.start_listen(true).unwrap();
        rt.block_on(Arc::clone(&ctrl).execute_listen(
            h,
            vec![4000i16; TARGET_SAMPLE_RATE as usize * 2],
            None,
            ai_cfg(WebMode::Never, ""),
            |_| {},
        ));

        let snap = ctrl.snapshot();
        assert_eq!(snap.error, None);
        assert_eq!(snap.history.len(), 1);
        assert_eq!(
            snap.history[0].heard.as_deref(),
            Some("What is our renewal date?")
        );
        assert_eq!(snap.history[0].answer, "March 15.");

        let calls = seen.lock().unwrap();
        assert!(calls[0].0.contains("/audio/transcriptions") && calls[0].1 == "stt-rl");
        assert!(calls[1].0.contains("/audio/transcriptions") && calls[1].1 == "stt-ok");
    }

    #[test]
    fn see_phone_rejects_when_busy() {
        let ctrl = AiController::new(Arc::new(FakeKeyStore::default()));
        let (h_active, _) = ctrl.start_question("Active question".to_string()).unwrap();
        let err = ctrl
            .start_see_phone(vec![0xFF, 0xD8, 0xFF, 0xD9])
            .unwrap_err();
        assert_eq!(err, WallyError::Busy);

        // Active question is untouched and can still finish cleanly.
        assert!(!h_active.token.is_cancelled());
        let done = ctrl
            .try_finish(
                &h_active,
                "Active answer".to_string(),
                vec![],
                vec![],
                false,
            )
            .unwrap();
        assert_eq!(done.history.len(), 1);
        assert_eq!(done.history[0].prompt_label, "Active question");
        assert_eq!(done.history[0].answer, "Active answer");
    }

    #[test]
    fn see_phone_retry_resends_after_stop_and_panic_erases_it() {
        let ctrl = AiController::new(Arc::new(FakeKeyStore::default()));
        let phone_bytes = vec![0xFF, 0xD8, 0x01, 0x02, 0xFF, 0xD9];

        let (h1, _) = ctrl.start_see_phone(phone_bytes.clone()).unwrap();
        assert_eq!(h1.kind, "phone");
        assert_eq!(h1.prompt_label, "Phone picture");
        let after_finish = ctrl
            .try_finish(
                &h1,
                "First phone answer".to_string(),
                vec![],
                vec!["Phone".to_string()],
                true,
            )
            .unwrap();
        assert!(after_finish.can_retry);
        assert_eq!(after_finish.history[0].tags, vec!["Phone"]);

        // Even after phone Stop, Retry may resend the last phone picture.
        let (h_retry, last, _) = ctrl.start_retry().unwrap();
        assert_eq!(h_retry.kind, "phone");
        assert_eq!(h_retry.prompt_label, "Phone picture");
        assert_eq!(last, LastInput::PhoneImage(phone_bytes));

        // Panic cancels active retry, erases stored phone image, and blocks future Retry.
        let after_panic = ctrl.panic_reset();
        assert!(h_retry.token.is_cancelled());
        assert!(!after_panic.can_retry);
        assert!(after_panic.history_collapsed);
        assert_eq!(ctrl.start_retry().unwrap_err(), WallyError::NothingToRetry);
        assert!(ctrl
            .try_finish(
                &h_retry,
                "LATE PHONE ANSWER".to_string(),
                vec![],
                vec!["Phone".to_string()],
                true
            )
            .is_none());
    }

    #[test]
    fn see_phone_cancel_discards_partial_and_keeps_retry() {
        let ctrl = AiController::new(Arc::new(FakeKeyStore::default()));
        let phone_bytes = vec![0xFF, 0xD8, 0xAA, 0xBB, 0xFF, 0xD9];

        let (h1, _) = ctrl.start_see_phone(phone_bytes.clone()).unwrap();
        ctrl.try_append_delta(&h1, "PARTIAL PHONE").unwrap();

        let after_cancel = ctrl.cancel();
        assert!(!after_cancel.busy);
        assert!(h1.token.is_cancelled());
        assert_eq!(after_cancel.streaming_text, "");
        assert!(after_cancel.history.is_empty());
        assert!(after_cancel.can_retry);

        // Late chunk from cancelled request is rejected.
        assert!(ctrl.try_append_delta(&h1, "LATE").is_none());

        // Retry still has the exact phone picture bytes.
        let (_h2, last, _) = ctrl.start_retry().unwrap();
        assert_eq!(last, LastInput::PhoneImage(phone_bytes));
    }

    #[test]
    fn fake_server_see_phone_uses_vision_and_tags_phone() {
        let ks = Arc::new(FakeKeyStore::default());
        ks.set(KeyProvider::Groq, 1, "vision-ok").unwrap();
        let ctrl = Arc::new(AiController::new(ks));
        let body_seen = Arc::new(Mutex::new(String::new()));
        let body_ref = Arc::clone(&body_seen);
        let phone_bytes = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, 0xFF, 0xD9];

        let rt = ctrl.runtime_handle();
        let url = rt.block_on(async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            tokio::spawn(async move {
                if let Ok((mut sock, _)) = listener.accept().await {
                    let mut buf = vec![0u8; 65536];
                    if let Ok(n) = sock.read(&mut buf).await {
                        *body_ref.lock().unwrap() = String::from_utf8_lossy(&buf[..n]).to_string();
                    }
                    let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n";
                    let _ = sock.write_all(head.as_bytes()).await;
                    let _ = sock.write_all(groq_sse("Phone answer: 42.").as_bytes()).await;
                    let _ = sock.write_all(b"data: [DONE]\n\n").await;
                }
            });
            format!("http://{addr}")
        });

        ctrl.set_endpoints(ProviderEndpoints {
            groq_base_url: Some(url),
            gemini_base_url: None,
            first_token_timeout: Duration::from_secs(5),
            operation_deadline: Duration::from_secs(10),
        });

        let (h, _) = ctrl.start_see_phone(phone_bytes).unwrap();
        rt.block_on(Arc::clone(&ctrl).execute_see_phone(
            h,
            vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, 0xFF, 0xD9],
            ai_cfg(WebMode::Never, ""),
            |_| {},
        ));

        let snap = ctrl.snapshot();
        assert_eq!(snap.error, None);
        assert_eq!(snap.history.len(), 1);
        assert_eq!(snap.history[0].kind, "phone");
        assert_eq!(snap.history[0].prompt_label, "Phone picture");
        assert_eq!(snap.history[0].tags, vec!["Phone"]);
        assert_eq!(snap.history[0].answer, "Phone answer: 42.");

        let raw_req = body_seen.lock().unwrap();
        assert!(raw_req.contains("data:image/jpeg;base64,"));
        assert!(raw_req.contains("This is my phone screen."));
    }
}
