//! dashboards/live-widgets — what the "Live" dashboard widgets show: the
//! current state of the machine Devotion runs beside (services, players…).
//!
//! Devotion collects nothing itself. The operator runs a small collector
//! and names it with `DEVOTION_LIVE_URL` + `DEVOTION_LIVE_TOKEN`; this
//! module fetches its JSON and hands it over untouched. The screen treats
//! every value as untrusted text. Nothing is stored.

use std::time::Duration;

use serde_json::Value;

use crate::error::AppError;

/// The collector answers from its own probes, each bounded to 6 s.
const TIMEOUT: Duration = Duration::from_secs(10);
const MAX_BYTES: usize = 1 << 20;

#[derive(Clone, Default)]
pub struct LiveConfig {
    source: Option<(String, String)>,
}

impl LiveConfig {
    /// Both values or nothing: a collector is never called without its token.
    pub fn new(url: Option<String>, token: Option<String>) -> Self {
        let clean = |v: Option<String>| v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        Self {
            source: clean(url).zip(clean(token)),
        }
    }

    pub fn from_env() -> Self {
        Self::new(
            std::env::var("DEVOTION_LIVE_URL").ok(),
            std::env::var("DEVOTION_LIVE_TOKEN").ok(),
        )
    }
}

fn unreachable(cause: impl std::fmt::Display) -> AppError {
    tracing::warn!(%cause, "live collector unavailable");
    AppError::refused("LIVE_UNREACHABLE", "The live collector did not answer")
}

pub async fn read(cfg: &LiveConfig) -> Result<Value, AppError> {
    let Some((url, token)) = &cfg.source else {
        return Err(AppError::refused(
            "LIVE_NOT_CONFIGURED",
            "DEVOTION_LIVE_URL and DEVOTION_LIVE_TOKEN are not set",
        ));
    };
    let client = reqwest::Client::builder()
        .no_proxy()
        // A redirect would carry the token to another address.
        .redirect(reqwest::redirect::Policy::none())
        .timeout(TIMEOUT)
        .build()
        .map_err(|e| AppError::internal("live client", e))?;
    let mut response = client
        .get(url)
        .header("X-Statut-Secret", token)
        .send()
        .await
        .map_err(|e| unreachable(e.without_url()))?;
    if response.status() != reqwest::StatusCode::OK {
        return Err(unreachable(response.status()));
    }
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
    serde_json::from_slice(&body).map_err(unreachable)
}
