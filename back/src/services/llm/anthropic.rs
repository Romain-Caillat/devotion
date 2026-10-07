//! Claude through the Anthropic Messages API: `POST {base}/v1/messages`
//! with `stream: true`. `tool_use` content blocks become the engine's
//! `ToolCall`, tool results go back as `tool_result` blocks in a user
//! turn. `baseUrl` is `https://api.anthropic.com` (a trailing `/v1` is
//! accepted).

use std::collections::BTreeMap;

use futures_util::future::BoxFuture;
use serde_json::{Value, json};

use super::http::{self, WireParser};
use super::sse::SseEvent;
use super::types::{
    ChatEvent, ChatMessage, ChatRequest, ContentPart, EventStream, LlmError, StopReason, ToolCall,
    Usage,
};
use super::{ChatProvider, ProviderConfig};

pub const API_VERSION: &str = "2023-06-01";
/// The Messages API requires `max_tokens`.
pub const DEFAULT_MAX_TOKENS: u32 = 2048;

pub struct Anthropic {
    pub client: reqwest::Client,
    pub config: ProviderConfig,
}

impl Anthropic {
    fn url(&self, path: &str) -> String {
        let base = self.config.base_url.trim_end_matches('/');
        let base = base.strip_suffix("/v1").unwrap_or(base);
        http::join(base, path)
    }

    fn authed(&self, req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        let req = req.header("anthropic-version", API_VERSION);
        match &self.config.api_key {
            Some(key) => req.header("x-api-key", key),
            None => req,
        }
    }
}

impl ChatProvider for Anthropic {
    fn stream(
        &self,
        model: &str,
        req: &ChatRequest,
    ) -> BoxFuture<'static, Result<EventStream, LlmError>> {
        let body = request_body(model, req);
        let rb = self.authed(self.client.post(self.url("/v1/messages")).json(&body));
        Box::pin(http::send_streaming(rb, StreamState::default()))
    }

    fn probe(&self) -> BoxFuture<'static, Result<(), LlmError>> {
        let rb = self.authed(self.client.get(self.url("/v1/models")));
        Box::pin(http::probe(rb))
    }
}

pub fn request_body(model: &str, req: &ChatRequest) -> Value {
    // The API wants user and assistant turns to alternate: consecutive
    // user-side turns (tool results, then a person's message) merge.
    let mut messages: Vec<Value> = Vec::new();
    let mut push = |role: &str, blocks: Vec<Value>| {
        if let Some(last) = messages.last_mut()
            && last["role"] == role
            && let Some(content) = last["content"].as_array_mut()
        {
            content.extend(blocks);
            return;
        }
        messages.push(json!({ "role": role, "content": blocks }));
    };
    for m in &req.messages {
        match m {
            ChatMessage::User { content } => push(
                "user",
                content
                    .iter()
                    .map(|p| match p {
                        ContentPart::Text { text } => json!({ "type": "text", "text": text }),
                        ContentPart::Image { media_type, data } => json!({
                            "type": "image",
                            "source": { "type": "base64", "media_type": media_type, "data": data }
                        }),
                    })
                    .collect(),
            ),
            ChatMessage::Assistant { text, tool_calls } => {
                let mut blocks = Vec::new();
                if !text.is_empty() {
                    blocks.push(json!({ "type": "text", "text": text }));
                }
                for c in tool_calls {
                    blocks.push(json!({ "type": "tool_use", "id": c.id, "name": c.name, "input": c.arguments }));
                }
                // The API refuses an empty content list.
                if !blocks.is_empty() {
                    push("assistant", blocks);
                }
            }
            ChatMessage::ToolResult { call_id, content } => push(
                "user",
                vec![json!({ "type": "tool_result", "tool_use_id": call_id, "content": content })],
            ),
        }
    }
    // intelligence/cache-model-calls — mark the last block of the
    // conversation reusable: the next round of a task (or the next
    // question of a conversation) sends the same beginning and reads it
    // back at the cache price.
    if let Some(last) = messages
        .last_mut()
        .and_then(|m| m["content"].as_array_mut())
        .and_then(|c| c.last_mut())
    {
        last["cache_control"] = cache_mark();
    }
    let mut body = json!({
        "model": model,
        "stream": true,
        "max_tokens": req.max_tokens.unwrap_or(DEFAULT_MAX_TOKENS),
        "messages": messages,
    });
    // Tools come first in the prompt, then the system text: a mark on
    // the system text keeps both, shared by every question of the day.
    if let Some(system) = &req.system {
        body["system"] = json!([{ "type": "text", "text": system, "cache_control": cache_mark() }]);
    }
    if !req.tools.is_empty() {
        body["tools"] = req
            .tools
            .iter()
            .map(|t| json!({ "name": t.name, "description": t.description, "input_schema": t.parameters }))
            .collect();
    }
    if let Some(t) = req.temperature {
        body["temperature"] = json!(t);
    }
    body
}

