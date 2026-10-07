//! A scripted provider for tests (this lot's and the later ones').
//! Compiled only with the `fake-llm` feature, which only the test build
//! turns on: no configuration, route or environment variable can reach
//! it in production.
//!
//! ```ignore
//! let fake = FakeProvider::new();
//! fake.push(vec![FakeStep::text("Deux "), FakeStep::text("factures")]);
//! fake.push(vec![FakeStep::tool_call("c1", "search", json!({"q": "x"}))]);
//! let engine = LlmEngine::with_fake(fake.clone(), Some(&KEY));
//! router.layer(axum::Extension(engine));
//! // … then read what the engine sent:
//! let sent = fake.requests();
//! ```
//!
//! Each model call takes the next script; with none queued it answers
//! "ok". A script without `Stop` or `Fail` ends with `Done` (`ToolUse`
//! when it made a tool call, `EndTurn` otherwise).

// The server binary is built with the feature in test runs, never uses it.
#![allow(dead_code)]

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::future::BoxFuture;
use serde_json::Value;

use super::types::{
    ChatEvent, ChatRequest, EventStream, LlmError, LlmErrorCode, StopReason, ToolCall, Usage,
};
use super::{ChatProvider, Connector, ProviderConfig, ProviderKind};

#[derive(Debug, Clone)]
pub enum FakeStep {
    Text(String),
    ToolCall(ToolCall),
    /// Wait before the next step (to exercise timeouts and cancellation).
    Delay(Duration),
    /// End the stream with this stop reason.
    Stop(StopReason),
    /// Fail the stream with this code.
    Fail(LlmErrorCode),
    /// Report what the call consumed, like a provider's usage chunk.
    Usage(Usage),
}

impl FakeStep {
    pub fn text(s: impl Into<String>) -> Self {
        FakeStep::Text(s.into())
    }

    /// Report `input` and `output` tokens consumed so far.
    pub fn usage(input: u64, output: u64) -> Self {
        FakeStep::Usage(Usage {
            input_tokens: Some(input),
            output_tokens: Some(output),
            ..Default::default()
        })
    }

    /// Report `input` tokens of which `cache_read` were read from and
    /// `cache_write` written to the provider's cache, and `output`.
    pub fn cached_usage(input: u64, cache_read: u64, cache_write: u64, output: u64) -> Self {
        FakeStep::Usage(Usage {
            input_tokens: Some(input),
            output_tokens: Some(output),
            cache_read_tokens: Some(cache_read),
            cache_write_tokens: Some(cache_write),
        })
    }

    pub fn tool_call(id: &str, name: &str, arguments: Value) -> Self {
        FakeStep::ToolCall(ToolCall {
            id: id.into(),
            name: name.into(),
            arguments,
        })
    }
}

/// One call the engine made: which provider (as configured, key
/// included, so a test can check it was opened), which model, what.
#[derive(Debug, Clone)]
pub struct FakeCall {
    pub kind: ProviderKind,
    pub base_url: String,
    pub api_key: Option<String>,
    pub model: String,
    pub request: ChatRequest,
}

#[derive(Default)]
struct Inner {
    scripts: VecDeque<Vec<FakeStep>>,
    calls: Vec<FakeCall>,
    probes: VecDeque<Result<(), LlmErrorCode>>,
    probed: Vec<ProviderConfig>,
}

#[derive(Clone, Default)]
pub struct FakeProvider {
    inner: Arc<Mutex<Inner>>,
}

impl FakeProvider {
    pub fn new() -> Self {
        Self::default()
    }

    /// Queue the answer of the next model call.
    pub fn push(&self, script: Vec<FakeStep>) {
        self.inner.lock().unwrap().scripts.push_back(script);
    }

    /// Queue the outcome of the next provider test.
    pub fn push_probe(&self, outcome: Result<(), LlmErrorCode>) {
        self.inner.lock().unwrap().probes.push_back(outcome);
    }

    pub fn requests(&self) -> Vec<FakeCall> {
        self.inner.lock().unwrap().calls.clone()
    }

    pub fn probed(&self) -> Vec<ProviderConfig> {
        self.inner.lock().unwrap().probed.clone()
    }
}

impl Connector for FakeProvider {
    fn connect(&self, config: ProviderConfig) -> Arc<dyn ChatProvider> {
        Arc::new(Bound {
            fake: self.clone(),
            config,
        })
    }
}

struct Bound {
    fake: FakeProvider,
    config: ProviderConfig,
}

impl ChatProvider for Bound {
    fn stream(
        &self,
        model: &str,
        req: &ChatRequest,
    ) -> BoxFuture<'static, Result<EventStream, LlmError>> {
        let script = {
            let mut inner = self.fake.inner.lock().unwrap();
            inner.calls.push(FakeCall {
                kind: self.config.kind,
                base_url: self.config.base_url.clone(),
                api_key: self.config.api_key.clone(),
                model: model.to_string(),
                request: req.clone(),
            });
            inner
                .scripts
                .pop_front()
                .unwrap_or_else(|| vec![FakeStep::text("ok")])
        };
        Box::pin(async move {
            let stream = futures_util::stream::unfold(
                (VecDeque::from(script), false, false),
                |(mut steps, called, ended)| async move {
                    if ended {
                        return None;
                    }
                    loop {
                        match steps.pop_front() {
                            Some(FakeStep::Delay(d)) => tokio::time::sleep(d).await,
                            Some(FakeStep::Text(t)) => {
                                return Some((Ok(ChatEvent::Text(t)), (steps, called, false)));
                            }
                            Some(FakeStep::Usage(u)) => {
                                return Some((Ok(ChatEvent::Usage(u)), (steps, called, false)));
                            }
                            Some(FakeStep::ToolCall(c)) => {
                                return Some((Ok(ChatEvent::ToolCall(c)), (steps, true, false)));
                            }
                            Some(FakeStep::Stop(stop)) => {
                                return Some((Ok(ChatEvent::Done { stop }), (steps, called, true)));
                            }
                            Some(FakeStep::Fail(code)) => {
                                return Some((
                                    Err(LlmError::new(code, "scripted failure")),
                                    (steps, called, true),
                                ));
                            }
                            None => {
                                let stop = if called {
                                    StopReason::ToolUse
                                } else {
                                    StopReason::EndTurn
                                };
                                return Some((Ok(ChatEvent::Done { stop }), (steps, called, true)));
                            }
                        }
                    }
                },
            );
            Ok(Box::pin(stream) as EventStream)
        })
    }

    fn probe(&self) -> BoxFuture<'static, Result<(), LlmError>> {
        let outcome = {
            let mut inner = self.fake.inner.lock().unwrap();
            inner.probed.push(self.config.clone());
            inner.probes.pop_front().unwrap_or(Ok(()))
        };
        Box::pin(
            async move { outcome.map_err(|code| LlmError::new(code, "scripted probe failure")) },
        )
    }
}
