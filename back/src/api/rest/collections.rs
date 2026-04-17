use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::response::IntoResponse;
use devotion_shared::models::property::{BehavioralTag, Decorator, SemanticTag};
use serde::Deserialize;
use sqlx::PgPool;
use std::str::FromStr;
use uuid::Uuid;

use super::response::{created, ok};
use crate::error::AppError;
use crate::services::collection_service;

const MAX_TAG_ARRAY_LEN: usize = 32;

/// `POST /api/blocks/collections`
/// Create a new top-level database (collection block) with the default
/// `Title` (Text) property in its schema. Returns 201 Created with the
/// standard `{ data: Block }` envelope.
pub async fn create_database(State(pool): State<PgPool>) -> Result<impl IntoResponse, AppError> {
    let block = collection_service::create_database(&pool).await?;
    Ok(created(block))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AddPropertyBody {
    pub name: String,
    #[serde(rename = "type")]
    pub property_type: String,
    #[serde(default)]
    pub semantic_tags: Vec<String>,
    #[serde(default)]
    pub decorators: Vec<String>,
    #[serde(default)]
    pub behavioral_tags: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UpdatePropertyTagsBody {
    /// Target property name. Resolved case-insensitively against the
    /// current schema. This body has **no** `type` field — renaming or
    /// retyping a property is scoped out of Story 2.2.
    pub name: String,
    #[serde(default)]
    pub semantic_tags: Vec<String>,
    #[serde(default)]
    pub decorators: Vec<String>,
    #[serde(default)]
    pub behavioral_tags: Vec<String>,
}

/// Parse a `Vec<String>` of tag identifiers into a `Vec<T>` of typed enum
/// values. Collects ALL invalid values per field rather than short-circuiting
/// on the first. Raw input is sanitized (control chars stripped, clipped to
/// 64 chars) before inclusion in error messages.
fn parse_tag_array<T: FromStr<Err = String>>(
    field_name: &'static str,
    strings: &[String],
) -> Result<Vec<T>, String> {
    if strings.len() > MAX_TAG_ARRAY_LEN {
        return Err(format!(
            "{field_name} exceeds maximum of {MAX_TAG_ARRAY_LEN} values"
        ));
    }
    let mut values = Vec::with_capacity(strings.len());
    let mut bad = Vec::new();
    for s in strings {
        match s.parse::<T>() {
            Ok(v) => values.push(v),
            Err(_) => {
                let sanitized: String = s.chars().filter(|c| !c.is_control()).take(64).collect();
                bad.push(sanitized);
            }
        }
    }
    if bad.is_empty() {
        Ok(values)
    } else {
        Err(format!("Invalid {field_name}: {}", bad.join(", ")))
    }
}

type ParsedTags = (Vec<SemanticTag>, Vec<Decorator>, Vec<BehavioralTag>);

fn parse_all_tags(
    semantic: &[String],
    decorators: &[String],
    behavioral: &[String],
) -> Result<ParsedTags, AppError> {
    let s = parse_tag_array("semanticTags", semantic);
    let d = parse_tag_array("decorators", decorators);
    let b = parse_tag_array("behavioralTags", behavioral);

    let mut errors = Vec::new();
    if let Err(e) = &s {
        errors.push(e.clone());
    }
    if let Err(e) = &d {
        errors.push(e.clone());
    }
    if let Err(e) = &b {
        errors.push(e.clone());
    }

    if errors.is_empty() {
        Ok((s.unwrap(), d.unwrap(), b.unwrap()))
    } else {
        Err(AppError::ValidationError(errors.join("; ")))
    }
}

/// Convert an Axum `JsonRejection` (serde parse error, missing content-type,
/// etc.) into a field-qualified `VALIDATION_ERROR` so the client sees our
/// standard `{error:{code,message}}` envelope rather than a raw serde message.
fn rejection_to_app_error(rejection: JsonRejection) -> AppError {
    AppError::ValidationError(format!("Invalid request body: {}", rejection.body_text()))
}

/// `POST /api/blocks/{id}/properties`
/// Append a typed property to an existing collection's schema. Returns
/// 201 Created — the operation creates a new schema entry.
pub async fn add_property(
    State(pool): State<PgPool>,
    Path(id): Path<Uuid>,
    body: Result<Json<AddPropertyBody>, JsonRejection>,
) -> Result<impl IntoResponse, AppError> {
    let Json(body) = body.map_err(rejection_to_app_error)?;
    let (semantic_tags, decorators, behavioral_tags) =
        parse_all_tags(&body.semantic_tags, &body.decorators, &body.behavioral_tags)?;

    let block = collection_service::add_property(
        &pool,
        id,
        &body.name,
        &body.property_type,
        semantic_tags,
        decorators,
        behavioral_tags,
    )
    .await?;
    Ok(created(block))
}

/// `PATCH /api/blocks/{id}/properties`
/// Replace the tag arrays on an existing property in the target
/// collection's schema. Does not (and cannot) rename or retype the
/// property — the body has no `type` field.
///
/// Returns 200 OK with the updated collection block.
pub async fn update_property_tags(
    State(pool): State<PgPool>,
    Path(id): Path<Uuid>,
    body: Result<Json<UpdatePropertyTagsBody>, JsonRejection>,
) -> Result<impl IntoResponse, AppError> {
    let Json(body) = body.map_err(rejection_to_app_error)?;
    let (semantic_tags, decorators, behavioral_tags) =
        parse_all_tags(&body.semantic_tags, &body.decorators, &body.behavioral_tags)?;

    let block = collection_service::update_property_tags(
        &pool,
        id,
        &body.name,
        semantic_tags,
        decorators,
        behavioral_tags,
    )
    .await?;
    Ok(ok(block))
}
