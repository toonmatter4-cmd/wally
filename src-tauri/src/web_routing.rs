//! Exact `NEEDS_WEB` marker detector, web routing types, and source URL extractor.
//! Ported from `reference/tally/src-tauri/src/web_routing.rs`.
//! Wally shows full clean `http://`/`https://` URLs with a Copy link button (never opens a browser).

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::mem;

pub const NEEDS_WEB_MARKER: &str = "NEEDS_WEB";

pub const NEEDS_WEB_PRIORITY_RULE: &str =
    "PRIORITY RULE, overriding every other rule below including \"Not found.\": if answering correctly needs current or real-time information you cannot reliably know (prices, news, \"latest\", \"today\", recent dates, scores, who currently holds a role), reply with exactly NEEDS_WEB and nothing else.";

pub const NEEDS_WEB_PRIORITY_NOTE: &str = " (the PRIORITY RULE above always wins)";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WebMode {
    #[default]
    Auto,
    Always,
    Never,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MarkerDecision {
    Hold,
    Recognized,
    Release(String),
}

fn strip_leading_bullet(s: &str) -> &str {
    let trimmed = s.trim_start();
    let mut chars = trimmed.chars();
    let Some(first) = chars.next() else {
        return trimmed;
    };
    if matches!(first, '-' | '*' | '•') {
        let rest = chars.as_str();
        rest.strip_prefix(' ').unwrap_or(rest)
    } else {
        trimmed
    }
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

#[derive(Default)]
pub struct NeedsWebDetector {
    accumulated: String,
    decided: bool,
    recognized: bool,
}

impl NeedsWebDetector {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn feed(&mut self, chunk: &str) -> MarkerDecision {
        if self.decided {
            return if self.recognized {
                MarkerDecision::Recognized
            } else {
                MarkerDecision::Release(chunk.to_string())
            };
        }

        self.accumulated.push_str(chunk);
        let cand = strip_leading_bullet(&self.accumulated);

        if cand.is_empty() || matches!(self.accumulated.trim(), "-" | "*" | "•") {
            return MarkerDecision::Hold;
        }

        if cand.len() < NEEDS_WEB_MARKER.len() {
            if NEEDS_WEB_MARKER.starts_with(cand) {
                return MarkerDecision::Hold;
            }
            self.decided = true;
            return MarkerDecision::Release(mem::take(&mut self.accumulated));
        }

        if let Some(after) = cand.strip_prefix(NEEDS_WEB_MARKER) {
            match after.chars().next() {
                None => MarkerDecision::Hold,
                Some(ch) if is_word_char(ch) => {
                    self.decided = true;
                    MarkerDecision::Release(mem::take(&mut self.accumulated))
                }
                Some(_) => {
                    self.decided = true;
                    self.recognized = true;
                    self.accumulated.clear();
                    MarkerDecision::Recognized
                }
            }
        } else {
            self.decided = true;
            MarkerDecision::Release(mem::take(&mut self.accumulated))
        }
    }

    pub fn finish(&mut self) -> MarkerDecision {
        if self.decided {
            return if self.recognized {
                MarkerDecision::Recognized
            } else {
                MarkerDecision::Release(String::new())
            };
        }
        self.decided = true;
        let cand = strip_leading_bullet(&self.accumulated);
        if let Some(after) = cand.strip_prefix(NEEDS_WEB_MARKER) {
            match after.chars().next() {
                None => {
                    self.recognized = true;
                    self.accumulated.clear();
                    MarkerDecision::Recognized
                }
                Some(ch) if !is_word_char(ch) => {
                    self.recognized = true;
                    self.accumulated.clear();
                    MarkerDecision::Recognized
                }
                _ => MarkerDecision::Release(mem::take(&mut self.accumulated)),
            }
        } else {
            MarkerDecision::Release(mem::take(&mut self.accumulated))
        }
    }
}

pub fn tools_executed_search(executed_tools: &[Value]) -> bool {
    executed_tools.iter().any(|t| {
        let ty = t.get("type").and_then(Value::as_str).unwrap_or("");
        let name = t.get("name").and_then(Value::as_str).unwrap_or("");
        matches!(ty, "browser_search" | "browser.open")
            || matches!(name, "browser.search" | "browser.open")
    })
}

pub fn should_attach_sources(answer_text: &str, executed_browser_search: bool) -> bool {
    if !executed_browser_search {
        return false;
    }
    let trimmed = answer_text
        .trim()
        .trim_end_matches(['.', '!', '?'])
        .trim()
        .to_ascii_lowercase();
    trimmed != "not found online" && trimmed != "not found"
}

fn sanitize_http_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
        let without_scheme = trimmed
            .strip_prefix("https://")
            .or_else(|| trimmed.strip_prefix("http://"))?;
        let host = without_scheme.split('/').next()?;
        if host.contains('.') && !trimmed.contains(char::is_whitespace) {
            return Some(trimmed.to_string());
        }
    }
    None
}

