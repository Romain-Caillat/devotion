//! editor/anchor-live-editing-server-side — a page body as a Yjs
//! document, in the shape the editor (Plate over `@slate-yjs/core`)
//! reads and writes.
//!
//! The body is a Slate node list. In the Yjs document it lives under the
//! root `content`, where:
//! - a text leaf is a run of characters whose formatting attributes are
//!   the leaf's marks (`{text: "hi", bold: true}` → "hi" formatted
//!   `bold: true`);
//! - an element is an embedded `Y.XmlText`: its attributes are the
//!   element's properties (`type`, `url`, ...) and its content is its
//!   children, recursively.
//!
//! Reading mirrors `yTextToSlateElement` + `normalizeInsertDelta`:
//! empty runs are dropped, adjacent runs with the same marks merge, and
//! an element with nothing inside reads as `children: [{text: ""}]`.
//!
//! Offsets are UTF-16 code units, like Yjs in the browser: every
//! document built here uses [`OffsetKind::Utf16`].

use std::collections::HashMap;
use std::sync::Arc;

use serde_json::{Map as JsonMap, Value as Json, json};
use sha2::{Digest, Sha256};
use uuid::Uuid;
use yrs::branch::BranchPtr;
use yrs::types::text::{Diff, YChange};
use yrs::types::{Attrs, Value};
use yrs::{
    Any, Doc, Map, MapRef, OffsetKind, Options, ReadTxn, StateVector, Text, TextRef, Transact,
    TransactionMut, XmlTextPrelim, XmlTextRef,
};

/// Name of the root shared type holding the body (Plate's default).
pub const ROOT: &str = "content";

/// What an empty page holds: one empty paragraph.
pub fn empty_value() -> Vec<Json> {
    vec![json!({ "type": "p", "children": [{ "text": "" }] })]
}

/// A document laid out like the browser's. `client_id` must be unique
/// per writer; `None` draws a random one.
pub fn new_doc(client_id: Option<u64>) -> Doc {
    let mut options = Options {
        offset_kind: OffsetKind::Utf16,
        ..Options::default()
    };
    if let Some(id) = client_id {
        options.client_id = id;
    } else {
        // Yjs client ids are 32-bit in the browser; stay in that range.
        options.client_id = u64::from(rand::random::<u32>() >> 1) + 1;
    }
    Doc::with_options(options)
}

pub fn root(doc: &Doc) -> TextRef {
    doc.get_or_insert_text(ROOT)
}

/// The first state of a page that was never edited live: its stored
/// body (or an empty paragraph), converted once. Deterministic: the
/// same page and body always give the same bytes.
pub fn seed_update(page_id: Uuid, content: Option<&Json>) -> Vec<u8> {
    let nodes = match content.and_then(Json::as_array) {
        Some(nodes) if !nodes.is_empty() => nodes.clone(),
        _ => empty_value(),
    };
    let mut hasher = Sha256::new();
    hasher.update(page_id.as_bytes());
    hasher.update(serde_json::to_vec(&nodes).unwrap_or_default());
    let digest = hasher.finalize();
    let id = u32::from_be_bytes([digest[0], digest[1], digest[2], digest[3]]) & 0x7fff_ffff;
    let doc = new_doc(Some(u64::from(id) + 1));
    let text = root(&doc);
    {
        let mut txn = doc.transact_mut();
        insert_nodes(&mut txn, &text, 0, &nodes);
    }
    doc.transact()
        .encode_state_as_update_v1(&StateVector::default())
}

/// The body as the editor would read it.
pub fn read_body<T: ReadTxn>(txn: &T, root: &TextRef) -> Vec<Json> {
    visible(read_level(txn, root))
}

/// Make the document hold `nodes`, touching as little as possible:
/// blocks equal on both sides are kept as they are (so concurrent edits
/// inside them survive), a changed paragraph is patched character by
/// character, anything else is replaced.
/// An empty body becomes one empty paragraph, as the editor would make it.
pub fn patch_body(txn: &mut TransactionMut, root: &TextRef, nodes: &[Json]) {
    patch_level(txn, root, &target(nodes));
}

