//! intelligence/configure-models — the one language-model engine every
//! feature shares (questions, document capture, later automations).
//!
//! How a feature calls a model:
//! ```ignore
//! let session = engine.open(&pool, user_id, Purpose::Questions).await?; // LLM_NOT_CONFIGURED when none
//! let prompt = redact::prompt_properties(&entry.properties);            // ALWAYS, for block data
//! let events = session.stream(ChatRequest { .. }, cancel).await?;      // audited, timed, cancellable
//! // → ChatEvent::Text / ToolCall … then Done; send ToolResult turns back for another round.
//! ```
//! Serving it to a screen: `api::rest::llm::sse_response` (the SSE
//! event shape every lot shares).
//!
//! - Two provider kinds (`ProviderKind`): OpenAI-compatible (Ollama, LM
//!   Studio, OpenRouter…) and Anthropic. Both map to the same
//!   `types::ChatEvent`s.
//! - Providers are configured by the owner (`providers`); each person
//!   chooses a model per `Purpose`. No choice = no model.
//! - Keys are sealed at rest (`services::sealing`), opened only to make
//!   a call.
//! - Block data goes into a prompt only through `redact` (protected
//!   values as their preview); permission filtering stays the caller's.
//! - Each call is journaled (`model_called`: who, model, egress; never
//!   content).
//! - Tests swap the HTTP connector for `fake::FakeProvider` (feature
//!   `fake-llm`, test builds only).

pub mod anthropic;
pub mod egress;
#[cfg(feature = "fake-llm")]
pub mod fake;
pub mod http;
pub mod openai;
pub mod providers;
pub mod redact;
pub mod spending;
pub mod sse;
pub mod types;

use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use futures_util::future::BoxFuture;
use serde::Serialize;
use serde_json::json;
use sqlx::PgPool;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::error::AppError;
use crate::services::audit_service::{self, Actor, AuditEvent};
use crate::services::sealing::{SealPurpose, SealingKey};
use types::{ChatEvent, ChatRequest, EventStream, LlmError, LlmErrorCode};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    OpenaiCompatible,
    Anthropic,
}

impl ProviderKind {
    pub fn as_wire_str(self) -> &'static str {
        match self {
            Self::OpenaiCompatible => "openai_compatible",
            Self::Anthropic => "anthropic",
        }
    }

    pub fn from_wire_str(s: &str) -> Option<Self> {
        match s {
            "openai_compatible" => Some(Self::OpenaiCompatible),
            "anthropic" => Some(Self::Anthropic),
            _ => None,
        }
    }
}

/// A provider as a call needs it, key opened. Lives only for the call.
#[derive(Clone)]
pub struct ProviderConfig {
    pub kind: ProviderKind,
    pub base_url: String,
    pub api_key: Option<String>,
}

impl std::fmt::Debug for ProviderConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProviderConfig")
            .field("kind", &self.kind)
            .field("base_url", &self.base_url)
            .field("api_key", &self.api_key.as_ref().map(|_| "…"))
            .finish()
    }
}

/// One provider kind's client.
pub trait ChatProvider: Send + Sync {
    /// Start a streamed completion. The future resolves once the
    /// provider accepted the request; the stream carries the answer.
    fn stream(
        &self,
        model: &str,
        req: &ChatRequest,
    ) -> BoxFuture<'static, Result<EventStream, LlmError>>;
    /// A cheap call that proves the address and key work (the models list).
    fn probe(&self) -> BoxFuture<'static, Result<(), LlmError>>;
}

/// Builds a client for a configured provider. Production: HTTP; tests:
/// `fake::FakeProvider`.
pub trait Connector: Send + Sync {
    fn connect(&self, config: ProviderConfig) -> Arc<dyn ChatProvider>;
}

pub struct HttpConnector {
    client: reqwest::Client,
}

impl Default for HttpConnector {
    fn default() -> Self {
        Self {
            client: http::client(),
        }
    }
}

