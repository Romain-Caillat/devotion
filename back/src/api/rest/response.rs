use axum::Json;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use serde::Serialize;
use serde_json::json;

/// Wrap a successful payload in the canonical `{ "data": … }` envelope
/// with `200 OK`. Replaces the repeated `Json(json!({ "data": block }))`
/// pattern at every REST handler site.
pub fn ok<T: Serialize>(value: T) -> impl IntoResponse {
    (StatusCode::OK, Json(json!({ "data": value })))
}

/// Same envelope as [`ok`] but with `201 Created` — used by handlers
/// that persist a new resource (`create_page`, `create_database`, etc.).
pub fn created<T: Serialize>(value: T) -> impl IntoResponse {
    (StatusCode::CREATED, Json(json!({ "data": value })))
}

/// platform/adapt-mobile-layout — one page of a list: the items in
/// `data` (so a caller reading `data` alone still gets the array) and
/// the cursor to resume from, `null` on the last page.
pub fn ok_page<T: Serialize>(page: crate::services::pagination::Page<T>) -> impl IntoResponse {
    (
        StatusCode::OK,
        Json(json!({ "data": page.items, "nextCursor": page.next_cursor })),
    )
}
