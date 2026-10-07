//! The owner's providers and each person's choice of model.
//!
//! - Only the owner (`users.is_admin`) reads or writes providers; for
//!   anyone else they do not exist (404), like the audit journal.
//! - An API key is write-only: sealed on the way in (`services::sealing`), shown
//!   back as its last four characters only.
//! - Everyone signed in sees the *available models* (label, what they
//!   read, where they send), never an address or a key.
//! - A person's choice is theirs: read and written by them only.

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

use super::egress;
use super::{LlmEngine, ProviderKind, Purpose, ResolvedModel};
use crate::db::{self, llm::ProviderRow};
use crate::error::AppError;
use crate::services::sealing::SealingKey;

pub const MAX_NAME_CHARS: usize = 80;
pub const MAX_URL_CHARS: usize = 2048;
pub const MAX_KEY_CHARS: usize = 4096;
pub const MAX_MODELS: usize = 50;
pub const MAX_MODEL_ID_CHARS: usize = 200;
pub const MAX_LABEL_CHARS: usize = 120;
/// Highest price accepted, in euros per million tokens.
pub const MAX_PRICE: f64 = 10_000.0;
/// A key shorter than this shows no characters at all.
const MIN_KEY_CHARS_FOR_HINT: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Capability {
    Text,
    Vision,
}

/// A model as the owner lists it (request body and stored form).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModelSpec {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default)]
    pub capabilities: Vec<Capability>,
    /// The owner's override of the derived egress label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub egress: Option<String>,
    /// What the provider charges (intelligence/cap-model-spending).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price: Option<ModelPrice>,
}

/// Euros per million tokens, as the provider shows them. The cache
/// prices are optional (intelligence/cache-model-calls): without one, a
/// token read from the cache costs the input price and a token written
/// to it 1.25 times that, the higher rate providers charge for writes.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModelPrice {
    pub input: f64,
    pub output: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_read: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_write: Option<f64>,
}

impl ModelSpec {
    fn label(&self) -> String {
        self.label.clone().unwrap_or_else(|| self.id.clone())
    }
}

/// Whether a model may be chosen and called: one that stays home is
/// free, a remote one needs a price.
fn usable(row: &ProviderRow, model: &ModelSpec) -> bool {
    effective_egress(row, model) == egress::LOCAL || model.price.is_some()
}

/// A provider as the owner sees it. No key: `apiKeyLast4` only.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderView {
    pub id: Uuid,
    pub name: String,
    pub kind: ProviderKind,
    pub base_url: String,
    pub has_api_key: bool,
    pub api_key_last4: Option<String>,
    /// What models of this provider are labelled when not overridden.
    pub derived_egress: String,
    pub models: Vec<ModelView>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelView {
    pub id: String,
    pub label: String,
    pub capabilities: Vec<Capability>,
    /// Effective label: the override, else the derived one.
    pub egress: String,
    pub egress_override: Option<String>,
    pub price: Option<ModelPrice>,
    /// A remote model without a price: offered to nobody until priced.
    pub needs_price: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NewProvider {
    pub name: String,
    pub kind: String,
    pub base_url: String,
    #[serde(default)]
    pub api_key: Option<String>,
    #[serde(default)]
    pub models: Vec<ModelSpec>,
}

impl std::fmt::Debug for NewProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NewProvider")
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

/// Absent field: keep. `apiKey: null`: remove the key.
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProviderPatch {
    pub name: Option<String>,
    pub kind: Option<String>,
    pub base_url: Option<String>,
    #[serde(default, deserialize_with = "present_or_null")]
    pub api_key: Option<Option<String>>,
    pub models: Option<Vec<ModelSpec>>,
}

impl std::fmt::Debug for ProviderPatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProviderPatch")
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

fn present_or_null<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

/// One model anyone signed in may choose.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AvailableModel {
    pub provider_id: Uuid,
    pub provider_name: String,
    pub model_id: String,
    pub label: String,
    pub capabilities: Vec<Capability>,
    pub egress: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModelRef {
    pub provider_id: Uuid,
    pub model_id: String,
}

/// A person's choices. `None`: no model for that use.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MyModels {
    pub questions_model: Option<ModelRef>,
    pub documents_model: Option<ModelRef>,
}

/// Absent: keep; `null`: none.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MyModelsPatch {
    #[serde(default, deserialize_with = "present_or_null")]
    pub questions_model: Option<Option<ModelRef>>,
    #[serde(default, deserialize_with = "present_or_null")]
    pub documents_model: Option<Option<ModelRef>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TestOutcome {
    pub ok: bool,
    /// `LLM_AUTH_FAILED`, `LLM_UNREACHABLE`, `LLM_TIMEOUT`, … when not ok.
    pub code: Option<&'static str>,
}

