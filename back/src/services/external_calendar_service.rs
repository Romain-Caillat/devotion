//! calendar-server/ingest-external-calendars — read-only subscriptions
//! to external calendars.
//!
//! A user pastes an ICS / webcal address (a Google or iCloud public or
//! secret address, an Outlook publish link…). The server fetches it at
//! once — an address that does not answer with a calendar is refused —
//! then again on a schedule. Each fetch replaces the stored occurrences,
//! recurring events expanded from a year back to two years ahead. The
//! global calendar shows them next to the databases' dates, marked
//! external; nothing can edit them here.
//!
//! Ownership: a subscription belongs to the user who added it and is
//! visible to that user only (not to share links, not to restricted
//! devices, not to the rest of the household). The address is a secret:
//! no response carries it (only its host), no log line prints it, and
//! fetch errors are stored in a form that never contains it.
//!
//! Outbound fetches go through `outbound_http::fetch_public` (no private
//! or loopback addresses unless `DEVOTION_EXTERNAL_CALENDARS_ALLOW_PRIVATE`
//! is `true`, size and time capped).

use std::time::Duration;

use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::{Map, Value};
use sqlx::PgPool;
use uuid::Uuid;

use crate::db::external_calendars::{self as db, CalendarRow, NewEvent};
use crate::error::{AppError, Refusal};
use crate::services::ics_feed;
use crate::services::outbound_http::{self, FetchError, FetchLimits};

const MAX_NAME_CHARS: usize = 100;
const MAX_URL_LEN: usize = 2048;
/// Subscriptions per user.
const MAX_PER_USER: i64 = 20;
/// Occurrences stored per calendar.
const MAX_OCCURRENCES: usize = 20_000;
/// Occurrences returned by one events read.
const MAX_EVENTS_PER_READ: i64 = 3_000;
/// Longest range one events read may ask for.
const MAX_READ_DAYS: i64 = 400;
/// Expansion window around the fetch time.
const WINDOW_PAST_DAYS: i64 = 366;
const WINDOW_FUTURE_DAYS: i64 = 731;
/// Calendars fetched per scheduler tick.
const SYNC_BATCH: i64 = 20;

/// Operator settings, read once at boot.
#[derive(Debug, Clone)]
pub struct ExternalCalendarConfig {
    pub allow_private: bool,
    pub refresh_every: Duration,
    pub max_bytes: usize,
    pub timeout: Duration,
}

impl Default for ExternalCalendarConfig {
    fn default() -> Self {
        Self {
            allow_private: false,
            refresh_every: Duration::from_secs(30 * 60),
            max_bytes: 5 * 1024 * 1024,
            timeout: Duration::from_secs(20),
        }
    }
}

impl ExternalCalendarConfig {
    /// - `DEVOTION_EXTERNAL_CALENDARS_ALLOW_PRIVATE=true` — also fetch
    ///   addresses on the local network (a self-hosted calendar server).
    /// - `DEVOTION_EXTERNAL_CALENDARS_REFRESH_MINUTES` — default 30,
    ///   at least 5.
    pub fn from_env() -> Self {
        let mut cfg = Self {
            allow_private: std::env::var("DEVOTION_EXTERNAL_CALENDARS_ALLOW_PRIVATE").as_deref()
                == Ok("true"),
            ..Self::default()
        };
        if let Some(minutes) = std::env::var("DEVOTION_EXTERNAL_CALENDARS_REFRESH_MINUTES")
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
        {
            cfg.refresh_every = Duration::from_secs(minutes.max(5) * 60);
        }
        cfg
    }

