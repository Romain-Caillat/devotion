//! access/hide-inaccessible-objects — what a reader cannot see is
//! absent, not greyed out.
//!
//! The route gates (`Access::read`, `read_gate_single`) and the list
//! filters (`Access::visible`, `read_filter_blocks`) decide which
//! *blocks* reach a caller. A block the caller may read can still point
//! at one they may not: a database entry's Relation cell stores the id
//! of an entry in another database. This module strips those pointers
//! before a row leaves the server, and keeps filters and sorts from
//! reacting to them, so nothing the reader is shown depends on what
//! they cannot see.
//!
//! Stripping happens on the way out only. Entry values are written by
//! per-key merge (`collection_service::update_entry_values`) and the
//! generic block PATCH refuses `values`, so a client echoing a stripped
//! row back cannot erase the hidden link.

use std::collections::{HashMap, HashSet};

use devotion_shared::models::block::BlockType;
use devotion_shared::models::property::PropertyType;
use devotion_shared::models::view::ViewConfig;
use sqlx::PgPool;
use uuid::Uuid;

use crate::db::blocks::{self, BlockRow};
use crate::error::AppError;
use crate::services::auth::CallerIdentity;
use crate::services::collection_service;
use crate::services::permission_service::{self, PermissionGraph};
use crate::services::protected_value;

/// Memoised read checks for one request.
struct Readable<'a> {
    graph: &'a PermissionGraph,
    caller: &'a CallerIdentity,
    seen: HashMap<Uuid, bool>,
}

impl<'a> Readable<'a> {
    fn new(graph: &'a PermissionGraph, caller: &'a CallerIdentity) -> Self {
        Self {
            graph,
            caller,
            seen: HashMap::new(),
        }
    }

    async fn check(&mut self, id: Uuid) -> bool {
        if let Some(&ok) = self.seen.get(&id) {
            return ok;
        }
        let ok = permission_service::ensure_can_read(self.graph, self.caller, id)
            .await
            .is_ok();
        self.seen.insert(id, ok);
        ok
    }

    /// A stored relation value is visible when it names a block the
    /// caller can read. Anything that is not a UUID is left alone: the
    /// write path only ever stores UUIDs, so it points at nothing.
    async fn value_visible(&mut self, value: &serde_json::Value) -> bool {
        match value.as_str().and_then(|s| s.parse::<Uuid>().ok()) {
            Some(id) => self.check(id).await,
            None => true,
        }
    }
}

/// Names of the Relation properties in a collection's schema.
fn relation_names(properties: &serde_json::Value) -> Result<Vec<String>, AppError> {
    Ok(collection_service::parse_schema(properties)?
        .into_iter()
        .filter(|p| p.property_type == PropertyType::Relation)
        .map(|p| p.name)
        .collect())
}

/// Remove from `rows` every pointer to a block the caller cannot read:
///
/// - on a database entry, a Relation value naming such a block — the
///   key disappears entirely, so the cell reads exactly like one that
///   was never filled;
/// - on a database, a Relation property's `targetCollectionId` naming
///   such a database — the column stays (it belongs to a database the
///   caller can read) but no longer says where it points.
pub async fn hide_unreadable_relations(
    pool: &PgPool,
    graph: &PermissionGraph,
    caller: &CallerIdentity,
    mut rows: Vec<BlockRow>,
) -> Result<Vec<BlockRow>, AppError> {
    // access/enforce-encryption-tiers — a caller holding no key (a
    // restricted device, a guest link) gets a protected value's clear
    // preview and never its ciphertext. Every response carrying entries
    // passes here, so this is the one place it happens.
    if !protected_value::caller_holds_keys(caller) {
        for row in rows.iter_mut() {
            protected_value::redact_values(&mut row.properties);
        }
    }
    let mut readable = Readable::new(graph, caller);

    for row in rows.iter_mut() {
        if row.block_type == BlockType::Collection {
            hide_schema_targets(&mut readable, &mut row.properties).await;
        }
    }

    // Only entries (pages under a collection) carry relation values.
    let parents: Vec<Uuid> = rows
        .iter()
        .filter(|r| r.block_type == BlockType::Page && has_values(&r.properties))
        .filter_map(|r| r.parent_id)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    if parents.is_empty() {
        return Ok(rows);
    }

    let mut relations_by_collection: HashMap<Uuid, Vec<String>> = HashMap::new();
    for (id, block_type, properties) in blocks::list_block_properties_by_ids(pool, &parents).await?
    {
        if block_type != BlockType::Collection.to_string() {
            continue;
        }
        let names = relation_names(&properties)?;
        if !names.is_empty() {
            relations_by_collection.insert(id, names);
        }
    }
    if relations_by_collection.is_empty() {
        return Ok(rows);
    }

    for row in rows.iter_mut() {
        if row.block_type != BlockType::Page {
            continue;
        }
        let Some(names) = row.parent_id.and_then(|p| relations_by_collection.get(&p)) else {
            continue;
        };
        let Some(values) = row
            .properties
            .get_mut("values")
            .and_then(|v| v.as_object_mut())
        else {
            continue;
        };
        for name in names {
            let hidden = match values.get(name) {
                Some(v) => !readable.value_visible(v).await,
                None => false,
            };
            if hidden {
                values.remove(name);
            }
        }
        if values.is_empty()
            && let Some(obj) = row.properties.as_object_mut()
        {
            // Same wire shape as an entry that never had values.
            obj.remove("values");
        }
    }
    Ok(rows)
}

