//! access/enforce-encryption-tiers — protect a file already attached in
//! clear ("Protéger ce fichier…").
//!
//! The client downloads the readable file, encrypts it on the device and
//! uploads the ciphertext (`file_service::store_encrypted_file`, which
//! records the uploader). This module then puts the protected file in
//! place of the readable one in the page, and erases the readable copy
//! wherever it is referenced. Each rule below is silent when broken.
//!
//! - **Never a readable copy left in silence.** The readable upload goes
//!   for good (row and bytes); so a reference to it anywhere still alive
//!   other than this page's body (another page or entry, the page's own
//!   cover or a cell) refuses the whole operation before anything
//!   changes, `FILE_USED_ELSEWHERE`: deleting the file would break that
//!   other place, and rewriting a page the caller did not ask about is
//!   not ours to do. The refusal names no page: the caller may not read
//!   it. The client asks the same question before the passkey gesture
//!   and the upload (`check`).
//! - **Only what the caller owns is erased.** The page's body is
//!   written by the caller, so citing a file there proves nothing: a
//!   trashed block, a revision or a stored live document of a block the
//!   caller does not own, or a document capture someone else made (and
//!   not filed into this page), refuses the whole operation before
//!   anything changes, `FILE_KEPT_ELSEWHERE`. Without it, anyone who knew
//!   a file's id could erase it from another person's trash and history.
//!   Checked before the swap (`check_file`) and again under the locks.
//! - **Trash, history, captures and imports are handled in one
//!   transaction**, with the deletion of the readable upload: a trashed
//!   block or a page revision referencing it gets the protected node in
//!   its place (restoring them shows the protected file, never a broken
//!   one), a document capture whose original it is goes (with its
//!   summary and the example made from it: its entry is this page), and
//!   an import remembering it forgets it. The bytes leave the disk after
//!   the commit.
//! - **The stored live document keeps nothing either.** A page edited
//!   live keeps every update it was sent; the old node (its address and
//!   real name) is dropped from it by compaction
//!   (`LiveDocs::rewrite_and_compact`), for this page and for any other
//!   page whose stored updates still mention the file. A page edited
//!   live has its body changed through its room before the erasing
//!   transaction, which then checks the body no longer refers to the
//!   file; a page never edited live has it changed in that transaction.
//! - **A failure after the live swap undoes it.** Open editors already
//!   show the protected node while the readable copy is all still there,
//!   and the block menu offers nothing on a protected node: left as is,
//!   the readable copy would stay for good in silence. Every live
//!   document that took the protected node gets the replaced node back
//!   (`undo_live_swaps`), and the encrypted upload, attached nowhere,
//!   goes.
//! - **The new file is the caller's own fresh upload**: encrypted,
//!   uploaded by the caller, attached in no other live block. A raw file id
//!   in a request is what "a document is confirmed by its capture id"
//!   (docs/platform/assistant/model-engine.md) forbids taking blindly:
//!   without these checks anyone could put someone else's upload in their page, then get it signed.
//!
//! Backups taken before keep the readable copy until they expire.

use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::db::blocks::{self, BlockRow};
use crate::db::{documents, files, imports, live_docs, revisions};
use crate::error::AppError;
use crate::services::export_markdown::{self, file_id_from_url};
use crate::services::file_service;
use crate::services::file_url_service::referenced_files;
use crate::services::history_service;
use crate::services::live_doc_service::LiveDocs;
use crate::services::permission_service::{PermissionGraph, Relation};
use devotion_shared::models::block::BlockType;

/// The file is referenced somewhere else than this page's body.
pub const USED_ELSEWHERE: &str = "FILE_USED_ELSEWHERE";
/// The file is already protected.
pub const ALREADY_PROTECTED: &str = "FILE_ALREADY_PROTECTED";
/// The replacement is not an encrypted upload of the caller's, unused.
pub const INVALID_REPLACEMENT: &str = "PROTECTED_FILE_INVALID";
/// The caller may write the page but does not own it.
pub const OWNER_ONLY: &str = "FILE_PROTECT_OWNER_ONLY";
/// The file is kept in someone else's trash, history or captures.
pub const KEPT_ELSEWHERE: &str = "FILE_KEPT_ELSEWHERE";