    fn limits(&self) -> FetchLimits {
        FetchLimits {
            allow_private: self.allow_private,
            max_bytes: self.max_bytes,
            timeout: self.timeout,
            max_redirects: 5,
            user_agent: "Devotion/1.0 calendar subscription",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalCalendar {
    pub id: Uuid,
    pub name: String,
    /// The address's host only: the full address is a secret.
    pub host: String,
    pub created_at: DateTime<Utc>,
    pub last_synced_at: Option<DateTime<Utc>>,
    pub last_attempt_at: Option<DateTime<Utc>>,
    /// The last failure in English, for logs and support.
    pub last_error: Option<String>,
    /// polish-errors-lang — its code and values, which the screen shows
    /// translated. `None` for a failure stored before codes existed.
    pub last_error_code: Option<String>,
    pub last_error_params: Option<Value>,
    pub event_count: i32,
}

impl From<CalendarRow> for ExternalCalendar {
    fn from(r: CalendarRow) -> Self {
        Self {
            id: r.id,
            name: r.name,
            host: r.host,
            created_at: r.created_at,
            last_synced_at: r.last_synced_at,
            last_attempt_at: r.last_attempt_at,
            last_error: r.last_error,
            last_error_code: r.last_error_code,
            last_error_params: r.last_error_params,
            event_count: r.event_count,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalEvent {
    pub calendar_id: Uuid,
    pub uid: String,
    pub title: String,
    pub location: Option<String>,
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub all_day: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalCalendarRef {
    pub id: Uuid,
    pub name: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalEvents {
    /// Every subscription of the caller, with or without events here.
    pub calendars: Vec<ExternalCalendarRef>,
    pub events: Vec<ExternalEvent>,
    pub truncated: bool,
}

/// Check and canonicalise a pasted address: `webcal(s)://` becomes
/// `https://`; only http(s), a host, and no credentials.
pub fn normalize_url(raw: &str) -> Result<url::Url, AppError> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err(AppError::refused(
            "CALENDAR_ADDRESS_EMPTY",
            "Calendar address cannot be empty",
        ));
    }
    if raw.len() > MAX_URL_LEN {
        return Err(AppError::refused(
            "CALENDAR_ADDRESS_TOO_LONG",
            "Calendar address is too long",
        ));
    }
    let lower = raw.to_ascii_lowercase();
    let rewritten = if lower.starts_with("webcal://") {
        format!("https://{}", &raw["webcal://".len()..])
    } else if lower.starts_with("webcals://") {
        format!("https://{}", &raw["webcals://".len()..])
    } else {
        raw.to_string()
    };
    // The parser's message may quote the input: keep it out.
    let invalid = || {
        AppError::refused(
            "CALENDAR_ADDRESS_INVALID",
            "This is not a valid calendar address",
        )
    };
    let url = url::Url::parse(&rewritten).map_err(|_| invalid())?;
    if url.scheme() != "https" && url.scheme() != "http" {
        return Err(AppError::refused(
            "CALENDAR_ADDRESS_SCHEME",
            "Calendar address must start with https://, http:// or webcal://",
        ));
    }
    if url.host_str().is_none_or(str::is_empty) {
        return Err(invalid());
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(AppError::refused(
            "CALENDAR_ADDRESS_CREDENTIALS",
            "Calendar addresses with a user name or password are not supported",
        ));
    }
    Ok(url)
}

fn clean_name(name: &str) -> Result<String, AppError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(AppError::refused(
            "CALENDAR_NAME_EMPTY",
            "Calendar name cannot be empty",
        ));
    }
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(AppError::refused(
            "CALENDAR_NAME_TOO_LONG",
            format!("Calendar name exceeds {MAX_NAME_CHARS} characters"),
        )
        .with("max", MAX_NAME_CHARS));
    }
    Ok(name.to_string())
}

/// Why a fetch did not produce a calendar. Safe to store and show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncError {
    Fetch(FetchError),
    NotACalendar,
}

impl SyncError {
    /// polish-errors-lang — the stable code the screen translates, for
    /// a refused subscription and for the stored last failure alike.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Fetch(FetchError::InvalidAddress(_)) => "CALENDAR_ADDRESS_INVALID",
            Self::Fetch(FetchError::Blocked) => "CALENDAR_FETCH_PRIVATE_NETWORK",
            Self::Fetch(FetchError::Unreachable) => "CALENDAR_FETCH_UNREACHABLE",
            Self::Fetch(FetchError::Timeout) => "CALENDAR_FETCH_TIMEOUT",
            Self::Fetch(FetchError::Status(_)) => "CALENDAR_FETCH_HTTP_STATUS",
            Self::Fetch(FetchError::TooManyRedirects) => "CALENDAR_FETCH_REDIRECTS",
            Self::Fetch(FetchError::TooLarge(_)) => "CALENDAR_FETCH_TOO_LARGE",
            Self::NotACalendar => "CALENDAR_FETCH_NOT_A_CALENDAR",
        }
    }

    /// The values the code's text needs.
    pub fn params(&self) -> Map<String, Value> {
        let mut m = Map::new();
        match self {
            Self::Fetch(FetchError::Status(status)) => {
                m.insert("status".into(), Value::from(*status));
            }
            Self::Fetch(FetchError::TooLarge(max)) => {
                m.insert("maxMb".into(), Value::from(max.div_ceil(1024 * 1024)));
            }
            _ => {}
        }
        m
    }
}

