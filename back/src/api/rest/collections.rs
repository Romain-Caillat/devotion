use axum::Extension;
use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::response::IntoResponse;
use devotion_shared::models::property::{
    Aggregate, BehavioralTag, Decorator, OptionColor, RollupConfig, SelectOption, SemanticTag,
};
use devotion_shared::models::view::{Filter, Sort, ViewConfig, ViewType};
use serde::Deserialize;
use sqlx::PgPool;
use std::str::FromStr;
use uuid::Uuid;

use super::access::Access;
use super::response::{created, ok};
use crate::error::AppError;
use crate::services::audit_service::{self, Actor, AuditEvent};
use crate::services::passkey_service::{self, PasskeyState, StepUpProof, StepUpPurpose};
use crate::services::{collection_service, compute_service, view_service, wording};

const MAX_TAG_ARRAY_LEN: usize = 32;

/// Optional body for `POST /api/blocks/collections`. `parentId` absent or
/// `null` creates a root-level database (unchanged pre-ticket behavior);
/// the whole body is optional too — a bare `POST` with no body at all
/// (the pre-ticket frontend's request shape) still works, see the
/// `Option<Json<..>>` extractor on the handler below.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CreateDatabaseBody {
    #[serde(default)]
    pub parent_id: Option<Uuid>,
}

/// `POST /api/blocks/collections`
/// Create a new database (collection block) with the default `Title`
/// (Text) property in its schema. Returns 201 Created with the standard
/// `{ data: Block }` envelope.
///
/// Story 4.2 — the creator is recorded as `owner` in the permission
/// graph.
///
/// `databases/nest-in-pages` — an optional `{ "parentId": "<uuid>" }`
/// body nests the database under that page at creation time. A missing
/// body, a `null`/absent `parentId`, or no body at all all mean
/// "root-level database" — see `collection_service::create_database` for
/// the parent validation (must be an alive `page` block, else `NotFound`).
pub async fn create_database(
    State(pool): State<PgPool>,
    access: Access,
    body: Option<Json<CreateDatabaseBody>>,
) -> Result<impl IntoResponse, AppError> {
    let created_by = access.user_id()?;
    let parent_id = body.and_then(|Json(b)| b.parent_id);
    if let Some(parent) = parent_id {
        access.linked_view_gate(&pool, parent).await?;
        access.write(parent).await?;
    }
    let block =
        collection_service::create_database(&pool, created_by, &access.graph, parent_id).await?;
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
    /// Story 2.5: Select-only initial option list. Empty / absent on
    /// non-Select properties (rejected at the service layer if the
    /// property type is not 'select'). Lets the client create a Select
    /// property with its options in a single round-trip rather than
    /// POST + PATCH-options.
    #[serde(default)]
    pub options: Vec<OptionInputBody>,
    /// Story 2.10: Relation-only target collection id. REQUIRED on
    /// `relation` properties (rejected at the service layer if absent);
    /// MUST be absent on every other type (rejected at the service
    /// layer if present). The service additionally checks that the
    /// target id refers to an alive `collection` block.
    #[serde(default)]
    pub target_collection_id: Option<Uuid>,
    /// compute-columns: Formula-only expression (required there,
    /// rejected elsewhere at the service layer).
    #[serde(default)]
    pub formula: Option<String>,
    /// compute-columns: Rollup-only definition (required there, rejected
    /// elsewhere at the service layer).
    #[serde(default)]
    pub rollup: Option<RollupConfig>,
}

/// Body of `PATCH /api/blocks/{id}/property-calculation`. Every field but
/// `name` is optional; `total: null` removes the footer total while an
/// absent `total` leaves it alone.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UpdatePropertyCalculationBody {
    pub name: String,
    #[serde(default)]
    pub formula: Option<String>,
    #[serde(default)]
    pub rollup: Option<RollupConfig>,
    #[serde(default, deserialize_with = "present_or_null")]
    pub total: Option<Option<Aggregate>>,
}

/// Distinguish `"total": null` (`Some(None)`) from an absent key (`None`).
fn present_or_null<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
// Story 2.10 AC7: this body intentionally does NOT carry a
// `targetCollectionId` field — re-targeting a Relation property requires
// destroy-and-recreate (the cell values reference UUIDs from the OLD
// target). `deny_unknown_fields` makes a client attempt to retarget via
// PATCH a hard 400 rather than a silent no-op, which is the safer
// failure mode while no UX exists for the destructive cell-orphan flow.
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

