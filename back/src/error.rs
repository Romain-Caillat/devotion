use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::{Map, Value, json};

#[derive(Debug)]
pub enum AppError {
    NotFound(String),
    ValidationError(String),
    /// polish-errors-lang — a 400 refusal with its own stable code and
    /// the values its text needs (a column name, a limit). The screen
    /// shows the translated text of `code` filled with `params`; the
    /// English `message` is for logs. Prefer this over a new
    /// `classify_validation` needle for any refusal that reaches a
    /// screen. Code shape: `VALIDATION_ERROR_<FAMILY>_<CASE>`.
    Refused(Refusal),
    InternalError(String),
    /// Story 4.1 — auth-related 401 with a structured machine-readable
    /// code (e.g. `INVALID_PASSKEY`, `INVALID_REFRESH_TOKEN`,
    /// `INVALID_ACCESS_TOKEN`). The body string IS the code so the
    /// frontend can dispatch by it.
    Unauthorized(String),
    /// Story 4.3 — caller is authenticated AND can see the target
    /// (Viewer-or-above) but lacks the role for the requested action.
    /// The body string IS the structured code
    /// (`INSUFFICIENT_ROLE_TO_GRANT`, `GRANT_RELATION_EXCEEDS_OWN`,
    /// `INSUFFICIENT_ROLE_TO_REVOKE`, `LAST_OWNER_PROTECTED`,
    /// `READONLY_DEVICE` reserved for Story 4.6). Symmetric to
    /// `Unauthorized` — same wire shape, distinct semantics: 401 says
    /// "I don't know who you are"; 403 says "I know you, but no".
    ///
    /// **Gap #13 discriminator**: a `Forbidden` response is only safe
    /// when the caller has ≥ Viewer on the target (so the target's
    /// existence is non-secret). Below-Viewer denial uses
    /// `NotFound("Block not found")` to preserve invisible-denial.
    Forbidden(String),
    /// access/rate-limit-sign-in — too many failed attempts at a
    /// credential; retry after this many seconds (429 + `Retry-After`).
    TooManyRequests {
        retry_after_secs: u64,
    },
}

/// See `AppError::Refused`.
#[derive(Debug, Clone)]
pub struct Refusal {
    pub code: &'static str,
    pub message: String,
    pub params: Map<String, Value>,
}

impl Refusal {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Refusal {
            code,
            message: message.into(),
            params: Map::new(),
        }
    }

    /// Adds one value for the text.
    pub fn with(mut self, key: &str, value: impl Into<Value>) -> Self {
        self.params.insert(key.to_string(), value.into());
        self
    }
}

impl From<Refusal> for AppError {
    fn from(r: Refusal) -> Self {
        AppError::Refused(r)
    }
}

impl AppError {
    /// A coded refusal (400). Add values with `.with(key, value)`.
    pub fn refused(code: &'static str, message: impl Into<String>) -> Self {
        AppError::Refused(Refusal::new(code, message))
    }

    /// Adds one value for the refusal's text. No-op on other variants.
    pub fn with(mut self, key: &str, value: impl Into<Value>) -> Self {
        if let AppError::Refused(r) = &mut self {
            r.params.insert(key.to_string(), value.into());
        }
        self
    }

    /// A 400 refusal (coded or not) as a `Refusal`, for callers that
    /// turn it into a report line instead of an error (the import).
    /// `None` for any other error.
    pub fn as_refusal(&self) -> Option<Refusal> {
        match self {
            AppError::ValidationError(msg) => {
                let d = classify_validation(msg);
                Some(Refusal {
                    code: d.code,
                    message: msg.clone(),
                    params: d.params,
                })
            }
            AppError::Refused(r) => Some(r.clone()),
            _ => None,
        }
    }
}

/// Parsed details extracted from a validation-error message. The
/// REST and GraphQL paths use this to surface a more specific `code`
/// (and optional `orphanProperty` field) so the frontend's orphan-
/// recovery path does not depend on pattern-matching English prose.
pub struct ErrorDetails {
    pub code: &'static str,
    pub orphan_property: Option<String>,
    /// Values the translated text of `code` needs.
    pub params: Map<String, Value>,
}