/// 404 unless `user_id` is the owner: for anyone else the providers do
/// not exist.
pub async fn ensure_owner(pool: &PgPool, user_id: Uuid) -> Result<(), AppError> {
    crate::services::audit_service::ensure_admin(pool, user_id).await
}

fn not_found() -> AppError {
    AppError::NotFound("Provider not found".into())
}

fn stored_models(row: &ProviderRow) -> Vec<ModelSpec> {
    serde_json::from_value(row.models.clone()).unwrap_or_else(|e| {
        tracing::warn!(provider = %row.id, error = %e, "unreadable models list; treated as empty");
        Vec::new()
    })
}

fn effective_egress(row: &ProviderRow, model: &ModelSpec) -> String {
    model
        .egress
        .clone()
        .unwrap_or_else(|| egress::derive(&row.base_url, &row.name))
}

pub(super) fn resolved(row: &ProviderRow, model: &ModelSpec) -> ResolvedModel {
    ResolvedModel {
        provider_id: row.id,
        model_id: model.id.clone(),
        label: model.label(),
        capabilities: model.capabilities.clone(),
        egress: effective_egress(row, model),
        price: if effective_egress(row, model) == egress::LOCAL {
            None
        } else {
            model.price
        },
    }
}

fn view(row: &ProviderRow) -> ProviderView {
    let kind = ProviderKind::from_wire_str(&row.kind).unwrap_or(ProviderKind::OpenaiCompatible);
    ProviderView {
        id: row.id,
        name: row.name.clone(),
        kind,
        base_url: row.base_url.clone(),
        has_api_key: row.api_key_sealed.is_some(),
        api_key_last4: row.api_key_last4.clone(),
        derived_egress: egress::derive(&row.base_url, &row.name),
        models: stored_models(row)
            .iter()
            .map(|m| ModelView {
                id: m.id.clone(),
                label: m.label(),
                capabilities: m.capabilities.clone(),
                egress: effective_egress(row, m),
                egress_override: m.egress.clone(),
                price: m.price,
                needs_price: !usable(row, m),
            })
            .collect(),
    }
}

// ---------------------------------------------------------------- checks

fn check_name(name: &str) -> Result<String, AppError> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME_CHARS {
        return Err(AppError::refused(
            "VALIDATION_ERROR_LLM_PROVIDER_NAME",
            "provider name must be 1-80 characters",
        )
        .with("max", MAX_NAME_CHARS));
    }
    Ok(name.to_string())
}

fn check_kind(kind: &str) -> Result<ProviderKind, AppError> {
    ProviderKind::from_wire_str(kind)
        .ok_or_else(|| AppError::ValidationError(format!("unknown provider kind '{kind}'")))
}

fn check_url(raw: &str) -> Result<String, AppError> {
    let bad = || {
        AppError::refused(
            "VALIDATION_ERROR_LLM_PROVIDER_URL",
            "provider address must be an http(s) URL",
        )
    };
    let raw = raw.trim();
    if raw.is_empty() || raw.len() > MAX_URL_CHARS {
        return Err(bad());
    }
    let url = url::Url::parse(raw).map_err(|_| bad())?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(bad());
    }
    Ok(raw.trim_end_matches('/').to_string())
}

fn check_key(key: &str) -> Result<String, AppError> {
    let key = key.trim();
    if key.is_empty()
        || key.chars().count() > MAX_KEY_CHARS
        || key.chars().any(|c| c.is_control() || c == ' ')
    {
        return Err(AppError::refused(
            "VALIDATION_ERROR_LLM_PROVIDER_KEY",
            "API key is empty or malformed",
        ));
    }
    Ok(key.to_string())
}

