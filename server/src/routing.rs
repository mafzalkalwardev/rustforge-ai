//! Smart model routing between the fast and the deep coding model.
//!
//! The rules implemented here map directly onto FR-1 of the PRD:
//!
//! * short inline completions (< `RF_FAST_MAX_PROMPT_TOKENS`) go to the 3B fast model;
//! * complex, multi-file, debugging and agentic tasks go to the 14B coding model.

use crate::config::Config;
use crate::models::ChatCompletionRequest;

/// Which locally hosted model should serve a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelTier {
    /// Qwen2.5-Coder-3B - autocomplete, short edits.
    Fast,
    /// Qwen3-Coder-14B - deep code reasoning and agentic work.
    Deep,
}

impl ModelTier {
    /// Stable textual identifier.
    pub fn as_str(self) -> &'static str {
        match self {
            ModelTier::Fast => "fast",
            ModelTier::Deep => "deep",
        }
    }
}

/// The outcome of the routing decision.
#[derive(Debug, Clone)]
pub struct RouteDecision {
    /// Concrete model id to send upstream.
    pub model: String,
    /// Tier the model belongs to.
    pub tier: ModelTier,
    /// Why this model was selected (surfaced in logs and `X-RustForge-Route`).
    pub reason: String,
    /// Estimated size of the prompt in tokens.
    pub estimated_tokens: usize,
}

/// Rough token estimate for mixed prose/code payloads.
///
/// Code is denser than prose, so ~3.6 characters per token is a good compromise.
pub fn estimate_tokens(text: &str) -> usize {
    tokens_from_chars(text.chars().count())
}

/// Convert a character count into an estimated token count.
fn tokens_from_chars(chars: usize) -> usize {
    if chars == 0 {
        return 0;
    }
    ((chars as f64) / 3.6).ceil() as usize
}

/// Estimate the prompt size of a full request.
pub fn estimate_request_tokens(request: &ChatCompletionRequest) -> usize {
    let message_chars: usize = request
        .messages
        .iter()
        .map(|m| m.content_text().chars().count())
        .sum();
    let tool_chars: usize = request
        .tools
        .iter()
        .map(|tool| tool.function.name.chars().count() + tool.function.description.chars().count())
        .sum();
    tokens_from_chars(message_chars + tool_chars)
}

/// Aliases that clients may use to explicitly pin a tier.
const FAST_ALIASES: &[&str] = &["fast", "small", "3b", "inline", "auto-fast"];
const DEEP_ALIASES: &[&str] = &["deep", "large", "14b", "agent", "reasoning", "auto-deep"];

/// Resolve a client supplied model name into a concrete upstream model id.
pub fn resolve_model(config: &Config, requested: Option<&str>) -> Option<(String, ModelTier)> {
    let requested = requested?.trim();
    if requested.is_empty() {
        return None;
    }
    let lowered = requested.to_ascii_lowercase();
    if FAST_ALIASES.contains(&lowered.as_str()) {
        return Some((config.model_fast.clone(), ModelTier::Fast));
    }
    if DEEP_ALIASES.contains(&lowered.as_str()) {
        return Some((config.model_deep.clone(), ModelTier::Deep));
    }
    if requested == config.model_fast {
        return Some((config.model_fast.clone(), ModelTier::Fast));
    }
    if requested == config.model_deep {
        return Some((config.model_deep.clone(), ModelTier::Deep));
    }
    None
}

/// Decide which model should serve the given request.
pub fn decide(request: &ChatCompletionRequest, config: &Config) -> RouteDecision {
    let estimated_tokens = estimate_request_tokens(request);

    if let Some((model, tier)) = resolve_model(config, request.model.as_deref()) {
        let reason = "explicit model requested".to_string();
        return RouteDecision {
            model,
            tier,
            reason,
            estimated_tokens,
        };
    }

    for tag in &request.tags {
        let tag = tag.trim().to_ascii_lowercase();
        if DEEP_ALIASES.contains(&tag.as_str()) {
            return RouteDecision {
                model: config.model_deep.clone(),
                tier: ModelTier::Deep,
                reason: format!("tag '{tag}' requested the deep model"),
                estimated_tokens,
            };
        }
        if FAST_ALIASES.contains(&tag.as_str()) {
            return RouteDecision {
                model: config.model_fast.clone(),
                tier: ModelTier::Fast,
                reason: format!("tag '{tag}' requested the fast model"),
                estimated_tokens,
            };
        }
    }

    if !request.tools.is_empty() {
        return RouteDecision {
            model: config.model_deep.clone(),
            tier: ModelTier::Deep,
            reason: "tool/agentic request requires the deep model".to_string(),
            estimated_tokens,
        };
    }

    if estimated_tokens > config.fast_max_prompt_tokens {
        return RouteDecision {
            model: config.model_deep.clone(),
            tier: ModelTier::Deep,
            reason: format!(
                "estimated prompt of {estimated_tokens} tokens exceeds the fast threshold of {} tokens",
                config.fast_max_prompt_tokens
            ),
            estimated_tokens,
        };
    }

    RouteDecision {
        model: config.model_fast.clone(),
        tier: ModelTier::Fast,
        reason: format!("short inline completion ({estimated_tokens} estimated tokens)"),
        estimated_tokens,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::models::{ChatCompletionRequest, ChatMessage};

    #[test]
    fn agent_tag_routes_to_the_deep_model() {
        let config = Config::default();
        let mut request = ChatCompletionRequest::default();
        request.messages.push(ChatMessage::text("user", "hi"));
        request.tags.push("agent".to_string());
        let decision = decide(&request, &config);
        assert_eq!(decision.tier, ModelTier::Deep);
        assert_eq!(decision.model, config.model_deep);
    }

    #[test]
    fn short_prompt_routes_to_the_fast_model() {
        let config = Config::default();
        let mut request = ChatCompletionRequest::default();
        request
            .messages
            .push(ChatMessage::text("user", "say hello"));
        let decision = decide(&request, &config);
        assert_eq!(decision.tier, ModelTier::Fast);
    }
}