fn not_in_page() -> AppError {
    AppError::NotFound("File not found in this page".into())
}

fn used_elsewhere() -> AppError {
    AppError::refused(
        USED_ELSEWHERE,
        "This file is attached somewhere else too; remove it there first",
    )
}

fn kept_elsewhere() -> AppError {
    AppError::refused(
        KEPT_ELSEWHERE,
        "This file is kept in the trash, history or captures of something you do not own",
    )
}

/// May the erasure rewrite this block's trashed state, history or
/// stored live document? Only the caller's own.
async fn owned(graph: &PermissionGraph, caller: Uuid, block_id: Uuid) -> bool {
    graph.can_access(caller, block_id, Relation::Owner).await
}

/// A capture the erasure may forget: the caller's own, or one filed into
/// the page (which the caller owns).
fn capture_forgettable(caller: Uuid, page_id: Uuid, capture: &(Uuid, Option<Uuid>)) -> bool {
    capture.0 == caller || capture.1 == Some(page_id)
}

/// The page body: its top-level nodes.
fn body_of(properties: &Value) -> Vec<Value> {
    properties
        .get("content")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

fn body_refers_to(body: &[Value], file_id: Uuid) -> bool {
    let mut found = Vec::new();
    export_markdown::referenced_files(&Value::Array(body.to_vec()), &mut found);
    found.contains(&file_id)
}

/// The page node of a protected attachment, as the client builds it
/// (`fileProtection.ts::ProtectedFileNode`): the hint as its name, the
/// public header to open it, never the real name.
fn protected_node(file_id: Uuid, header: &Value, keep_id: Option<&Value>) -> Value {
    let mut node = json!({
        "type": "file",
        "url": format!("/api/files/{file_id}"),
        "name": header.get("preview").and_then(Value::as_str).unwrap_or(""),
        "encryption": header,
        "isUpload": true,
        "children": [{ "text": "" }],
    });
    if let Some(id) = keep_id {
        node["id"] = id.clone();
    }
    node
}

/// Plate's inline link. A link pointing at the upload sits inside a
/// paragraph: turning it into the protected file block would drop a block
/// in the middle of the text and lose the link's words.
const LINK_TYPE: &str = "a";

fn points_at(map: &serde_json::Map<String, Value>, old: Uuid) -> bool {
    map.get("url")
        .and_then(Value::as_str)
        .and_then(file_id_from_url)
        == Some(old)
}

fn is_link(map: &serde_json::Map<String, Value>) -> bool {
    map.get("type").and_then(Value::as_str) == Some(LINK_TYPE)
}

/// `value` with every node pointing at `old` replaced by the protected
/// node, every link pointing at it unwrapped (its words stay, its
/// address goes: the readable upload it led to is erased), and every
/// other string pointing at it (a cover, a cell) emptied. `None` when
/// nothing referred to it.
fn replace_references(
    value: &Value,
    old: Uuid,
    node: &dyn Fn(Option<&Value>) -> Value,
) -> Option<Value> {
    match value {
        Value::Object(map) => {
            if points_at(map, old) {
                if is_link(map) {
                    // Outside a list of children (never, in a page body):
                    // nothing to put its words back into.
                    return Some(Value::Null);
                }
                return Some(node(map.get("id")));
            }
            let mut changed = false;
            let mut out = map.clone();
            for (k, v) in map {
                if let Some(nv) = replace_references(v, old, node) {
                    out.insert(k.clone(), nv);
                    changed = true;
                }
            }
            changed.then_some(Value::Object(out))
        }
        Value::Array(items) => {
            let mut changed = false;
            let mut out: Vec<Value> = Vec::with_capacity(items.len());
            for item in items {
                if let Value::Object(map) = item
                    && points_at(map, old)
                    && is_link(map)
                {
                    changed = true;
                    let children = map.get("children").cloned().unwrap_or(Value::Array(vec![]));
                    let children = replace_references(&children, old, node).unwrap_or(children);
                    if let Value::Array(children) = children {
                        out.extend(children);
                    }
                    continue;
                }
                match replace_references(item, old, node) {
                    Some(n) => {
                        changed = true;
                        out.push(n);
                    }
                    None => out.push(item.clone()),
                }
            }
            changed.then_some(Value::Array(out))
        }
        Value::String(s) if file_id_from_url(s) == Some(old) => Some(Value::Null),
        _ => None,
    }
}

/// Whether a block, as stored, still refers to the upload `file_id`
/// anywhere (body, cover, any value).
fn block_refers_to(row: &BlockRow, file_id: Uuid) -> bool {
    referenced_files(&row.properties).contains(&file_id)
}

/// The page's properties with its body's file nodes replaced: anything
/// left referring to `old` is a reference elsewhere.
fn page_refers_elsewhere(page: &BlockRow, old: Uuid) -> bool {
    let mut rest = page.properties.clone();
    if let Some(map) = rest.as_object_mut() {
        map.remove("content");
    }
    referenced_files(&rest).contains(&old)
}

/// May `file_id`, attached in clear to `page_id`'s body, be protected?
/// The caller owns the page (checked by the route). 404 when the page's body
/// does not hold that upload (or the upload is gone); `FILE_ALREADY_PROTECTED`;
/// `FILE_USED_ELSEWHERE` when anything alive but this page's body refers
/// to it; `FILE_KEPT_ELSEWHERE` when the erasure would touch what the
/// caller does not own.
pub async fn check(
    pool: &PgPool,
    graph: &PermissionGraph,
    caller: Uuid,
    page_id: Uuid,
    file_id: Uuid,
) -> Result<(), AppError> {
    // Every open room: a copy pasted elsewhere a moment ago counts.
    LiveDocs::global().save_all_open().await?;
    let page = blocks::get_block(pool, page_id).await?;
    if page.block_type != BlockType::Page || !body_refers_to(&body_of(&page.properties), file_id) {
        return Err(not_in_page());
    }
    check_file(pool, graph, caller, &page, file_id).await
}

/// The upload is readable, nothing alive but `page`'s body refers to it,
/// and everything else the erasure would rewrite or forget is the
/// caller's own.
async fn check_file(
    pool: &PgPool,
    graph: &PermissionGraph,
    caller: Uuid,
    page: &BlockRow,
    file_id: Uuid,
) -> Result<(), AppError> {
    let file = files::find_file(pool, file_id)
        .await?
        .ok_or_else(not_in_page)?;
    if file.encryption.is_some() {
        return Err(AppError::refused(
            ALREADY_PROTECTED,
            "This file is already protected",
        ));
    }
    if page_refers_elsewhere(page, file_id) {
        return Err(used_elsewhere());
    }
    let needle = file_id.to_string();
    let mut kept = false;
    for row in blocks::mentioning(pool, &needle).await? {
        if row.id == page.id || !block_refers_to(&row, file_id) {
            continue;
        }
        if row.alive {
            return Err(used_elsewhere());
        }
        kept |= !owned(graph, caller, row.id).await;
    }
    for (_, block_id, props) in revisions::mentioning(pool, &needle).await? {
        if referenced_files(&props).contains(&file_id) {
            kept |= !owned(graph, caller, block_id).await;
        }
    }
    // A trashed page whose stored live document mentions it gets that
    // document rewritten (alive ones are only compacted: nothing they
    // show changes).
    for other in live_docs::pages_mentioning(pool, needle.as_bytes()).await? {
        if other != page.id && blocks::get_block(pool, other).await.is_err() {
            kept |= !owned(graph, caller, other).await;
        }
    }
    for capture in documents::captures_of_file(pool, file_id).await? {
        kept |= !capture_forgettable(caller, page.id, &capture);
    }
    if kept {
        return Err(kept_elsewhere());
    }
    Ok(())
}

/// Put the encrypted upload `protected_id` in place of `file_id` in
/// `page_id`'s body and erase the readable upload everywhere (see the
/// module doc). Idempotent: a retry finishes what a failed run left
/// (the page already holding the protected file, or the readable
/// upload already gone). The caller owns the page (checked by the route).
pub async fn protect(
    pool: &PgPool,
    graph: &PermissionGraph,
    caller: Uuid,
    page_id: Uuid,
    file_id: Uuid,
    protected_id: Uuid,
) -> Result<BlockRow, AppError> {
    let invalid = || {
        AppError::refused(
            INVALID_REPLACEMENT,
            "The protected file must be your own encrypted upload, attached nowhere yet",
        )
    };
    let replacement = files::find_file(pool, protected_id)
        .await?
        .ok_or_else(invalid)?;
    let header = replacement.encryption.clone().ok_or_else(invalid)?;
    if replacement.uploaded_by != Some(caller) || protected_id == file_id {
        return Err(invalid());
    }
    // Attached in no other live page: trashed blocks may hold it, a
    // finished run put it there in place of the readable one.
    for row in blocks::mentioning(pool, &protected_id.to_string()).await? {
        if row.id != page_id && row.alive && block_refers_to(&row, protected_id) {
            return Err(invalid());
        }
    }

    // Every open room: a copy pasted elsewhere a moment ago counts.
    LiveDocs::global().save_all_open().await?;
    let page = blocks::get_block(pool, page_id).await?;
    if page.block_type != BlockType::Page {
        return Err(not_in_page());
    }
    let body = body_of(&page.properties);
    let holds_old = body_refers_to(&body, file_id);
    let holds_new = body_refers_to(&body, protected_id);
    if files::find_file(pool, file_id).await?.is_none() {
        // Already erased: done, if this page holds the protected file.
        return if holds_new && !holds_old {
            Ok(page)
        } else {
            Err(not_in_page())
        };
    }
    if !holds_old && !holds_new {
        return Err(not_in_page());
    }
    check_file(pool, graph, caller, &page, file_id).await?;

    let node = |keep_id: Option<&Value>| protected_node(protected_id, &header, keep_id);
    let rewrite = |body: &[Value]| {
        replace_references(&Value::Array(body.to_vec()), file_id, &node).and_then(|v| match v {
            Value::Array(nodes) => Some(nodes),
            _ => None,
        })
    };
    let leave_alone = |_: &[Value]| None;
    let needle = file_id.to_string();
    // Each live document whose body took the protected node before the
    // erasing transaction (open editors see it at once), with the nodes
    // it replaced: put back if anything after fails.
    let swapped = std::sync::Mutex::new(Vec::<(Uuid, Vec<Value>)>::new());
    let recording = |page: Uuid| {
        let (swapped, rewrite) = (&swapped, &rewrite);
        move |body: &[Value]| {
            let out = rewrite(body);
            if out.is_some() {
                let replaced = nodes_pointing_at(&Value::Array(body.to_vec()), file_id);
                swapped
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push((page, replaced));
            }
            out
        }
    };

    // `Some(storage path)` of the readable bytes once the erasure is
    // committed; `None` when a concurrent run erased it first.
    let erased: Result<Option<String>, AppError> = async {
        // One retry when the page turns live between the two steps below
        // (an editor opened it): its body must then change through its room.
        for _ in 0..2 {
            // A page edited live: its body changes through its room (open
            // editors see the protected file at once), and its stored
            // updates keep nothing of the old node.
            let live = LiveDocs::global()
                .rewrite_and_compact(pool, page_id, caller, recording(page_id))
                .await?;
            // Any other page whose stored updates still mention the file: a
            // trashed one gets the protected node too; an alive one (refused
            // above if its body held the file) only drops its old updates.
            for other in live_docs::pages_mentioning(pool, needle.as_bytes()).await? {
                if other == page_id {
                    continue;
                }
                if blocks::get_block(pool, other).await.is_ok() {
                    LiveDocs::global()
                        .rewrite_and_compact(pool, other, caller, &leave_alone)
                        .await?;
                } else if owned(graph, caller, other).await {
                    LiveDocs::global()
                        .rewrite_and_compact(pool, other, caller, recording(other))
                        .await?;
                } else {
                    return Err(kept_elsewhere());
                }
            }

            // What editors typed since the check is in the rows the
            // transaction re-reads.
            LiveDocs::global().save_all_open().await?;
            let mut tx = pool.begin().await?;
            let page = blocks::lock_block_in_tx(&mut tx, page_id, BlockType::Page).await?;
            let Some(old) = files::lock_file_in_tx(&mut tx, file_id).await? else {
                // Erased by a concurrent run.
                tx.commit().await?;
                return Ok(None);
            };
            if !live {
                if live_docs::has_any_in_tx(&mut tx, page_id).await? {
                    tx.rollback().await?;
                    continue;
                }
                if let Some(nodes) = rewrite(&body_of(&page.properties)) {
                    let updated = blocks::merge_block_properties_in_tx(
                        &mut tx,
                        page_id,
                        json!({ "content": nodes }),
                    )
                    .await?;
                    history_service::record_in_tx(&mut tx, &page, &updated.properties, caller)
                        .await?;
                }
            }
            for row in blocks::mentioning_in_tx(&mut tx, &needle).await? {
                if !block_refers_to(&row, file_id) {
                    continue;
                }
                // Alive and still referring: written meanwhile, or this
                // page's body did not take the change. Nothing is erased.
                if row.alive {
                    return Err(used_elsewhere());
                }
                if row.id != page_id && !owned(graph, caller, row.id).await {
                    return Err(kept_elsewhere());
                }
                if let Some(props) = replace_references(&row.properties, file_id, &node) {
                    blocks::replace_properties_any_state_in_tx(&mut tx, row.id, &props).await?;
                }
            }
            for (id, block_id, props) in revisions::mentioning_in_tx(&mut tx, &needle).await? {
                if let Some(props) = replace_references(&props, file_id, &node) {
                    if !owned(graph, caller, block_id).await {
                        return Err(kept_elsewhere());
                    }
                    revisions::rewrite_in_tx(&mut tx, id, &props).await?;
                }
            }
            for capture in documents::captures_of_file_in_tx(&mut tx, file_id).await? {
                if !capture_forgettable(caller, page_id, &capture) {
                    return Err(kept_elsewhere());
                }
            }
            documents::forget_captures_of_file_in_tx(&mut tx, file_id).await?;
            imports::forget_target_in_tx(&mut tx, "file", file_id).await?;
            files::delete_file_in_tx(&mut tx, file_id).await?;
            tx.commit().await?;
            return Ok(Some(old.storage_path));
        }
        Err(AppError::internal(
            "protect attached file",
            "the page kept turning live between two steps",
        ))
    }
    .await;

    let storage_path = match erased {
        Ok(path) => path,
        Err(e) => {
            let swapped = std::mem::take(&mut *swapped.lock().unwrap_or_else(|e| e.into_inner()));
            undo_live_swaps(pool, caller, protected_id, swapped).await;
            return Err(e);
        }
    };
    if let Some(path) = storage_path
        && let Err(e) = file_service::remove_stored_bytes(&path).await
    {
        // The row is gone, so nothing signs or serves these bytes;
        // they stay on disk until removed by hand.
        tracing::error!(%file_id, "readable copy of a protected file left on disk: {e:?}");
    }
    blocks::get_block(pool, page_id).await
}

/// The nodes of `value` pointing at the upload `old` that the swap turns
/// into the protected node (a link is unwrapped instead: its words stay).
fn nodes_pointing_at(value: &Value, old: Uuid) -> Vec<Value> {
    fn walk(value: &Value, old: Uuid, out: &mut Vec<Value>) {
        match value {
            Value::Object(map) if points_at(map, old) && !is_link(map) => out.push(value.clone()),
            Value::Object(map) => map.values().for_each(|v| walk(v, old, out)),
            Value::Array(items) => items.iter().for_each(|v| walk(v, old, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(value, old, &mut out);
    out
}

/// The erasure failed after live documents took the protected node: open
/// editors already show it, the readable copy is all still there, and the
/// block menu no longer offers the action on a protected node. Put each
/// replaced node back (matched by its id), so the refusal's "nothing
/// changed" is true and the action can be run again; then drop the
/// encrypted upload, attached nowhere any more. Best effort: a failure is
/// logged, and the upload is then kept (a page may still show it). A
/// link unwrapped by the swap keeps its words without its address.
async fn undo_live_swaps(
    pool: &PgPool,
    caller: Uuid,
    protected_id: Uuid,
    swapped: Vec<(Uuid, Vec<Value>)>,
) {
    if swapped.is_empty() {
        return;
    }
    let mut undone = true;
    for (page, replaced) in swapped {
        let restore = |keep_id: Option<&Value>| {
            keep_id
                .and_then(|id| replaced.iter().find(|n| n.get("id") == Some(id)))
                .or_else(|| replaced.first())
                .cloned()
                .unwrap_or(Value::Null)
        };
        let back = |body: &[Value]| match replace_references(
            &Value::Array(body.to_vec()),
            protected_id,
            &restore,
        ) {
            Some(Value::Array(nodes)) => Some(nodes),
            _ => None,
        };
        if let Err(e) = LiveDocs::global()
            .rewrite_and_compact(pool, page, caller, back)
            .await
        {
            undone = false;
            tracing::error!(%page, "a failed file protection left its protected node in the page: {e:?}");
        }
    }
    if !undone {
        return;
    }
    if let Err(e) = drop_unattached_upload(pool, protected_id).await {
        tracing::warn!(%protected_id, "encrypted upload of a failed protection kept: {e:?}");
    }
}

/// Delete an upload no block and no revision refers to (row, then bytes).
async fn drop_unattached_upload(pool: &PgPool, file_id: Uuid) -> Result<(), AppError> {
    let needle = file_id.to_string();
    let mut tx = pool.begin().await?;
    for row in blocks::mentioning_in_tx(&mut tx, &needle).await? {
        if block_refers_to(&row, file_id) {
            return Ok(());
        }
    }
    for (_, _, props) in revisions::mentioning_in_tx(&mut tx, &needle).await? {
        if referenced_files(&props).contains(&file_id) {
            return Ok(());
        }
    }
    let Some(row) = files::lock_file_in_tx(&mut tx, file_id).await? else {
        return Ok(());
    };
    files::delete_file_in_tx(&mut tx, file_id).await?;
    tx.commit().await?;
    file_service::remove_stored_bytes(&row.storage_path).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_reference_is_replaced_and_nothing_else_moves() {
        let (old, other) = (Uuid::new_v4(), Uuid::new_v4());
        let props = json!({
            "title": "Passport",
            "cover": format!("/api/files/{old}"),
            "content": [
                { "type": "p", "children": [{ "text": "scan below" }] },
                { "type": "file", "id": "n1", "url": format!("http://host/api/files/{old}?exp=1&sig=x"),
                  "name": "passeport-romain.pdf", "children": [{ "text": "" }] },
                { "type": "img", "url": format!("/api/files/{other}"), "children": [{ "text": "" }] },
            ],
        });
        let header = json!({ "v": 1, "level": "secret", "alg": "A256GCM", "kv": 1, "iv": "AAECAwQFBgcICQoL", "preview": "exp. 2031" });
        let new = Uuid::new_v4();
        let node = |id: Option<&Value>| protected_node(new, &header, id);
        let out = replace_references(&props, old, &node).unwrap();
        let text = out.to_string();
        assert!(!text.contains(&old.to_string()), "{text}");
        assert!(!text.contains("passeport-romain"), "{text}");
        assert_eq!(out["cover"], Value::Null);
        assert_eq!(out["content"][1]["id"], "n1");
        assert_eq!(out["content"][1]["name"], "exp. 2031");
        assert_eq!(out["content"][1]["encryption"], header);
        assert_eq!(out["content"][2], props["content"][2]);
        assert_eq!(out["content"][0], props["content"][0]);
        assert!(replace_references(&props, Uuid::new_v4(), &node).is_none());
    }

    #[test]
    fn a_link_to_the_file_keeps_its_words_and_loses_its_address() {
        let old = Uuid::new_v4();
        let body = json!([
            { "type": "p", "children": [
                { "text": "see " },
                { "type": "a", "url": format!("/api/files/{old}?exp=1&sig=x"),
                  "children": [{ "text": "the scan" }] },
                { "text": " below" },
            ] },
            { "type": "file", "id": "n1", "url": format!("/api/files/{old}"),
              "name": "passeport-romain.pdf", "children": [{ "text": "" }] },
        ]);
        let header = json!({ "v": 1, "level": "secret", "alg": "A256GCM", "kv": 1, "iv": "AAECAwQFBgcICQoL" });
        let new = Uuid::new_v4();
        let node = |id: Option<&Value>| protected_node(new, &header, id);
        let out = replace_references(&body, old, &node).unwrap();
        assert_eq!(
            out[0],
            json!({ "type": "p", "children": [
                { "text": "see " }, { "text": "the scan" }, { "text": " below" },
            ] }),
            "the paragraph keeps its words and holds no block"
        );
        assert_eq!(out[1]["url"], format!("/api/files/{new}"));
        assert!(!out.to_string().contains(&old.to_string()));
    }
}
