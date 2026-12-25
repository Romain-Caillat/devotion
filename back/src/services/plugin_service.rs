//! plugins/declare-capabilities — panels and actions brought by a service
//! outside Devotion (protocol: `docs/plugins.md`).
//!
//! - Devotion calls the plugin; the plugin never calls Devotion and gets
//!   nothing that would let it: no address, no token, no data.
//! - No code of a plugin runs here or in a browser. It sends data, the
//!   screen draws it with its own components and trusts no value.
//! - Nothing is shown or sent before an administrator approved the
//!   manifest, and only declared actions leave. A manifest that differs
//!   from the approved one closes the plugin until it is approved again.
//! - The token is sealed, and only travels over TLS (or to this machine).

use std::time::Duration;

use axum::body::Bytes;
use futures_util::{Stream, StreamExt};
use reqwest::{Method, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::db::{self, plugins::PluginRow};
use crate::error::AppError;
use crate::services::audit_service::{self, Actor, AuditEvent};
use crate::services::sealing::{SealPurpose, SealingKey};

const PROTOCOL: u32 = 1;
const TIMEOUT: Duration = Duration::from_secs(10);
/// The plugin says it is alive at least this often on an open stream.
const SILENCE: Duration = Duration::from_secs(45);
/// A stream ends by itself after this long and the screen opens another:
/// the caller's rights and the manifest are then checked again.
const STREAM_LIFE: Duration = Duration::from_secs(600);
const MAX_BYTES: usize = 512 * 1024;
const MAX_ITEMS: usize = 32;
const MAX_ID: usize = 40;
const MAX_TEXT: usize = 300;
const MAX_URL: usize = 2048;
const MAX_SECRET: usize = 4096;
const MAX_CERTIFICATE: usize = 16 * 1024;

#[derive(Clone, Default)]
pub struct PluginConfig {
    secret: Option<SealingKey>,
}

impl PluginConfig {
    pub fn new(hmac_key: Option<&[u8]>) -> Self {
        Self {
            secret: hmac_key.map(|k| SealingKey::derive(k, SealPurpose::PluginToken)),
        }
    }
}

/// A text of a plugin: the same everywhere, or by language with English
/// as the fallback.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Text {
    Same(String),
    ByLanguage {
        en: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fr: Option<String>,
    },
}

