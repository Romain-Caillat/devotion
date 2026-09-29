//! platform/report-ui-feedback — reports sent from the in-app debug
//! picker, for a development agent to act on.
//!
//! A report names the elements someone pointed at on screen, what they
//! wrote about them, and the context the browser could see (route,
//! viewport, recent console errors). It is stored in its own table,
//! never in anyone's pages, and — when `DEVOTION_DEBUG_REPORTS_DIR` is
//! set — also written as one JSON file per report so an agent working
//! in the repository reads it directly (`docs/debug-reports.md`).
//!
//! The server fills in who sent it, when, and its own version; the
//! client cannot claim those. Anything that looks like a secret (share
//! tokens, signed file addresses, bearer tokens) is masked before
//! anything is stored: the file sits in a working tree, and tokens are
//! never stored raw.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use chrono::{DateTime, NaiveDate, Utc};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::db::debug_reports::{self, DebugReportRow};
use crate::error::AppError;

pub const MAX_ELEMENTS: usize = 10;
pub const MAX_CONSOLE: usize = 20;
pub const MAX_PROMPT_CHARS: usize = 10_000;
pub const MAX_HTML_CHARS: usize = 4_096;
const MAX_TEXT_CHARS: usize = 500;
const MAX_PATH_CHARS: usize = 2_000;
const MAX_SHORT_CHARS: usize = 300;
const MAX_URL_CHARS: usize = 2_000;
const MAX_CONSOLE_CHARS: usize = 2_000;
const MAX_CLASSES: usize = 50;
const MAX_COMPONENTS: usize = 10;
pub const MAX_LIST: i64 = 500;
pub const DEFAULT_LIST: i64 = 100;
pub const SERVER_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Reports one person may send in a window. A developer iterating on a
/// screen sends a handful; a runaway client loop is stopped.
pub const RATE_BUDGET: usize = 30;
pub const RATE_WINDOW: Duration = Duration::from_secs(10 * 60);

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ReportElement {
    pub tag: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default)]
    pub classes: Vec<String>,
    #[serde(default)]
    pub text: String,
    /// A CSS selector that finds this element again.
    pub path: String,
    /// Nearest React components, innermost first (development builds).
    #[serde(default)]
    pub components: Vec<String>,
    pub rect: Rect,
    /// `outerHTML`, truncated by the client.
    pub html: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Viewport {
    pub width: f64,
    pub height: f64,
    #[serde(default = "one")]
    pub device_pixel_ratio: f64,
}

