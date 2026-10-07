//! The engine's own vocabulary, shared by both provider kinds. Each
//! provider maps it to its wire format (OpenAI function calling,
//! Anthropic `tool_use`) and back; callers never see a wire format.

use std::pin::Pin;

use futures_util::Stream;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// One part of a person's message: text, or an image for a vision
/// model (`data` is base64, no `data:` prefix).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ContentPart {
    Text { text: String },
    Image { media_type: String, data: String },
}

impl ContentPart {
    pub fn text(text: impl Into<String>) -> Self {
        ContentPart::Text { text: text.into() }
    }
}

/// One turn of a conversation. The system prompt is not a turn: it is
/// `ChatRequest::system`.
#[derive(Debug, Clone, PartialEq)]
#[allow(dead_code)] // tool turns: built by the questions lot
pub enum ChatMessage {
    User {
        content: Vec<ContentPart>,
    },
    /// What the model said, including the tools it asked to call. Send
    /// it back as is before the matching `ToolResult`s.
    Assistant {
        text: String,
        tool_calls: Vec<ToolCall>,
    },
    /// The answer to one tool call, by its id.
    ToolResult {
        call_id: String,
        content: String,
    },
}

impl ChatMessage {
    pub fn user_text(text: impl Into<String>) -> Self {
        ChatMessage::User {
            content: vec![ContentPart::text(text)],
        }
    }
}

/// A tool the model may call. `parameters` is a JSON Schema object.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}

/// A call the model asked for. `arguments` is the parsed JSON object
/// (an unparsable argument string arrives as `{"_raw": "..."}`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: Value,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ChatRequest {
    pub system: Option<String>,
    pub messages: Vec<ChatMessage>,
    pub tools: Vec<ToolSpec>,
    pub max_tokens: Option<u32>,
    pub temperature: Option<f32>,
}

impl ChatRequest {
    pub fn has_images(&self) -> bool {
        self.messages.iter().any(|m| match m {
            ChatMessage::User { content } => content
                .iter()
                .any(|p| matches!(p, ContentPart::Image { .. })),
            _ => false,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StopReason {
    EndTurn,
    ToolUse,
    MaxTokens,
    Other,
}

/// What a stream yields, in order: text pieces and tool calls as they
/// complete, then exactly one `Done` (or an error).
#[derive(Debug, Clone, PartialEq)]
pub enum ChatEvent {
    Text(String),
    ToolCall(ToolCall),
    /// What the provider says this call consumed so far. Each figure it
    /// carries replaces the previous one (providers report running
    /// totals). The engine counts it and never hands it to callers.
    Usage(Usage),
    Done {
        stop: StopReason,
    },
}

/// Tokens a provider reported for one call; `None`: not in this report.
/// `input_tokens` is every input token billed, cache included;
/// `cache_read_tokens` and `cache_write_tokens` are the parts of it the
/// provider read from or wrote to its prompt cache.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Usage {
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub cache_read_tokens: Option<u64>,
    pub cache_write_tokens: Option<u64>,
}

impl Usage {
    /// Fold a later report in: what it carries wins.
    pub fn merge(&mut self, later: Usage) {
        if later.input_tokens.is_some() {
            self.input_tokens = later.input_tokens;
        }
        if later.output_tokens.is_some() {
            self.output_tokens = later.output_tokens;
        }
        if later.cache_read_tokens.is_some() {
            self.cache_read_tokens = later.cache_read_tokens;
        }
        if later.cache_write_tokens.is_some() {
            self.cache_write_tokens = later.cache_write_tokens;
        }
    }

    pub fn is_reported(&self) -> bool {
        self.input_tokens.is_some() || self.output_tokens.is_some()
    }
}

/// Why a model call failed. `code` goes on the wire; `detail` is for
/// logs only and never holds a key or an upstream body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LlmError {
    pub code: LlmErrorCode,
    pub detail: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LlmErrorCode {
    /// No model chosen for this use, or the chosen one is gone.
    NotConfigured,
    /// The provider answered with an error or something unreadable.
    ProviderError,
    /// The provider refused the key (401/403).
    AuthFailed,
    /// The provider could not be reached.
    Unreachable,
    /// No answer in time (first token, between tokens, or overall).
    Timeout,
    /// The caller cancelled.
    Cancelled,
    /// The stored key cannot be opened (server secret changed or unset).
    KeyUnreadable,
    /// Images sent to a model not marked as reading images.
    VisionUnsupported,
    /// A remote model the owner has not priced: it cannot be used.
    ModelUnpriced,
    /// The household's monthly cap is reached: no paid call leaves.
    SpendingCapReached,
}

impl LlmErrorCode {
    pub fn as_wire_str(self) -> &'static str {
        match self {
            Self::NotConfigured => "LLM_NOT_CONFIGURED",
            Self::ProviderError => "LLM_PROVIDER_ERROR",
            Self::AuthFailed => "LLM_AUTH_FAILED",
            Self::Unreachable => "LLM_UNREACHABLE",
            Self::Timeout => "LLM_TIMEOUT",
            Self::Cancelled => "LLM_CANCELLED",
            Self::KeyUnreadable => "LLM_KEY_UNREADABLE",
            Self::VisionUnsupported => "LLM_VISION_UNSUPPORTED",
            Self::ModelUnpriced => "LLM_MODEL_UNPRICED",
            Self::SpendingCapReached => "LLM_SPENDING_CAP_REACHED",
        }
    }
}

impl LlmError {
    pub fn new(code: LlmErrorCode, detail: impl Into<String>) -> Self {
        Self {
            code,
            detail: detail.into(),
        }
    }

    pub fn wire_code(&self) -> &'static str {
        self.code.as_wire_str()
    }
}

impl std::fmt::Display for LlmError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code.as_wire_str(), self.detail)
    }
}

impl From<LlmError> for crate::error::AppError {
    /// A refusal the screen translates by code (400).
    fn from(e: LlmError) -> Self {
        tracing::warn!(code = e.wire_code(), detail = %e.detail, "model call refused");
        crate::error::AppError::refused(e.wire_code(), "model call failed")
    }
}

pub type EventStream = Pin<Box<dyn Stream<Item = Result<ChatEvent, LlmError>> + Send>>;