impl std::fmt::Display for SyncError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Fetch(e) => e.fmt(f),
            Self::NotACalendar => write!(f, "The address did not return a calendar"),
        }
    }
}

/// Fetch and expand a feed, without storing anything.
async fn fetch_occurrences(
    url: &url::Url,
    cfg: &ExternalCalendarConfig,
) -> Result<Vec<ics_feed::Occurrence>, SyncError> {
    let body = outbound_http::fetch_public(url, &cfg.limits())
        .await
        .map_err(SyncError::Fetch)?;
    let now = Utc::now();
    let (from, to) = (
        now - chrono::Duration::days(WINDOW_PAST_DAYS),
        now + chrono::Duration::days(WINDOW_FUTURE_DAYS),
    );
    // Parsing and expansion are CPU work: keep them off the async workers.
    tokio::task::spawn_blocking(move || {
        let text = String::from_utf8_lossy(&body);
        if !ics_feed::looks_like_calendar(&text) {
            return Err(SyncError::NotACalendar);
        }
        Ok(ics_feed::expand(
            &ics_feed::parse_events(&text),
            from,
            to,
            MAX_OCCURRENCES,
        ))
    })
    .await
    .unwrap_or(Err(SyncError::NotACalendar))
}

async fn store(
    pool: &PgPool,
    id: Uuid,
    occurrences: &[ics_feed::Occurrence],
) -> Result<bool, AppError> {
    let rows: Vec<NewEvent<'_>> = occurrences
        .iter()
        .map(|o| NewEvent {
            uid: &o.uid,
            title: &o.title,
            location: o.location.as_deref(),
            starts_at: o.starts_at,
            ends_at: o.ends_at,
            all_day: o.all_day,
        })
        .collect();
    db::replace_events(pool, id, &rows).await
}

/// Subscribe: the address is fetched first, and refused when it does not
/// answer with a calendar.
pub async fn create(
    pool: &PgPool,
    cfg: &ExternalCalendarConfig,
    user_id: Uuid,
    name: &str,
    raw_url: &str,
) -> Result<ExternalCalendar, AppError> {
    let name = clean_name(name)?;
    let url = normalize_url(raw_url)?;
    if db::count_for_user(pool, user_id).await? >= MAX_PER_USER {
        return Err(AppError::refused(
            "CALENDAR_LIMIT",
            format!("At most {MAX_PER_USER} external calendars; remove one first"),
        )
        .with("max", MAX_PER_USER));
    }
    let occurrences = fetch_occurrences(&url, cfg).await.map_err(|e| {
        AppError::Refused(Refusal {
            code: e.code(),
            message: format!("Could not read this calendar: {e}"),
            params: e.params(),
        })
    })?;
    let row = db::insert(pool, user_id, &name, url.as_str()).await?;
    store(pool, row.id, &occurrences).await?;
    let row = db::get_for_user(pool, user_id, row.id)
        .await?
        .ok_or_else(|| AppError::NotFound("External calendar not found".into()))?;
    Ok(row.into())
}

pub async fn list(pool: &PgPool, user_id: Uuid) -> Result<Vec<ExternalCalendar>, AppError> {
    Ok(db::list_for_user(pool, user_id)
        .await?
        .into_iter()
        .map(Into::into)
        .collect())
}

/// Another user's calendar and an unknown id both answer 404.
pub async fn delete(pool: &PgPool, user_id: Uuid, id: Uuid) -> Result<(), AppError> {
    if db::delete_for_user(pool, user_id, id).await? {
        Ok(())
    } else {
        Err(AppError::NotFound("External calendar not found".into()))
    }
}

/// Fetch now. A failed fetch keeps the previous events and is reported
/// in `lastError`, not as an HTTP error.
pub async fn refresh(
    pool: &PgPool,
    cfg: &ExternalCalendarConfig,
    user_id: Uuid,
    id: Uuid,
) -> Result<ExternalCalendar, AppError> {
    if db::get_for_user(pool, user_id, id).await?.is_none() {
        return Err(AppError::NotFound("External calendar not found".into()));
    }
    sync_one(pool, cfg, id).await?;
    db::get_for_user(pool, user_id, id)
        .await?
        .map(Into::into)
        .ok_or_else(|| AppError::NotFound("External calendar not found".into()))
}