// ============================================================
// Story 2.5: Select property option list.
// ============================================================

/// Hard cap on the option-name byte-length enforced at the deserialize
/// layer. The service-layer validator caps at `MAX_OPTION_NAME_LEN`
/// (60 chars), but a body can fit ~50 multi-megabyte names within the
/// 256 KiB endpoint cap before that runs — bound here too so we don't
/// allocate megabyte names just to reject them.
const MAX_OPTION_NAME_BYTES: usize = 256;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OptionInputBody {
    /// Client-minted UUID (v4). Stable across renames — changing `name`
    /// while preserving `id` triggers a bulk cell-rewrite; dropping an
    /// `id` marks the option removed (entries with that value become
    /// orphan per AC12).
    pub id: Uuid,
    #[serde(deserialize_with = "deserialize_bounded_option_name")]
    pub name: String,
    #[serde(default)]
    pub color: Option<OptionColor>,
}

fn deserialize_bounded_option_name<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    use serde::de::Error;
    let s = String::deserialize(deserializer)?;
    if s.len() > MAX_OPTION_NAME_BYTES {
        return Err(D::Error::custom(format!(
            "option name exceeds {MAX_OPTION_NAME_BYTES} bytes"
        )));
    }
    Ok(s)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UpdatePropertyOptionsBody {
    /// Target property name. Resolved case-insensitively against the
    /// current schema.
    pub name: String,
    /// Full replacement option list. Options absent from this list are
    /// removed; options whose `id` was already present but whose `name`
    /// changed trigger a rename-cascade on every entry in the
    /// collection (see `update_property_options` contract).
    pub options: Vec<OptionInputBody>,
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
    access: Access,
    body: Result<Json<AddPropertyBody>, JsonRejection>,
) -> Result<impl IntoResponse, AppError> {
    let Json(body) = body.map_err(rejection_to_app_error)?;
    access.linked_view_gate(&pool, id).await?;
    access.write(id).await?;
    // A relation points at its target database: one the caller cannot
    // read answers exactly like one that does not exist.
    let target_readable = match body.target_collection_id {
        Some(target) => {
            access.linked_view_gate(&pool, target).await.is_ok()
                && access.read(target).await.is_ok()
        }
        None => true,
    };
    // A rollup reads another database: the caller must be able to read
    // it, and an unreadable one is as absent as a missing one (404).
    if let Some(cfg) = &body.rollup {
        access
            .linked_view_gate(&pool, cfg.source_collection_id)
            .await?;
        access.read(cfg.source_collection_id).await?;
    }
    let (semantic_tags, decorators, behavioral_tags) =
        parse_all_tags(&body.semantic_tags, &body.decorators, &body.behavioral_tags)?;
    let options: Vec<SelectOption> = body
        .options
        .into_iter()
        .map(|o| SelectOption {
            id: o.id,
            name: o.name,
            color: o.color,
        })
        .collect();

    let block = collection_service::add_property_as(
        &pool,
        id,
        &body.name,
        &body.property_type,
        semantic_tags,
        decorators,
        behavioral_tags,
        options,
        body.target_collection_id,
        body.formula,
        body.rollup,
        target_readable,
    )
    .await?;
    Ok(created(access.hide_one(&pool, block).await?))
}

