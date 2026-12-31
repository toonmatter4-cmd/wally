//! Step 2A AI controller: serialized operations, Ask (typed question), See (screen capture),
//! Retry, Cancel, Follow-ups (last 3 turns), memory-only History, and Panic reset.
//!
//! All state writes from async tasks are guarded by `epoch` + `op_id` + `CancellationToken` so
//! cancelled or panicked requests can never leak partial or late results onto the UI.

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

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryItem {
    pub id: u64,
    pub kind: String,
    pub prompt_label: String,
    pub answer: String,
    pub sources: Vec<String>,
    pub tags: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LastInput {
    Question(String),
    Screenshot(Vec<u8>),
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
            history: self.history.clone(),
            history_collapsed: self.history_collapsed,
            can_retry: self.last_input.is_some(),
            follow_up_count: self.follow_ups.len(),
        }
    }
}

pub struct AiController {
    inner: Mutex<AiInner>,
    pub keystore: Arc<dyn KeyStore>,
    pub client: Option<ProviderClient>,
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
            runtime,
        }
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
        let (kind, label) = match &last {
            LastInput::Question(q) => ("ask".to_string(), q.clone()),
            LastInput::Screenshot(_) => ("see".to_string(), "Screen capture".to_string()),
        };
        s.stage = "thinking".to_string();
        s.streaming_text.clear();
        s.streaming_label = label.clone();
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
        s.history.insert(
            0,
            HistoryItem {
                id,
                kind: h.kind.clone(),
                prompt_label: h.prompt_label.clone(),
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
        let deadline = tokio::time::Instant::now() + OPERATION_DEADLINE;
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
            if remaining < Duration::from_secs(2) {
                return Err(WallyError::TimedOut);
            }
            let ctx = CallContext {
                api_key,
                base_url: None,
                timeout: FIRST_TOKEN_TIMEOUT.min(remaining),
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
        let groq_keys = match self.collect_candidates(KeyProvider::Groq) {
            Ok(k) => k,
            Err(e) => return AutoOutcome::Failed(e),
        };
        let gemini_keys = match self.collect_candidates(KeyProvider::Gemini) {
            Ok(k) => k,
            Err(e) => return AutoOutcome::Failed(e),
        };
        let Some((provider, slot, api_key, model)) = groq_keys
            .into_iter()
            .next()
            .filter(|_| !ai_cfg.models.groq_chat.trim().is_empty())
            .map(|(s, k)| {
                (
                    KeyProvider::Groq,
                    s,
                    k,
                    ai_cfg.models.groq_chat.trim().to_string(),
                )
            })
            .or_else(|| {
                let gem_m = ai_cfg.models.gemini_fallback.trim();
                if gem_m.is_empty() {
                    None
                } else {
                    gemini_keys
                        .into_iter()
                        .next()
                        .map(|(s, k)| (KeyProvider::Gemini, s, k, gem_m.to_string()))
                }
            })
        else {
            return AutoOutcome::Failed(WallyError::NoKeysConfigured);
        };

        let ctx = CallContext {
            api_key,
            base_url: None,
            timeout: FIRST_TOKEN_TIMEOUT,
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
            Ok(resp) => AutoOutcome::Answered(resp),
            Err(ProviderError::Cancelled) => AutoOutcome::Cancelled,
            Err(err) => AutoOutcome::Failed(err.to_wally_error(provider, slot, "chat", &model)),
        }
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
        if let Some(snap) = self.try_set_stage(&handle, "thinking") {
            on_emit(snap);
        }
        let profile = crate::profiles::active_profile(&ai_cfg.profiles, &ai_cfg.active_profile);
        let req = ChatRequest {
            model: ai_cfg.models.groq_vision.clone(),
            system_prompt: Some(build_system_prompt(&profile, false)),
            user_text: SEE_USER_PROMPT.to_string(),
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
                    vec!["from screen".to_string()],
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
}