/// Bring into the document the changes a writer made from `base` (the
/// body it started from) to `nodes`, keeping what others changed since:
/// a three-way merge of the top-level blocks. A block only the writer
/// changed takes its version; a block only the document changed keeps
/// its own; where both changed the same blocks, the writer's version
/// wins; blocks both inserted at the same place are all kept.
pub fn merge_body(txn: &mut TransactionMut, root: &TextRef, base: &[Json], nodes: &[Json]) {
    let current: Vec<Json> = read_level(txn, root).into_iter().map(|i| i.json).collect();
    let merged = merge3(&normalize(base), &current, &normalize(&target(nodes)));
    patch_level(txn, root, &target(&merged));
}

fn target(nodes: &[Json]) -> Vec<Json> {
    if normalize(nodes).is_empty() {
        empty_value()
    } else {
        nodes.to_vec()
    }
}

/// Past this many cell comparisons, alignment falls back to the common
/// prefix and suffix only.
const LCS_BUDGET: usize = 4_000_000;

/// The pairs `(i, j)` of a longest common subsequence of `a` and `b`
/// (increasing in both).
fn lcs<A, B>(a: &[A], b: &[B], eq: impl Fn(&A, &B) -> bool) -> Vec<(usize, usize)> {
    let (n, m) = (a.len(), b.len());
    let mut prefix = 0;
    while prefix < n.min(m) && eq(&a[prefix], &b[prefix]) {
        prefix += 1;
    }
    let mut suffix = 0;
    while suffix < (n - prefix).min(m - prefix) && eq(&a[n - 1 - suffix], &b[m - 1 - suffix]) {
        suffix += 1;
    }
    let mut pairs: Vec<(usize, usize)> = (0..prefix).map(|i| (i, i)).collect();
    let (ra, rb) = (&a[prefix..n - suffix], &b[prefix..m - suffix]);
    if !ra.is_empty() && !rb.is_empty() && ra.len() * rb.len() <= LCS_BUDGET {
        // table[i][j]: LCS length of ra[i..] and rb[j..].
        let w = rb.len() + 1;
        let mut table = vec![0u32; (ra.len() + 1) * w];
        for i in (0..ra.len()).rev() {
            for j in (0..rb.len()).rev() {
                table[i * w + j] = if eq(&ra[i], &rb[j]) {
                    table[(i + 1) * w + j + 1] + 1
                } else {
                    table[(i + 1) * w + j].max(table[i * w + j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < ra.len() && j < rb.len() {
            if eq(&ra[i], &rb[j]) {
                pairs.push((prefix + i, prefix + j));
                i += 1;
                j += 1;
            } else if table[(i + 1) * w + j] >= table[i * w + j + 1] {
                i += 1;
            } else {
                j += 1;
            }
        }
    }
    pairs.extend((0..suffix).map(|s| (n - suffix + s, m - suffix + s)));
    pairs
}

/// The unmatched stretches between the pairs of an alignment of lists
/// of lengths `n` and `m`, as `(a_range, b_range)`, in order.
fn gaps(
    pairs: &[(usize, usize)],
    n: usize,
    m: usize,
) -> Vec<(std::ops::Range<usize>, std::ops::Range<usize>)> {
    let mut out = Vec::new();
    let (mut i, mut j) = (0, 0);
    for &(pi, pj) in pairs.iter().chain(std::iter::once(&(n, m))) {
        if pi > i || pj > j {
            out.push((i..pi, j..pj));
        }
        i = pi + 1;
        j = pj + 1;
    }
    out
}

/// One side's change to the base: `base[start..end]` becomes `with`.
struct Hunk {
    start: usize,
    end: usize,
    with: Vec<Json>,
    writer: bool,
}

impl Hunk {
    fn is_insertion(&self) -> bool {
        self.start == self.end
    }

    /// Two changes to the same blocks, or insertions at the same place.
    fn overlaps(&self, other: &Hunk) -> bool {
        match (self.is_insertion(), other.is_insertion()) {
            (true, true) => self.start == other.start,
            (true, false) => other.start < self.start && self.start < other.end,
            (false, true) => self.start < other.start && other.start < self.end,
            (false, false) => self.start < other.end && other.start < self.end,
        }
    }
}

/// What `side` changed from `base`. A stretch of as many blocks on both
/// sides is one change per block (a block edited in place).
fn hunks(base: &[Json], side: &[Json], writer: bool) -> Vec<Hunk> {
    let mut out = Vec::new();
    for (b, s) in gaps(&lcs(base, side, |a, b| a == b), base.len(), side.len()) {
        if b.len() == s.len() {
            for k in 0..b.len() {
                out.push(Hunk {
                    start: b.start + k,
                    end: b.start + k + 1,
                    with: vec![side[s.start + k].clone()],
                    writer,
                });
            }
        } else {
            out.push(Hunk {
                start: b.start,
                end: b.end,
                with: side[s].to_vec(),
                writer,
            });
        }
    }
    out
}

fn merge3(base: &[Json], current: &[Json], new: &[Json]) -> Vec<Json> {
    let mut all = hunks(base, current, false);
    all.extend(hunks(base, new, true));
    // Insertions at a place sort before a change starting there.
    all.sort_by_key(|h| (h.start, h.end, h.writer));
    let mut clusters: Vec<Vec<Hunk>> = Vec::new();
    for h in all {
        match clusters.last_mut() {
            Some(cluster) if cluster.iter().any(|c| c.overlaps(&h)) => cluster.push(h),
            _ => clusters.push(vec![h]),
        }
    }
    let mut out = Vec::new();
    let mut pos = 0;
    for cluster in clusters {
        // Clusters come in order; the clamps only keep a slip from
        // panicking inside the document's transaction.
        let start = cluster
            .iter()
            .map(|h| h.start)
            .min()
            .unwrap_or(pos)
            .max(pos);
        let end = cluster
            .iter()
            .map(|h| h.end)
            .max()
            .unwrap_or(pos)
            .max(start);
        out.extend_from_slice(&base[pos..start]);
        let (writer, other): (Vec<&Hunk>, Vec<&Hunk>) = cluster.iter().partition(|h| h.writer);
        if writer.is_empty() || other.is_empty() {
            // One side only (its changes never overlap each other).
            for h in &cluster {
                out.extend_from_slice(&h.with);
            }
        } else if cluster.iter().all(Hunk::is_insertion) {
            // Both inserted blocks at the same place: all are kept.
            for h in other.iter().chain(writer.iter()) {
                out.extend_from_slice(&h.with);
            }
        } else {
            // Both changed the same blocks: the writer's version wins;
            // a block only the other side edited in place keeps its edit,
            // and one both edited in place is merged inside (two cells
            // of one table, two items of one list).
            let mut p = start;
            for h in &writer {
                while p < h.start {
                    out.push(edited_in_place(&other, p).unwrap_or(&base[p]).clone());
                    p += 1;
                }
                match (
                    edited_in_place(&[*h], h.start),
                    edited_in_place(&other, h.start),
                ) {
                    (Some(mine), Some(theirs)) => {
                        out.push(merge_element(&base[h.start], theirs, mine))
                    }
                    _ => out.extend_from_slice(&h.with),
                }
                p = p.max(h.end);
            }
            while p < end {
                out.push(edited_in_place(&other, p).unwrap_or(&base[p]).clone());
                p += 1;
            }
        }
        pos = pos.max(end);
    }
    out.extend_from_slice(&base[pos..]);
    out
}

/// One block both sides edited: when it is the same element on all
/// three sides (same properties), its children are merged; otherwise
/// the writer's version wins.
fn merge_element(base: &Json, current: &Json, new: &Json) -> Json {
    let children = |j: &Json| j.get("children").and_then(Json::as_array).cloned();
    fn props(j: &Json) -> Option<Vec<(&String, &Json)>> {
        j.as_object()
            .map(|o| o.iter().filter(|(k, _)| *k != "children").collect())
    }
    match (children(base), children(current), children(new)) {
        (Some(b), Some(c), Some(n))
            if props(base) == props(current) && props(base) == props(new) =>
        {
            let mut out = new.clone();
            out["children"] = Json::Array(merge3(&b, &c, &n));
            out
        }
        _ => new.clone(),
    }
}

fn edited_in_place<'a>(hunks: &[&'a Hunk], at: usize) -> Option<&'a Json> {
    hunks
        .iter()
        .find(|h| h.start == at && h.end == at + 1 && h.with.len() == 1)
        .map(|h| &h.with[0])
}

// ---------------------------------------------------------------- read

enum Kind {
    Text(JsonMap<String, Json>, String),
    Element(XmlTextRef),
    /// Something the editor never writes (a map, a binary...): kept in
    /// the sequence so offsets stay right, left out of the body.
    Opaque,
}

struct Item {
    json: Json,
    /// Length in the Yjs sequence: UTF-16 units for text, 1 per element.
    len: u32,
    kind: Kind,
}

fn read_level<T: ReadTxn, X: Text>(txn: &T, text: &X) -> Vec<Item> {
    let mut out: Vec<Item> = Vec::new();
    for Diff {
        insert, attributes, ..
    } in text.diff(txn, YChange::identity)
    {
        match insert {
            Value::Any(Any::String(s)) => {
                if s.is_empty() {
                    continue;
                }
                let marks = attrs_to_json(attributes.as_deref());
                if let Some(Item {
                    kind: Kind::Text(prev_marks, prev),
                    json,
                    len,
                }) = out.last_mut()
                    && *prev_marks == marks
                {
                    prev.push_str(&s);
                    *len += utf16_len(&s);
                    *json = text_json(prev_marks, prev);
                    continue;
                }
                out.push(Item {
                    json: text_json(&marks, &s),
                    len: utf16_len(&s),
                    kind: Kind::Text(marks, s.to_string()),
                });
            }
            Value::YXmlText(x) => out.push(Item {
                json: element_json(txn, &x),
                len: 1,
                kind: Kind::Element(x),
            }),
            _ => out.push(Item {
                json: Json::Null,
                len: 1,
                kind: Kind::Opaque,
            }),
        }
    }
    out
}

fn visible(items: Vec<Item>) -> Vec<Json> {
    items
        .into_iter()
        .filter(|item| !matches!(item.kind, Kind::Opaque))
        .map(|item| item.json)
        .collect()
}

fn text_json(marks: &JsonMap<String, Json>, text: &str) -> Json {
    let mut obj = marks.clone();
    obj.insert("text".into(), Json::String(text.to_string()));
    Json::Object(obj)
}

fn element_json<T: ReadTxn>(txn: &T, x: &XmlTextRef) -> Json {
    let mut obj = JsonMap::new();
    for (key, value) in attributes_of(x).iter(txn) {
        if key == "children" {
            continue;
        }
        if let Value::Any(any) = value {
            obj.insert(key.to_string(), any_to_json(&any));
        }
    }
    let children = visible(read_level(txn, x));
    obj.insert(
        "children".into(),
        if children.is_empty() {
            json!([{ "text": "" }])
        } else {
            Json::Array(children)
        },
    );
    Json::Object(obj)
}

/// An element's properties live in the map half of its `XmlText`,
/// written as plain values (`Xml::insert_attribute` would turn every
/// value into a string).
fn attributes_of(x: &XmlTextRef) -> MapRef {
    MapRef::from(BranchPtr::from(x.as_ref()))
}

fn attrs_to_json(attrs: Option<&Attrs>) -> JsonMap<String, Json> {
    let mut out = JsonMap::new();
    if let Some(attrs) = attrs {
        for (k, v) in attrs {
            if matches!(v, Any::Null | Any::Undefined) {
                continue;
            }
            out.insert(k.to_string(), any_to_json(v));
        }
    }
    out
}

pub fn any_to_json(any: &Any) -> Json {
    match any {
        Any::Null | Any::Undefined => Json::Null,
        Any::Bool(b) => Json::Bool(*b),
        Any::Number(n) => {
            // Yjs has one number type; an integral value reads back as an
            // integer, or every save would turn `1` into `1.0`.
            if n.fract() == 0.0 && n.abs() < 9_007_199_254_740_992.0 {
                json!(*n as i64)
            } else {
                serde_json::Number::from_f64(*n)
                    .map(Json::Number)
                    .unwrap_or(Json::Null)
            }
        }
        Any::BigInt(n) => json!(*n),
        Any::String(s) => Json::String(s.to_string()),
        Any::Buffer(_) => Json::Null,
        Any::Array(items) => Json::Array(items.iter().map(any_to_json).collect()),
        Any::Map(map) => Json::Object(
            map.iter()
                .map(|(k, v)| (k.clone(), any_to_json(v)))
                .collect(),
        ),
    }
}

pub fn json_to_any(value: &Json) -> Any {
    match value {
        Json::Null => Any::Null,
        Json::Bool(b) => Any::Bool(*b),
        // Never BigInt: the browser would read it as a JS BigInt, which
        // JSON.stringify refuses.
        Json::Number(n) => Any::Number(n.as_f64().unwrap_or(0.0)),
        Json::String(s) => Any::String(Arc::from(s.as_str())),
        Json::Array(items) => Any::Array(items.iter().map(json_to_any).collect::<Vec<_>>().into()),
        Json::Object(map) => Any::Map(Arc::new(
            map.iter()
                .map(|(k, v)| (k.clone(), json_to_any(v)))
                .collect::<HashMap<_, _>>(),
        )),
    }
}

fn utf16_len(s: &str) -> u32 {
    s.encode_utf16().count() as u32
}

// --------------------------------------------------------------- write

/// A node as the editor sends it: a text leaf (`text` is a string) or
/// an element (anything else that is an object). Non-objects are
/// ignored.
enum Node<'a> {
    Text(JsonMap<String, Json>, &'a str),
    Element(&'a JsonMap<String, Json>),
}

fn classify(node: &Json) -> Option<Node<'_>> {
    let obj = node.as_object()?;
    if let Some(Json::String(text)) = obj.get("text") {
        let mut marks = obj.clone();
        marks.remove("text");
        marks.retain(|_, v| !v.is_null());
        return Some(Node::Text(marks, text));
    }
    Some(Node::Element(obj))
}

/// The form reading gives back: empty leaves dropped, neighbour leaves
/// with the same marks merged, nulls dropped.
fn normalize(nodes: &[Json]) -> Vec<Json> {
    let mut out: Vec<Json> = Vec::new();
    for node in nodes {
        match classify(node) {
            None => {}
            Some(Node::Text(_, "")) => {}
            Some(Node::Text(marks, text)) => {
                if let Some(Json::Object(prev)) = out.last_mut()
                    && let Some(Json::String(prev_text)) = prev.get("text").cloned()
                {
                    let mut prev_marks = prev.clone();
                    prev_marks.remove("text");
                    if prev_marks == marks {
                        prev.insert("text".into(), Json::String(prev_text + text));
                        continue;
                    }
                }
                out.push(text_json(&marks, text));
            }
            Some(Node::Element(obj)) => out.push(normalize_element(obj)),
        }
    }
    out
}

fn normalize_element(obj: &JsonMap<String, Json>) -> Json {
    let mut out = JsonMap::new();
    for (k, v) in obj {
        if k != "children" && !v.is_null() {
            out.insert(k.clone(), v.clone());
        }
    }
    let children = normalize(
        obj.get("children")
            .and_then(Json::as_array)
            .map(Vec::as_slice)
            .unwrap_or(&[]),
    );
    out.insert(
        "children".into(),
        if children.is_empty() {
            json!([{ "text": "" }])
        } else {
            Json::Array(children)
        },
    );
    Json::Object(out)
}

fn marks_to_attrs(marks: &JsonMap<String, Json>) -> Attrs {
    marks
        .iter()
        .map(|(k, v)| (Arc::from(k.as_str()), json_to_any(v)))
        .collect()
}

/// Insert `nodes` at `index`; returns the index just after them. Every
/// run is written with its full set of marks (an empty set clears the
/// neighbours' formatting instead of inheriting it, like the browser's
/// `applyDelta`).
fn insert_nodes<X: Text>(
    txn: &mut TransactionMut,
    text: &X,
    mut index: u32,
    nodes: &[Json],
) -> u32 {
    for node in nodes {
        match classify(node) {
            None => {}
            Some(Node::Text(marks, s)) => {
                if s.is_empty() {
                    continue;
                }
                text.insert_with_attributes(txn, index, s, marks_to_attrs(&marks));
                index += utf16_len(s);
            }
            Some(Node::Element(obj)) => {
                let x: XmlTextRef = text.insert_embed_with_attributes(
                    txn,
                    index,
                    XmlTextPrelim::new(""),
                    Attrs::new(),
                );
                let attributes = attributes_of(&x);
                for (k, v) in obj {
                    if k != "children" && !v.is_null() {
                        attributes.insert(txn, k.as_str(), json_to_any(v));
                    }
                }
                if let Some(children) = obj.get("children").and_then(Json::as_array) {
                    insert_nodes(txn, &x, 0, children);
                }
                index += 1;
            }
        }
    }
    index
}

fn patch_level<X: Text>(txn: &mut TransactionMut, text: &X, nodes: &[Json]) {
    let old = read_level(txn, text);
    let new = normalize(nodes);
    let pairs = lcs(&old, &new, |item, node| item.json == *node);
    let offsets: Vec<u32> = old
        .iter()
        .scan(0, |at, item| {
            let here = *at;
            *at += item.len;
            Some(here)
        })
        .chain(std::iter::once(old.iter().map(|i| i.len).sum()))
        .collect();
    // Last first, so the offsets of the earlier stretches still hold.
    for (o, n) in gaps(&pairs, old.len(), new.len()).into_iter().rev() {
        let (old_mid, new_mid) = (&old[o.clone()], &new[n]);
        let start = offsets[o.start];
        if old_mid.len() == new_mid.len() {
            // Same number of blocks changed: patch each in place.
            for i in (0..old_mid.len()).rev() {
                patch_item(txn, text, offsets[o.start + i], &old_mid[i], &new_mid[i]);
            }
            continue;
        }
        let old_len: u32 = old_mid.iter().map(|i| i.len).sum();
        if old_len > 0 {
            text.remove_range(txn, start, old_len);
        }
        insert_nodes(txn, text, start, new_mid);
    }
}

fn patch_item<X: Text>(txn: &mut TransactionMut, text: &X, at: u32, old: &Item, new: &Json) {
    match (&old.kind, classify(new)) {
        (Kind::Element(x), Some(Node::Element(obj))) => {
            let attributes = attributes_of(x);
            let current: Vec<(String, Json)> = attributes
                .iter(txn)
                .map(|(k, v)| {
                    (
                        k.to_string(),
                        if let Value::Any(a) = v {
                            any_to_json(&a)
                        } else {
                            Json::Null
                        },
                    )
                })
                .collect();
            for (k, v) in &current {
                if k != "children" && !obj.contains_key(k) {
                    attributes.remove(txn, k);
                } else if let Some(nv) = obj.get(k)
                    && nv != v
                    && k != "children"
                {
                    attributes.insert(txn, k.as_str(), json_to_any(nv));
                }
            }
            for (k, v) in obj {
                if k != "children" && !current.iter().any(|(ck, _)| ck == k) {
                    attributes.insert(txn, k.as_str(), json_to_any(v));
                }
            }
            let children = obj
                .get("children")
                .and_then(Json::as_array)
                .cloned()
                .unwrap_or_default();
            patch_level(txn, x, &children);
        }
        (Kind::Text(old_marks, old_text), Some(Node::Text(marks, new_text)))
            if *old_marks == marks =>
        {
            let a: Vec<u16> = old_text.encode_utf16().collect();
            let b: Vec<u16> = new_text.encode_utf16().collect();
            let mut p = 0;
            while p < a.len().min(b.len()) && a[p] == b[p] {
                p += 1;
            }
            // Never cut a surrogate pair in two.
            if p > 0 && is_high_surrogate(a.get(p - 1).copied()) {
                p -= 1;
            }
            let mut s = 0;
            while s < (a.len() - p).min(b.len() - p) && a[a.len() - 1 - s] == b[b.len() - 1 - s] {
                s += 1;
            }
            if s > 0 && is_low_surrogate(a.get(a.len() - s).copied()) {
                s -= 1;
            }
            let removed = (a.len() - p - s) as u32;
            if removed > 0 {
                text.remove_range(txn, at + p as u32, removed);
            }
            let inserted = String::from_utf16_lossy(&b[p..b.len() - s]);
            if !inserted.is_empty() {
                text.insert_with_attributes(txn, at + p as u32, &inserted, marks_to_attrs(&marks));
            }
        }
        _ => {
            if old.len > 0 {
                text.remove_range(txn, at, old.len);
            }
            insert_nodes(txn, text, at, std::slice::from_ref(new));
        }
    }
}

fn is_high_surrogate(u: Option<u16>) -> bool {
    matches!(u, Some(0xD800..=0xDBFF))
}

fn is_low_surrogate(u: Option<u16>) -> bool {
    matches!(u, Some(0xDC00..=0xDFFF))
}

#[cfg(test)]
mod tests {
    use super::*;
    use yrs::Update;
    use yrs::updates::decoder::Decode;

    fn p(text: &str) -> Json {
        json!({ "type": "p", "children": [{ "text": text }] })
    }

    fn doc_with(nodes: &[Json]) -> Doc {
        let doc = new_doc(None);
        let r = root(&doc);
        insert_nodes(&mut doc.transact_mut(), &r, 0, nodes);
        doc
    }

    fn body(doc: &Doc) -> Vec<Json> {
        let r = root(doc);
        read_body(&doc.transact(), &r)
    }

    fn patch(doc: &Doc, nodes: &[Json]) {
        let r = root(doc);
        patch_body(&mut doc.transact_mut(), &r, nodes);
    }

    #[test]
    fn a_body_reads_back_as_written() {
        let nodes = vec![
            json!({ "type": "h1", "id": "a", "children": [{ "text": "Titre é🙂" }] }),
            json!({ "type": "p", "indent": 1, "checked": true, "colSizes": [120, 80], "children": [
                { "text": "plain " },
                { "text": "bold", "bold": true },
                { "type": "a", "url": "https://x.test", "children": [{ "text": "link" }] },
                { "text": " tail" },
            ]}),
            json!({ "type": "img", "url": "/api/files/1", "width": 1.5, "children": [{ "text": "" }] }),
        ];
        assert_eq!(body(&doc_with(&nodes)), nodes);
    }

    #[test]
    fn reading_merges_neighbour_runs_and_drops_empty_ones() {
        let doc = doc_with(&[json!({ "type": "p", "children": [
            { "text": "a" }, { "text": "" }, { "text": "b" },
        ]})]);
        assert_eq!(body(&doc), vec![p("ab")]);
    }

    #[test]
    fn a_new_run_does_not_inherit_the_formatting_before_it() {
        let doc = doc_with(&[json!({ "type": "p", "children": [
            { "text": "bold", "bold": true }, { "text": " plain" },
        ]})]);
        assert_eq!(
            body(&doc)[0]["children"],
            json!([{ "text": "bold", "bold": true }, { "text": " plain" }])
        );
    }

    #[test]
    fn seeding_is_deterministic_and_never_empty() {
        let page = Uuid::new_v4();
        let content = json!([p("hello")]);
        assert_eq!(
            seed_update(page, Some(&content)),
            seed_update(page, Some(&content))
        );
        let doc = new_doc(None);
        doc.transact_mut()
            .apply_update(Update::decode_v1(&seed_update(page, None)).unwrap());
        assert_eq!(body(&doc), empty_value());
    }

    #[test]
    fn patching_keeps_untouched_blocks_and_edits_text_in_place() {
        let doc = doc_with(&[p("one"), p("two é🙂 two"), p("three")]);
        let target = vec![p("one"), p("two é🙂🙂 two!"), p("three"), p("four")];
        patch(&doc, &target);
        assert_eq!(body(&doc), target);
    }

    #[test]
    fn patching_merges_with_a_concurrent_edit_elsewhere() {
        // A and B start from the same document; A edits the first
        // paragraph through a body patch, B types in the last one.
        let a = doc_with(&[p("first"), p("last")]);
        let b = new_doc(None);
        b.transact_mut().apply_update(
            Update::decode_v1(
                &a.transact()
                    .encode_state_as_update_v1(&StateVector::default()),
            )
            .unwrap(),
        );
        patch(&a, &[p("first, edited"), p("last")]);
        patch(&b, &[p("first"), p("last, typed")]);
        let from_b = b
            .transact()
            .encode_state_as_update_v1(&a.transact().state_vector());
        a.transact_mut()
            .apply_update(Update::decode_v1(&from_b).unwrap());
        assert_eq!(body(&a), vec![p("first, edited"), p("last, typed")]);
    }

    fn merge(doc: &Doc, base: &[Json], nodes: &[Json]) {
        let r = root(doc);
        merge_body(&mut doc.transact_mut(), &r, base, nodes);
    }

    #[test]
    fn merging_a_stale_body_keeps_what_the_writer_did_not_touch() {
        let base = vec![p("a"), p("b"), p("c")];
        let doc = doc_with(&[p("a"), p("b, by B"), p("c"), p("d, by B")]);
        merge(&doc, &base, &[p("new"), p("a, by A"), p("b"), p("c")]);
        assert_eq!(
            body(&doc),
            vec![p("new"), p("a, by A"), p("b, by B"), p("c"), p("d, by B")]
        );
        // The writer deletes a block nobody else changed.
        let now = body(&doc);
        merge(
            &doc,
            &now,
            &[p("new"), p("a, by A"), p("b, by B"), p("d, by B")],
        );
        assert_eq!(
            body(&doc),
            vec![p("new"), p("a, by A"), p("b, by B"), p("d, by B")]
        );
    }

    #[test]
    fn merging_lets_the_writer_win_on_the_same_block_and_keeps_both_insertions() {
        let base = vec![p("a"), p("z")];
        let doc = doc_with(&[p("a, by B"), p("B's"), p("z")]);
        merge(&doc, &base, &[p("a, by A"), p("A's"), p("z")]);
        // Both changed "a" and inserted after it: one stretch, the
        // writer's version wins.
        assert_eq!(body(&doc), vec![p("a, by A"), p("A's"), p("z")]);
        let doc = doc_with(&[p("a"), p("B's"), p("z")]);
        merge(&doc, &base, &[p("a"), p("A's"), p("z")]);
        assert_eq!(body(&doc), vec![p("a"), p("B's"), p("A's"), p("z")]);
    }

    #[test]
    fn merging_edits_in_two_cells_of_one_table_keeps_both() {
        let cell = |t: &str| json!({ "type": "td", "children": [p(t)] });
        let table = |a: &str, b: &str| json!({ "type": "table", "children": [{ "type": "tr", "children": [cell(a), cell(b)] }] });
        let base = vec![table("a", "b")];
        let doc = doc_with(&[table("a", "b, by B")]);
        merge(&doc, &base, &[table("a, by A", "b")]);
        assert_eq!(body(&doc), vec![table("a, by A", "b, by B")]);
    }

    #[test]
    fn patching_an_insertion_leaves_the_neighbours_in_place() {
        // A paragraph inserted before an edited one: the untouched
        // blocks are aligned, not replaced.
        let a = doc_with(&[p("one"), p("two"), p("three")]);
        let b = new_doc(None);
        b.transact_mut().apply_update(
            Update::decode_v1(
                &a.transact()
                    .encode_state_as_update_v1(&StateVector::default()),
            )
            .unwrap(),
        );
        patch(&a, &[p("zero"), p("one"), p("two"), p("three, edited")]);
        patch(&b, &[p("one"), p("two, typed"), p("three")]);
        let from_b = b
            .transact()
            .encode_state_as_update_v1(&a.transact().state_vector());
        a.transact_mut()
            .apply_update(Update::decode_v1(&from_b).unwrap());
        assert_eq!(
            body(&a),
            vec![p("zero"), p("one"), p("two, typed"), p("three, edited")]
        );
    }

    #[test]
    fn patching_changes_element_properties_and_structure() {
        let doc = doc_with(&[p("a"), p("b")]);
        let target = vec![
            json!({ "type": "h2", "children": [{ "text": "a" }] }),
            json!({ "type": "ul", "children": [{ "type": "li", "children": [{ "text": "x" }] }] }),
            p("b"),
        ];
        patch(&doc, &target);
        assert_eq!(body(&doc), target);
        patch(&doc, &[]);
        assert_eq!(body(&doc), empty_value());
    }
}