/// `PATCH /api/blocks/{id}/property-calculation`
/// Change a column's formula, rollup definition or footer total. The
/// `{id}` path segment is the **collection** id. Returns 200 OK with the
/// updated collection block.
pub async fn update_property_calculation(
    State(pool): State<PgPool>,
    Path(id): Path<Uuid>,
    access: Access,
    body: Result<Json<UpdatePropertyCalculationBody>, JsonRejection>,
) -> Result<impl IntoResponse, AppError> {
    let Json(body) = body.map_err(rejection_to_app_error)?;
    access.linked_view_gate(&pool, id).await?;
    access.write(id).await?;
    if let Some(cfg) = &body.rollup {
        access
            .linked_view_gate(&pool, cfg.source_collection_id)
            .await?;
        access.read(cfg.source_collection_id).await?;
    }
    let block = collection_service::update_property_calculation(
        &pool,
        id,
        &body.name,
        body.formula,
        body.rollup,
        body.total,
    )
    .await?;
    Ok(ok(access.hide_one(&pool, block).await?))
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
    access: Access,
    body: Result<Json<UpdatePropertyTagsBody>, JsonRejection>,
) -> Result<impl IntoResponse, AppError> {
    let Json(body) = body.map_err(rejection_to_app_error)?;
    access.linked_view_gate(&pool, id).await?;
    access.write(id).await?;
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
    Ok(ok(access.hide_one(&pool, block).await?))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DeletePropertyBody {
    /// Name of the column to delete (case-insensitive).
    pub name: String,
}

/// `DELETE /api/blocks/{id}/properties`
/// Delete a column: it leaves the schema, its values leave every entry
/// and every version of them, and the database's views forget it.
/// The `{id}` path segment is the **collection** id. Returns 200 OK
/// with the updated collection block.
pub async fn delete_property(
    State(pool): State<PgPool>,
    Path(id): Path<Uuid>,
    access: Access,
    body: Result<Json<DeletePropertyBody>, JsonRejection>,
) -> Result<impl IntoResponse, AppError> {
    let Json(body) = body.map_err(rejection_to_app_error)?;
    access.linked_view_gate(&pool, id).await?;
    access.write(id).await?;
    let block = collection_service::delete_property(&pool, id, &body.name).await?;
    Ok(ok(access.hide_one(&pool, block).await?))
}

/// `PATCH /api/blocks/{id}/property-options`
/// Replace the option list on a Select property. Returns 200 OK with
/// the updated collection block. Body's `{id}` path segment is the
/// **collection** id; target property lookup is by name.
///
/// Validation failures (non-Select target, duplicate option names,
/// invalid option name, too many options) surface as `VALIDATION_ERROR`
/// (400). A rename cascade (same `id`, new `name`) is executed in the
/// same transaction as the schema write — stored cells matching the
/// old name are rewritten to the new name.
pub async fn update_property_options(
    State(pool): State<PgPool>,
    Path(id): Path<Uuid>,
    access: Access,
    body: Result<Json<UpdatePropertyOptionsBody>, JsonRejection>,
) -> Result<impl IntoResponse, AppError> {
    let Json(body) = body.map_err(rejection_to_app_error)?;
    access.linked_view_gate(&pool, id).await?;
    access.write(id).await?;
    let options: Vec<SelectOption> = body
        .options
        .into_iter()
        .map(|o| SelectOption {
            id: o.id,
            name: o.name,
            color: o.color,
        })
        .collect();

    let block = collection_service::update_property_options(&pool, id, &body.name, options).await?;
    Ok(ok(access.hide_one(&pool, block).await?))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PropertyProtectionBody {
    pub name: String,
    /// `"secret"`, `"yubikey"`, or `null` for ordinary.
    pub level: Option<devotion_shared::models::property::ProtectionLevel>,
    /// Lowering only: a fresh passkey assertion for
    /// `POST /api/passkeys/step-up {purpose: "lower_protection"}`.
    #[serde(default)]
    pub step_up: Option<StepUpProof>,
}

/// `PUT /api/blocks/{id}/property-protection` — access/enforce-encryption-tiers.
/// Set a column's protection level (`{id}` is the collection). Raising
/// it takes write access, and is refused with 403 `CLEAR_VALUES_REMAIN`
/// while an entry still holds a clear value; otherwise the clear values
/// left in the trash and in the page history are erased (see
/// `collection_service::set_property_protection`).
///
/// Lowering it (to ordinary, or YubiKey to Secret) lets clear values, or
/// the weaker level, back in for every value written after: an owner of
/// the database only (403 `PROTECTION_LOWER_OWNER_ONLY`), with a fresh
/// passkey gesture (`stepUp`; 403 `STEP_UP_REQUIRED` without it), a
/// YubiKey's for a YubiKey column (403 `PROTECTION_LOWER_NEEDS_YUBIKEY`), and
/// journaled. A stolen session or an editor holding no key cannot do it.
pub async fn set_property_protection(
    State(pool): State<PgPool>,
    Extension(passkeys): Extension<PasskeyState>,
    Path(id): Path<Uuid>,
    access: Access,
    body: Result<Json<PropertyProtectionBody>, JsonRejection>,
) -> Result<impl IntoResponse, AppError> {
    let Json(body) = body.map_err(rejection_to_app_error)?;
    access.linked_view_gate(&pool, id).await?;
    access.write(id).await?;
    let mut signer_name = None;
    let lowering = match body.step_up {
        None => None,
        Some(proof) => {
            let user = access.user_id()?;
            access
                .own(id)
                .await
                .map_err(|_| AppError::Forbidden("PROTECTION_LOWER_OWNER_ONLY".into()))?;
            let (signer, name) = passkey_service::verify_step_up_signer(
                &pool,
                &passkeys,
                user,
                StepUpPurpose::LowerProtection,
                proof,
            )
            .await?;
            signer_name = Some(name);
            let connection = passkey_service::connection_of(&pool, user, signer).await?;
            Some(collection_service::LoweringProof {
                signer_is_security_key: connection.not_a_security_key().is_none(),
            })
        }
    };
    let change =
        collection_service::set_property_protection(&pool, id, &body.name, body.level, lowering)
            .await?;
    if collection_service::lowers(change.before, body.level) {
        // Names and levels only: never a value.
        let wire = |l: Option<devotion_shared::models::property::ProtectionLevel>| {
            l.map(|l| l.as_wire_str())
        };
        audit_service::record(
            &pool,
            AuditEvent::ColumnProtectionLowered,
            Actor::caller(&access.caller),
            Some(id),
            serde_json::json!({
                "column": body.name,
                "from": wire(change.before),
                "to": wire(body.level),
                "approvedWith": signer_name,
            }),
        )
        .await;
    }
    Ok(ok(access.hide_one(&pool, change.collection).await?))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OfflinePolicyBody {
    /// `"always"` | `"visited"` | `"never"`.
    pub offline: serde_json::Value,
}

/// `PUT /api/blocks/{id}/offline` — platform/work-offline. Set what the
/// database `{id}` lets each device keep. 200 with the collection.
pub async fn set_offline_policy(
    State(pool): State<PgPool>,
    Path(id): Path<Uuid>,
    access: Access,
    body: Result<Json<OfflinePolicyBody>, JsonRejection>,
) -> Result<impl IntoResponse, AppError> {
    let Json(body) = body.map_err(rejection_to_app_error)?;
    access.linked_view_gate(&pool, id).await?;
    access.write(id).await?;
    let block = collection_service::set_offline_policy(&pool, id, &body.offline).await?;
    Ok(ok(access.hide_one(&pool, block).await?))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DocumentAutoCreateBody {
    pub document_auto_create: bool,
}

/// `PUT /api/blocks/{id}/document-auto-create` — capture/photograph-documents.
/// Whether a document read for the database `{id}` becomes an entry
/// alone when every field is sure. 200 with the collection.
pub async fn set_document_auto_create(
    State(pool): State<PgPool>,
    Path(id): Path<Uuid>,
    access: Access,
    body: Result<Json<DocumentAutoCreateBody>, JsonRejection>,
) -> Result<impl IntoResponse, AppError> {
    let Json(body) = body.map_err(rejection_to_app_error)?;
    access.linked_view_gate(&pool, id).await?;
    access.write(id).await?;
    let block =
        collection_service::set_document_auto_create(&pool, id, body.document_auto_create).await?;
    Ok(ok(access.hide_one(&pool, block).await?))
}

// ============================================================
// Story 2.3: Database entries (create + update-values).
//
// Entries are `page`-typed blocks whose `parent_id` points at a
// collection. The two endpoints below are write paths; the read path
// is GraphQL (`collectionEntries` resolver) per architecture.md §API
// Patterns (writes = REST, reads = GraphQL).
// ============================================================

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CreateEntryBody {
    /// Optional title. `None` / empty / whitespace-only collapses to
    /// an empty title — matches the default for plain pages.
    #[serde(default)]
    pub title: Option<String>,
    /// Optional per-property values keyed by property name (case-
    /// insensitive against the parent schema). Values are type-checked
    /// against their declared `PropertyType`. Omitted or empty → an
    /// entry with only a title is created, and the `values` key is
    /// absent from the persisted JSONB.
    #[serde(default)]
    pub values: serde_json::Map<String, serde_json::Value>,
    /// databases/embed-linked-views — the view the entry is created
    /// from (a view of this database, or a linked view of it): its
    /// filters prefill what they impose without ambiguity. Anything
    /// else, or a view the caller cannot read, is 404.
    #[serde(default)]
    pub view_id: Option<Uuid>,
    /// platform/work-offline — a client-chosen id. Sending the same
    /// create again (a lost response) returns the entry it made, 200,
    /// never a duplicate; an id taken otherwise is 404.
    #[serde(default)]
    pub id: Option<Uuid>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UpdateEntryValuesBody {
    /// Partial update. Keys present in this map are validated and merged
    /// into the entry's stored `values`. Keys with a `null` value are
    /// deleted from the stored map. Keys absent from this map are
    /// preserved. Unknown property names are rejected.
    pub values: serde_json::Map<String, serde_json::Value>,
    /// platform/work-offline — per cell, the value the edit was made on
    /// (`null`: the cell was empty). Every key must also be in `values`.
    /// A cell whose server value moved since is still written (last
    /// writer wins) and reported in `superseded`.
    #[serde(default)]
    pub base: Option<serde_json::Map<String, serde_json::Value>>,
    /// The person asked to make a protected value readable again. Without
    /// it, a readable value never replaces a protected one.
    #[serde(default)]
    pub make_ordinary: bool,
}

/// `POST /api/blocks/{id}/entries`
/// Create a new database entry (a `page`-typed block) under the target
/// collection. Returns 201 Created with the created entry block.
///
/// The `{id}` path segment is the **collection id**. Validation errors
/// (unknown property, type mismatch, Title-in-values) come back as
/// VALIDATION_ERROR (400) with every bad cell enumerated.
pub async fn create_entry(
    State(pool): State<PgPool>,
    Path(collection_id): Path<Uuid>,
    access: Access,
    body: Result<Json<CreateEntryBody>, JsonRejection>,
) -> Result<impl IntoResponse, AppError> {
    let Json(body) = body.map_err(rejection_to_app_error)?;
    access.linked_view_gate(&pool, collection_id).await?;
    access.write(collection_id).await?;
    let ident = crate::db::blocks::NewBlockIdentity {
        id: body.id,
        created_by: Some(access.caller.subject_id),
    };
    // A replay answers before the view is resolved: it may be gone since.
    if let Some(existing) =
        collection_service::find_replayed_entry(&pool, collection_id, ident).await?
    {
        let block = access.hide_one(&pool, existing).await?;
        let block = compute_service::with_computed_values(&pool, &access.viewer(), block).await?;
        return Ok(ok(block).into_response());
    }
    let filters = match body.view_id {
        Some(view_id) => {
            crate::services::linked_view_service::filters_for_new_entry(
                &pool,
                &access.graph,
                &access.caller,
                collection_id,
                view_id,
            )
            .await?
        }
        None => Vec::new(),
    };
    let (block, fresh) = collection_service::create_entry_in_view(
        &pool,
        collection_id,
        body.title,
        body.values,
        &filters,
        ident,
        &access.graph,
    )
    .await?;
    let block = access.hide_one(&pool, block).await?;
    let block = compute_service::with_computed_values(&pool, &access.viewer(), block).await?;
    Ok(if fresh {
        created(block).into_response()
    } else {
        ok(block).into_response()
    })
}

/// `PATCH /api/blocks/{id}/values`
/// Partial-update the `values` map of an entry. Returns 200 OK with the
/// updated entry block.
///
/// The `{id}` path segment is the **entry id**. Hitting this endpoint
/// with a collection id or a plain (non-entry) page id returns 404 (the
/// service layer rejects both with the same shape to avoid leaking the
/// distinction).
pub async fn update_entry_values(
    State(pool): State<PgPool>,
    Path(entry_id): Path<Uuid>,
    access: Access,
    body: Result<Json<UpdateEntryValuesBody>, JsonRejection>,
) -> Result<impl IntoResponse, AppError> {
    let Json(body) = body.map_err(rejection_to_app_error)?;
    access.linked_view_gate(&pool, entry_id).await?;
    access.write(entry_id).await?;
    let author = access.caller.subject_id;
    let (block, superseded) = collection_service::update_entry_values_from(
        &pool,
        entry_id,
        body.values,
        body.base,
        body.make_ordinary,
        author,
    )
    .await?;
    let superseded = visible_superseded(&pool, &access, &block, superseded).await?;
    let block = access.hide_one(&pool, block).await?;
    let block = compute_service::with_computed_values(&pool, &access.viewer(), block).await?;
    Ok(axum::Json(
        serde_json::json!({ "data": block, "superseded": superseded }),
    ))
}

/// platform/work-offline — the overwritten server values as this caller
/// may see them. They leave outside the entry, so they take the same
/// filter as the entry (`hide_one`): a keyless caller gets an envelope's
/// redacted form, and an old link to an entry the caller cannot read is
/// dropped. An emptied cell (`null`) reveals nothing and stays.
async fn visible_superseded(
    pool: &PgPool,
    access: &Access,
    entry: &crate::db::blocks::BlockRow,
    superseded: Vec<collection_service::Superseded>,
) -> Result<Vec<collection_service::Superseded>, AppError> {
    if superseded.is_empty() {
        return Ok(superseded);
    }
    let mut probe = entry.clone();
    let cells: serde_json::Map<String, serde_json::Value> = superseded
        .iter()
        .filter(|s| !s.server_value.is_null())
        .map(|s| (s.cell.clone(), s.server_value.clone()))
        .collect();
    probe.properties = serde_json::json!({ "values": cells });
    let probe = access.hide_one(pool, probe).await?;
    let seen = probe.properties.get("values").and_then(|v| v.as_object());
    Ok(superseded
        .into_iter()
        .filter_map(|s| {
            if s.server_value.is_null() {
                return Some(s);
            }
            let v = seen.and_then(|m| m.get(&s.cell))?.clone();
            Some(collection_service::Superseded {
                cell: s.cell,
                server_value: v,
            })
        })
        .collect())
}

// ============================================================
// Collection views (`databases/manage-named-views`).
//
// Writes stay REST; reads go through the GraphQL `collectionViews`
// and `collectionEntries(filters, sorts, groupBy)` resolvers.
// ============================================================

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UpdateViewConfigBody {
    /// Presentation dispatcher. Missing / absent → Table.
    /// Unknown values are rejected by the `ViewType` serde enum.
    #[serde(default)]
    pub view_type: devotion_shared::models::view::ViewType,
    /// Complete filter list. Missing / `[]` clears any prior filters.
    #[serde(default)]
    pub filters: Vec<Filter>,
    /// Complete sort list (primary first). Missing / `[]` clears any
    /// prior sorts.
    #[serde(default)]
    pub sorts: Vec<Sort>,
    /// Canonical property name when grouping is active, `null` /
    /// absent when off.
    #[serde(default)]
    pub group_by: Option<String>,
    /// Columns this view hides. Missing / `[]` shows every column.
    #[serde(default)]
    pub hidden_properties: Vec<String>,
    /// Kanban columns (Select option ids) this view hides. Missing /
    /// `[]` shows every column.
    #[serde(default)]
    pub hidden_options: Vec<Uuid>,
}

/// `PATCH /api/blocks/{id}/view-config`
/// Replace the filter / sort / group-by configuration and the hidden
/// columns of a `collection-view` block. Returns 200 OK with the
/// updated block.
///
/// The `{id}` path segment is the **view block id**. Hitting this
/// endpoint with a collection id or a plain page id returns 404 — the
/// service layer rejects both with the same shape to avoid leaking the
/// distinction (Gap #13).
pub async fn update_view_config(
    State(pool): State<PgPool>,
    Path(view_id): Path<Uuid>,
    access: Access,
    body: Result<Json<UpdateViewConfigBody>, JsonRejection>,
) -> Result<impl IntoResponse, AppError> {
    let Json(body) = body.map_err(rejection_to_app_error)?;
    access.linked_view_gate(&pool, view_id).await?;
    access.write(view_id).await?;
    let config = ViewConfig {
        view_type: body.view_type,
        filters: body.filters,
        sorts: body.sorts,
        group_by: body.group_by,
    };
    let hidden = view_service::Hidden {
        properties: body.hidden_properties,
        options: body.hidden_options,
    };
    let block = view_service::update_view_config(&pool, view_id, config, hidden).await?;
    Ok(ok(block))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CreateViewBody {
    /// Presentation of the new view (`"table"`, `"kanban"`, ...).
    pub view_type: ViewType,
    /// Display name. Absent → the presentation's label ("Table", ...).
    #[serde(default)]
    pub name: Option<String>,
}

/// `POST /api/blocks/{collectionId}/views`
/// Append a new, unconfigured view to a database. 201 with the view.
pub async fn create_view(
    State(pool): State<PgPool>,
    Path(collection_id): Path<Uuid>,
    access: Access,
    body: Result<Json<CreateViewBody>, JsonRejection>,
) -> Result<impl IntoResponse, AppError> {
    let Json(body) = body.map_err(rejection_to_app_error)?;
    access.linked_view_gate(&pool, collection_id).await?;
    access.write(collection_id).await?;
    let block = view_service::create_view(
        &pool,
        &access.graph,
        collection_id,
        body.view_type,
        body.name.as_deref(),
    )
    .await?;
    Ok(created(block))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RenameViewBody {
    pub name: String,
}

/// `PATCH /api/blocks/{viewId}/view-name` — rename a view.
pub async fn rename_view(
    State(pool): State<PgPool>,
    Path(view_id): Path<Uuid>,
    access: Access,
    body: Result<Json<RenameViewBody>, JsonRejection>,
) -> Result<impl IntoResponse, AppError> {
    let Json(body) = body.map_err(rejection_to_app_error)?;
    access.linked_view_gate(&pool, view_id).await?;
    access.write(view_id).await?;
    let block = view_service::rename_view(&pool, view_id, &body.name).await?;
    Ok(ok(block))
}

/// `POST /api/blocks/{viewId}/view-duplicate` — copy a view, placed
/// right after the original. 201 with the copy.
pub async fn duplicate_view(
    State(pool): State<PgPool>,
    Path(view_id): Path<Uuid>,
    access: Access,
) -> Result<impl IntoResponse, AppError> {
    access.linked_view_gate(&pool, view_id).await?;
    access.write(view_id).await?;
    let language = match access.user_id() {
        Ok(user) => wording::account_language(&pool, user).await,
        Err(_) => wording::Language::Fr,
    };
    let block = view_service::duplicate_view(&pool, &access.graph, view_id, language).await?;
    Ok(created(block))
}

/// `DELETE /api/blocks/{viewId}/view` — move a view to the trash. 204.
/// Refused (400) on the last view of a database.
pub async fn delete_view(
    State(pool): State<PgPool>,
    Path(view_id): Path<Uuid>,
    access: Access,
) -> Result<impl IntoResponse, AppError> {
    access.linked_view_gate(&pool, view_id).await?;
    access.write(view_id).await?;
    view_service::delete_view(&pool, view_id).await?;
    Ok(axum::http::StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReorderViewsBody {
    /// Every view of the database, in the new tab order.
    pub view_ids: Vec<Uuid>,
}

/// `PATCH /api/blocks/{collectionId}/view-order` — reorder the views
/// of a database. 200 with the views in their new order.
pub async fn reorder_views(
    State(pool): State<PgPool>,
    Path(collection_id): Path<Uuid>,
    access: Access,
    body: Result<Json<ReorderViewsBody>, JsonRejection>,
) -> Result<impl IntoResponse, AppError> {
    let Json(body) = body.map_err(rejection_to_app_error)?;
    access.linked_view_gate(&pool, collection_id).await?;
    access.write(collection_id).await?;
    let views = view_service::reorder_views(&pool, collection_id, &body.view_ids).await?;
    Ok(ok(views))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UpdateActiveViewBody {
    /// Id of the view to reopen on the next visit. Must be an alive
    /// view of this database (404 otherwise).
    pub active_view_id: Uuid,
}

/// `PATCH /api/blocks/{collectionId}/active-view`
///
/// Remember the open view on the collection (`properties.activeViewId`)
/// so the next visit reopens it. Strip-then-merge preserves every other
/// key on the collection (schema, etc).
pub async fn update_active_view(
    State(pool): State<PgPool>,
    Path(collection_id): Path<Uuid>,
    access: Access,
    body: Result<Json<UpdateActiveViewBody>, JsonRejection>,
) -> Result<impl IntoResponse, AppError> {
    let Json(body) = body.map_err(rejection_to_app_error)?;
    access.linked_view_gate(&pool, collection_id).await?;
    access.write(collection_id).await?;
    let block = view_service::set_active_view(&pool, collection_id, body.active_view_id).await?;
    Ok(ok(access.hide_one(&pool, block).await?))
}