/// Detect orphan-property messages (any of the three shapes emitted
/// by `view_service::validate_view_config`: filter / sort / groupBy)
/// and extract the single-quoted property name. Falls back to the
/// generic `VALIDATION_ERROR` code when the pattern doesn't match.
///
/// Also detects Story 2.10's Relation-target-not-found shape and surfaces
/// `VALIDATION_ERROR_RELATION_TARGET_NOT_FOUND` so the frontend's
/// PropertyEditor can show a "this database no longer exists" affordance.
pub fn classify_validation(message: &str) -> ErrorDetails {
    // `"Unknown property 'X' in filter #0"` | `... in sort #0"` |
    // `... in groupBy"`. The message may be a `;`-joined accumulator
    // of several errors; we only need the first orphan's name.
    let needle = "Unknown property '";
    if let Some(start) = message.find(needle)
        && let Some(end_rel) = message[start + needle.len()..].find('\'')
    {
        let name = &message[start + needle.len()..start + needle.len() + end_rel];
        return ErrorDetails {
            code: "VALIDATION_ERROR_ORPHAN_PROPERTY",
            orphan_property: Some(name.to_string()),
            params: Map::new(),
        };
    }
    // Story 2.10: Relation target validation surfaces a unique needle so
    // we can route a structured code to the client without exposing
    // whether the target was the wrong type vs. nonexistent (Gap #13).
    if message.starts_with("Relation target collection ") && message.contains(" not found") {
        return ErrorDetails {
            code: "VALIDATION_ERROR_RELATION_TARGET_NOT_FOUND",
            orphan_property: None,
            params: Map::new(),
        };
    }
    // Story 3.2: per-widget validation surfaces distinct codes so the
    // frontend can render specific toasts (cf. AC6.4) instead of falling
    // through to the generic VALIDATION_ERROR. Each needle is unique so
    // the dispatch is order-insensitive within this block.
    if message.starts_with("Widget data source forbidden") {
        return ErrorDetails {
            code: "VALIDATION_ERROR_WIDGET_DATA_SOURCE_FORBIDDEN",
            orphan_property: None,
            params: Map::new(),
        };
    }
    // Review patch (P10) — `Widget data source required for type 'X'`
    // surfaces a structured code so the frontend can render a specific
    // toast instead of the generic VALIDATION_ERROR fallback.
    if message.starts_with("Widget data source required") {
        return ErrorDetails {
            code: "VALIDATION_ERROR_WIDGET_DATA_SOURCE_REQUIRED",
            orphan_property: None,
            params: Map::new(),
        };
    }
    if message.starts_with("Widget data source ") && message.contains(" not found") {
        return ErrorDetails {
            code: "VALIDATION_ERROR_WIDGET_DATA_SOURCE_INVALID",
            orphan_property: None,
            params: Map::new(),
        };
    }
    if message.starts_with("Widget data source ") && message.contains(" is not a collection") {
        return ErrorDetails {
            code: "VALIDATION_ERROR_WIDGET_DATA_SOURCE_TYPE",
            orphan_property: None,
            params: Map::new(),
        };
    }
    if message.starts_with("Widget ") && message.contains(" not found in dashboard ") {
        return ErrorDetails {
            code: "VALIDATION_ERROR_WIDGET_NOT_FOUND",
            orphan_property: None,
            params: Map::new(),
        };
    }
    if message.starts_with("Layout entry has invalid shape")
        || message.starts_with("Layout entry missing required key")
        || message.starts_with("Layout entry has invalid type")
    {
        return ErrorDetails {
            code: "VALIDATION_ERROR_LAYOUT_ENTRY_SHAPE",
            orphan_property: None,
            params: Map::new(),
        };
    }
    if message.starts_with("Layout entry has out-of-range geometry") {
        return ErrorDetails {
            code: "VALIDATION_ERROR_LAYOUT_ENTRY_GEOMETRY",
            orphan_property: None,
            params: Map::new(),
        };
    }
    if message.starts_with("Layout has duplicate widget id ") {
        return ErrorDetails {
            code: "VALIDATION_ERROR_LAYOUT_DUPLICATE_ID",
            orphan_property: None,
            params: Map::new(),
        };
    }
    // Story 3.3 — per-type widget config arms. Distinct needles per kind
    // so the frontend can render specific toasts (AC2.4 — text-shape
    // mismatch ≠ metrics column-mismatch ≠ calendar bad-date-property).
    // The wrong-property-TYPE case (Metrics on a Text column, Calendar
    // on a Select column) reuses the existing
    // `VALIDATION_ERROR_WIDGET_DATA_SOURCE_TYPE` arm above — same
    // semantics ("the data source isn't shaped right").
    if message.starts_with("Widget config text shape:") {
        return ErrorDetails {
            code: "VALIDATION_ERROR_WIDGET_CONFIG_TEXT",
            orphan_property: None,
            params: Map::new(),
        };
    }
    if message.starts_with("Widget config list shape:") {
        return ErrorDetails {
            code: "VALIDATION_ERROR_WIDGET_CONFIG_LIST",
            orphan_property: None,
            params: Map::new(),
        };
    }
    if message.starts_with("Widget config metrics shape:") {
        return ErrorDetails {
            code: "VALIDATION_ERROR_WIDGET_CONFIG_METRICS",
            orphan_property: None,
            params: Map::new(),
        };
    }
    if message.starts_with("Widget config calendar shape:") {
        return ErrorDetails {
            code: "VALIDATION_ERROR_WIDGET_CONFIG_CALENDAR",
            orphan_property: None,
            params: Map::new(),
        };
    }
    // Story 4.4 — guest share-link validation. Distinct needles so the
    // frontend's link generator can render a specific toast (scope vs.
    // TTL) instead of the generic VALIDATION_ERROR.
    if message.starts_with("Share scope escapes anchor") {
        return ErrorDetails {
            code: "VALIDATION_ERROR_SHARE_SCOPE_ESCAPES_ANCHOR",
            orphan_property: None,
            params: Map::new(),
        };
    }
    if message.starts_with("Share TTL out of range") {
        return ErrorDetails {
            code: "VALIDATION_ERROR_SHARE_TTL_OUT_OF_RANGE",
            orphan_property: None,
            params: Map::new(),
        };
    }
    // polish-errors-lang — `view_service::validate_filter`: a filter
    // whose value does not fit its operator (most often: no value yet).
    // After the orphan arm: a `; `-joined message reports its first
    // orphan before any bad value.
    let needle = "Filter on '";
    if let Some(start) = message.find(needle)
        && let Some(end_rel) = message[start + needle.len()..].find("': ")
    {
        let name = &message[start + needle.len()..start + needle.len() + end_rel];
        let mut params = Map::new();
        params.insert("property".into(), Value::String(name.to_string()));
        return ErrorDetails {
            code: "VALIDATION_ERROR_FILTER_VALUE",
            orphan_property: None,
            params,
        };
    }
    ErrorDetails {
        code: "VALIDATION_ERROR",
        orphan_property: None,
        params: Map::new(),
    }
}