fn check_models(models: Vec<ModelSpec>) -> Result<Vec<ModelSpec>, AppError> {
    let bad = |why: &str| {
        AppError::refused(
            "VALIDATION_ERROR_LLM_PROVIDER_MODELS",
            format!("models: {why}"),
        )
    };
    if models.len() > MAX_MODELS {
        return Err(bad("too many").with("max", MAX_MODELS));
    }
    let mut out: Vec<ModelSpec> = Vec::with_capacity(models.len());
    for m in models {
        let id = m.id.trim().to_string();
        if id.is_empty() || id.chars().count() > MAX_MODEL_ID_CHARS {
            return Err(bad("id must be 1-200 characters"));
        }
        if out.iter().any(|o| o.id == id) {
            return Err(bad("duplicate id").with("model", id));
        }
        let label = m
            .label
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty());
        if label
            .as_ref()
            .is_some_and(|l| l.chars().count() > MAX_LABEL_CHARS)
        {
            return Err(bad("label too long"));
        }
        let egress = m
            .egress
            .map(|e| e.trim().to_string())
            .filter(|e| !e.is_empty());
        if egress
            .as_ref()
            .is_some_and(|e| e.chars().count() > MAX_NAME_CHARS)
        {
            return Err(bad("egress label too long"));
        }
        let price = match m.price {
            None => None,
            Some(p) => {
                let optional = |p: Option<f64>| match p {
                    None => Ok(None),
                    Some(p) => check_price(p).map(Some).ok_or_else(|| bad("price")),
                };
                Some(ModelPrice {
                    input: check_price(p.input).ok_or_else(|| bad("price"))?,
                    output: check_price(p.output).ok_or_else(|| bad("price"))?,
                    cache_read: optional(p.cache_read)?,
                    cache_write: optional(p.cache_write)?,
                })
            }
        };
        let mut capabilities = Vec::new();
        for c in [Capability::Text, Capability::Vision] {
            if m.capabilities.contains(&c) {
                capabilities.push(c);
            }
        }
        if capabilities.is_empty() {
            capabilities.push(Capability::Text);
        }
        out.push(ModelSpec {
            id,
            label,
            capabilities,
            egress,
            price,
        });
    }
    Ok(out)
}

/// A price between 0 and `MAX_PRICE`, kept to four decimals.
fn check_price(p: f64) -> Option<f64> {
    (p.is_finite() && (0.0..=MAX_PRICE).contains(&p)).then(|| (p * 10_000.0).round() / 10_000.0)
}

/// Last four characters, only for keys long enough that four do not
/// give much of it away.
fn last4(key: &str) -> Option<String> {
    let chars: Vec<char> = key.chars().collect();
    (chars.len() >= MIN_KEY_CHARS_FOR_HINT).then(|| chars[chars.len() - 4..].iter().collect())
}

fn seal(
    secret: Option<&SealingKey>,
    id: Uuid,
    key: &str,
) -> Result<(String, Option<String>), AppError> {
    let secret = secret.ok_or_else(|| {
        AppError::refused(
            "LLM_SERVER_SECRET_MISSING",
            "DEVOTION_TOKEN_HMAC_KEY is not set: API keys cannot be stored",
        )
    })?;
    Ok((secret.seal(id.as_bytes(), key), last4(key)))
}

// ---------------------------------------------------------------- owner

pub async fn list_providers(pool: &PgPool) -> Result<Vec<ProviderView>, AppError> {
    Ok(db::llm::list(pool).await?.iter().map(view).collect())
}

pub async fn create_provider(
    pool: &PgPool,
    secret: Option<&SealingKey>,
    input: NewProvider,
) -> Result<ProviderView, AppError> {
    let name = check_name(&input.name)?;
    let kind = check_kind(&input.kind)?;
    let base_url = check_url(&input.base_url)?;
    let models = check_models(input.models)?;
    let id = Uuid::new_v4();
    let key = match input
        .api_key
        .as_deref()
        .map(str::trim)
        .filter(|k| !k.is_empty())
    {
        Some(k) => Some(seal(secret, id, &check_key(k)?)?),
        None => None,
    };
    let models =
        serde_json::to_value(&models).map_err(|e| AppError::internal("serialize models", e))?;
    let row = db::llm::insert(
        pool,
        db::llm::ProviderWrite {
            id,
            name: &name,
            kind: kind.as_wire_str(),
            base_url: &base_url,
            api_key_sealed: key.as_ref().map(|(s, _)| s.as_str()),
            api_key_last4: key.as_ref().and_then(|(_, l)| l.as_deref()),
            models: &models,
        },
    )
    .await?;
    Ok(view(&row))
}

pub async fn update_provider(
    pool: &PgPool,
    secret: Option<&SealingKey>,
    id: Uuid,
    patch: ProviderPatch,
) -> Result<ProviderView, AppError> {
    let current = db::llm::get(pool, id).await?.ok_or_else(not_found)?;
    let name = match patch.name {
        Some(n) => check_name(&n)?,
        None => current.name.clone(),
    };
    let kind = match patch.kind {
        Some(k) => check_kind(&k)?.as_wire_str().to_string(),
        None => current.kind.clone(),
    };
    let base_url = match patch.base_url {
        Some(u) => check_url(&u)?,
        None => current.base_url.clone(),
    };
    let models: Value = match patch.models {
        Some(m) => serde_json::to_value(check_models(m)?)
            .map_err(|e| AppError::internal("serialize models", e))?,
        None => current.models.clone(),
    };
    let (sealed, hint) = match patch.api_key {
        None => (
            current.api_key_sealed.clone(),
            current.api_key_last4.clone(),
        ),
        Some(None) => (None, None),
        Some(Some(k)) => {
            let (s, l) = seal(secret, id, &check_key(&k)?)?;
            (Some(s), l)
        }
    };
    let row = db::llm::update(
        pool,
        db::llm::ProviderWrite {
            id,
            name: &name,
            kind: &kind,
            base_url: &base_url,
            api_key_sealed: sealed.as_deref(),
            api_key_last4: hint.as_deref(),
            models: &models,
        },
    )
    .await?
    .ok_or_else(not_found)?;
    Ok(view(&row))
}

