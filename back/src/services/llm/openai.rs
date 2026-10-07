//! The OpenAI-compatible chat format, shared by Ollama, LM Studio,
//! OpenRouter, vLLM and most hosted services: `POST {base}/chat/completions`
//! with `stream: true`, tools as `function` definitions, streamed
//! `tool_calls` fragments keyed by index, `data: [DONE]` at the end.
//! `baseUrl` includes the version segment (`http://localhost:11434/v1`).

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

pub struct OpenAiCompatible {
    pub client: reqwest::Client,
    pub config: ProviderConfig,
}

impl OpenAiCompatible {
    fn authed(&self, req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        match &self.config.api_key {
            Some(key) => req.bearer_auth(key),
            None => req,
        }
    }
}

impl ChatProvider for OpenAiCompatible {
    fn stream(
        &self,
        model: &str,
        req: &ChatRequest,
    ) -> BoxFuture<'static, Result<EventStream, LlmError>> {
        let body = request_body(model, req);
        let rb = self.authed(
            self.client
                .post(http::join(&self.config.base_url, "/chat/completions"))
                .json(&body),
        );
        Box::pin(http::send_streaming(rb, StreamState::default()))
    }

    fn probe(&self) -> BoxFuture<'static, Result<(), LlmError>> {
        let rb = self.authed(
            self.client
                .get(http::join(&self.config.base_url, "/models")),
        );
        Box::pin(http::probe(rb))
    }
}

/// The request body for `model`.
pub fn request_body(model: &str, req: &ChatRequest) -> Value {
    let mut messages = Vec::new();
    if let Some(system) = &req.system {
        messages.push(json!({ "role": "system", "content": system }));
    }
    for m in &req.messages {
        messages.push(match m {
            ChatMessage::User { content } => {
                let only_text = content.iter().all(|p| matches!(p, ContentPart::Text { .. }));
                if only_text {
                    let text: Vec<&str> = content
                        .iter()
                        .filter_map(|p| match p {
                            ContentPart::Text { text } => Some(text.as_str()),
                            _ => None,
                        })
                        .collect();
                    json!({ "role": "user", "content": text.join("\n\n") })
                } else {
                    let parts: Vec<Value> = content
                        .iter()
                        .map(|p| match p {
                            ContentPart::Text { text } => json!({ "type": "text", "text": text }),
                            ContentPart::Image { media_type, data } => json!({
                                "type": "image_url",
                                "image_url": { "url": format!("data:{media_type};base64,{data}") }
                            }),
                        })
                        .collect();
                    json!({ "role": "user", "content": parts })
                }
            }
            ChatMessage::Assistant { text, tool_calls } => {
                let mut msg = json!({
                    "role": "assistant",
                    "content": if text.is_empty() { Value::Null } else { Value::String(text.clone()) },
                });
                if !tool_calls.is_empty() {
                    msg["tool_calls"] = tool_calls
                        .iter()
                        .map(|c| {
                            json!({
                                "id": c.id,
                                "type": "function",
                                "function": { "name": c.name, "arguments": c.arguments.to_string() }
                            })
                        })
                        .collect();
                }
                msg
            }
            ChatMessage::ToolResult { call_id, content } => {
                json!({ "role": "tool", "tool_call_id": call_id, "content": content })
            }
        });
    }
    // `include_usage`: the last chunk carries the tokens consumed, which
    // the spending cap counts (intelligence/cap-model-spending).
    let mut body = json!({
        "model": model,
        "stream": true,
        "stream_options": { "include_usage": true },
        "messages": messages,
    });
    if !req.tools.is_empty() {
        body["tools"] = req
            .tools
            .iter()
            .map(|t| {
                json!({
                    "type": "function",
                    "function": { "name": t.name, "description": t.description, "parameters": t.parameters }
                })
            })
            .collect();
    }
    if let Some(n) = req.max_tokens {
        body["max_tokens"] = json!(n);
    }
    if let Some(t) = req.temperature {
        body["temperature"] = json!(t);
    }
    body
}

#[derive(Default)]
struct PartialCall {
    id: String,
    name: String,
    arguments: String,
}

/// Reads `chat.completion.chunk` events.
#[derive(Default)]
pub struct StreamState {
    calls: BTreeMap<u64, PartialCall>,
    stop: Option<StopReason>,
    done: bool,
}