/// Extracts up to `max_sources` unique `http(s)` URLs from Groq `executed_tools[]`, preferring
/// `browser.open` entries first and then `browser.search` entries.
pub fn extract_source_urls(executed_tools: &[Value], max_sources: usize) -> Vec<String> {
    let mut out = Vec::new();
    let push_urls = |tool: &Value, dest: &mut Vec<String>| {
        let Some(results) = tool
            .get("search_results")
            .and_then(|s| s.get("results"))
            .and_then(Value::as_array)
        else {
            return;
        };
        for item in results {
            if dest.len() >= max_sources {
                break;
            }
            let Some(url) = item.get("url").and_then(Value::as_str) else {
                continue;
            };
            if let Some(clean) = sanitize_http_url(url) {
                if !dest.contains(&clean) {
                    dest.push(clean);
                }
            }
        }
    };

    for tool in executed_tools {
        let name = tool.get("name").and_then(Value::as_str).unwrap_or("");
        let ty = tool.get("type").and_then(Value::as_str).unwrap_or("");
        if name == "browser.open" || ty == "browser.open" {
            push_urls(tool, &mut out);
        }
    }
    for tool in executed_tools {
        if out.len() >= max_sources {
            break;
        }
        let name = tool.get("name").and_then(Value::as_str).unwrap_or("");
        let ty = tool.get("type").and_then(Value::as_str).unwrap_or("");
        if name != "browser.open" && ty != "browser.open" {
            push_urls(tool, &mut out);
        }
    }
    out
}

pub fn format_web_tags(executed_browser_search: bool, fallback_no_web: bool) -> Vec<String> {
    if fallback_no_web {
        vec!["no web".to_string()]
    } else if executed_browser_search {
        vec!["from web".to_string()]
    } else {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run_stream(chunks: &[&str]) -> (bool, String) {
        let mut d = NeedsWebDetector::new();
        let mut emitted = String::new();
        let mut recognized = false;
        for c in chunks {
            match d.feed(c) {
                MarkerDecision::Hold => {}
                MarkerDecision::Recognized => {
                    recognized = true;
                    emitted.clear();
                    break;
                }
                MarkerDecision::Release(text) => emitted.push_str(&text),
            }
        }
        if !recognized {
            match d.finish() {
                MarkerDecision::Recognized => {
                    recognized = true;
                    emitted.clear();
                }
                MarkerDecision::Release(text) => emitted.push_str(&text),
                MarkerDecision::Hold => {}
            }
        }
        (recognized, emitted)
    }

    #[test]
    fn recognizes_marker_split_across_chunks() {
        assert_eq!(run_stream(&["NEEDS_", "WEB"]), (true, String::new()));
        assert_eq!(
            run_stream(&["  - ", "NEEDS_", "WEB"]),
            (true, String::new())
        );
        assert_eq!(
            run_stream(&["NEEDS_WEB", "SITE is great"]),
            (false, "NEEDS_WEBSITE is great".to_string())
        );
    }

    #[test]
    fn extracts_full_http_urls_and_rejects_bad_schemes() {
        let tools = vec![serde_json::json!({
            "name": "browser.search",
            "search_results": {
                "results": [
                    { "url": "javascript:alert(1)" },
                    { "url": "https://example.com/a" },
                    { "url": "https://example.com/a" },
                    { "url": "https://docs.example.org/b" }
                ]
            }
        })];
        assert_eq!(
            extract_source_urls(&tools, 3),
            vec!["https://example.com/a", "https://docs.example.org/b"]
        );
        assert!(!should_attach_sources("Not found online.", true));
        assert!(should_attach_sources("It is 42.", true));
    }

    #[test]
    fn rejects_word_continuation_and_releases_diverging_prefix() {
        assert_eq!(
            run_stream(&["NEED", "ED more details."]),
            (false, "NEEDED more details.".to_string())
        );
        assert_eq!(run_stream(&["NEED"]), (false, "NEED".to_string()));
        assert_eq!(
            run_stream(&["- ", "Paris is the capital."]),
            (false, "- Paris is the capital.".to_string())
        );
        assert!(format_web_tags(false, false).is_empty());
        assert_eq!(format_web_tags(false, true), vec!["no web"]);
        assert_eq!(format_web_tags(true, false), vec!["from web"]);
    }
}