/// Drop `targetCollectionId` (and a Rollup's `sourceCollectionId`) from
/// the schema entries that point at a database the caller cannot read. Works on the raw JSON so a schema
/// this build does not fully understand is never rewritten wholesale.
async fn hide_schema_targets(readable: &mut Readable<'_>, properties: &mut serde_json::Value) {
    let Some(schema) = properties.get_mut("schema").and_then(|v| v.as_array_mut()) else {
        return;
    };
    for property in schema.iter_mut() {
        let Some(obj) = property.as_object_mut() else {
            continue;
        };
        let hidden = match obj.get("targetCollectionId") {
            Some(target) => !readable.value_visible(target).await,
            None => false,
        };
        if hidden {
            obj.remove("targetCollectionId");
        }
        // databases/compute-columns: a Rollup names the database it
        // aggregates. One the caller cannot read loses that pointer too;
        // its values already read as "no linked entries".
        let Some(rollup) = obj.get_mut("rollup").and_then(|v| v.as_object_mut()) else {
            continue;
        };
        let hidden = match rollup.get("sourceCollectionId") {
            Some(source) => !readable.value_visible(source).await,
            None => false,
        };
        if hidden {
            rollup.remove("sourceCollectionId");
        }
    }
}

/// Single-row form of `hide_unreadable_relations`.
pub async fn hide_unreadable_relations_one(
    pool: &PgPool,
    graph: &PermissionGraph,
    caller: &CallerIdentity,
    row: BlockRow,
) -> Result<BlockRow, AppError> {
    let mut rows = hide_unreadable_relations(pool, graph, caller, vec![row]).await?;
    rows.pop().ok_or_else(|| {
        AppError::internal(
            "visibility filter lost a row",
            "hide_unreadable_relations_one",
        )
    })
}

fn has_values(properties: &serde_json::Value) -> bool {
    properties.get("values").is_some_and(|v| v.is_object())
}

/// The Relation values, among the ones a filter or sort of `config`
/// looks at, that the caller cannot read.
pub(crate) async fn hidden_relation_targets(
    pool: &PgPool,
    graph: &PermissionGraph,
    caller: &CallerIdentity,
    collection_id: Uuid,
    config: &ViewConfig,
) -> Result<Vec<String>, AppError> {
    let collection = blocks::get_block(pool, collection_id).await?;
    if collection.block_type != BlockType::Collection {
        // `view_service::list_filtered_entries` reports the NOT_FOUND.
        return Ok(Vec::new());
    }
    let relations = relation_names(&collection.properties)?;
    let referenced = |name: &str| {
        let lower = name.to_lowercase();
        relations
            .iter()
            .find(|r| r.to_lowercase() == lower)
            .cloned()
    };
    let keys: Vec<String> = config
        .filters
        .iter()
        .map(|f| f.property.as_str())
        .chain(config.sorts.iter().map(|s| s.property.as_str()))
        .chain(config.group_by.as_deref())
        .filter_map(referenced)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    if keys.is_empty() {
        return Ok(Vec::new());
    }

    let mut readable = Readable::new(graph, caller);
    let mut hidden = Vec::new();
    for value in blocks::list_distinct_child_values(pool, collection_id, &keys).await? {
        let json = serde_json::Value::String(value);
        if !readable.value_visible(&json).await
            && let serde_json::Value::String(v) = json
        {
            hidden.push(v);
        }
    }
    Ok(hidden)
}