impl AppError {
    /// Log a system/internal error with context and return a generic
    /// `InternalError` suitable for an API response. The raw error never
    /// reaches the client — only the `context` string does (after the
    /// `IntoResponse` impl replaces it with a generic message), while the
    /// full details are captured by `tracing::error!`.
    ///
    /// Use this for errors that represent unexpected system failures:
    /// I/O errors, HTTP client errors, broken invariants, etc.
    pub fn internal<E: std::fmt::Display>(context: &str, err: E) -> Self {
        tracing::error!("{context}: {err}");
        AppError::InternalError(context.to_string())
    }

    /// Log a user-triggered error whose underlying details should NOT be
    /// exposed (network errors, DNS failures, reqwest errors, etc.) and
    /// return a `ValidationError` carrying only the provided user message.
    ///
    /// Use this when the user gave invalid input that caused a downstream
    /// failure with potentially sensitive details (e.g., the resolved IP
    /// of a host, the exact reqwest error chain, a system errno).
    pub fn bad_request_hidden<E: std::fmt::Display>(user_message: &str, err: E) -> Self {
        tracing::warn!("{user_message}: {err}");
        AppError::ValidationError(user_message.to_string())
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, body) = match self {
            AppError::NotFound(msg) => (
                StatusCode::NOT_FOUND,
                json!({ "error": { "code": "NOT_FOUND", "message": msg } }),
            ),
            AppError::ValidationError(msg) => {
                let details = classify_validation(&msg);
                let mut err = json!({ "error": { "code": details.code, "message": msg } });
                if let Some(name) = details.orphan_property {
                    err["error"]["details"] = json!({ "orphanProperty": name });
                }
                if !details.params.is_empty() {
                    err["error"]["details"]["params"] = Value::Object(details.params);
                }
                (StatusCode::BAD_REQUEST, err)
            }
            AppError::Refused(r) => {
                let mut err = json!({ "error": { "code": r.code, "message": r.message } });
                if !r.params.is_empty() {
                    err["error"]["details"] = json!({ "params": r.params });
                }
                (StatusCode::BAD_REQUEST, err)
            }
            AppError::InternalError(msg) => {
                tracing::error!("Internal error: {msg}");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    json!({ "error": { "code": "INTERNAL_ERROR", "message": "An internal error occurred" } }),
                )
            }
            AppError::Unauthorized(code) => (
                StatusCode::UNAUTHORIZED,
                json!({ "error": { "code": code, "message": "Authentication required." } }),
            ),
            AppError::Forbidden(code) => (
                StatusCode::FORBIDDEN,
                json!({ "error": { "code": code, "message": "Insufficient role." } }),
            ),
            AppError::TooManyRequests { retry_after_secs } => {
                // The seconds are in the body too: a cross-origin client
                // (the native shell) cannot read an unexposed header.
                let body = json!({ "error": {
                    "code": "TOO_MANY_ATTEMPTS",
                    "message": "Too many attempts. Try again later.",
                    "details": { "retryAfterSeconds": retry_after_secs },
                } });
                return (
                    StatusCode::TOO_MANY_REQUESTS,
                    [(
                        axum::http::header::RETRY_AFTER,
                        retry_after_secs.to_string(),
                    )],
                    Json(body),
                )
                    .into_response();
            }
        };
        (status, Json(body)).into_response()
    }
}