pub async fn delete_provider(pool: &PgPool, id: Uuid) -> Result<(), AppError> {
    if db::llm::delete(pool, id).await? {
        Ok(())
    } else {
        Err(not_found())
    }
}

/// Call the provider's models list with its stored key.
pub async fn test_provider(
    pool: &PgPool,
    engine: &LlmEngine,
    id: Uuid,
) -> Result<TestOutcome, AppError> {
    let row = db::llm::get(pool, id).await?.ok_or_else(not_found)?;
    Ok(match engine.probe(&row).await {
        Ok(()) => TestOutcome {
            ok: true,
            code: None,
        },
        Err(e) => {
            tracing::info!(provider = %id, code = e.wire_code(), detail = %e.detail, "provider test failed");
            TestOutcome {
                ok: false,
                code: Some(e.wire_code()),
            }
        }
    })
}

// ---------------------------------------------------------------- everyone

pub async fn available_models(pool: &PgPool) -> Result<Vec<AvailableModel>, AppError> {
    let mut out = Vec::new();
    for row in db::llm::list(pool).await? {
        for m in stored_models(&row) {
            if !usable(&row, &m) {
                continue;
            }
            out.push(AvailableModel {
                provider_id: row.id,
                provider_name: row.name.clone(),
                model_id: m.id.clone(),
                label: m.label(),
                capabilities: m.capabilities.clone(),
                egress: effective_egress(&row, &m),
            });
        }
    }
    Ok(out)
}

/// The person's choice for `purpose`, if it still names a listed model.
pub(super) async fn resolve(
    pool: &PgPool,
    user_id: Uuid,
    purpose: Purpose,
) -> Result<Option<(ProviderRow, ModelSpec)>, AppError> {
    let Some(choice) = db::llm::list_choices(pool, user_id)
        .await?
        .into_iter()
        .find(|c| c.purpose == purpose.as_wire_str())
    else {
        return Ok(None);
    };
    let Some(row) = db::llm::get(pool, choice.provider_id).await? else {
        return Ok(None);
    };
    let model = stored_models(&row)
        .into_iter()
        .find(|m| m.id == choice.model_id);
    Ok(model.map(|m| (row, m)))
}

pub async fn my_models(pool: &PgPool, user_id: Uuid) -> Result<MyModels, AppError> {
    let mut out = MyModels::default();
    for purpose in Purpose::ALL {
        let r = resolve(pool, user_id, purpose)
            .await?
            .map(|(row, m)| ModelRef {
                provider_id: row.id,
                model_id: m.id,
            });
        match purpose {
            Purpose::Questions => out.questions_model = r,
            Purpose::Documents => out.documents_model = r,
        }
    }
    Ok(out)
}

pub async fn set_my_models(
    pool: &PgPool,
    user_id: Uuid,
    patch: MyModelsPatch,
) -> Result<MyModels, AppError> {
    let changes = [
        (Purpose::Questions, patch.questions_model),
        (Purpose::Documents, patch.documents_model),
    ];
    // Check every choice before writing any.
    for (_, change) in &changes {
        if let Some(Some(r)) = change {
            let found = match db::llm::get(pool, r.provider_id).await? {
                Some(row) => stored_models(&row)
                    .into_iter()
                    .find(|m| m.id == r.model_id)
                    .map(|m| usable(&row, &m)),
                None => None,
            };
            match found {
                None => {
                    return Err(AppError::refused(
                        "VALIDATION_ERROR_LLM_MODEL_UNKNOWN",
                        "no such model",
                    ));
                }
                Some(false) => {
                    return Err(AppError::refused(
                        "LLM_MODEL_UNPRICED",
                        "a remote model needs a price before it can be chosen",
                    ));
                }
                Some(true) => {}
            }
        }
    }
    for (purpose, change) in changes {
        match change {
            None => {}
            Some(None) => db::llm::clear_choice(pool, user_id, purpose.as_wire_str()).await?,
            Some(Some(r)) => {
                db::llm::set_choice(
                    pool,
                    user_id,
                    purpose.as_wire_str(),
                    r.provider_id,
                    &r.model_id,
                )
                .await?
            }
        }
    }
    my_models(pool, user_id).await
}
