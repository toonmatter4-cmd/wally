//! Groq and Gemini HTTP adapters with SSE streaming, redirects disabled, and strict parameter rules.
//! Ported from `reference/tally/src-tauri/src/providers/`.

use crate::errors::WallyError;
use crate::keystore::KeyProvider;
use crate::web_routing;
use base64::Engine;
use futures_util::StreamExt;
use serde_json::{json, Value};
use std::time::Duration;
use tokio_util::sync::CancellationToken;

pub const DEFAULT_GROQ_BASE_URL: &str = "https://api.groq.com";
pub const DEFAULT_GEMINI_BASE_URL: &str = "https://generativelanguage.googleapis.com";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImagePart {
    pub mime_type: String,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatRequest {
    pub model: String,
    pub system_prompt: Option<String>,
    pub user_text: String,
    pub image: Option<ImagePart>,
    pub stream: bool,
    pub enable_browser_search: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatResponse {
    pub text: String,
    pub executed_browser_search: bool,
    pub sources: Vec<String>,
    pub fallback_no_web: bool,
}

#[derive(Clone, Debug)]
pub struct CallContext {
    pub api_key: String,
    pub base_url: Option<String>,
    pub timeout: Duration,
    pub cancel: CancellationToken,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProviderError {
    Unauthorized,
    RateLimited { retry_after_secs: Option<u64> },
    ModelRetired { model_id: String },
    CapabilityUnsupported { detail: String },
    BadRequest { detail: String },
    ToolUseFailed,
    ServerError { status: u16 },
    Network,
    TimedOut,
    Cancelled,
    MalformedResponse,
}

impl ProviderError {
    pub fn to_wally_error(
        &self,
        provider: KeyProvider,
        slot: u8,
        task: &str,
        model: &str,
    ) -> WallyError {
        match self {
            Self::Unauthorized => WallyError::KeyInvalid {
                provider: provider.display_name().to_string(),
                slot,
            },
            Self::RateLimited { retry_after_secs } => WallyError::AllKeysExhausted {
                retry_after_secs: retry_after_secs.unwrap_or(30),
            },
            Self::ModelRetired { model_id } => WallyError::ModelRetired {
                model_id: model_id.clone(),
            },
            Self::CapabilityUnsupported { .. } => WallyError::ModelLacksCapability {
                model_id: model.to_string(),
                task: task.to_string(),
            },
            Self::BadRequest { detail } => WallyError::BadRequest {
                detail: detail.clone(),
            },
            Self::ToolUseFailed
            | Self::ServerError { .. }
            | Self::MalformedResponse
            | Self::Network => WallyError::NetworkDown,
            Self::TimedOut => WallyError::TimedOut,
            Self::Cancelled => WallyError::Cancelled,
        }
    }
}

pub fn sanitize_detail(text: &str, api_key: &str) -> String {
    let mut out = text.to_string();
    let trimmed = api_key.trim();
    if !trimmed.is_empty() {
        out = out.replace(trimmed, "[redacted]");
    }
    while let Some(start) = out.find("data:image/") {
        let rest = &out[start..];
        let end = rest
            .find(|c: char| c.is_whitespace() || c == '"' || c == '\'' || c == ')' || c == '}')
            .unwrap_or(rest.len());
        out.replace_range(start..start + end, "[image-data-removed]");
    }
    out.chars().take(200).collect()
}

fn short_detail(body: &str, api_key: &str) -> String {
    let raw = serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|v| {
            v.get("error")
                .and_then(|e| e.get("message"))
                .and_then(Value::as_str)
                .map(ToString::to_string)
        })
        .unwrap_or_else(|| body.trim().to_string());
    sanitize_detail(&raw, api_key)
}

pub fn classify_400(body: &str, api_key: &str) -> ProviderError {
    let lower = body.to_ascii_lowercase();
    if lower.contains("tool_use_failed")
        || lower.contains("tool choice is required, but model did not call a tool")
    {
        return ProviderError::ToolUseFailed;
    }
    let cap_hints = [
        "does not support image",
        "does not support vision",
        "does not support multimodal",
        "not support image",
        "image input is not supported",
        "image input not supported",
        "vision is not supported",
        "vision not supported",
        "multimodal is not supported",
        "is not a vision model",
        "not a vision model",
        "does not support tool",
    ];
    if cap_hints.iter().any(|h| lower.contains(h)) {
        return ProviderError::CapabilityUnsupported {
            detail: short_detail(body, api_key),
        };
    }
    ProviderError::BadRequest {
        detail: short_detail(body, api_key),
    }
}

pub fn map_http_error(
    status: u16,
    retry_after: Option<&str>,
    body: &str,
    model_id: &str,
    api_key: &str,
) -> ProviderError {
    match status {
        401 | 403 => ProviderError::Unauthorized,
        429 => ProviderError::RateLimited {
            retry_after_secs: retry_after.and_then(|s| s.trim().parse::<u64>().ok()),
        },
        404 => ProviderError::ModelRetired {
            model_id: model_id.to_string(),
        },
        400 => classify_400(body, api_key),
        s if s >= 500 => ProviderError::ServerError { status: s },
        _ => ProviderError::MalformedResponse,
    }
}

pub fn build_http_client() -> Result<reqwest::Client, ProviderError> {
    static INIT: std::sync::Once = std::sync::Once::new();
    INIT.call_once(|| {
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| ProviderError::Network)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SseEvent {
    Data(String),
    Error(String),
    Done,
}

#[derive(Default)]
pub struct SseParser {
    buffer: String,
    current_event: Option<String>,
    saw_done: bool,
}

impl SseParser {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn saw_done(&self) -> bool {
        self.saw_done
    }

    pub fn feed(&mut self, chunk: &str) -> Vec<SseEvent> {
        self.buffer.push_str(chunk);
        let mut events = Vec::new();
        while let Some(pos) = self.buffer.find('\n') {
            let line = self.buffer[..pos].trim_end_matches('\r').to_string();
            self.buffer.drain(..=pos);
            if let Some(ev) = self.parse_line(&line) {
                if ev == SseEvent::Done {
                    self.saw_done = true;
                }
                events.push(ev);
            }
        }
        events
    }

    pub fn finish(&mut self) -> Vec<SseEvent> {
        if self.buffer.is_empty() {
            return Vec::new();
        }
        let line = std::mem::take(&mut self.buffer);
        let line = line.trim_end_matches('\r');
        match self.parse_line(line) {
            Some(ev) => {
                if ev == SseEvent::Done {
                    self.saw_done = true;
                }
                vec![ev]
            }
            None => Vec::new(),
        }
    }

    fn parse_line(&mut self, line: &str) -> Option<SseEvent> {
        if line.is_empty() {
            self.current_event = None;
            return None;
        }
        if line.starts_with(':') {
            return None;
        }
        if let Some(ev_name) = line.strip_prefix("event:") {
            self.current_event = Some(ev_name.trim().to_ascii_lowercase());
            return None;
        }
        let rest = line.strip_prefix("data:")?;
        let payload = rest.strip_prefix(' ').unwrap_or(rest).trim();
        if payload.is_empty() {
            return None;
        }
        if payload == "[DONE]" {
            self.current_event = None;
            return Some(SseEvent::Done);
        }
        if self.current_event.as_deref() == Some("error") {
            return Some(SseEvent::Error(payload.to_string()));
        }
        Some(SseEvent::Data(payload.to_string()))
    }
}

async fn await_cancellable<F, T>(fut: F, ctx: &CallContext) -> Result<T, ProviderError>
where
    F: std::future::Future<Output = Result<T, reqwest::Error>>,
{
    tokio::select! {
        () = ctx.cancel.cancelled() => Err(ProviderError::Cancelled),
        res = fut => match res {
            Ok(val) => Ok(val),
            Err(err) if err.is_timeout() => Err(ProviderError::TimedOut),
            Err(_) => Err(ProviderError::Network),
        }
    }
}

#[derive(Clone)]
pub struct ProviderClient {
    client: reqwest::Client,
}

impl ProviderClient {
    pub fn new() -> Result<Self, ProviderError> {
        Ok(Self {
            client: build_http_client()?,
        })
    }

    fn base(provider: KeyProvider, ctx: &CallContext) -> &str {
        let fallback = match provider {
            KeyProvider::Groq => DEFAULT_GROQ_BASE_URL,
            KeyProvider::Gemini => DEFAULT_GEMINI_BASE_URL,
        };
        ctx.base_url
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(fallback)
            .trim_end_matches('/')
    }

    pub fn build_groq_body(req: &ChatRequest) -> Value {
        let mut messages = Vec::new();
        if let Some(sys) = req.system_prompt.as_deref().filter(|s| !s.is_empty()) {
            messages.push(json!({ "role": "system", "content": sys }));
        }
        let user_content = if let Some(img) = &req.image {
            let b64 = base64::engine::general_purpose::STANDARD.encode(&img.bytes);
            json!([
                { "type": "text", "text": req.user_text },
                {
                    "type": "image_url",
                    "image_url": { "url": format!("data:{};base64,{b64}", img.mime_type) }
                }
            ])
        } else {
            json!(req.user_text)
        };
        messages.push(json!({ "role": "user", "content": user_content }));

        let mut body = json!({
            "model": req.model,
            "messages": messages,
            "stream": req.stream,
        });

        let model_lc = req.model.to_ascii_lowercase();
        if model_lc.starts_with("openai/gpt-oss") {
            body["reasoning_effort"] = json!("low");
            body["include_reasoning"] = json!(false);
        } else if model_lc.starts_with("qwen/") {
            body["reasoning_effort"] = json!("none");
        }
        if req.enable_browser_search {
            body["tools"] = json!([{ "type": "browser_search" }]);
            body["tool_choice"] = json!("required");
        }
        body
    }

    pub fn build_gemini_body(req: &ChatRequest) -> Value {
        let mut parts = vec![json!({ "text": req.user_text })];
        if let Some(img) = &req.image {
            let b64 = base64::engine::general_purpose::STANDARD.encode(&img.bytes);
            parts.push(json!({
                "inlineData": {
                    "mimeType": img.mime_type,
                    "data": b64
                }
            }));
        }
        let mut body = json!({
            "contents": [{ "role": "user", "parts": parts }],
            "generationConfig": {
                "thinkingConfig": {
                    "thinkingLevel": "low",
                    "includeThoughts": false
                }
            }
        });
        if let Some(sys) = req.system_prompt.as_deref().filter(|s| !s.is_empty()) {
            body["systemInstruction"] = json!({ "parts": [{ "text": sys }] });
        }
        body
    }

    /// Lists models to test whether an API key is accepted (`Save & Test`).
    pub async fn test_key(
        &self,
        provider: KeyProvider,
        ctx: &CallContext,
    ) -> Result<usize, ProviderError> {
        let base = Self::base(provider, ctx);
        let req = match provider {
            KeyProvider::Groq => self
                .client
                .get(format!("{base}/openai/v1/models"))
                .bearer_auth(&ctx.api_key)
                .timeout(ctx.timeout),
            KeyProvider::Gemini => self
                .client
                .get(format!("{base}/v1beta/models"))
                .header("x-goog-api-key", &ctx.api_key)
                .timeout(ctx.timeout),
        };
        let resp = await_cancellable(req.send(), ctx).await?;
        let status = resp.status().as_u16();
        if status >= 300 {
            let ra = resp
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .map(ToString::to_string);
            let body = await_cancellable(resp.text(), ctx)
                .await
                .unwrap_or_default();
            return Err(map_http_error(
                status,
                ra.as_deref(),
                &body,
                "",
                &ctx.api_key,
            ));
        }
        let body = await_cancellable(resp.text(), ctx).await?;
        let v: Value = serde_json::from_str(&body).map_err(|_| ProviderError::MalformedResponse)?;
        let count = match provider {
            KeyProvider::Groq => v.get("data").and_then(Value::as_array).map(Vec::len),
            KeyProvider::Gemini => v.get("models").and_then(Value::as_array).map(Vec::len),
        }
        .ok_or(ProviderError::MalformedResponse)?;
        Ok(count)
    }

    /// Transcribes in-memory WAV bytes using Groq Whisper (`/openai/v1/audio/transcriptions`).
    /// Never writes audio to disk and is NEVER called with Gemini.
    pub async fn transcribe_groq(
        &self,
        ctx: &CallContext,
        model: &str,
        wav_bytes: Vec<u8>,
    ) -> Result<String, ProviderError> {
        let url = format!(
            "{}/openai/v1/audio/transcriptions",
            Self::base(KeyProvider::Groq, ctx)
        );
        let file_part = reqwest::multipart::Part::bytes(wav_bytes)
            .file_name("audio.wav")
            .mime_str("audio/wav")
            .map_err(|_| ProviderError::MalformedResponse)?;
        let form = reqwest::multipart::Form::new()
            .text("model", model.to_string())
            .text("response_format", "json")
            .part("file", file_part);
        let resp = await_cancellable(
            self.client
                .post(url)
                .bearer_auth(&ctx.api_key)
                .multipart(form)
                .timeout(ctx.timeout)
                .send(),
            ctx,
        )
        .await?;
        let status = resp.status().as_u16();
        if status >= 300 {
            let ra = resp
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .map(ToString::to_string);
            let body = await_cancellable(resp.text(), ctx)
                .await
                .unwrap_or_default();
            return Err(map_http_error(
                status,
                ra.as_deref(),
                &body,
                model,
                &ctx.api_key,
            ));
        }
        let body = await_cancellable(resp.text(), ctx).await?;
        let v: Value = serde_json::from_str(&body).map_err(|_| ProviderError::MalformedResponse)?;
        let text = v
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        Ok(text)
    }

    pub async fn chat_stream<F>(
        &self,
        provider: KeyProvider,
        ctx: &CallContext,
        req: &ChatRequest,
        mut on_delta: F,
    ) -> Result<ChatResponse, ProviderError>
    where
        F: FnMut(&str),
    {
        match provider {
            KeyProvider::Groq => self.groq_chat_stream(ctx, req, &mut on_delta).await,
            KeyProvider::Gemini => self.gemini_chat_stream(ctx, req, &mut on_delta).await,
        }
    }

    async fn groq_chat_stream<F>(
        &self,
        ctx: &CallContext,
        req: &ChatRequest,
        on_delta: &mut F,
    ) -> Result<ChatResponse, ProviderError>
    where
        F: FnMut(&str),
    {
        let mut r = req.clone();
        r.stream = true;
        let url = format!(
            "{}/openai/v1/chat/completions",
            Self::base(KeyProvider::Groq, ctx)
        );
        let payload = Self::build_groq_body(&r);
        let resp = await_cancellable(
            self.client
                .post(url)
                .bearer_auth(&ctx.api_key)
                .json(&payload)
                .timeout(ctx.timeout)
                .send(),
            ctx,
        )
        .await?;
        let status = resp.status().as_u16();
        if status >= 300 {
            let ra = resp
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .map(ToString::to_string);
            let body = await_cancellable(resp.text(), ctx)
                .await
                .unwrap_or_default();
            return Err(map_http_error(
                status,
                ra.as_deref(),
                &body,
                &r.model,
                &ctx.api_key,
            ));
        }

        let mut parser = SseParser::new();
        let mut stream = resp.bytes_stream();
        let mut full_text = String::new();
        let mut executed_tools: Vec<Value> = Vec::new();
        let mut pending_utf8 = Vec::new();

        loop {
            let next = tokio::select! {
                () = ctx.cancel.cancelled() => return Err(ProviderError::Cancelled),
                () = tokio::time::sleep(Duration::from_secs(20)) => return Err(ProviderError::TimedOut),
                item = stream.next() => item,
            };
            let Some(chunk_res) = next else {
                break;
            };
            let bytes = chunk_res.map_err(|_| ProviderError::Network)?;
            pending_utf8.extend_from_slice(&bytes);
            let text_chunk = match std::str::from_utf8(&pending_utf8) {
                Ok(s) => {
                    let owned = s.to_string();
                    pending_utf8.clear();
                    owned
                }
                Err(e) if e.error_len().is_none() => {
                    let valid_up_to = e.valid_up_to();
                    let owned = String::from_utf8_lossy(&pending_utf8[..valid_up_to]).to_string();
                    pending_utf8.drain(..valid_up_to);
                    owned
                }
                Err(_) => {
                    let owned = String::from_utf8_lossy(&pending_utf8).to_string();
                    pending_utf8.clear();
                    owned
                }
            };
            for ev in parser.feed(&text_chunk) {
                match ev {
                    SseEvent::Error(err_body) => return Err(classify_400(&err_body, &ctx.api_key)),
                    SseEvent::Done => break,
                    SseEvent::Data(data) => {
                        let Ok(v) = serde_json::from_str::<Value>(&data) else {
                            continue;
                        };
                        let delta = v
                            .get("choices")
                            .and_then(Value::as_array)
                            .and_then(|a| a.first())
                            .and_then(|c| c.get("delta"));
                        if let Some(d) = delta {
                            if let Some(tools) = d.get("executed_tools").and_then(Value::as_array) {
                                executed_tools.extend(tools.iter().cloned());
                            }
                            if let Some(t) = d.get("content").and_then(Value::as_str) {
                                if !t.is_empty() {
                                    full_text.push_str(t);
                                    on_delta(t);
                                }
                            }
                        }
                    }
                }
            }
            if parser.saw_done() {
                break;
            }
        }
        for ev in parser.finish() {
            if let SseEvent::Error(err_body) = ev {
                return Err(classify_400(&err_body, &ctx.api_key));
            }
        }
        if full_text.is_empty() && !parser.saw_done() {
            return Err(ProviderError::MalformedResponse);
        }
        let ran_search = web_routing::tools_executed_search(&executed_tools);
        let sources = if web_routing::should_attach_sources(&full_text, ran_search) {
            web_routing::extract_source_urls(&executed_tools, 3)
        } else {
            Vec::new()
        };
        Ok(ChatResponse {
            text: full_text,
            executed_browser_search: ran_search,
            sources,
            fallback_no_web: false,
        })
    }

    async fn gemini_chat_stream<F>(
        &self,
        ctx: &CallContext,
        req: &ChatRequest,
        on_delta: &mut F,
    ) -> Result<ChatResponse, ProviderError>
    where
        F: FnMut(&str),
    {
        let model = req.model.strip_prefix("models/").unwrap_or(&req.model);
        let url = format!(
            "{}/v1beta/models/{model}:streamGenerateContent?alt=sse",
            Self::base(KeyProvider::Gemini, ctx)
        );
        let payload = Self::build_gemini_body(req);
        let resp = await_cancellable(
            self.client
                .post(url)
                .header("x-goog-api-key", &ctx.api_key)
                .json(&payload)
                .timeout(ctx.timeout)
                .send(),
            ctx,
        )
        .await?;
        let status = resp.status().as_u16();
        if status >= 300 {
            let ra = resp
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .map(ToString::to_string);
            let body = await_cancellable(resp.text(), ctx)
                .await
                .unwrap_or_default();
            return Err(map_http_error(
                status,
                ra.as_deref(),
                &body,
                model,
                &ctx.api_key,
            ));
        }

        let mut parser = SseParser::new();
        let mut stream = resp.bytes_stream();
        let mut full_text = String::new();
        let mut saw_finish = false;

        loop {
            let next = tokio::select! {
                () = ctx.cancel.cancelled() => return Err(ProviderError::Cancelled),
                () = tokio::time::sleep(Duration::from_secs(20)) => return Err(ProviderError::TimedOut),
                item = stream.next() => item,
            };
            let Some(chunk_res) = next else {
                break;
            };
            let bytes = chunk_res.map_err(|_| ProviderError::Network)?;
            let text_chunk = String::from_utf8_lossy(&bytes);
            for ev in parser.feed(&text_chunk) {
                match ev {
                    SseEvent::Error(err_body) => return Err(classify_400(&err_body, &ctx.api_key)),
                    SseEvent::Done => saw_finish = true,
                    SseEvent::Data(data) => {
                        let Ok(v) = serde_json::from_str::<Value>(&data) else {
                            continue;
                        };
                        let cand = v
                            .get("candidates")
                            .and_then(Value::as_array)
                            .and_then(|a| a.first());
                        if cand
                            .and_then(|c| c.get("finishReason"))
                            .and_then(Value::as_str)
                            .is_some_and(|s| !s.is_empty())
                        {
                            saw_finish = true;
                        }
                        if let Some(parts) = cand
                            .and_then(|c| c.get("content"))
                            .and_then(|c| c.get("parts"))
                            .and_then(Value::as_array)
                        {
                            for part in parts {
                                if part.get("thought").and_then(Value::as_bool) == Some(true) {
                                    continue;
                                }
                                if let Some(t) = part.get("text").and_then(Value::as_str) {
                                    if !t.is_empty() {
                                        full_text.push_str(t);
                                        on_delta(t);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        if full_text.is_empty() && !saw_finish {
            return Err(ProviderError::MalformedResponse);
        }
        Ok(ChatResponse {
            text: full_text,
            executed_browser_search: false,
            sources: Vec::new(),
            fallback_no_web: false,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groq_body_sets_exact_reasoning_flags_and_never_reasoning_format() {
        let req = ChatRequest {
            model: "openai/gpt-oss-20b".to_string(),
            system_prompt: Some("sys".to_string()),
            user_text: "hi".to_string(),
            image: None,
            stream: true,
            enable_browser_search: true,
        };
        let body = ProviderClient::build_groq_body(&req);
        assert_eq!(body["reasoning_effort"], "low");
        assert_eq!(body["include_reasoning"], false);
        assert!(body.get("reasoning_format").is_none());
        assert_eq!(body["tool_choice"], "required");

        let qwen = ChatRequest {
            model: "qwen/qwen3.8-27b".to_string(),
            enable_browser_search: false,
            ..req
        };
        let qbody = ProviderClient::build_groq_body(&qwen);
        assert_eq!(qbody["reasoning_effort"], "none");
    }

    #[test]
    fn sse_parser_handles_split_chunks_errors_and_done() {
        let mut p = SseParser::new();
        assert!(p.feed("da").is_empty());
        assert_eq!(
            p.feed("ta: {\"a\":1}\r\n\r\n"),
            vec![SseEvent::Data("{\"a\":1}".to_string())]
        );
        assert_eq!(
            p.feed("event: error\ndata: {\"error\":{\"code\":\"tool_use_failed\"}}\n\n"),
            vec![SseEvent::Error(
                "{\"error\":{\"code\":\"tool_use_failed\"}}".to_string()
            )]
        );
        assert_eq!(p.feed("data: [DONE]\n"), vec![SseEvent::Done]);
        assert!(p.saw_done());
    }

    #[test]
    fn sanitize_strips_secret_and_image_base64() {
        let dirty = "bad key gsk_SECRET_123 data:image/jpeg;base64,ABCDEF end";
        let clean = sanitize_detail(dirty, "gsk_SECRET_123");
        assert!(!clean.contains("gsk_SECRET_123"));
        assert!(!clean.contains("ABCDEF"));
        assert!(clean.contains("[redacted]"));
        assert!(clean.contains("[image-data-removed]"));
    }

    #[test]
    fn gemini_body_sends_thinking_low_and_no_sampling_params() {
        let req = ChatRequest {
            model: "fake-gemini".to_string(),
            system_prompt: Some("sys".to_string()),
            user_text: "hi".to_string(),
            image: None,
            stream: true,
            enable_browser_search: false,
        };
        let body = ProviderClient::build_gemini_body(&req);
        assert_eq!(
            body["generationConfig"]["thinkingConfig"]["thinkingLevel"],
            "low"
        );
        assert_eq!(
            body["generationConfig"]["thinkingConfig"]["includeThoughts"],
            false
        );
        assert!(body["generationConfig"].get("temperature").is_none());
        assert!(body["generationConfig"].get("topP").is_none());
        assert!(body["generationConfig"].get("topK").is_none());
        assert!(body.get("systemInstruction").is_some());
    }

    #[test]
    fn sse_disconnect_malformed_and_trailing_done() {
        let mut p = SseParser::new();
        assert_eq!(
            p.feed("data: {\"partial\":true}\n\n"),
            vec![SseEvent::Data("{\"partial\":true}".to_string())]
        );
        assert!(p.finish().is_empty());
        assert!(!p.saw_done());

        let mut p2 = SseParser::new();
        assert_eq!(
            p2.feed("data: {not json\n\n"),
            vec![SseEvent::Data("{not json".to_string())]
        );

        let mut p3 = SseParser::new();
        assert!(p3.feed("data: [DONE]").is_empty());
        assert_eq!(p3.finish(), vec![SseEvent::Done]);
        assert!(p3.saw_done());
    }

    #[test]
    fn classify_400_and_retry_after_mapping() {
        assert_eq!(
            classify_400(r#"{"error":{"code":"tool_use_failed"}}"#, ""),
            ProviderError::ToolUseFailed
        );
        assert!(matches!(
            classify_400(
                r#"{"error":{"message":"Model does not support image input"}}"#,
                ""
            ),
            ProviderError::CapabilityUnsupported { .. }
        ));
        assert_eq!(
            map_http_error(429, Some("42"), "{}", "m", ""),
            ProviderError::RateLimited {
                retry_after_secs: Some(42)
            }
        );
        assert_eq!(
            map_http_error(404, None, "{}", "old-model", ""),
            ProviderError::ModelRetired {
                model_id: "old-model".to_string()
            }
        );
    }
}