impl StreamState {
    fn flush_calls(&mut self) -> Vec<ChatEvent> {
        std::mem::take(&mut self.calls)
            .into_values()
            .map(|c| {
                let arguments = if c.arguments.trim().is_empty() {
                    json!({})
                } else {
                    serde_json::from_str(&c.arguments)
                        .unwrap_or_else(|_| json!({ "_raw": c.arguments }))
                };
                ChatEvent::ToolCall(ToolCall {
                    id: c.id,
                    name: c.name,
                    arguments,
                })
            })
            .collect()
    }

    fn finish(&mut self) -> Vec<ChatEvent> {
        self.done = true;
        let mut out = self.flush_calls();
        let stop = self.stop.unwrap_or(StopReason::EndTurn);
        out.push(ChatEvent::Done { stop });
        out
    }
}

fn stop_reason(s: &str) -> StopReason {
    match s {
        "stop" => StopReason::EndTurn,
        "tool_calls" | "function_call" => StopReason::ToolUse,
        "length" => StopReason::MaxTokens,
        _ => StopReason::Other,
    }
}

impl WireParser for StreamState {
    fn on_event(&mut self, event: SseEvent) -> Result<Vec<ChatEvent>, LlmError> {
        if self.done {
            return Ok(vec![]);
        }
        let data = event.data.trim();
        if data == "[DONE]" {
            return Ok(self.finish());
        }
        let v: Value =
            serde_json::from_str(data).map_err(|_| http::unreadable("chunk is not JSON"))?;
        if v.get("error").is_some() {
            return Err(http::unreadable("provider sent an error in the stream"));
        }
        let mut out = Vec::new();
        if let Some(usage) = v.get("usage").filter(|u| u.is_object()) {
            // `prompt_tokens` counts the cached part too; the details say
            // how much of it came from (or went to) the provider's cache.
            let details = usage.get("prompt_tokens_details");
            let detail = |k: &str| details.and_then(|d| d.get(k)).and_then(Value::as_u64);
            out.push(ChatEvent::Usage(Usage {
                input_tokens: usage.get("prompt_tokens").and_then(Value::as_u64),
                output_tokens: usage.get("completion_tokens").and_then(Value::as_u64),
                cache_read_tokens: detail("cached_tokens"),
                cache_write_tokens: detail("cache_write_tokens"),
            }));
        }
        for choice in v
            .get("choices")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let delta = choice.get("delta").unwrap_or(&Value::Null);
            if let Some(text) = delta.get("content").and_then(Value::as_str)
                && !text.is_empty()
            {
                out.push(ChatEvent::Text(text.to_string()));
            }
            for call in delta
                .get("tool_calls")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                let index = call.get("index").and_then(Value::as_u64).unwrap_or(0);
                let entry = self.calls.entry(index).or_default();
                if let Some(id) = call.get("id").and_then(Value::as_str) {
                    entry.id = id.to_string();
                }
                if let Some(f) = call.get("function") {
                    if let Some(name) = f.get("name").and_then(Value::as_str) {
                        entry.name.push_str(name);
                    }
                    if let Some(args) = f.get("arguments").and_then(Value::as_str) {
                        entry.arguments.push_str(args);
                    }
                }
            }
            if let Some(reason) = choice.get("finish_reason").and_then(Value::as_str) {
                self.stop = Some(stop_reason(reason));
            }
        }
        Ok(out)
    }

    fn on_end(&mut self) -> Result<Vec<ChatEvent>, LlmError> {
        if self.done {
            return Ok(vec![]);
        }
        // Some servers close without `[DONE]` once they sent a finish
        // reason; without either, the answer was cut.
        if self.stop.is_some() {
            Ok(self.finish())
        } else {
            Err(http::unreadable("stream ended early"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::llm::types::ToolSpec;
    use futures_util::StreamExt;

    async fn run(chunks: Vec<&'static str>) -> Vec<Result<ChatEvent, LlmError>> {
        let bytes = futures_util::stream::iter(
            chunks
                .into_iter()
                .map(|c| Ok::<_, LlmError>(axum::body::Bytes::from_static(c.as_bytes()))),
        );
        http::parse_stream(bytes, StreamState::default())
            .collect()
            .await
    }

    #[tokio::test]
    async fn text_and_a_fragmented_tool_call_come_out_as_engine_events() {
        let out = run(vec![
            "data: {\"choices\":[{\"delta\":{\"role\":\"assistant\",\"content\":\"Je \"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"cherche\"}}]}\n\ndata: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"type\":\"function\",\"function\":{\"name\":\"search\",\"arguments\":\"{\\\"q\\\":\"}}]}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"\\\"factures\\\"}\"}}]}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\ndata: [DONE]\n\n",
        ])
        .await;
        let out: Vec<ChatEvent> = out.into_iter().map(Result::unwrap).collect();
        assert_eq!(
            out,
            vec![
                ChatEvent::Text("Je ".into()),
                ChatEvent::Text("cherche".into()),
                ChatEvent::ToolCall(ToolCall {
                    id: "call_1".into(),
                    name: "search".into(),
                    arguments: json!({ "q": "factures" })
                }),
                ChatEvent::Done {
                    stop: StopReason::ToolUse
                },
            ]
        );
    }

    #[tokio::test]
    async fn the_usage_chunk_after_the_finish_reason_is_reported() {
        let out = run(vec![
            "data: {\"choices\":[{\"delta\":{\"content\":\"Oui\"},\"finish_reason\":\"stop\"}],\"usage\":null}\n\n",
            "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":1200,\"completion_tokens\":34,\"total_tokens\":1234}}\n\ndata: [DONE]\n\n",
        ])
        .await;
        let out: Vec<ChatEvent> = out.into_iter().map(Result::unwrap).collect();
        assert_eq!(
            out,
            vec![
                ChatEvent::Text("Oui".into()),
                ChatEvent::Usage(Usage {
                    input_tokens: Some(1200),
                    output_tokens: Some(34),
                    ..Default::default()
                }),
                ChatEvent::Done {
                    stop: StopReason::EndTurn
                },
            ]
        );
    }

    #[tokio::test]
    async fn a_cut_stream_is_an_error_not_a_short_answer() {
        let out = run(vec![
            "data: {\"choices\":[{\"delta\":{\"content\":\"Je \"}}]}\n\n",
        ])
        .await;
        assert_eq!(out.len(), 2);
        assert_eq!(
            out[1].as_ref().unwrap_err().code,
            super::super::types::LlmErrorCode::ProviderError
        );
    }

    #[test]
    fn tool_results_images_and_tools_use_the_function_calling_shape() {
        let req = ChatRequest {
            system: Some("sys".into()),
            messages: vec![
                ChatMessage::User {
                    content: vec![
                        ContentPart::text("lis"),
                        ContentPart::Image {
                            media_type: "image/png".into(),
                            data: "QUJD".into(),
                        },
                    ],
                },
                ChatMessage::Assistant {
                    text: String::new(),
                    tool_calls: vec![ToolCall {
                        id: "c1".into(),
                        name: "search".into(),
                        arguments: json!({"q":"x"}),
                    }],
                },
                ChatMessage::ToolResult {
                    call_id: "c1".into(),
                    content: "[]".into(),
                },
            ],
            tools: vec![ToolSpec {
                name: "search".into(),
                description: "d".into(),
                parameters: json!({"type":"object"}),
            }],
            max_tokens: Some(100),
            temperature: None,
        };
        let body = request_body("m", &req);
        assert_eq!(
            body["messages"][0],
            json!({ "role": "system", "content": "sys" })
        );
        assert_eq!(
            body["messages"][1]["content"][1]["image_url"]["url"],
            "data:image/png;base64,QUJD"
        );
        assert_eq!(
            body["messages"][2]["tool_calls"][0]["function"]["arguments"],
            "{\"q\":\"x\"}"
        );
        assert_eq!(
            body["messages"][3],
            json!({ "role": "tool", "tool_call_id": "c1", "content": "[]" })
        );
        assert_eq!(body["tools"][0]["function"]["name"], "search");
        assert_eq!(body["max_tokens"], 100);
    }

    #[tokio::test]
    async fn the_cached_part_of_the_prompt_is_reported_apart() {
        let out = run(vec![
            "data: {\"choices\":[{\"delta\":{\"content\":\"Oui\"},\"finish_reason\":\"stop\"}]}\n\n",
            "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":1200,\"completion_tokens\":34,\"prompt_tokens_details\":{\"cached_tokens\":1000,\"cache_write_tokens\":150}}}\n\ndata: [DONE]\n\n",
        ])
        .await;
        let usage = out
            .into_iter()
            .map(Result::unwrap)
            .find_map(|e| match e {
                ChatEvent::Usage(u) => Some(u),
                _ => None,
            })
            .unwrap();
        assert_eq!(
            usage,
            Usage {
                input_tokens: Some(1200),
                output_tokens: Some(34),
                cache_read_tokens: Some(1000),
                cache_write_tokens: Some(150),
            }
        );
    }
}