fn one() -> f64 {
    1.0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ConsoleEntry {
    pub level: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ReportContext {
    pub url: String,
    pub route: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_id: Option<Uuid>,
    pub viewport: Viewport,
    pub user_agent: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(default)]
    pub console: Vec<ConsoleEntry>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct NewReport {
    #[serde(default)]
    pub prompt: String,
    pub elements: Vec<ReportElement>,
    pub context: ReportContext,
}

/// One stored report, as the API, the CLI and the files show it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DebugReport {
    pub id: Uuid,
    pub created_at: DateTime<Utc>,
    pub user_id: Option<Uuid>,
    pub user_email: Option<String>,
    pub prompt: String,
    pub elements: Value,
    pub context: Value,
    pub server_version: String,
}

impl From<DebugReportRow> for DebugReport {
    fn from(r: DebugReportRow) -> Self {
        Self {
            id: r.id,
            created_at: r.created_at,
            user_id: r.user_id,
            user_email: r.user_email,
            prompt: r.prompt,
            elements: r.elements,
            context: r.context,
            server_version: r.server_version,
        }
    }
}

/// Where reports go besides the table, and the per-person budget.
#[derive(Clone, Default)]
pub struct DebugReportsConfig {
    /// `DEVOTION_DEBUG_REPORTS_DIR` — also write each report there.
    pub dir: Option<PathBuf>,
    limiter: Arc<Mutex<HashMap<Uuid, VecDeque<Instant>>>>,
}

impl DebugReportsConfig {
    pub fn from_env() -> Self {
        Self::with_dir(
            std::env::var("DEVOTION_DEBUG_REPORTS_DIR")
                .ok()
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
                .map(PathBuf::from),
        )
    }

    pub fn with_dir(dir: Option<PathBuf>) -> Self {
        Self {
            dir,
            limiter: Arc::default(),
        }
    }

    /// Count one report for `user`; refused past the budget.
    fn spend(&self, user: Uuid, now: Instant) -> Result<(), AppError> {
        let mut map = self.limiter.lock().unwrap_or_else(|p| p.into_inner());
        let sent = map.entry(user).or_default();
        while sent
            .front()
            .is_some_and(|t| now.duration_since(*t) >= RATE_WINDOW)
        {
            sent.pop_front();
        }
        if sent.len() >= RATE_BUDGET {
            let oldest = *sent.front().expect("non-empty past the budget");
            let wait = RATE_WINDOW.saturating_sub(now.duration_since(oldest));
            return Err(AppError::TooManyRequests {
                retry_after_secs: wait.as_secs().max(1),
            });
        }
        sent.push_back(now);
        Ok(())
    }
}

/// Validate, mask, store, then (best effort) write the file.
pub async fn create(
    pool: &PgPool,
    cfg: &DebugReportsConfig,
    user_id: Uuid,
    report: NewReport,
) -> Result<DebugReport, AppError> {
    let NewReport {
        prompt,
        mut elements,
        mut context,
    } = report;
    if elements.is_empty() {
        return Err(AppError::ValidationError(
            "A report needs at least one element".into(),
        ));
    }
    if elements.len() > MAX_ELEMENTS {
        return Err(AppError::ValidationError(format!(
            "A report holds at most {MAX_ELEMENTS} elements"
        )));
    }
    if context.console.len() > MAX_CONSOLE {
        return Err(AppError::ValidationError(format!(
            "A report holds at most {MAX_CONSOLE} console entries"
        )));
    }
    let prompt = clip(prompt.trim(), MAX_PROMPT_CHARS);
    for el in &mut elements {
        el.tag = clip(&el.tag, MAX_SHORT_CHARS);
        el.id = el.id.as_deref().map(|s| clip(s, MAX_SHORT_CHARS));
        el.classes.truncate(MAX_CLASSES);
        for c in &mut el.classes {
            *c = clip(c, MAX_SHORT_CHARS);
        }
        el.text = mask_secrets(&clip(&el.text, MAX_TEXT_CHARS));
        el.path = clip(&el.path, MAX_PATH_CHARS);
        el.components.truncate(MAX_COMPONENTS);
        for c in &mut el.components {
            *c = clip(c, MAX_SHORT_CHARS);
        }
        el.html = mask_secrets(&clip(&el.html, MAX_HTML_CHARS));
    }
    context.url = mask_secrets(&clip(&context.url, MAX_URL_CHARS));
    context.route = mask_secrets(&clip(&context.route, MAX_URL_CHARS));
    context.user_agent = clip(&context.user_agent, MAX_SHORT_CHARS);
    for s in [
        &mut context.app_version,
        &mut context.commit,
        &mut context.theme,
        &mut context.language,
    ]
    .into_iter()
    .flatten()
    {
        *s = clip(s, MAX_SHORT_CHARS);
    }
    for entry in &mut context.console {
        entry.level = clip(&entry.level, 16);
        entry.message = mask_secrets(&clip(&entry.message, MAX_CONSOLE_CHARS));
        entry.at = entry.at.as_deref().map(|s| clip(s, 64));
    }

    cfg.spend(user_id, Instant::now())?;

    let elements = serde_json::to_value(&elements)
        .map_err(|e| AppError::internal("debug report serialisation failed", e))?;
    let context = serde_json::to_value(&context)
        .map_err(|e| AppError::internal("debug report serialisation failed", e))?;
    let row =
        debug_reports::insert(pool, user_id, &prompt, &elements, &context, SERVER_VERSION).await?;
    let report = DebugReport::from(row);

    // The row is the record: a file that cannot be written only warns.
    if let Some(dir) = &cfg.dir {
        if let Err(e) = write_file(dir, &report) {
            tracing::warn!(dir = %dir.display(), "debug report {} not written to disk: {e}", report.id);
        }
    }
    Ok(report)
}

/// Newest first, at most `limit` (capped), from `since` when given.
pub async fn list(
    pool: &PgPool,
    since: Option<DateTime<Utc>>,
    limit: Option<i64>,
) -> Result<Vec<DebugReport>, AppError> {
    let limit = limit.unwrap_or(DEFAULT_LIST).clamp(1, MAX_LIST);
    Ok(debug_reports::list(pool, since, limit)
        .await?
        .into_iter()
        .map(DebugReport::from)
        .collect())
}

/// `<utc timestamp>-<id>.json`: file names sort by time. Written under
/// a temporary name and renamed, so a reader never sees half a file.
pub fn file_name(report: &DebugReport) -> String {
    format!(
        "{}-{}.json",
        report.created_at.format("%Y%m%dT%H%M%S%.3fZ"),
        report.id
    )
}

fn write_file(dir: &Path, report: &DebugReport) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let name = file_name(report);
    let partial = dir.join(format!(".{name}.partial"));
    let body = serde_json::to_vec_pretty(report).map_err(std::io::Error::other)?;
    std::fs::write(&partial, body)?;
    std::fs::rename(&partial, dir.join(name))
}