impl Text {
    fn fits(&self) -> bool {
        let ok = |s: &str| !s.trim().is_empty() && s.chars().count() <= MAX_TEXT;
        match self {
            Self::Same(s) => ok(s),
            Self::ByLanguage { en, fr } => ok(en) && fr.as_deref().is_none_or(ok),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Panel {
    pub id: String,
    pub title: Text,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Action {
    pub id: String,
    /// What it lets Devotion's administrators do, as shown before
    /// approval.
    pub label: Text,
}

/// Only the fields known here are read, kept, shown and compared.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub protocol: u32,
    pub id: String,
    pub name: Text,
    pub description: Text,
    pub panels: Vec<Panel>,
    #[serde(default)]
    pub actions: Vec<Action>,
}

/// The shape of every id a plugin chooses.
pub fn is_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= MAX_ID
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn distinct<'a>(ids: impl Iterator<Item = &'a String> + Clone) -> bool {
    ids.clone().all(|id| is_id(id)) && {
        let mut seen = std::collections::HashSet::new();
        ids.into_iter().all(|id| seen.insert(id))
    }
}

impl Manifest {
    fn valid(&self) -> bool {
        self.protocol == PROTOCOL
            && is_id(&self.id)
            && self.name.fits()
            && self.description.fits()
            && (1..=MAX_ITEMS).contains(&self.panels.len())
            && self.actions.len() <= MAX_ITEMS
            && distinct(self.panels.iter().map(|p| &p.id))
            && distinct(self.actions.iter().map(|a| &a.id))
            && self.panels.iter().all(|p| p.title.fits())
            && self.actions.iter().all(|a| a.label.fits())
    }
}

/// A plugin as an administrator sees it. No token.
#[derive(Debug, Clone, Serialize)]
pub struct PluginView {
    pub id: Uuid,
    pub url: String,
    /// The approved manifest; `null` until someone approves one.
    pub manifest: Option<Manifest>,
}

/// What the plugin offers right now, for the approval screen.
#[derive(Debug, Clone, Serialize)]
pub struct Offer {
    pub manifest: Manifest,
    pub approved: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NewPlugin {
    pub url: String,
    pub token: String,
    #[serde(default)]
    pub certificate: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Approval {
    /// The manifest as it was shown: approving another one is refused.
    pub manifest: Manifest,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ActionCall {
    pub action: String,
    #[serde(default)]
    pub key: Option<String>,
    #[serde(default)]
    pub value: Value,
}

fn not_found() -> AppError {
    AppError::NotFound("Plugin not found".into())
}

fn unreachable(cause: impl std::fmt::Display) -> AppError {
    tracing::warn!(%cause, "plugin unavailable");
    AppError::refused("PLUGIN_UNREACHABLE", "The plugin did not answer")
}

fn approved(row: &PluginRow) -> Option<Manifest> {
    serde_json::from_value(row.manifest.clone()?).ok()
}

fn view(row: &PluginRow) -> PluginView {
    PluginView {
        id: row.id,
        url: row.url.clone(),
        manifest: approved(row),
    }
}

/// https, or plain http to this very machine: the token never crosses a
/// network in clear.
fn check_url(raw: &str) -> Result<String, AppError> {
    let bad = || {
        AppError::refused(
            "VALIDATION_ERROR_PLUGIN_URL",
            "plugin address must be an https URL",
        )
    };
    let raw = raw.trim();
    let url = url::Url::parse(raw).map_err(|_| bad())?;
    let here = match url.host() {
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        Some(url::Host::Domain(_)) => false,
        None => return Err(bad()),
    };
    if raw.len() > MAX_URL
        || !(url.scheme() == "https" || (url.scheme() == "http" && here))
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(bad());
    }
    Ok(raw.trim_end_matches('/').to_string())
}

/// One plugin, ready to be called.
struct Door {
    client: reqwest::Client,
    url: String,
    token: String,
}

impl Door {
    fn open(cfg: &PluginConfig, row: &PluginRow) -> Result<Self, AppError> {
        let token = cfg
            .secret
            .as_ref()
            .and_then(|s| s.open(row.id.as_bytes(), &row.token_sealed))
            .ok_or_else(|| {
                AppError::refused("PLUGIN_TOKEN_UNREADABLE", "The plugin token does not open")
            })?;
        let mut builder = reqwest::Client::builder()
            .no_proxy()
            // A redirect would carry the token to another address.
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(TIMEOUT)
            .read_timeout(SILENCE);
        if let Some(pem) = &row.certificate {
            builder = builder
                .tls_built_in_root_certs(false)
                .add_root_certificate(parse_certificate(pem)?);
        }
        let client = builder
            .build()
            .map_err(|e| AppError::internal("plugin client", e))?;
        Ok(Self {
            client,
            url: row.url.clone(),
            token,
        })
    }

    fn request(&self, method: Method, path: &str) -> reqwest::RequestBuilder {
        self.client
            .request(method, format!("{}{path}", self.url))
            .bearer_auth(&self.token)
    }

    async fn manifest(&self) -> Result<Manifest, AppError> {
        let request = self.request(Method::GET, "/manifest").timeout(TIMEOUT);
        let response = request
            .send()
            .await
            .map_err(|e| unreachable(e.without_url()))?;
        if response.status() != StatusCode::OK {
            return Err(unreachable(response.status()));
        }
        let bad = || AppError::refused("PLUGIN_BAD_MANIFEST", "The plugin manifest is not valid");
        let manifest: Manifest =
            serde_json::from_slice(&read_body(response).await?).map_err(|_| bad())?;
        if manifest.valid() {
            Ok(manifest)
        } else {
            Err(bad())
        }
    }
}

fn parse_certificate(pem: &str) -> Result<reqwest::Certificate, AppError> {
    let bad = || {
        AppError::refused(
            "VALIDATION_ERROR_PLUGIN_CERTIFICATE",
            "certificate must be one PEM certificate",
        )
    };
    if pem.len() > MAX_CERTIFICATE || pem.matches("-----BEGIN CERTIFICATE-----").count() != 1 {
        return Err(bad());
    }
    reqwest::Certificate::from_pem(pem.as_bytes()).map_err(|_| bad())
}

async fn read_body(mut response: reqwest::Response) -> Result<Vec<u8>, AppError> {
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|e| unreachable(e.without_url()))?
    {
        if body.len() + chunk.len() > MAX_BYTES {
            return Err(unreachable("answer too large"));
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

pub async fn list(pool: &PgPool) -> Result<Vec<PluginView>, AppError> {
    Ok(db::plugins::list(pool).await?.iter().map(view).collect())
}

/// Stored without approval; the plugin must answer first, so that a
/// typing mistake is seen at once.
pub async fn add(
    pool: &PgPool,
    cfg: &PluginConfig,
    input: NewPlugin,
) -> Result<PluginView, AppError> {
    let secret = cfg.secret.as_ref().ok_or_else(|| {
        AppError::refused(
            "PLUGIN_SERVER_SECRET_MISSING",
            "DEVOTION_TOKEN_HMAC_KEY is not set: a plugin token cannot be stored",
        )
    })?;
    let url = check_url(&input.url)?;
    let token = input.token.trim();
    if token.is_empty() || token.len() > MAX_SECRET || !token.bytes().all(|b| b.is_ascii_graphic())
    {
        return Err(AppError::refused(
            "VALIDATION_ERROR_PLUGIN_TOKEN",
            "plugin token is empty or malformed",
        ));
    }
    let certificate = input
        .certificate
        .map(|c| c.trim().to_string())
        .filter(|c| !c.is_empty());
    if let Some(pem) = &certificate {
        parse_certificate(pem)?;
    }
    let id = Uuid::new_v4();
    let row = PluginRow {
        id,
        url,
        token_sealed: secret.seal(id.as_bytes(), token),
        certificate,
        manifest: None,
    };
    Door::open(cfg, &row)?.manifest().await?;
    db::plugins::insert(pool, &row).await?;
    Ok(view(&row))
}

pub async fn remove(pool: &PgPool, actor: Actor, id: Uuid) -> Result<(), AppError> {
    let row = db::plugins::get(pool, id).await?.ok_or_else(not_found)?;
    if !db::plugins::delete(pool, id).await? {
        return Err(not_found());
    }
    record(pool, AuditEvent::PluginRemoved, actor, &row, json!({})).await;
    Ok(())
}

pub async fn offer(pool: &PgPool, cfg: &PluginConfig, id: Uuid) -> Result<Offer, AppError> {
    let row = db::plugins::get(pool, id).await?.ok_or_else(not_found)?;
    let manifest = Door::open(cfg, &row)?.manifest().await?;
    Ok(Offer {
        approved: approved(&row).as_ref() == Some(&manifest),
        manifest,
    })
}

pub async fn approve(
    pool: &PgPool,
    cfg: &PluginConfig,
    actor: Actor,
    id: Uuid,
    input: Approval,
) -> Result<PluginView, AppError> {
    let mut row = db::plugins::get(pool, id).await?.ok_or_else(not_found)?;
    let manifest = Door::open(cfg, &row)?.manifest().await?;
    if manifest != input.manifest {
        return Err(changed());
    }
    let stored =
        serde_json::to_value(&manifest).map_err(|e| AppError::internal("serialize manifest", e))?;
    db::plugins::set_manifest(pool, id, &stored).await?;
    row.manifest = Some(stored);
    record(pool, AuditEvent::PluginApproved, actor, &row, json!({})).await;
    Ok(view(&row))
}

fn changed() -> AppError {
    AppError::refused(
        "PLUGIN_CHANGED",
        "The plugin no longer offers what was approved",
    )
}

fn not_approved() -> AppError {
    AppError::refused("PLUGIN_NOT_APPROVED", "The plugin is not approved")
}

/// What the plugin shows, then every change, as the JSON it sent. Ends
/// when the plugin stops, or after `STREAM_LIFE`.
pub async fn events(
    pool: &PgPool,
    cfg: &PluginConfig,
    id: Uuid,
) -> Result<impl Stream<Item = String> + Send + use<>, AppError> {
    let row = db::plugins::get(pool, id).await?.ok_or_else(not_found)?;
    let manifest = approved(&row).ok_or_else(not_approved)?;
    let door = Door::open(cfg, &row)?;
    if door.manifest().await? != manifest {
        return Err(changed());
    }
    let response = door
        .request(Method::GET, "/events")
        .send()
        .await
        .map_err(|e| unreachable(e.without_url()))?;
    if response.status() != StatusCode::OK {
        return Err(unreachable(response.status()));
    }
    Ok(data_lines(response.bytes_stream()).take_until(tokio::time::sleep(STREAM_LIFE)))
}

/// The `data:` lines of an event stream that hold a JSON object. Stops at
/// the first error or oversized line: the screen then opens a new stream.
fn data_lines<E>(
    bytes: impl Stream<Item = Result<Bytes, E>> + Send + 'static,
) -> impl Stream<Item = String> + Send + 'static {
    bytes
        .map(|chunk| chunk.ok())
        .scan(Vec::new(), |pending: &mut Vec<u8>, chunk| {
            let lines = chunk.and_then(|chunk| {
                pending.extend_from_slice(&chunk);
                let mut lines = Vec::new();
                while let Some(end) = pending.iter().position(|b| *b == b'\n') {
                    let line: Vec<u8> = pending.drain(..=end).collect();
                    if let Some(data) = line.strip_prefix(b"data:")
                        && let Ok(value @ Value::Object(_)) = serde_json::from_slice(data)
                    {
                        lines.push(value.to_string());
                    }
                }
                (pending.len() <= MAX_BYTES).then_some(lines)
            });
            futures_util::future::ready(lines)
        })
        .flat_map(futures_util::stream::iter)
}

/// The plugin's answer to an action it declared: `None` when done, or
/// why it refused, in its own words.
pub async fn act(
    pool: &PgPool,
    cfg: &PluginConfig,
    actor: Actor,
    id: Uuid,
    call: ActionCall,
) -> Result<Option<Text>, AppError> {
    let row = db::plugins::get(pool, id).await?.ok_or_else(not_found)?;
    let manifest = approved(&row).ok_or_else(not_approved)?;
    if !manifest.actions.iter().any(|a| a.id == call.action) {
        return Err(AppError::refused(
            "PLUGIN_ACTION_UNKNOWN",
            "The plugin did not declare this action",
        ));
    }
    let response = Door::open(cfg, &row)?
        .request(Method::POST, "/action")
        .timeout(TIMEOUT)
        .json(&json!({ "action": call.action, "key": call.key, "value": call.value }))
        .send()
        .await
        .map_err(|e| unreachable(e.without_url()))?;
    let refused = match response.status() {
        StatusCode::OK => None,
        StatusCode::CONFLICT => {
            let body: Value =
                serde_json::from_slice(&read_body(response).await?).unwrap_or_default();
            let said = serde_json::from_value(body["error"].clone()).ok();
            Some(
                said.filter(Text::fits)
                    .unwrap_or_else(|| Text::Same("?".into())),
            )
        }
        status => return Err(unreachable(status)),
    };
    // Never the value: it may be anything the plugin asks for.
    let details = json!({ "action": call.action, "ok": refused.is_none() });
    record(pool, AuditEvent::PluginActed, actor, &row, details).await;
    Ok(refused)
}

async fn record(
    pool: &PgPool,
    event: AuditEvent,
    actor: Actor,
    row: &PluginRow,
    mut details: Value,
) {
    details["plugin"] = match approved(row) {
        Some(m) => json!(m.id),
        None => json!(row.url),
    };
    audit_service::record(pool, event, actor, None, details).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_token_only_travels_encrypted_or_to_this_machine() {
        for ok in [
            "https://10.0.0.5:8094",
            "https://plugin.home/base/",
            "http://127.0.0.1:9",
        ] {
            assert!(check_url(ok).is_ok(), "{ok}");
        }
        for bad in [
            "http://10.0.0.5:8094",
            "http://localhost.evil.example",
            "https://user:pass@host",
            "https://host/?a=1",
            "ftp://host",
            "host:80",
            "",
        ] {
            assert!(check_url(bad).is_err(), "{bad}");
        }
    }

    #[tokio::test]
    async fn events_survive_any_cut_and_drop_what_is_not_an_object() {
        let wire =
            "data: {\"a\":\"é\"}\n\n: alive\n\ndata: nope\n\ndata: [1]\n\ndata: {\"b\":2}\n\n";
        for size in [1, 3, 7, 1000] {
            let parts: Vec<Result<Bytes, ()>> = wire
                .as_bytes()
                .chunks(size)
                .map(|c| Ok(Bytes::copy_from_slice(c)))
                .collect();
            let got: Vec<String> = data_lines(futures_util::stream::iter(parts))
                .collect()
                .await;
            assert_eq!(got, ["{\"a\":\"é\"}", "{\"b\":2}"], "chunks of {size}");
        }
        let endless = futures_util::stream::iter(
            (0..2000).map(|_| Ok::<_, ()>(Bytes::from(vec![b'x'; 1024]))),
        );
        let got: Vec<String> = data_lines(endless).collect().await;
        assert!(got.is_empty());
    }
}