impl Connector for HttpConnector {
    fn connect(&self, config: ProviderConfig) -> Arc<dyn ChatProvider> {
        match config.kind {
            ProviderKind::OpenaiCompatible => Arc::new(openai::OpenAiCompatible {
                client: self.client.clone(),
                config,
            }),
            ProviderKind::Anthropic => Arc::new(anthropic::Anthropic {
                client: self.client.clone(),
                config,
            }),
        }
    }
}

/// What a person uses a model for; each has its own choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Purpose {
    Questions,
    Documents,
}

impl Purpose {
    pub const ALL: [Purpose; 2] = [Purpose::Questions, Purpose::Documents];

    pub fn as_wire_str(self) -> &'static str {
        match self {
            Self::Questions => "questions",
            Self::Documents => "documents",
        }
    }

    pub fn from_wire_str(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.as_wire_str() == s)
    }
}

/// How long a model may keep a screen waiting.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// Until the first event (a local model may first load into memory).
    pub first_event: Duration,
    /// Between two events.
    pub idle: Duration,
    /// The whole answer.
    pub total: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            first_event: Duration::from_secs(120),
            idle: Duration::from_secs(60),
            total: Duration::from_secs(600),
        }
    }
}

/// The model a person's choice resolved to, as screens may see it
/// (no address, no key).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedModel {
    pub provider_id: Uuid,
    pub model_id: String,
    pub label: String,
    pub capabilities: Vec<providers::Capability>,
    /// `local`, or the name of whoever receives the excerpts.
    pub egress: String,
    /// What a call costs; `None` for a model that stays home (free) or
    /// a remote one the owner has not priced (unusable).
    #[serde(skip)]
    pub price: Option<providers::ModelPrice>,
}

impl ResolvedModel {
    /// Stays home: free, outside the cap.
    pub fn is_local(&self) -> bool {
        self.egress == egress::LOCAL
    }
}

/// The shared engine, mounted as an `axum::Extension`.
#[derive(Clone)]
pub struct LlmEngine {
    connector: Arc<dyn Connector>,
    secret: Option<SealingKey>,
    limits: Limits,
}

impl LlmEngine {
    /// `hmac_key`: the *configured* `DEVOTION_TOKEN_HMAC_KEY`
    /// (`auth::configured_hmac_key`), never the per-process fallback.
    pub fn new(connector: Arc<dyn Connector>, hmac_key: Option<&[u8]>, limits: Limits) -> Self {
        Self {
            connector,
            secret: hmac_key.map(|k| SealingKey::derive(k, SealPurpose::LlmProviderKey)),
            limits,
        }
    }

    pub fn http(hmac_key: Option<&[u8]>) -> Self {
        Self::new(
            Arc::new(HttpConnector::default()),
            hmac_key,
            Limits::default(),
        )
    }

    #[cfg(feature = "fake-llm")]
    #[allow(dead_code)] // tests only
    pub fn with_fake(fake: fake::FakeProvider, hmac_key: Option<&[u8]>) -> Self {
        Self::new(Arc::new(fake), hmac_key, Limits::default())
    }

    #[allow(dead_code)] // the binary keeps the defaults; tests shorten them
    pub fn with_limits(mut self, limits: Limits) -> Self {
        self.limits = limits;
        self
    }

    pub fn secret(&self) -> Option<&SealingKey> {
        self.secret.as_ref()
    }

    fn connect(
        &self,
        row: &crate::db::llm::ProviderRow,
    ) -> Result<Arc<dyn ChatProvider>, LlmError> {
        let kind = ProviderKind::from_wire_str(&row.kind)
            .ok_or_else(|| LlmError::new(LlmErrorCode::NotConfigured, "unknown provider kind"))?;
        let api_key = match &row.api_key_sealed {
            None => None,
            Some(sealed) => Some(
                self.secret
                    .as_ref()
                    .and_then(|s| s.open(row.id.as_bytes(), sealed))
                    .ok_or_else(|| {
                        LlmError::new(LlmErrorCode::KeyUnreadable, "provider key cannot be opened")
                    })?,
            ),
        };
        Ok(self.connector.connect(ProviderConfig {
            kind,
            base_url: row.base_url.clone(),
            api_key,
        }))
    }

