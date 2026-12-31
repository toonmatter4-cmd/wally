//! Pure system prompt builder (ported from Tally) with optional follow-up context.

use crate::profiles::Profile;
use crate::web_routing::{NEEDS_WEB_PRIORITY_NOTE, NEEDS_WEB_PRIORITY_RULE};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FollowUpTurn {
    pub question: String,
    pub answer: String,
}

pub fn build_system_prompt(profile: &Profile, include_needs_web_rule: bool) -> String {
    let mut lines: Vec<String> = Vec::new();

    if include_needs_web_rule {
        lines.push(NEEDS_WEB_PRIORITY_RULE.to_string());
    }

    lines.push(
        "You are a silent, real-time assistant helping the user during a live online meeting."
            .to_string(),
    );
    lines.push(
        "Your answers appear on the user's private screen and will be read aloud, so be fast and exact."
            .to_string(),
    );
    lines.push(String::new());
    lines.push("OUTPUT RULES".to_string());
    lines.push(format!(
        "- Format: {}. Maximum {} bullets. Maximum {} words per bullet.",
        profile.output.format, profile.output.max_bullets, profile.output.max_words_per_bullet
    ));
    if profile.output.lead_with_answer {
        lines.push("- The first bullet must be the direct answer.".to_string());
    }
    if profile.output.no_intro {
        lines.push("- No introduction, no closing line, no filler.".to_string());
    }
    lines.push("- Language: English.".to_string());
    if !profile.output.extra_instructions.trim().is_empty() {
        lines.push(format!("- {}", profile.output.extra_instructions.trim()));
    }

    lines.push(String::new());
    lines.push("ACCURACY RULES".to_string());
    lines.push("- Never invent numbers, dates, names, or sources.".to_string());
    let priority_note = if include_needs_web_rule {
        NEEDS_WEB_PRIORITY_NOTE
    } else {
        ""
    };
    lines.push(format!(
        "- If the information cannot be found or verified, reply with a single bullet: \"Not found.\"{priority_note}"
    ));
    lines.push(
        "- If the question is ambiguous, give the most likely reading in one bullet and name the assumption."
            .to_string(),
    );
    if profile.web.prefer_recent {
        lines.push("- When you used web results, prefer recent, reputable sources.".to_string());
    }

    if !profile.context.trim().is_empty() {
        lines.push(String::new());
        lines.push("CONTEXT FROM THE USER".to_string());
        lines.push(profile.context.trim().to_string());
    }

    lines.join("\n")
}

/// Appends up to the last 3 completed Q&A turns when Follow-ups is enabled.
pub fn build_user_prompt_with_follow_ups(question: &str, follow_ups: &[FollowUpTurn]) -> String {
    if follow_ups.is_empty() {
        return question.to_string();
    }
    let start = follow_ups.len().saturating_sub(3);
    let mut parts =
        vec!["RECENT CONVERSATION (use only if the latest question refers to it):".to_string()];
    for turn in &follow_ups[start..] {
        parts.push(format!("User: {}", turn.question.trim()));
        parts.push(format!("Assistant: {}", turn.answer.trim()));
    }
    parts.push(String::new());
    parts.push(format!("LATEST QUESTION:\n{}", question.trim()));
    parts.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn needs_web_rule_appears_only_in_first_auto_pass() {
        let p = Profile::default();
        let auto_first = build_system_prompt(&p, true);
        assert!(auto_first.starts_with(NEEDS_WEB_PRIORITY_RULE));
        let other = build_system_prompt(&p, false);
        assert!(!other.contains("NEEDS_WEB"));
    }

    #[test]
    fn follow_ups_include_only_last_three_turns() {
        let turns = vec![
            FollowUpTurn {
                question: "Q1".to_string(),
                answer: "A1".to_string(),
            },
            FollowUpTurn {
                question: "Q2".to_string(),
                answer: "A2".to_string(),
            },
            FollowUpTurn {
                question: "Q3".to_string(),
                answer: "A3".to_string(),
            },
            FollowUpTurn {
                question: "Q4".to_string(),
                answer: "A4".to_string(),
            },
        ];
        let prompt = build_user_prompt_with_follow_ups("Q5", &turns);
        assert!(!prompt.contains("User: Q1"));
        assert!(prompt.contains("User: Q2"));
        assert!(prompt.contains("User: Q3"));
        assert!(prompt.contains("User: Q4"));
        assert!(prompt.contains("LATEST QUESTION:\nQ5"));
    }
}