impl From<sqlx::Error> for AppError {
    fn from(err: sqlx::Error) -> Self {
        match &err {
            sqlx::Error::RowNotFound => AppError::NotFound("Resource not found".to_string()),
            sqlx::Error::Database(db_err) => {
                // Recognized constraint violations → map to user-facing
                // VALIDATION_ERROR with a safe generic message. The raw
                // error (including constraint name, column name, etc.)
                // is logged but never sent to the client.
                if db_err.is_unique_violation() {
                    tracing::warn!("Unique constraint violation: {err}");
                    return AppError::ValidationError("Resource already exists".to_string());
                }
                if db_err.is_foreign_key_violation() {
                    tracing::warn!("Foreign key violation: {err}");
                    return AppError::ValidationError(
                        "Referenced resource does not exist".to_string(),
                    );
                }
                if db_err.is_check_violation() {
                    tracing::warn!("Check constraint violation: {err}");
                    return AppError::ValidationError(
                        "Input fails validation constraint".to_string(),
                    );
                }
                tracing::error!("Database error: {err}");
                AppError::InternalError("Database error".to_string())
            }
            // Connection errors, pool timeouts, protocol errors, etc.
            _ => {
                tracing::error!("sqlx error: {err}");
                AppError::InternalError("Database error".to_string())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::to_bytes;

    async fn error_to_json(err: AppError) -> (StatusCode, serde_json::Value) {
        let response = err.into_response();
        let status = response.status();
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
        (status, json)
    }

    #[tokio::test]
    async fn not_found_returns_404() {
        let (status, json) = error_to_json(AppError::NotFound("missing".into())).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(json["error"]["code"], "NOT_FOUND");
        assert_eq!(json["error"]["message"], "missing");
    }

    #[tokio::test]
    async fn validation_error_returns_400() {
        let (status, json) = error_to_json(AppError::ValidationError("bad input".into())).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(json["error"]["code"], "VALIDATION_ERROR");
    }

    #[tokio::test]
    async fn internal_error_returns_500_with_generic_message() {
        let (status, json) = error_to_json(AppError::InternalError("secret db error".into())).await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(json["error"]["code"], "INTERNAL_ERROR");
        assert_eq!(json["error"]["message"], "An internal error occurred");
    }

    #[tokio::test]
    async fn internal_helper_hides_raw_error() {
        // Simulate a "sensitive" error that must not reach the client.
        let sensitive = "Connection refused (os error 111) tcp://10.0.0.5:5432";
        let app_err = AppError::internal("Database unavailable", sensitive);
        let (status, json) = error_to_json(app_err).await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(json["error"]["message"], "An internal error occurred");
        // The raw error must NOT appear in the serialized response
        let body_str = serde_json::to_string(&json).unwrap();
        assert!(!body_str.contains("10.0.0.5"));
        assert!(!body_str.contains("os error"));
    }

    #[tokio::test]
    async fn orphan_validation_error_carries_code_and_details() {
        let msg = "Unknown property 'Ghost' in filter #0";
        let (status, json) = error_to_json(AppError::ValidationError(msg.into())).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(json["error"]["code"], "VALIDATION_ERROR_ORPHAN_PROPERTY");
        assert_eq!(json["error"]["details"]["orphanProperty"], "Ghost");
        assert_eq!(json["error"]["message"], msg);
    }

    #[tokio::test]
    async fn non_orphan_validation_error_keeps_generic_code() {
        let msg = "Operator 'gt' not compatible with type 'text'";
        let (status, json) = error_to_json(AppError::ValidationError(msg.into())).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(json["error"]["code"], "VALIDATION_ERROR");
        assert!(json["error"].get("details").is_none());
    }

    #[test]
    fn classify_validation_finds_first_orphan_in_accumulated_message() {
        let msg = "Unknown property 'Ghost1' in filter #0; Unknown property 'Ghost2' in sort #1";
        let d = classify_validation(msg);
        assert_eq!(d.code, "VALIDATION_ERROR_ORPHAN_PROPERTY");
        assert_eq!(d.orphan_property.as_deref(), Some("Ghost1"));
    }

    #[test]
    fn classify_validation_detects_relation_target_not_found() {
        // Story 2.10: validate_new_property emits a unique needle so
        // verify_relation_target's failure mode reaches the client as a
        // structured `VALIDATION_ERROR_RELATION_TARGET_NOT_FOUND`.
        let msg = "Relation target collection 7c0bbc91-f9d8-44d2-a3b1-a3318a1f5ee0 not found";
        let d = classify_validation(msg);
        assert_eq!(d.code, "VALIDATION_ERROR_RELATION_TARGET_NOT_FOUND");
        assert!(d.orphan_property.is_none());
    }

    #[tokio::test]
    async fn forbidden_error_serialises_to_403_with_code() {
        let (status, json) =
            error_to_json(AppError::Forbidden("INSUFFICIENT_ROLE_TO_GRANT".into())).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(json["error"]["code"], "INSUFFICIENT_ROLE_TO_GRANT");
        assert_eq!(json["error"]["message"], "Insufficient role.");
    }

    #[tokio::test]
    async fn share_token_error_codes_serialise_correctly() {
        // Story 4.4 — Forbidden share codes → 403 with structured code.
        let (status, json) =
            error_to_json(AppError::Forbidden("INSUFFICIENT_ROLE_TO_SHARE".into())).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(json["error"]["code"], "INSUFFICIENT_ROLE_TO_SHARE");

        // INVALID_SHARE_TOKEN → 401.
        let (status, json) =
            error_to_json(AppError::Unauthorized("INVALID_SHARE_TOKEN".into())).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(json["error"]["code"], "INVALID_SHARE_TOKEN");

        // Validation needles → structured codes via classify_validation.
        assert_eq!(
            classify_validation("Share scope escapes anchor: block X is not under Y").code,
            "VALIDATION_ERROR_SHARE_SCOPE_ESCAPES_ANCHOR"
        );
        assert_eq!(
            classify_validation("Share TTL out of range: 60s (allowed 300..=7776000)").code,
            "VALIDATION_ERROR_SHARE_TTL_OUT_OF_RANGE"
        );
    }

    #[tokio::test]
    async fn refused_error_carries_its_code_and_params() {
        let err = AppError::refused(
            "VALIDATION_ERROR_FORMULA_UNKNOWN_COLUMN",
            "Formula refers to …",
        )
        .with("column", "Price");
        let (status, json) = error_to_json(err).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(
            json["error"]["code"],
            "VALIDATION_ERROR_FORMULA_UNKNOWN_COLUMN"
        );
        assert_eq!(json["error"]["details"]["params"]["column"], "Price");
    }

    #[tokio::test]
    async fn filter_without_value_gets_its_code_and_property() {
        let msg = "Filter on 'Title': Operator 'contains' requires a value";
        let (status, json) = error_to_json(AppError::ValidationError(msg.into())).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(json["error"]["code"], "VALIDATION_ERROR_FILTER_VALUE");
        assert_eq!(json["error"]["details"]["params"]["property"], "Title");
        // A stale filter reported first still wins (orphan recovery).
        let both = "Unknown property 'Ghost' in filter #1; Filter on 'Title': x";
        assert_eq!(
            classify_validation(both).code,
            "VALIDATION_ERROR_ORPHAN_PROPERTY"
        );
    }

    #[tokio::test]
    async fn bad_request_hidden_hides_raw_error() {
        let sensitive = "dns error: failed to lookup address info for 'internal-svc.local': Name or service not known";
        let app_err = AppError::bad_request_hidden("Invalid URL", sensitive);
        let (status, json) = error_to_json(app_err).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(json["error"]["code"], "VALIDATION_ERROR");
        assert_eq!(json["error"]["message"], "Invalid URL");
        let body_str = serde_json::to_string(&json).unwrap();
        assert!(!body_str.contains("internal-svc"));
        assert!(!body_str.contains("dns error"));
    }
}