/// Anthropic's short-lived prompt cache. A prefix shorter than the
/// model's minimum is silently not cached; a write costs more than plain
/// input, which `ModelPrice::cache_write` accounts for.
fn cache_mark() -> Value {
    json!({ "type": "ephemeral" })
}

struct ToolBlock {
    id: String,
    name: String,
    json: String,
}

/// Reads `message_start` … `message_stop` events.
#[derive(Default)]
pub struct StreamState {
    tools: BTreeMap<u64, ToolBlock>,
    stop: Option<StopReason>,
    done: bool,
}

fn stop_reason(s: &str) -> StopReason {
    match s {
        "end_turn" | "stop_sequence" => StopReason::EndTurn,
        "tool_use" => StopReason::ToolUse,
        "max_tokens" => StopReason::MaxTokens,
        _ => StopReason::Other,
    }
}

/// A `usage` object of `message_start` or `message_delta` (running
/// totals). Cache writes and reads come on top of `input_tokens`: the
/// engine's input is their sum, with both parts kept apart.
fn usage(u: &Value) -> Option<ChatEvent> {
    if !u.is_object() {
        return None;
    }
    let input = [
        "input_tokens",
        "cache_creation_input_tokens",
        "cache_read_input_tokens",
    ]
    .iter()
    .filter_map(|k| u.get(*k).and_then(Value::as_u64))
    .reduce(|a, b| a + b);
    let usage = Usage {
        input_tokens: input,
        output_tokens: u.get("output_tokens").and_then(Value::as_u64),
        cache_read_tokens: u.get("cache_read_input_tokens").and_then(Value::as_u64),
        cache_write_tokens: u.get("cache_creation_input_tokens").and_then(Value::as_u64),
    };
    usage.is_reported().then_some(ChatEvent::Usage(usage))
}

impl WireParser for StreamState {
    fn on_event(&mut self, event: SseEvent) -> Result<Vec<ChatEvent>, LlmError> {
        if self.done {
            return Ok(vec![]);
        }
        let v: Value =
            serde_json::from_str(&event.data).map_err(|_| http::unreadable("event is not JSON"))?;
        let kind = v
            .get("type")
            .and_then(Value::as_str)
            .or(event.event.as_deref())
            .unwrap_or("");
        let index = v.get("index").and_then(Value::as_u64).unwrap_or(0);
        match kind {
            "content_block_start" => {
                let block = &v["content_block"];
                if block["type"] == "tool_use" {
                    self.tools.insert(
                        index,
                        ToolBlock {
                            id: block["id"].as_str().unwrap_or_default().to_string(),
                            name: block["name"].as_str().unwrap_or_default().to_string(),
                            json: String::new(),
                        },
                    );
                }
                if let Some(text) = block.get("text").and_then(Value::as_str)
                    && !text.is_empty()
                {
                    return Ok(vec![ChatEvent::Text(text.to_string())]);
                }
                Ok(vec![])
            }
            "content_block_delta" => {
                let delta = &v["delta"];
                match delta["type"].as_str() {
                    Some("text_delta") => {
                        let text = delta["text"].as_str().unwrap_or_default();
                        Ok(if text.is_empty() {
                            vec![]
                        } else {
                            vec![ChatEvent::Text(text.to_string())]
                        })
                    }
                    Some("input_json_delta") => {
                        if let Some(tool) = self.tools.get_mut(&index) {
                            tool.json
                                .push_str(delta["partial_json"].as_str().unwrap_or_default());
                        }
                        Ok(vec![])
                    }
                    _ => Ok(vec![]),
                }
            }
            "content_block_stop" => Ok(self
                .tools
                .remove(&index)
                .map(|t| {
                    let arguments = if t.json.trim().is_empty() {
                        json!({})
                    } else {
                        serde_json::from_str(&t.json).unwrap_or_else(|_| json!({ "_raw": t.json }))
                    };
                    vec![ChatEvent::ToolCall(ToolCall {
                        id: t.id,
                        name: t.name,
                        arguments,
                    })]
                })
                .unwrap_or_default()),
            "message_start" => Ok(usage(&v["message"]["usage"]).into_iter().collect()),
            "message_delta" => {
                if let Some(reason) = v["delta"]["stop_reason"].as_str() {
                    self.stop = Some(stop_reason(reason));
                }
                Ok(usage(&v["usage"]).into_iter().collect())
            }
            "message_stop" => {
                self.done = true;
                Ok(vec![ChatEvent::Done {
                    stop: self.stop.unwrap_or(StopReason::EndTurn),
                }])
            }
            "error" => Err(http::unreadable("provider sent an error in the stream")),
            _ => Ok(vec![]),
        }
    }