/// Fetch one calendar and store the result (events, or the error).
pub async fn sync_one(
    pool: &PgPool,
    cfg: &ExternalCalendarConfig,
    id: Uuid,
) -> Result<(), AppError> {
    let Some(raw) = db::url_of(pool, id).await? else {
        return Ok(());
    };
    let outcome = match normalize_url(&raw) {
        Ok(url) => fetch_occurrences(&url, cfg).await,
        Err(_) => Err(SyncError::NotACalendar),
    };
    match outcome {
        Ok(occurrences) => {
            store(pool, id, &occurrences).await?;
        }
        Err(e) => {
            tracing::warn!(calendar_id = %id, "external calendar fetch failed: {e}");
            db::mark_failed(
                pool,
                id,
                &e.to_string(),
                e.code(),
                &Value::Object(e.params()),
            )
            .await?;
        }
    }
    Ok(())
}

/// The caller's occurrences overlapping `[from, to)`.
pub async fn events(
    pool: &PgPool,
    user_id: Uuid,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> Result<ExternalEvents, AppError> {
    if to <= from {
        return Err(AppError::ValidationError(
            "'to' must be after 'from'".into(),
        ));
    }
    if to - from > chrono::Duration::days(MAX_READ_DAYS) {
        return Err(AppError::refused(
            "VALIDATION_ERROR_RANGE_TOO_LONG",
            format!("A range of at most {MAX_READ_DAYS} days can be read at once"),
        )
        .with("max", MAX_READ_DAYS));
    }
    let calendars = db::list_for_user(pool, user_id)
        .await?
        .into_iter()
        .map(|c| ExternalCalendarRef {
            id: c.id,
            name: c.name,
        })
        .collect();
    let mut rows =
        db::list_events_for_user(pool, user_id, from, to, MAX_EVENTS_PER_READ + 1).await?;
    let truncated = rows.len() as i64 > MAX_EVENTS_PER_READ;
    rows.truncate(MAX_EVENTS_PER_READ as usize);
    Ok(ExternalEvents {
        calendars,
        events: rows
            .into_iter()
            .map(|r| ExternalEvent {
                calendar_id: r.calendar_id,
                uid: r.uid,
                title: r.title,
                location: r.location,
                start: r.starts_at,
                end: r.ends_at,
                all_day: r.all_day,
            })
            .collect(),
        truncated,
    })
}

/// Background refresh: every minute, fetch the calendars whose last
/// attempt is older than the refresh interval, one at a time.
pub fn spawn_scheduler(pool: PgPool, cfg: ExternalCalendarConfig) {
    tokio::spawn(async move {
        let start = tokio::time::Instant::now() + Duration::from_secs(30);
        let mut tick = tokio::time::interval_at(start, Duration::from_secs(60));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            let before = Utc::now()
                - chrono::Duration::from_std(cfg.refresh_every)
                    .unwrap_or(chrono::Duration::minutes(30));
            let due = match db::list_due(&pool, before, SYNC_BATCH).await {
                Ok(due) => due,
                Err(e) => {
                    tracing::warn!("external calendar schedule: {e:?}");
                    continue;
                }
            };
            for id in due {
                if let Err(e) = sync_one(&pool, &cfg, id).await {
                    tracing::warn!(calendar_id = %id, "external calendar sync failed: {e:?}");
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn webcal_becomes_https_and_bad_addresses_are_refused() {
        assert_eq!(
            normalize_url(" webcal://p01-caldav.icloud.com/published/2/abc ")
                .unwrap()
                .as_str(),
            "https://p01-caldav.icloud.com/published/2/abc"
        );
        assert_eq!(
            normalize_url("WEBCALS://example.com/a.ics")
                .unwrap()
                .as_str(),
            "https://example.com/a.ics"
        );
        for bad in [
            "",
            "calendar.ics",
            "ftp://example.com/a.ics",
            "https://u:p@example.com/a.ics",
            "javascript:alert(1)",
        ] {
            assert!(normalize_url(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_refused_address_is_not_echoed_back() {
        let secret = "https://exa mple.com/private-secret-token";
        let AppError::Refused(r) = normalize_url(secret).unwrap_err() else {
            panic!()
        };
        assert!(!r.message.contains("secret") && !format!("{:?}", r.params).contains("secret"));
    }
}