    /// The person's model for `purpose`, ready to call.
    /// `LLM_NOT_CONFIGURED` when they chose none (or it is gone).
    pub async fn open(
        &self,
        pool: &PgPool,
        user_id: Uuid,
        purpose: Purpose,
    ) -> Result<ModelSession, AppError> {
        let Some((row, model)) = providers::resolve(pool, user_id, purpose).await? else {
            return Err(LlmError::new(LlmErrorCode::NotConfigured, "no model chosen").into());
        };
        let resolved = providers::resolved(&row, &model);
        if !resolved.is_local() {
            if resolved.price.is_none() {
                return Err(LlmError::new(
                    LlmErrorCode::ModelUnpriced,
                    "remote model has no price",
                )
                .into());
            }
            if spending::cap_reached(pool, user_id).await? {
                return Err(spending::cap_reached_error().into());
            }
        }
        let provider = self.connect(&row)?;
        Ok(ModelSession {
            model: resolved,
            provider,
            limits: self.limits,
            pool: pool.clone(),
            user_id,
            purpose,
        })
    }

    /// Prove a configured provider answers (owner's "Test" button).
    pub async fn probe(&self, row: &crate::db::llm::ProviderRow) -> Result<(), LlmError> {
        self.connect(row)?.probe().await
    }
}

/// One person's model for one purpose.
pub struct ModelSession {
    pub model: ResolvedModel,
    provider: Arc<dyn ChatProvider>,
    limits: Limits,
    pool: PgPool,
    user_id: Uuid,
    purpose: Purpose,
}

impl ModelSession {
    /// Send `req` and stream the answer. Journals the call first (who,
    /// which model, where it goes; no content). The stream ends after
    /// `Done` or one error: `LLM_TIMEOUT` past the limits,
    /// `LLM_CANCELLED` once `cancel` fires (dropping the stream also
    /// stops the upstream request).
    ///
    /// A paid model is refused at the household cap
    /// (`LLM_SPENDING_CAP_REACHED`, checked before every call: a long
    /// task stops at its next round) and its consumption is counted
    /// before the stream yields its last item. Callers never see
    /// `ChatEvent::Usage`.
    pub async fn stream(
        &self,
        req: ChatRequest,
        cancel: CancellationToken,
    ) -> Result<EventStream, LlmError> {
        let price = match self.model.price {
            Some(price) if !self.model.is_local() => {
                match spending::cap_reached(&self.pool, self.user_id).await {
                    Ok(false) => {}
                    Ok(true) => return Err(spending::cap_reached_error()),
                    Err(e) => {
                        tracing::error!(error = ?e, "spending could not be checked");
                        return Err(LlmError::new(
                            LlmErrorCode::ProviderError,
                            "spending could not be checked",
                        ));
                    }
                }
                Some(price)
            }
            _ if !self.model.is_local() => {
                return Err(LlmError::new(
                    LlmErrorCode::ModelUnpriced,
                    "remote model has no price",
                ));
            }
            _ => None,
        };
        if req.has_images()
            && !self
                .model
                .capabilities
                .contains(&providers::Capability::Vision)
        {
            return Err(LlmError::new(
                LlmErrorCode::VisionUnsupported,
                "model does not read images",
            ));
        }
        audit_service::record(
            &self.pool,
            AuditEvent::ModelCalled,
            Actor::user(self.user_id),
            None,
            json!({
                "purpose": self.purpose.as_wire_str(),
                "providerId": self.model.provider_id,
                "model": self.model.model_id,
                "egress": self.model.egress,
            }),
        )
        .await;
        let limits = self.limits;
        let deadline = tokio::time::Instant::now() + limits.total;
        let started = self.provider.stream(&self.model.model_id, &req);
        let inner = tokio::select! {
            _ = cancel.cancelled() => return Err(cancelled()),
            r = tokio::time::timeout_at(deadline.min(tokio::time::Instant::now() + limits.first_event), started) => {
                r.map_err(|_| timed_out())??
            }
        };
        // Metered once the provider took the call: a refusal before it
        // (vision, a 401, no answer) consumed nothing.
        let meter = price.map(|price| Meter {
            pool: self.pool.clone(),
            user_id: self.user_id,
            purpose: self.purpose,
            provider_id: self.model.provider_id,
            model_id: self.model.model_id.clone(),
            price,
            usage: types::Usage::default(),
            recorded: false,
        });
        Ok(guard(inner, limits, deadline, cancel, meter))
    }
}