/// `--since` for the CLI: RFC 3339, a date (`2026-09-27`, midnight UTC),
/// or a span back from now (`30m`, `12h`, `7d`).
pub fn parse_since(value: &str, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let v = value.trim();
    if let Ok(t) = DateTime::parse_from_rfc3339(v) {
        return Some(t.with_timezone(&Utc));
    }
    if let Ok(d) = NaiveDate::parse_from_str(v, "%Y-%m-%d") {
        return d.and_hms_opt(0, 0, 0).map(|t| t.and_utc());
    }
    let (num, unit) = v.split_at(v.find(|c: char| !c.is_ascii_digit())?);
    let n: i64 = num.parse().ok()?;
    let span = match unit {
        "m" => chrono::Duration::try_minutes(n)?,
        "h" => chrono::Duration::try_hours(n)?,
        "d" => chrono::Duration::try_days(n)?,
        _ => return None,
    };
    now.checked_sub_signed(span)
}

/// The JSON the CLI prints.
pub fn to_json(reports: &[DebugReport]) -> Value {
    json!(reports)
}

fn clip(s: &str, max_chars: usize) -> String {
    match s.char_indices().nth(max_chars) {
        Some((cut, _)) => format!("{}…", &s[..cut]),
        None => s.to_string(),
    }
}

/// Mask what would let someone in: share and pairing links, token-like
/// query values, signed file addresses and bearer tokens.
pub fn mask_secrets(s: &str) -> String {
    static QUERY: OnceLock<Regex> = OnceLock::new();
    static PATH: OnceLock<Regex> = OnceLock::new();
    static BEARER: OnceLock<Regex> = OnceLock::new();
    let query = QUERY.get_or_init(|| {
        Regex::new(
            r#"(?i)([?&](?:amp;)?(?:access_token|refresh_token|token|st|code|secret|sig|signature|key)=)[^&#"'\s<>]+"#,
        )
        .expect("static regex")
    });
    let path = PATH
        .get_or_init(|| Regex::new(r#"(/(?:share|pair)/)[^/?#"'\s<>]+"#).expect("static regex"));
    let bearer = BEARER
        .get_or_init(|| Regex::new(r"(?i)(bearer\s+)[A-Za-z0-9._~+/=-]+").expect("static regex"));
    let s = query.replace_all(s, "${1}REDACTED");
    let s = path.replace_all(&s, "${1}REDACTED");
    bearer.replace_all(&s, "${1}REDACTED").into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_are_masked_but_the_rest_stays() {
        let s = mask_secrets(
            r#"<img src="/api/files/abc?exp=1700&amp;sig=deadbeef"> /share/tok123/block/x?st=zzz&view=2 Bearer ey.J.x"#,
        );
        assert!(
            !s.contains("deadbeef")
                && !s.contains("tok123")
                && !s.contains("zzz")
                && !s.contains("ey.J.x"),
            "{s}"
        );
        assert!(
            s.contains("/api/files/abc?exp=1700") && s.contains("view=2") && s.contains("/block/x"),
            "{s}"
        );
    }

    #[test]
    fn since_accepts_dates_instants_and_spans() {
        let now = DateTime::parse_from_rfc3339("2026-09-27T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        assert_eq!(
            parse_since("2026-09-01", now).unwrap().to_rfc3339(),
            "2026-09-01T00:00:00+00:00"
        );
        assert_eq!(
            parse_since("2026-09-27T10:00:00+02:00", now)
                .unwrap()
                .to_rfc3339(),
            "2026-09-27T08:00:00+00:00"
        );
        assert_eq!(
            parse_since("2h", now).unwrap().to_rfc3339(),
            "2026-09-27T10:00:00+00:00"
        );
        assert_eq!(
            parse_since("7d", now).unwrap().to_rfc3339(),
            "2026-09-20T12:00:00+00:00"
        );
        assert!(parse_since("yesterday", now).is_none());
        assert!(parse_since("5w", now).is_none());
    }

    #[test]
    fn the_budget_refills_as_the_window_slides() {
        let cfg = DebugReportsConfig::default();
        let user = Uuid::new_v4();
        let t0 = Instant::now();
        for _ in 0..RATE_BUDGET {
            cfg.spend(user, t0).unwrap();
        }
        assert!(matches!(
            cfg.spend(user, t0),
            Err(AppError::TooManyRequests { .. })
        ));
        // Someone else is not affected.
        cfg.spend(Uuid::new_v4(), t0).unwrap();
        cfg.spend(user, t0 + RATE_WINDOW).unwrap();
    }

    #[test]
    fn clipping_respects_characters() {
        assert_eq!(clip("éééé", 2), "éé…");
        assert_eq!(clip("ab", 2), "ab");
    }
}