    fn on_end(&mut self) -> Result<Vec<ChatEvent>, LlmError> {
        if self.done {
            Ok(vec![])
        } else {
            Err(http::unreadable("stream ended early"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::StreamExt;

    #[tokio::test]
    async fn tool_use_blocks_map_to_the_same_tool_calls_as_function_calling() {
        let sse = concat!(
            "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"m\",\"usage\":{\"input_tokens\":900,\"cache_read_input_tokens\":100,\"output_tokens\":1}}}\n\n",
            "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
            "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Je cherche\"}}\n\n",
            "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
            "event: ping\ndata: {\"type\":\"ping\"}\n\n",
            "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"tool_use\",\"id\":\"toolu_1\",\"name\":\"search\",\"input\":{}}}\n\n",
            "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"q\\\": \\\"fac\"}}\n\n",
            "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"tures\\\"}\"}}\n\n",
            "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":1}\n\n",
            "event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"tool_use\"},\"usage\":{\"output_tokens\":57}}\n\n",
            "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n",
        );
        let (a, b) = sse.split_at(sse.len() / 2);
        let bytes = futures_util::stream::iter(vec![
            Ok::<_, LlmError>(axum::body::Bytes::from(a.to_string())),
            Ok(axum::body::Bytes::from(b.to_string())),
        ]);
        let out: Vec<ChatEvent> = http::parse_stream(bytes, StreamState::default())
            .map(Result::unwrap)
            .collect()
            .await;
        assert_eq!(
            out,
            vec![
                ChatEvent::Usage(Usage {
                    input_tokens: Some(1000),
                    output_tokens: Some(1),
                    cache_read_tokens: Some(100),
                    cache_write_tokens: None,
                }),
                ChatEvent::Text("Je cherche".into()),
                ChatEvent::ToolCall(ToolCall {
                    id: "toolu_1".into(),
                    name: "search".into(),
                    arguments: json!({ "q": "factures" })
                }),
                ChatEvent::Usage(Usage {
                    output_tokens: Some(57),
                    ..Default::default()
                }),
                ChatEvent::Done {
                    stop: StopReason::ToolUse
                },
            ]
        );
    }

    #[test]
    fn tool_results_and_the_next_question_share_one_user_turn() {
        let req = ChatRequest {
            system: Some("sys".into()),
            messages: vec![
                ChatMessage::user_text("q"),
                ChatMessage::Assistant {
                    text: "".into(),
                    tool_calls: vec![ToolCall {
                        id: "t1".into(),
                        name: "search".into(),
                        arguments: json!({"q":"x"}),
                    }],
                },
                ChatMessage::ToolResult {
                    call_id: "t1".into(),
                    content: "[]".into(),
                },
                ChatMessage::User {
                    content: vec![ContentPart::Image {
                        media_type: "image/jpeg".into(),
                        data: "QUJD".into(),
                    }],
                },
            ],
            ..Default::default()
        };
        let body = request_body("claude", &req);
        assert_eq!(body["system"][0]["text"], "sys");
        assert_eq!(body["system"][0]["cache_control"]["type"], "ephemeral");
        assert_eq!(body["max_tokens"], DEFAULT_MAX_TOKENS);
        let msgs = body["messages"].as_array().unwrap();
        assert_eq!(msgs.len(), 3);
        assert_eq!(
            msgs[1]["content"][0],
            json!({ "type": "tool_use", "id": "t1", "name": "search", "input": {"q":"x"} })
        );
        assert_eq!(msgs[2]["content"][0]["type"], "tool_result");
        assert_eq!(msgs[2]["content"][1]["source"]["media_type"], "image/jpeg");
        // Only the very last block of the conversation carries the mark.
        assert_eq!(msgs[2]["content"][1]["cache_control"]["type"], "ephemeral");
        assert!(msgs[2]["content"][0].get("cache_control").is_none());
        assert!(msgs[1]["content"][0].get("cache_control").is_none());
    }
}