/// Counts one paid call: usage reports fold in as they come, the row is
/// written once, when the stream ends (or, cut short, when it is
/// dropped).
struct Meter {
    pool: PgPool,
    user_id: Uuid,
    purpose: Purpose,
    provider_id: Uuid,
    model_id: String,
    price: providers::ModelPrice,
    usage: types::Usage,
    recorded: bool,
}

impl Meter {
    async fn record(&mut self) {
        if std::mem::replace(&mut self.recorded, true) {
            return;
        }
        spending::record(
            &self.pool,
            self.user_id,
            self.purpose,
            self.provider_id,
            &self.model_id,
            self.price,
            self.usage,
        )
        .await;
    }
}

impl Drop for Meter {
    fn drop(&mut self) {
        if self.recorded {
            return;
        }
        self.recorded = true;
        let (pool, user_id, purpose, provider_id, model_id, price, usage) = (
            self.pool.clone(),
            self.user_id,
            self.purpose,
            self.provider_id,
            std::mem::take(&mut self.model_id),
            self.price,
            self.usage,
        );
        if let Ok(rt) = tokio::runtime::Handle::try_current() {
            rt.spawn(async move {
                spending::record(
                    &pool,
                    user_id,
                    purpose,
                    provider_id,
                    &model_id,
                    price,
                    usage,
                )
                .await;
            });
        }
    }
}

fn cancelled() -> LlmError {
    LlmError::new(LlmErrorCode::Cancelled, "cancelled by the caller")
}

fn timed_out() -> LlmError {
    LlmError::new(LlmErrorCode::Timeout, "model did not answer in time")
}

/// Timeouts, cancellation and metering around a provider stream.
fn guard(
    inner: EventStream,
    limits: Limits,
    deadline: tokio::time::Instant,
    cancel: CancellationToken,
    meter: Option<Meter>,
) -> EventStream {
    struct St {
        inner: EventStream,
        first: bool,
        ended: bool,
        meter: Option<Meter>,
    }
    let st = St {
        inner,
        first: true,
        ended: false,
        meter,
    };
    let stream = futures_util::stream::unfold(st, move |mut st| {
        let cancel = cancel.clone();
        async move {
            if st.ended {
                return None;
            }
            let item = loop {
                let wait = if st.first {
                    limits.first_event
                } else {
                    limits.idle
                };
                let until = deadline.min(tokio::time::Instant::now() + wait);
                let item = tokio::select! {
                    _ = cancel.cancelled() => Err(cancelled()),
                    r = tokio::time::timeout_at(until, st.inner.next()) => match r {
                        Err(_) => Err(timed_out()),
                        Ok(None) => {
                            if let Some(m) = st.meter.as_mut() {
                                m.record().await;
                            }
                            return None;
                        }
                        Ok(Some(item)) => item,
                    },
                };
                st.first = false;
                match item {
                    Ok(ChatEvent::Usage(u)) => {
                        if let Some(m) = st.meter.as_mut() {
                            m.usage.merge(u);
                        }
                    }
                    other => break other,
                }
            };
            if matches!(item, Ok(ChatEvent::Done { .. }) | Err(_)) {
                st.ended = true;
                if let Some(m) = st.meter.as_mut() {
                    m.record().await;
                }
            }
            Some((item, st))
        }
    });
    Box::pin(stream)
}
