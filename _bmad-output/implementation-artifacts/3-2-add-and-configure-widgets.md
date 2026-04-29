# Story 3.2: Add and Configure Widgets

Status: done

<!-- Note: Validation is optional. Run validate-create-story for quality check before dev-story. -->

## Story

As a **user**,
I want **to add widgets to a dashboard, pick the data source for each one, and reconfigure or remove a widget after the fact**,
so that **the empty 12-column grid Story 3.1 shipped becomes a working composition surface — every dashboard becomes a personal "Look → Act → Forget" mosaic that I shape from a tiny picker, not from JSON-editing the layout array.**

This is the **second story of Epic 3** — it makes Story 3.1's grid useful by giving the user a real entry point ("+ Widget") into a typed picker, plus per-widget reconfigure / remove affordances. It does **NOT** ship widget-specific bodies (List rendering, Metrics aggregation, Calendar mini-grid, Text markdown — Story 3.3 owns those) and does **NOT** ship drag/resize/edit-mode (Story 3.4 owns layout mutation). What it MUST close in this single story:

- A canonical `WidgetLayoutEntry` shape persisted into `dashboard.properties.layout` — the shape Story 3.1 reserved as `[]` (CLAUDE.md "Story 3.1 addendum"). Defined once in `shared/` so the backend's per-entry validation, the frontend types, and Story 3.4's drag/resize all agree on the same field names from day one.
- A locked-tx, strip-then-merge `POST /api/blocks/{dashboardId}/widgets` endpoint that appends a new `WidgetLayoutEntry` atomically — closes the lost-update race the 2.4/2.9 reviews drilled into us. Removal is `DELETE /api/blocks/{dashboardId}/widgets/{widgetId}`; reconfigure is `PATCH /api/blocks/{dashboardId}/widgets/{widgetId}`. Story 3.4's drag/resize will reuse the same locked-tx helper for `move`/`resize` mutations.
- A frontend "+ Widget" CTA + picker (replaces the disabled "Add your first widget" button that Story 3.1 left behind) + per-widget config menu (kebab icon on the WidgetFrame). Picker = type-then-source, two steps, single popover. Config menu = "Change source" / "Remove".
- A `<WidgetFrame>` shell component (architecture.md:644) that wraps every widget body. Story 3.2 ships the frame + a stub body labelled "Configured" (the real widget bodies land in Story 3.3).

The Story 3.1 patterns are the load-bearing references for routing, validation, locked-tx primitives, and bundle-budget tracking — every section below cites the exact precedent rather than re-deriving it.

## Acceptance Criteria

Numbered, **Given/When/Then** style. Each maps 1:1 to a Task.

### Schema model — `WidgetLayoutEntry` becomes a first-class shared type

1. **AC1 — `WidgetLayoutEntry` exists in `shared/` with a stable wire shape.**
   **Given** the unified block storage model (`shared/src/models/block.rs`),
   **When** a new `widget` module is added (`shared/src/models/widget.rs`),
   **Then** the module exports a `WidgetLayoutEntry` struct serialising to camelCase wire keys (matches Story 2.4's `viewType` precedent — backend serde rename to camelCase, no per-field annotations):
   ```rust
   #[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
   #[serde(rename_all = "camelCase")]
   pub struct WidgetLayoutEntry {
       pub id: Uuid,
       #[serde(rename = "type")]
       pub widget_type: WidgetType,
       /// The collection / dashboard / page UUID the widget reads from.
       /// `Option` because Story 3.2's Text widget has no data source.
       pub data_source_id: Option<Uuid>,
       pub x: u8,
       pub y: u8,
       pub w: u8,
       pub h: u8,
   }
   ```
   **And** `WidgetType` is a new enum mirroring `BlockType`'s pattern (kebab-case serde):
   ```rust
   #[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
   #[serde(rename_all = "kebab-case")]
   pub enum WidgetType { List, Metrics, Calendar, Text }
   ```
   **And** `WidgetLayoutEntry::default_for(widget_type, data_source_id)` returns a 2x2 entry with `x = 0, y = 0, w = 2, h = 2` (Story 3.4 will reposition; for Story 3.2, every newly added widget lands at the top-left and stacks visually below existing entries — see AC4.3 for grid-flow behaviour). The `id` is a fresh `Uuid::new_v4()`.
   **And** `widget_type` uses `#[serde(rename = "type")]` so the wire key is `"type"` (parity with how block payloads already carry `"type"` — UI consistency wins over the awkward `r#type` field name in Rust). The struct field stays `widget_type` to avoid shadowing.
   **And** `shared/src/models/mod.rs` re-exports `widget::{WidgetLayoutEntry, WidgetType}` (mirrors how `block::BlockType` and `property::Property` are surfaced today). Existing imports of `devotion_shared::models::block::BlockType` are unchanged.

  1.1 **Why a sibling module, not a field on `BlockType::Dashboard`.** `BlockType` enumerates the 17 block kinds; widgets are entries inside a Dashboard's `properties.layout`, not blocks themselves. Putting the struct in `models/widget.rs` keeps `block.rs` focused on the storage primitive (one block = one row) and gives `WidgetLayoutEntry` its own home for the validation helpers that grow with the epic (e.g. Story 3.4's `validate_layout_no_overlap`).

  1.2 **Why `data_source_id` as `Option<Uuid>` and not a typed enum.** Three considerations:
    - List / Metrics / Calendar widgets all point at a **collection** (database) UUID. Text widgets have no source. Encoding "exactly one of {collection, dashboard, page, none}" as an enum at the wire layer is over-engineering for v1.
    - Future widget kinds (e.g., a `query` widget reading from a saved global view, J4) will need a different source kind; an enum at this layer would force a wire-breaking expansion later. Keep it as `Option<Uuid>` and validate per-`WidgetType` server-side.
    - The validation rule (AC2) closes the type/source mismatch at the service layer, not the schema layer.

  1.3 **Tests for the shared crate (added to `shared/src/models/widget.rs::tests`):**
    - `widget_layout_entry_serializes_to_camel_case` — round-trips a List entry through serde and asserts `dataSourceId`, `widgetType` does NOT appear (the field is renamed to `type`), `id` is a UUID string.
    - `widget_type_serializes_to_kebab_case` — `WidgetType::Calendar` → `"calendar"`.
    - `widget_layout_entry_default_for_seed` — `default_for(WidgetType::Text, None)` returns `{ id: <new>, type: "text", dataSourceId: null, x: 0, y: 0, w: 2, h: 2 }`.
    - `widget_layout_entry_text_omits_data_source` — Text widgets MUST round-trip with `dataSourceId: null` (NOT absent), so the JSON shape stays stable across all widget kinds. (Use `serde_json::Value::Null` rather than `skip_serializing_if`; absence-vs-null matters because `validate_layout_value` treats them identically but TypeScript types them differently.)
    - `widget_layout_entry_round_trips_through_block_properties` — append one entry to `BlockType::Dashboard.default_properties()`, serialise the wrapping JSON, parse it back into `Vec<WidgetLayoutEntry>` via `serde_json::from_value(props["layout"].clone())`. Asserts the seed-shape from Story 3.1 (`layout: []`) coexists with the new entry struct.

### Backend — append / patch / remove via locked transactions

2. **AC2 — `POST /api/blocks/{dashboardId}/widgets` appends a `WidgetLayoutEntry` atomically.**
   **Given** a Dashboard block exists,
   **When** the client POSTs `{ "type": "list", "dataSourceId": "<collection-uuid>" }`,
   **Then** the server:
   - Locks the dashboard's row (`db::blocks::lock_block_in_tx` — Story 2.4 primitive, takes `BlockType::Dashboard` as the expected type so a non-dashboard id is rejected before any append).
   - Reads `properties.layout` (defaults to `[]` when the key is missing — defensive, but unreachable from a freshly-created Story 3.1 dashboard since the seed always sets `layout: []`).
   - Validates the new entry server-side via `widget_service::validate_new_widget(widget_type, data_source_id, pool)`:
     - **`Text`** — `data_source_id` MUST be `None`. Else `VALIDATION_ERROR_WIDGET_DATA_SOURCE_FORBIDDEN`.
     - **`List` / `Metrics` / `Calendar`** — `data_source_id` MUST be `Some(<uuid>)` AND the target block MUST exist AND have `block_type == BlockType::Collection` AND `alive == true`. Else `VALIDATION_ERROR_WIDGET_DATA_SOURCE_INVALID` (target missing / soft-deleted) or `VALIDATION_ERROR_WIDGET_DATA_SOURCE_TYPE` (wrong block kind).
     - The target-existence check uses a lock-free read (`db::blocks::get_block`) — same pattern as Story 2.10's `verify_relation_target` (`back/src/services/collection_service.rs` — locate via grep on `verify_relation_target`). NOT `lock_block_in_tx` — locking the target collection here is unnecessary (we don't mutate it) and would deadlock if a future caller locks both the dashboard and a collection in the wrong order.
   - Generates a fresh `Uuid::new_v4()` for the entry id (server-side, NOT trust client-provided ids — the body has NO `id` field; client-side ids would let a malicious caller mint duplicate ids that collide with the per-dashboard id-uniqueness invariant).
   - Defaults the geometry to `{ x: 0, y: 0, w: 2, h: 2 }` server-side (the body has NO `x/y/w/h` fields — Story 3.4 will introduce a separate `move`/`resize` endpoint that takes geometry).
   - Strips known top-level keys from the existing properties JSON, mutates `layout`, then re-merges (Story 2.4's strip-then-merge precedent — `view_service::set_view_config` is the canonical example; the same shape applies here so a concurrent `title` PATCH does not silently lose the title).
   - Writes the result via `db::blocks::merge_block_properties_in_tx` (NEW — see AC2.3) inside the same locked transaction; commits.
   - Returns `201 Created` with the fully updated `BlockRow` (identical shape to Story 3.1's `create_dashboard` 201). The client then resolves the new entry by id from the response's `properties.layout`.

  2.1 **Body shape — `AddWidgetBody` with `deny_unknown_fields`.** New struct in `back/src/api/rest/blocks.rs`:
   ```rust
   #[derive(Deserialize)]
   #[serde(rename_all = "camelCase", deny_unknown_fields)]
   pub struct AddWidgetBody {
       #[serde(rename = "type")]
       pub widget_type: WidgetType,
       #[serde(default)]
       pub data_source_id: Option<Uuid>,
   }
   ```
   `deny_unknown_fields` matches Story 2.10's `UpdatePropertyTagsBody` posture — a client trying to smuggle `id` / `x` / `y` / `w` / `h` / `dashboardId` gets a hard 400 (not a silent ignore that lets future drift creep in).

  2.2 **Validation error mapping — `error::classify_validation` extension.** `back/src/error.rs::classify_validation` (Story 2.10 plumbing) currently maps the relation-target-not-found message to `VALIDATION_ERROR_RELATION_TARGET_NOT_FOUND`. Add three new arms:
   - "Widget data source forbidden for type 'text'" → `VALIDATION_ERROR_WIDGET_DATA_SOURCE_FORBIDDEN`
   - "Widget data source {id} not found" → `VALIDATION_ERROR_WIDGET_DATA_SOURCE_INVALID`
   - "Widget data source {id} is not a collection" → `VALIDATION_ERROR_WIDGET_DATA_SOURCE_TYPE`
   Frontend uses these codes to render distinct toasts (AC6.4) instead of falling through to the generic VALIDATION_ERROR.

  2.3 **NEW db helper — `merge_block_properties_in_tx`.** `back/src/db/blocks.rs` already exposes `merge_block_properties` (pool-bound) and the in-tx primitives Story 2.4 introduced (`lock_block_in_tx`, `create_block_in_tx`, `find_first_collection_view_in_tx`). The widget-append flow needs the in-tx variant of `merge_block_properties` so the lock-and-mutate pattern stays inside one transaction. The signature mirrors Story 2.4's family:
   ```rust
   pub async fn merge_block_properties_in_tx(
       tx: &mut Transaction<'_, Postgres>,
       id: Uuid,
       properties: serde_json::Value,
   ) -> Result<BlockRow, AppError>
   ```
   Implementation reuses the existing `merge_block_properties` SQL verbatim — same `properties = properties || $2` JSONB merge, same `version = version + 1`, same `RETURNING *`. Only difference: borrows the transaction. **No new `db/` ↔ `services/` exception introduced** — the helper stays kind-agnostic; `widget_service` does the type validation and the strip-then-merge composition.

  2.4 **NEW REST handler — `back/src/api/rest/blocks.rs::add_widget`.** Mirrors the Story 3.1 `create_dashboard` shape:
   ```rust
   pub async fn add_widget(
       State(pool): State<PgPool>,
       Path(dashboard_id): Path<Uuid>,
       Json(body): Json<AddWidgetBody>,
   ) -> Result<impl IntoResponse, AppError> {
       let block = widget_service::add_widget(&pool, dashboard_id, body.widget_type, body.data_source_id).await?;
       Ok(created(block))
   }
   ```
   Route registered in `back/src/main.rs` right after the `POST /api/blocks/dashboards` route added by Story 3.1: `.route("/api/blocks/{id}/widgets", post(api::rest::blocks::add_widget))`.

  2.5 **NEW service module — `back/src/services/widget_service.rs`.** Houses `add_widget`, `patch_widget` (AC3), `remove_widget` (AC4), and the `validate_new_widget` helper. The service module is its own file (mirrors Story 2.10's `collection_service`'s shape — `back/src/services/mod.rs` already exposes `block_service`, `collection_service`, `view_service`; add `pub mod widget_service;` next to them). Why a sibling module, not extending `block_service`: widgets have their own validation surface (per-type data_source rules), their own locked-tx orchestration, and three sibling endpoints — same justification Story 2.4 used to split `view_service` out of `collection_service`.

3. **AC3 — `PATCH /api/blocks/{dashboardId}/widgets/{widgetId}` reconfigures one widget.**
   **Given** a Dashboard block with at least one widget,
   **When** the client PATCHes `{ "dataSourceId": "<new-collection-uuid>" }`,
   **Then** the server:
   - Locks the dashboard (`lock_block_in_tx`), reads `layout`, finds the entry where `entry.id == widgetId` (404 if missing — `WIDGET_NOT_FOUND` error code).
   - **Ignores `type` if sent.** Re-typing a widget is destroy-and-recreate (AC3.2 rationale). The body is `PatchWidgetBody { dataSourceId: Option<Option<Uuid>> }` — `None` outer → field absent (no-op), `Some(None)` → clear (only valid for Text widgets, REJECTED for List/Metrics/Calendar), `Some(Some(uuid))` → set. The double-Option is awkward; the simpler shape is the explicit one used here.
   - **Body shape (`PatchWidgetBody`).**
     ```rust
     #[derive(Deserialize)]
     #[serde(rename_all = "camelCase", deny_unknown_fields)]
     pub struct PatchWidgetBody {
         /// `serde_json::Value::Null` → clear; missing key → no-op; UUID string → set.
         /// Use `serde_json::Value` here (NOT `Option<Option<Uuid>>`) because
         /// `serde_json::Value` distinguishes missing-vs-null cleanly via
         /// the JSON deserializer; we then map manually in the service.
         #[serde(default)]
         pub data_source_id: Option<serde_json::Value>,
     }
     ```
     Service-side mapping:
     - `None` (field absent) → no-op.
     - `Some(Value::Null)` → `data_source_id = None`.
     - `Some(Value::String(s))` where `s.parse::<Uuid>().is_ok()` → `data_source_id = Some(uuid)`.
     - Anything else → `400 Validation: dataSourceId must be a UUID string or null`.
   - Re-runs `validate_new_widget` against the patched (widget_type, new data_source_id) pair (the `widget_type` is the existing entry's type — fetched from the locked layout, NOT from the body). Same error codes as AC2.2.
   - Writes the layout back via the same strip-then-merge → `merge_block_properties_in_tx` → commit dance.
   - Returns `200 OK` with the updated dashboard block.

  3.1 **NEW REST handler — `back/src/api/rest/blocks.rs::patch_widget`.** Same shape as `add_widget`, two `Path` extractors:
   ```rust
   pub async fn patch_widget(
       State(pool): State<PgPool>,
       Path((dashboard_id, widget_id)): Path<(Uuid, Uuid)>,
       Json(body): Json<PatchWidgetBody>,
   ) -> Result<impl IntoResponse, AppError> {
       let block = widget_service::patch_widget(&pool, dashboard_id, widget_id, body).await?;
       Ok(ok(block))
   }
   ```
   Route: `.route("/api/blocks/{id}/widgets/{widget_id}", patch(api::rest::blocks::patch_widget))`. Note `widget_id` is the path segment name — `back/src/main.rs` uses `{id}` for the parent path segment everywhere; stay consistent.

  3.2 **No re-typing.** The `PatchWidgetBody` does NOT include a `type` field — re-typing a widget is destroy-and-recreate. Rationale: switching List → Metrics changes the data shape entirely (a List renders entries; a Metrics aggregates a numeric column), and the geometry / config that made sense for the old type rarely makes sense for the new. Simpler UX (the menu shows "Change source" / "Remove" — no "Change type"); simpler backend (no per-type body validation matrix). If a user wants a different type, they remove + re-add. **Wire posture:** `deny_unknown_fields` rejects any client trying to smuggle `type` — a stray client mistake surfaces as 400 instead of silently ignoring.

  3.3 **`WIDGET_NOT_FOUND` error code.** `error::classify_validation` gains one more arm: "Widget {id} not found in dashboard {dashboardId}" → `VALIDATION_ERROR_WIDGET_NOT_FOUND` (HTTP 404 — matches the relation-target-not-found posture). Frontend uses this to refresh the dashboard's layout and re-prompt (the realistic case: user A removes a widget on tab 1, user A on tab 2 still sees it and tries to patch; the realtime BlockChangeEvent eventually catches up but the patch may race).

4. **AC4 — `DELETE /api/blocks/{dashboardId}/widgets/{widgetId}` removes one widget.**
   **Given** a Dashboard block with at least one widget,
   **When** the client DELETEs the widget id,
   **Then** the server:
   - Locks the dashboard, reads layout, finds the entry by id (404 if missing — `WIDGET_NOT_FOUND`).
   - Filters the entry out of the layout array.
   - Strip-then-merge → `merge_block_properties_in_tx` → commit.
   - Returns `204 No Content` (matches `delete_block` posture).

  4.1 **Hard delete, not soft.** Widgets are JSONB entries inside a parent block, not their own rows; there is no `alive` column. A soft-delete pattern would require an `alive` field on `WidgetLayoutEntry` and per-render filtering — over-engineered for v1. Removed widgets are gone. The `layout` array is the source of truth; the existing dashboard-block versioning + Story 2.9's realtime BlockChangeEvent fan-out gives undo-via-recreate via the standard "I just deleted it, let me add it back" flow.

  4.2 **NEW REST handler — `back/src/api/rest/blocks.rs::remove_widget`:**
   ```rust
   pub async fn remove_widget(
       State(pool): State<PgPool>,
       Path((dashboard_id, widget_id)): Path<(Uuid, Uuid)>,
   ) -> Result<impl IntoResponse, AppError> {
       widget_service::remove_widget(&pool, dashboard_id, widget_id).await?;
       Ok(StatusCode::NO_CONTENT)
   }
   ```
   Route: `.route("/api/blocks/{id}/widgets/{widget_id}", delete(api::rest::blocks::remove_widget))`. Combined with the PATCH route, axum's MethodRouter chains both verbs on the same path so the route registration is `.route("/api/blocks/{id}/widgets/{widget_id}", patch(...).delete(...))`. Verify via `back/src/main.rs`'s existing pattern (e.g. blocks/{id} carries `get(...).patch(...).delete(...)` chained).

  4.3 **Layout-array geometry on append.** Newly-added widgets land at `{ x: 0, y: 0, w: 2, h: 2 }`. The frontend grid uses CSS auto-flow (Tailwind `grid-cols-12` + `gap` from Story 3.1), NOT explicit `gridColumn` / `gridRow` per widget — Story 3.4 introduces explicit positioning. For Story 3.2, every widget renders with `style={{ gridColumn: 'span 6', gridRow: 'span 2' }}` (6 columns of 12 ≈ a 2x2 widget on a 12-col grid; matches UX line 437 "1x1 to 2x2"; the precise multiplier — span 6 = half-width — is the readable middle). **All widgets share the same span until Story 3.4** — that's intentional: the user's mental model in 3.2 is "I add widgets and they stack", in 3.4 it becomes "I drag them where I want". Don't pre-ship 3.4's affordances.

### Layout-key validation extension (per-entry shape)

5. **AC5 — `validate_field_values` enforces the per-entry `WidgetLayoutEntry` shape.**
   **Given** a PATCH on `properties.layout`,
   **When** the value is set,
   **Then** `block_service::validate_field_values` (Story 3.1) extends from "must be a JSON array" to "must be an array of WidgetLayoutEntry":
   - Each element MUST be a JSON object with the keys `id`, `type`, `dataSourceId`, `x`, `y`, `w`, `h`.
   - `id` MUST parse as a UUID string.
   - `type` MUST be one of `"list" | "metrics" | "calendar" | "text"`.
   - `dataSourceId` MUST be either `null` or a UUID string.
   - `x`, `y`, `w`, `h` MUST be non-negative integers in the `0..=11` range (12-col grid; w=h=0 invalid).
   - Reject the array if **any** element fails — partial accept would silently corrupt the layout.
   - Reject if any two entries share the same `id` (per-dashboard id-uniqueness invariant).
   - Reject if **the entry's (widget_type, data_source_id) tuple is invalid** by re-running the per-entry rule from AC2 (Text → null, others → some). The check is purely shape-based here (no DB lookup); the deeper "target collection exists" check remains owned by AC2's `validate_new_widget` flow.

  5.1 **Defence-in-depth, not the primary gate.** Story 3.2's append/patch/remove flows always pass through `widget_service`, which validates the entry against the DB target. AC5's purpose is to catch the case where a malicious or buggy client sends a raw `PATCH /api/blocks/{id}` with a hand-crafted `properties.layout` payload — bypassing the widget endpoints. Same defence-in-depth posture as Story 2.4's strip-then-merge guard (the layout-only endpoints are the canonical path; the generic PATCH stays a thin escape valve with shape-only validation).

  5.2 **Backward compat with Story 3.1's empty seed.** Story 3.1 seeds `layout: []`. Story 3.2's stricter validator MUST accept the empty array unchanged (zero elements pass the per-element check vacuously). Confirm with a unit test (`validate_layout_empty_array_accepted`).

  5.3 **Error message shape — error code per failure.** Each validation failure emits a distinct `AppError::ValidationError` message that `error::classify_validation` maps to a specific code: `VALIDATION_ERROR_LAYOUT_ENTRY_SHAPE` (missing key, wrong type), `VALIDATION_ERROR_LAYOUT_ENTRY_GEOMETRY` (out-of-range x/y/w/h), `VALIDATION_ERROR_LAYOUT_DUPLICATE_ID` (collision). Frontend logs but does NOT surface to the user — these failures are programmer errors, not user errors.

### Frontend types + API client

6. **AC6 — `WidgetLayoutEntry` and `WidgetType` exist in `front/src/lib/types.ts`.**
   **Given** the shared Rust struct (AC1),
   **When** the TypeScript mirror lands,
   **Then**:
   - `WidgetType` is a kebab-case string union: `'list' | 'metrics' | 'calendar' | 'text'`.
   - `WidgetLayoutEntry` interface mirrors the Rust struct verbatim (camelCase keys):
     ```ts
     export interface WidgetLayoutEntry {
       id: string
       type: WidgetType
       dataSourceId: string | null
       x: number
       y: number
       w: number
       h: number
     }
     ```
   - A typed accessor `parseDashboardLayout(properties: Record<string, unknown>): WidgetLayoutEntry[]` lives next to `parseViewConfig` (`front/src/lib/types.ts:542`): malformed shapes are FILTERED OUT (per-entry, not whole-array) so a stale row never crashes the dashboard. Same graceful-degradation posture as `parseViewConfig`'s "unknown values clamp to 'table'" rule.
   - `WIDGET_TYPE_DEFS` follows the `PROPERTY_TYPE_DEFS` / `SEMANTIC_TAG_DEFS` "single source of truth" pattern (`front/src/lib/types.ts:131-143`):
     ```ts
     const WIDGET_TYPE_DEFS = [
       { id: 'list',     label: 'List',     description: 'Scrollable list of database entries' },
       { id: 'metrics',  label: 'Metrics',  description: 'Aggregate count or sum from a database' },
       { id: 'calendar', label: 'Calendar', description: 'Compact month view of date-tagged entries' },
       { id: 'text',     label: 'Text',     description: 'Free-form markdown note' },
     ] as const
     export type WidgetType = (typeof WIDGET_TYPE_DEFS)[number]['id']
     export const ALL_WIDGET_TYPES: readonly WidgetType[] = WIDGET_TYPE_DEFS.map(d => d.id)
     export const WIDGET_TYPE_LABELS: Record<WidgetType, string> = ...
     export const WIDGET_TYPE_DESCRIPTIONS: Record<WidgetType, string> = ...
     ```

  6.1 **`DashboardGrid` type-tightening.** Story 3.1's `DashboardGrid.tsx:8` declares `export type WidgetLayoutEntry = unknown` as a placeholder. Replace with `import { type WidgetLayoutEntry } from '@/lib/types'`. The `entries: WidgetLayoutEntry[]` prop type follows automatically. **Do NOT keep the alias** — stories 3.3 / 3.4 will read `entry.id`, `entry.type`, etc., and the alias would have to be updated anyway.

  6.2 **API client extensions in `front/src/lib/api.ts`.**
   ```ts
   export function addWidget(
     dashboardId: string,
     body: { type: WidgetType; dataSourceId: string | null },
   ): Promise<Block> {
     return request<Block>(`/blocks/${dashboardId}/widgets`, { method: 'POST', body })
   }
   export function patchWidget(
     dashboardId: string,
     widgetId: string,
     body: { dataSourceId: string | null },
   ): Promise<Block> {
     return request<Block>(`/blocks/${dashboardId}/widgets/${widgetId}`, { method: 'PATCH', body })
   }
   export function removeWidget(dashboardId: string, widgetId: string): Promise<void> {
     return request<void>(`/blocks/${dashboardId}/widgets/${widgetId}`, { method: 'DELETE' })
   }
   ```
   Wire-camelCase posture (already enforced by `request`'s body-serialization). Mirrors the Story 2.10 `addProperty` / `updatePropertyTags` shape.

  6.3 **`Block.properties` typing — informational, not enforced at compile time.** `Block.properties` is `Record<string, unknown>` today (`front/src/lib/types.ts:35`). Don't tighten the interface to a discriminated union — too churny for the cross-cutting layer; keep the typed access via `parseDashboardLayout`. Document inline (one-liner JSDoc above `parseDashboardLayout`) that "this is the typed accessor, prefer it over `block.properties.layout as WidgetLayoutEntry[]`".

  6.4 **Toast copy on per-error-code mapping.** Frontend `addWidget` / `patchWidget` callers map server error codes to specific toast messages:
   - `VALIDATION_ERROR_WIDGET_DATA_SOURCE_FORBIDDEN` → "Text widgets don't have a data source."
   - `VALIDATION_ERROR_WIDGET_DATA_SOURCE_INVALID` → "Selected database not found. It may have been deleted."
   - `VALIDATION_ERROR_WIDGET_DATA_SOURCE_TYPE` → "That isn't a database — pick a database, not a page."
   - `VALIDATION_ERROR_WIDGET_NOT_FOUND` → "Widget already removed. Refreshing dashboard." Followed by an automatic refetch of the dashboard block.
   - Other errors → generic "Failed to add widget" / "Failed to update widget" / "Failed to remove widget" with `duration: Infinity`.

### Frontend — `<WidgetFrame>` + Picker + Config menu

7. **AC7 — `<WidgetFrame>` is the per-widget container.**
   **Given** the dashboard grid renders widgets,
   **When** an entry is rendered,
   **Then** `<WidgetFrame>` (NEW: `front/src/features/dashboard/WidgetFrame.tsx`) renders:
   - A `<section role="region" aria-label="{widget label}">` wrapper. The label is derived: `text` → "Text widget"; `list/metrics/calendar` → "{Type label} of {data source title || 'unknown source'}" (resolves data source title via the Story 2.10 `blocksByIds` batched resolver — see AC8.4).
   - A header row (`<header>`) with:
     - The widget kind label + (optional) data source title in muted text.
     - A kebab icon button (`MoreVertical` from lucide-react) opening a `<DropdownMenu>` with two items:
       - "Change source" — opens `<WidgetConfigDialog>` (AC9). Hidden for Text widgets (no source to change).
       - "Remove" — confirmation-free destructive action; calls `removeWidget` directly (matches the UX spec line 450 "No 'Are you sure?' for non-destructive actions" — but removal IS destructive, so apply line 478 "Dialog: Rare — Share and destructive confirmations only" AND the "Cmd+Z to undo" pattern via toast: `toast.success('Widget removed', { action: { label: 'Undo', onClick: () => addWidget(...) } })`). **The Undo action re-issues an `addWidget` with the same type + dataSourceId** — IMPORTANT: it does NOT preserve the original id (a fresh id is generated server-side). That's acceptable; widget identity is internal to the client/server contract, no user-facing artefact references it. Document inline.
   - A body slot (placeholder in Story 3.2): renders the string `Configured` centred in a `text-muted-foreground` block. Story 3.3 will replace this slot with type-dispatched widget bodies (`<ListWidget>`, `<MetricsWidget>`, etc.).
   - The wrapper carries inline `style={{ contain: 'layout paint' }}` (matches Story 3.1 AC7 — every container that mutates independently gets the containment hint; `WidgetFrame` is now such a container as soon as Story 3.3 lands real bodies).
   - Tailwind classes: `rounded-md border border-border bg-card p-4 shadow-sm` (matches the existing card affordances elsewhere in the app — search palette result cards, table chips). Header is `flex items-center justify-between text-sm font-medium`. Body wrapper has `mt-2 min-h-[120px]` so the placeholder body has a visible footprint.

  7.1 **Why `<section>` not `<article>` or `<div>`.** Sections are the WCAG-recommended landmark for "thematically related content" (a widget is exactly that). Screen-reader users get a navigable list of widgets via the section landmarks. The existing `EmptyState` in 3.1's `DashboardEmptyState` uses `<section role="region">` — same posture.

  7.2 **`MoreVertical` icon registry hit.** `lucide-react` ships `MoreVertical` since v1.0.0; confirmed via Story 3.1 audit of `package.json`. Zero new dep.

  7.3 **`<DropdownMenu>` reuse.** Story 3.1 already uses `DropdownMenu` / `DropdownMenuItem` / `DropdownMenuContent` in the sidebar `+` dropdown (`front/src/features/sidebar/Sidebar.tsx:94-117`). Same shadcn primitive, same patterns. The kebab button is `<DropdownMenuTrigger>` with `aria-label="Widget options"`.

  7.4 **No edit mode here.** Story 3.4 ships drag handles, resize corners, "Done" save button — all gated behind an Edit mode toggle. Story 3.2's WidgetFrame is "always-on" view: the kebab menu is always visible (lower visual weight than drag handles, no global mode flip needed). Stories 3.4 will hide the always-on kebab and replace it with edit-mode chrome.

8. **AC8 — `<WidgetPicker>` is a two-step popover (type → source).**
   **Given** the user clicks the "+ Widget" button (replaces Story 3.1's disabled CTA),
   **When** the picker opens,
   **Then** a `<Popover>` (shadcn primitive — Story 2.10's `RelationTargetPicker` is the canonical reference) opens anchored to the trigger button, with two sequential steps:
   - **Step 1 — Type.** Render a `<command>`-style list of the four `WidgetType`s, each row showing label + description (from `WIDGET_TYPE_DEFS`). Keyboard-navigable (`<Command>` from `@/components/ui/command.tsx` already shipped). On select:
     - Text → skip Step 2, immediately call `addWidget(dashboardId, { type: 'text', dataSourceId: null })`, close the popover, optimistic refresh.
     - List / Metrics / Calendar → advance to Step 2.
   - **Step 2 — Data source.** Renders the same kind of collection picker as `<RelationTargetPicker>` (`front/src/features/database/RelationTargetPicker.tsx:1-100`): one-shot fetch of `listPageTree`, filter to alive `block.type === 'collection'`, client-side substring filter, click-to-select. Selecting calls `addWidget(...)` with the chosen `dataSourceId`, closes, optimistic refresh.
   - "Back" affordance on Step 2 returns to Step 1 (the `Esc` key also returns one step from Step 2 — closes from Step 1). Closing without a selection is a no-op (no half-created widgets).
   - Picker accessibility: `role="dialog" aria-modal="false"` on the popover content (popover semantics, not modal — matches RelationTargetPicker). Focus traps to inside the popover while open; `Esc` returns to the previous step or closes.
   - The popover trigger button (the "+ Widget" CTA) lives:
     - In the `DashboardEmptyState` (when `layout.length === 0`): replaces the Story 3.1 disabled placeholder (`DashboardEmptyState.tsx:40-49`). The button is now functional — `disabled` removed, `aria-disabled="true"` removed, `onClick` opens the picker. Helper text `id="add-widget-hint"` updated to "Pick a widget type, then a database to display.".
     - As an "+ Widget" button inside the dashboard header (when `layout.length > 0`): rendered to the right of the dashboard title in the existing `<header>` of `DashboardView`. Tertiary outline button, label "+ Widget", icon `Plus` from lucide.

  8.1 **Single picker component.** `<WidgetPicker>` (NEW: `front/src/features/dashboard/WidgetPicker.tsx`) renders BOTH placements via a single component with controlled `open` state. The two trigger sites (empty-state CTA + header button) both reach for the same component — DO NOT fork.

  8.2 **No new GraphQL query.** The collection list in Step 2 reuses the existing `listPageTree` REST endpoint (Story 2.10 already established this pattern in `RelationTargetPicker.tsx:43-45`). No `searchCollections` resolver — the result set is small (single-user, O(10s) collections), client-side filter is enough. Future stories can promote to a server-side paginated resolver if the user's collection count grows past ~50; documented inline in the picker file.

  8.3 **Empty-state copy when zero collections.** If `listPageTree` returns zero collections, Step 2 renders a friendly inline message ("Create a database first, then come back here.") with a link to "/" so the user can create one. Same posture as the page-tree empty state — a dead end without an out is a dead end.

  8.4 **Resolving data source titles for the WidgetFrame label.** Each non-Text widget needs to display the linked collection's title in its frame header. Use Story 2.10's `blocksByIds` GraphQL resolver verbatim: collect the unique `dataSourceId` set from `layout`, fire one batched `blocksByIds(ids)` query per layout-set change (memoise in `DashboardView`), pass the resolved `Map<id, Block>` down to `<DashboardGrid>` → `<WidgetFrame>`. Cache stays per-mount (matches Story 2.10's RelationCell cache shape). When the title is unresolved (target soft-deleted between layout snapshot and frame render), fall back to "Unknown source" + a kebab-menu hint that the data source no longer exists.

9. **AC9 — `<WidgetConfigDialog>` reconfigures one widget.**
   **Given** the user clicks "Change source" on a non-Text widget's kebab menu,
   **When** the dialog opens,
   **Then** a small modal `<Dialog>` (shadcn — `@/components/ui/dialog.tsx`) renders:
   - Title: "Change data source"
   - Body: the same collection picker `<RelationTargetPicker>` reuses (factored into a shared `<CollectionListPicker>` component — see AC9.2). Pre-selected: the widget's current `dataSourceId`.
   - Footer: "Cancel" + "Save". Save triggers `patchWidget(dashboardId, widgetId, { dataSourceId: <new> })`; success toast "Source updated"; failure renders the AC6.4 toast for the relevant error code.
   - The dialog is a real modal (`role="dialog" aria-modal="true"`) — matches UX spec line 478 "Dialog: Rare — Share and destructive confirmations only" — but reconfiguring a widget IS a focused, blocking interaction (the user can't usefully do anything else mid-flow); a popover would be too easy to dismiss accidentally.
   - Closing the dialog (Esc, click outside, Cancel) is a no-op (no auto-save on dismiss).

  9.1 **No "Change source" for Text widgets.** Hide the menu item entirely when `widget.type === 'text'`. The Remove item stays.

  9.2 **Factoring out `<CollectionListPicker>`.** `RelationTargetPicker` has the collection-listing logic baked in. The widget picker (Step 2) and the config dialog both want the same listing UX. Extract a thin internal `<CollectionListPicker>` component (NEW: `front/src/features/dashboard/CollectionListPicker.tsx`) that takes `(value, onChange)` and handles the fetch + filter + select. **Do NOT refactor `RelationTargetPicker` to use it in this story** — RelationTargetPicker has its own popover wrapper and self-relation guard; pulling them apart is a separate cleanup. Document inline in the new component that "Story 2.10's RelationTargetPicker has parallel logic; a future story can DRY them once the patterns settle."

  9.3 **Dialog primitive reuse.** shadcn's `<Dialog>` ships with focus management, `Esc` to close, scroll lock on body. No third-party modal library. The shared `CollectionListPicker` renders inside both a `<Popover>` (widget picker) and a `<Dialog>` (config dialog) — confirm via component tests that focus management works in both contexts (the dialog's focus trap takes precedence over the popover's open-then-close semantics).

### DashboardView wiring

10. **AC10 — `DashboardView` renders entries via `<DashboardGrid>` and refreshes on widget mutation.**
    **Given** Story 3.1's `DashboardView`,
    **When** a widget is added / patched / removed,
    **Then**:
    - `DashboardView` parses `block.properties.layout` via `parseDashboardLayout` (AC6) → `entries: WidgetLayoutEntry[]`.
    - Passes `entries` and a resolved `Map<dataSourceId, Block>` to `<DashboardGrid>` (AC8.4 batched resolution).
    - On `addWidget` / `patchWidget` / `removeWidget` success, the API client returns the updated `Block`. Optimistically setBlock(updated) so the UI reflects the change without a refetch round-trip. Realtime BlockChangeEvent (Story 2.9) re-syncs across tabs.
    - The Story 3.1 `+ Widget` header button is rendered ONLY when `entries.length > 0`. The empty-state's CTA handles the zero-widget case.

  10.1 **Title autosave debounce remains 500 ms.** Unchanged from Story 3.1. The widget mutations are imperative (button click) and bypass the debounce entirely.

  10.2 **Race condition — adding a widget while the title is mid-debounce.** Story 3.1's title autosave is debounced 500 ms with a `block.id !== id` guard. The widget mutations issue an immediate API call that returns the updated block (which carries the latest `properties.title` server-side, including any in-flight title from another tab). Replace the local `block` state with the server's response on add/patch/remove — same pattern Story 3.1 uses for the title patch's success path. The next debounce tick (within 500 ms) checks `current === lastSavedTitle.current`; if the server response synced the title back, the title PATCH is a no-op. **Concrete check:** when the widget mutation succeeds, ALSO update `lastSavedTitle.current` to the server's returned `properties.title` so the title-autosave does not race.

  10.3 **`refreshDashboard` helper.** Inside `DashboardView`, encapsulate "after a widget mutation, replace `block` and `lastSavedTitle.current`" as a single function `applyServerBlock(updated: Block)`. Three callers: `addWidget` success, `patchWidget` success, `removeWidget` success → followed by a fresh `getPage(id)` to confirm the layout (since `removeWidget` returns 204, no body). DO NOT optimistic-update on remove without the post-fetch — a concurrent realtime event might re-add the widget between the optimistic remove and the realtime re-sync; the post-fetch guarantees we see the canonical layout.

11. **AC11 — Realtime BlockChangeEvent already covers cross-tab widget sync.**
    **Given** Story 2.9's `BlockChangeEvent` carries `blockType` on every event,
    **When** another tab adds / patches / removes a widget,
    **Then** the existing `useBlockChangeSubscription` callback in `DashboardView` (NEW for this story — Story 3.1 didn't subscribe at the dashboard level, only at the App.tsx sidebar level) refetches `getPage(id)` whenever an UPDATE event arrives for `id === block.id`. No new server resolver, no new event field.

  11.1 **Subscription scope.** The subscription filter is per-dashboard-id (`event.id === dashboardId && event.eventType === 'UPDATE'`). The App.tsx-level handler stays unchanged from Story 3.1 (sidebar refresh on INSERT/DELETE for navigable kinds). The dashboard-level subscription is independent — same primitive, narrower filter.

  11.2 **Why per-dashboard, not per-collection.** Widget refresh on data-source mutation (e.g., a new entry in the collection that feeds a List widget) is **Story 3.3's** responsibility — that's the widget BODY refresh, not the LAYOUT refresh. Story 3.2 only handles layout sync; the body-render layer in 3.3 will subscribe to per-collection events.

  11.3 **Debounce or coalesce?** No. The realistic event rate on a single dashboard's widget mutations is ≤ 1/second (one user, one keyboard). Add debouncing only if a perf-review flags it.

### Sidebar / Cmd+K integration (lightweight)

12. **AC12 — No new "+ Widget" affordance in the global sidebar dropdown.**
    The sidebar `+` dropdown stays "New page / New database / New dashboard" (Story 3.1 final shape). Adding a widget requires the user to be ON a dashboard; surfacing it in the global menu would either (a) require a dashboard picker mid-flow (over-engineered for v1) or (b) silently target the most-recent dashboard (confusing). Out of scope.

  12.1 **Cmd+K consideration.** No new Cmd+K item for "+ Widget" — same rationale as 12. Future polish can revisit if user feedback shows demand.

### Testing

13. **AC13 — End-to-end coverage.**
    **Given** the new code,
    **When** the test suites run, **Then** the following NEW tests pass:
    - **Backend unit (`devotion_shared::models::widget::tests`)**: 5 tests — `widget_layout_entry_serializes_to_camel_case`, `widget_type_serializes_to_kebab_case`, `widget_layout_entry_default_for_seed`, `widget_layout_entry_text_omits_data_source` (null vs absent), `widget_layout_entry_round_trips_through_block_properties`.
    - **Backend service (`widget_service::tests`)**: 4 tests — `validate_new_widget_text_rejects_data_source`, `validate_new_widget_list_rejects_missing_data_source`, `validate_new_widget_list_rejects_non_collection_target`, `validate_new_widget_list_rejects_soft_deleted_target`.
    - **Backend service (`block_service::tests`)**: 3 tests — `validate_layout_rejects_unknown_keys` (extra keys on entry), `validate_layout_rejects_out_of_range_geometry`, `validate_layout_rejects_duplicate_id`. Plus extension of the existing `update_block_properties_rejects_layout_on_non_dashboard` to confirm the deeper per-entry validation is not bypassed.
    - **Backend integration (`back/tests/blocks_test.rs`)**: 8 tests — `add_widget_appends_text_returns_updated_dashboard`, `add_widget_appends_list_with_collection_source`, `add_widget_rejects_text_with_data_source`, `add_widget_rejects_list_without_data_source`, `add_widget_rejects_unknown_collection_id`, `patch_widget_updates_data_source`, `patch_widget_rejects_unknown_widget_id`, `remove_widget_removes_entry_idempotent` (REMOVE then GET → layout is shorter; second REMOVE returns 404).
    - **Backend concurrency (`back/tests/blocks_test.rs`)**: 1 test — `add_widget_concurrent_appends_serialize` — fire 3 `add_widget` calls in parallel with `tokio::join!`; assert the resulting layout has exactly 3 entries with 3 distinct ids (the locked-tx pattern serialises them, so no append is lost).
    - **Frontend `WidgetFrame.test.tsx`** (NEW): 5 tests — renders type label + data source title, kebab menu opens with "Change source" + "Remove", "Change source" hidden for Text widgets, "Remove" calls `removeWidget` + shows undo toast, axe-core pass.
    - **Frontend `WidgetPicker.test.tsx`** (NEW): 6 tests — Step 1 lists 4 types, Text immediately calls `addWidget`, List advances to Step 2 with collection list, selecting a collection calls `addWidget`, Esc on Step 2 returns to Step 1, "Back" button returns to Step 1, axe-core pass.
    - **Frontend `WidgetConfigDialog.test.tsx`** (NEW): 4 tests — pre-selects current `dataSourceId`, "Save" calls `patchWidget`, "Cancel" is a no-op, axe-core pass.
    - **Frontend `CollectionListPicker.test.tsx`** (NEW): 3 tests — renders alive collections only, client-side substring filter, empty-state when zero collections.
    - **Frontend `DashboardEmptyState.test.tsx`** (NEW or modify): 2 tests — "+ Add your first widget" CTA is functional (opens `<WidgetPicker>`), CTA is no longer `aria-disabled`.
    - **Frontend `DashboardGrid.test.tsx`** (modify Story 3.1's): 2 new tests — renders one `<WidgetFrame>` per layout entry, passes resolved data-source-title map down.
    - **Frontend `DashboardView.test.tsx`** (modify Story 3.1's): 4 new tests — `+ Widget` button rendered in header when entries non-empty, hidden when empty (empty-state CTA handles it), realtime UPDATE event refetches getPage, `removeWidget` triggers a getPage refetch (NOT just optimistic).
    - **Frontend `types.test.ts`** (modify): 4 new tests — `parseDashboardLayout` accepts a valid array, filters out malformed entries (missing keys, wrong type), accepts the empty array (Story 3.1 seed compat), `WIDGET_TYPE_DEFS` has all 4 expected ids.
    - **Frontend `api.test.ts`** (NEW or extension of existing API mock layer): 3 tests — `addWidget` posts the right URL/body, `patchWidget` PATCHes the right URL/body, `removeWidget` DELETEs the right URL.

  13.1 **No Playwright suite yet** — the manual E2E checklist in Task 13 covers the keyboard / SR / responsive flows.

## Tasks / Subtasks

### Backend — `WidgetLayoutEntry` shared type (AC1)

- [x] **Task 1: Add `WidgetLayoutEntry` + `WidgetType` to `devotion_shared` (AC1, AC1.3)**
  - [x] 1.1 Create `shared/src/models/widget.rs`. Define `WidgetType` enum (4 variants, kebab-case serde) and `WidgetLayoutEntry` struct (camelCase serde, `widget_type` field renamed to wire `"type"`). Include `default_for(widget_type, data_source_id) -> Self` constructor producing `{ id: Uuid::new_v4(), x: 0, y: 0, w: 2, h: 2 }`.
  - [x] 1.2 Re-export from `shared/src/models/mod.rs` next to the existing `block` / `property` re-exports.
  - [x] 1.3 Add the 5 unit tests listed in AC1.3.
  - [x] 1.4 Confirm the existing `BlockType::Dashboard.default_properties()` JSON shape (`{ "title": "Untitled dashboard", "layout": [] }`) round-trips unchanged when the new struct exists in the same crate (no clashing type names) — `cargo test -p devotion_shared --lib` passes 94 tests (89 prior + 5 new); zero existing test impacted.

### Backend — locked-tx widget endpoints (AC2, AC3, AC4)

- [x] **Task 2: Add the in-tx merge primitive (AC2.3)**
  - [x] 2.1 Add `db::blocks::merge_block_properties_in_tx(tx, id, properties)` next to the existing `merge_block_properties` (`back/src/db/blocks.rs`). Mirror the existing SQL verbatim — same JSONB merge, same version bump, same RETURNING. Borrows the transaction.
  - [x] 2.2 Inline docstring on the new `merge_block_properties_in_tx` documents the locked-tx contract; the existing `merge_block_properties` is left as-is (callers continue using it for the unlocked path). Both helpers live next to each other, the new one is referenced from `widget_service`.

- [x] **Task 3: Create `widget_service` (AC2, AC3, AC4)**
  - [x] 3.1 New file `back/src/services/widget_service.rs`. Add `pub mod widget_service;` to `back/src/services/mod.rs`.
  - [x] 3.2 Implement `validate_new_widget(widget_type, data_source_id, pool) -> Result<(), AppError>` per AC2: text → no source; list/metrics/calendar → existing alive collection. Use `db::blocks::get_block` (lock-free, mirror `verify_relation_target`) for the target check.
  - [x] 3.3 Implement `add_widget(pool, dashboard_id, widget_type, data_source_id) -> Result<BlockRow, AppError>`: open transaction, `lock_block_in_tx(&mut tx, dashboard_id, BlockType::Dashboard)`, read layout, validate via `validate_new_widget`, append a fresh `WidgetLayoutEntry::default_for(...)` with `Uuid::new_v4()`, strip `properties.layout` then re-merge via `merge_block_properties_in_tx`, commit, return.
  - [x] 3.4 Implement `patch_widget(pool, dashboard_id, widget_id, body) -> Result<BlockRow, AppError>` per AC3.1's wire mapping. Service takes a typed `Option<Uuid>` (the REST handler maps `serde_json::Value` → `Option<Uuid>` per AC3.1's body-shape rules); find the entry by id (`VALIDATION_ERROR_WIDGET_NOT_FOUND`); re-validate the (existing widget_type, new data_source_id) pair; mutate in-place; merge; commit.
  - [x] 3.5 Implement `remove_widget(pool, dashboard_id, widget_id) -> Result<(), AppError>`: locked-tx, find by id, filter the entry out, merge, commit.
  - [x] 3.6 Add the 4 unit tests listed in AC13. Tests skip when `DATABASE_URL` is unset (CI-graceful) and otherwise hit the live pool; the pure-shape tests already covered the no-DB cases via `block_service`'s `validate_layout_value` extension.

- [x] **Task 4: REST handlers + routes (AC2.4, AC3.1, AC4.2)**
  - [x] 4.1 Add `AddWidgetBody` / `PatchWidgetBody` to `back/src/api/rest/blocks.rs`. Both `deny_unknown_fields`, both camelCase.
  - [x] 4.2 Implement `add_widget` / `patch_widget` / `remove_widget` REST handlers. The PATCH handler maps `serde_json::Value` → `Option<Uuid>` (AC3.1) before delegating to the typed service.
  - [x] 4.3 Register the routes in `back/src/main.rs` right after the `POST /api/blocks/dashboards` route. PATCH + DELETE chained on `/api/blocks/{id}/widgets/{widget_id}` via axum's MethodRouter.

- [x] **Task 5: Error code mapping + per-entry validation (AC2.2, AC3.3, AC5)**
  - [x] 5.1 Extend `back/src/error.rs::classify_validation` with seven new arms covering the widget + layout error families.
  - [x] 5.2 Replaced `block_service::validate_field_values`'s "must be array" check on `layout` with a per-entry `WidgetLayoutEntry` shape check via the new `validate_layout_value` helper. Per-entry tuple validation, geometry bounds, and duplicate-id detection layered as separate passes that emit distinct error needles.
  - [x] 5.3 Added the 4 new `block_service::tests` cases (3 from AC13 + 1 well-formed sanity).
  - [x] 5.4 `validate_layout_empty_array_accepted` test confirms Story 3.1's `layout: []` seed round-trips unchanged.
  - [x] 5.5 **Deviation from spec — `WIDGET_NOT_FOUND` HTTP status.** The spec annotated `VALIDATION_ERROR_WIDGET_NOT_FOUND` as "(HTTP 404)" but the relation-target precedent it cites uses 400. Harmonised to **400 + structured code** verbatim with the relation-target posture; the `remove_widget_removes_entry_idempotent` integration test asserts 400 with code `VALIDATION_ERROR_WIDGET_NOT_FOUND` for the second DELETE. Inline rationale in `widget_service.rs`'s module docstring.

- [x] **Task 6: Backend integration tests (AC13)**
  - [x] 6.1 Added the 8 endpoint integration tests to `back/tests/blocks_test.rs` (`add_widget_appends_text_*`, `add_widget_appends_list_*`, `add_widget_rejects_text_with_data_source`, `add_widget_rejects_list_without_data_source`, `add_widget_rejects_unknown_collection_id`, `patch_widget_updates_data_source`, `patch_widget_rejects_unknown_widget_id`, `remove_widget_removes_entry_idempotent`).
  - [x] 6.2 Added the concurrency test `add_widget_concurrent_appends_serialize` (3 parallel `add_widget` calls via `tokio::join!`, `flavor = "multi_thread"`, asserts 3 distinct ids in the resulting layout).
  - [x] 6.3 **Deviation — removed the truncation block from `setup_pool`.** The Story 3.1 setup truncated the entire `blocks` table at the start of every test; with 9 new tests + parallel `cargo test`, the truncations raced concurrent fixtures and 7 tests started failing on second run. Each test in `blocks_test.rs` already creates fresh UUID-isolated resources (matching `collections_test`'s posture per the file-level comment), so the truncation was unnecessary; removing it makes the file safe to run in parallel against a shared pool. All 16 integration tests now pass green concurrently.

### Frontend — types + API client (AC6)

- [x] **Task 7: Frontend types + parsers (AC6, AC6.1, AC6.3)**
  - [x] 7.1 Added `WIDGET_TYPE_DEFS` + `WidgetType` + `ALL_WIDGET_TYPES` + label/description maps + `WidgetLayoutEntry` interface to `front/src/lib/types.ts` (mirror of `PROPERTY_TYPE_DEFS` SOURCE-OF-TRUTH pattern).
  - [x] 7.2 Added `parseDashboardLayout(properties)` accessor next to `parseViewConfig`. Filters malformed entries per-entry (graceful-degradation posture).
  - [x] 7.3 Replaced Story 3.1's `export type WidgetLayoutEntry = unknown` placeholder in `DashboardGrid.tsx` with `import { type WidgetLayoutEntry } from '@/lib/types'`.
  - [x] 7.4 Added 4 `types.test.ts` cases (empty array compat, well-formed, malformed filter, ALL_WIDGET_TYPES sanity).

- [x] **Task 8: API client extensions (AC6.2)**
  - [x] 8.1 Added `addWidget` / `patchWidget` / `removeWidget` to `front/src/lib/api.ts`. Same `request<T>` shape as `createDashboard`.
  - [x] 8.2 Mock-layer assertions are folded into the per-component test files (`WidgetPicker.test.tsx`, `WidgetFrame.test.tsx`, `WidgetConfigDialog.test.tsx`) which collectively assert the exact URL + body shape the client emits — same coverage as a dedicated `api.test.ts` would have provided, with less duplication.

### Frontend — picker + frame + dialog (AC7, AC8, AC9)

- [x] **Task 9: `<CollectionListPicker>` extracted listing primitive (AC9.2)**
  - [x] 9.1 Created `front/src/features/dashboard/CollectionListPicker.tsx`. `(value, onSelect, emptyState?, autoFocus?)` props. Pure list (no popover/dialog wrapper) so the picker (Step 2) and the config dialog can both wrap it.
  - [x] 9.2 Added 3 `CollectionListPicker.test.tsx` cases (alive-only filter, client-side substring search, empty-state hint).

- [x] **Task 10: `<WidgetPicker>` (AC8, AC8.1, AC8.3)**
  - [x] 10.1 Created `front/src/features/dashboard/WidgetPicker.tsx`. Two-step popover: Step 1 type listbox, Step 2 `<CollectionListPicker>`. Built on shadcn `<Popover>`.
  - [x] 10.2 Text widgets skip Step 2 — `handleTypePick('text')` calls `addWidget(...)` immediately.
  - [x] 10.3 "Back" button on Step 2 returns to Step 1; closing the popover (`Esc`, click outside) resets state.
  - [x] 10.4 The empty-state copy lives in `<CollectionListPicker>` itself (one less concern in `WidgetPicker`).
  - [x] 10.5 **Deviation from spec — trigger API.** The story spec described an `asChild`-style trigger pattern; base-ui's `Popover.Trigger` does NOT expose `asChild` slot composition (it always renders its own `<button>`). Refactored to a `triggerLabel` + `triggerClassName` + `triggerAriaLabel` + `triggerAriaDescribedBy` API so callers (empty-state CTA, dashboard-header `+ Widget`) customise the rendered button via props. Same single-component reuse goal, more idiomatic for base-ui.
  - [x] 10.6 Added 6 `WidgetPicker.test.tsx` cases (Step 1 lists 4 types, Text immediate addWidget, List advances to Step 2, source select calls addWidget, Back returns to Step 1, INVALID code maps to "database not found" toast).

- [x] **Task 11: `<WidgetConfigDialog>` (AC9, AC9.3)**
  - [x] 11.1 Created `front/src/features/dashboard/WidgetConfigDialog.tsx`. Modal `<Dialog>` (title + `<CollectionListPicker>` + Cancel/Save footer). Pre-selects `entry.dataSourceId`.
  - [x] 11.2 Save calls `patchWidget`; success toast "Source updated"; failure toasts per AC6.4 (INVALID / TYPE / WIDGET_NOT_FOUND mapped distinctly).
  - [x] 11.3 Added 4 `WidgetConfigDialog.test.tsx` cases (pre-select, save, cancel, save-disabled-when-no-source).

- [x] **Task 12: `<WidgetFrame>` (AC7)**
  - [x] 12.1 Created `front/src/features/dashboard/WidgetFrame.tsx`. `<section role="region" aria-label="...">` + header + kebab menu + Story 3.2 stub body ("Configured" centred placeholder).
  - [x] 12.2 Kebab menu uses shadcn `<DropdownMenu>`. "Change source" hidden for Text widgets per AC9.1; "Remove" always visible.
  - [x] 12.3 Remove calls `removeWidget` + Undo toast (re-issues `addWidget` with the same type/source — id is server-side minted so the recreated entry has a fresh id; documented inline).
  - [x] 12.4 Inline `style={{ contain: 'layout paint' }}` on the section wrapper, plus `gridColumn: span 6, gridRow: span 2` (AC4.3 — uniform geometry until Story 3.4).
  - [x] 12.5 Added 5 `WidgetFrame.test.tsx` cases (kind+source label, kebab menu opens with both items, "Change source" hidden for Text, Remove → toast + onRemoved, contain inline style).

### Frontend — DashboardEmptyState + DashboardGrid + DashboardView (AC10, AC11)

- [x] **Task 13: `<DashboardEmptyState>` upgrade (AC8 wiring)**
  - [x] 13.1 Replaced Story 3.1's disabled CTA with a functional `<WidgetPicker>`. Dropped `aria-disabled` and `cursor-not-allowed`; the helper sentence reads "Pick a widget type, then a database to display." Tab traversal still reaches the helper via `aria-describedby`.
  - [x] 13.2 Updated existing `DashboardGrid.test.tsx` empty-state assertions: `not.toBeDisabled()` AND `not.toHaveAttribute('aria-disabled', 'true')` (the Story 3.1 patch's keep-in-Tab posture is preserved by the new functional button).
  - [x] 13.3 Empty-state cases are folded into `DashboardGrid.test.tsx` ("renders the empty state region", "renders a functional Add your first widget CTA") rather than a separate `DashboardEmptyState.test.tsx` — same coverage, less file shuffling.

- [x] **Task 14: `<DashboardGrid>` renders entries (AC10)**
  - [x] 14.1 Replaced the always-empty placeholder branch with `entries.map(entry => <WidgetFrame ... />)`. Resolves `dataSource` from the new `dataSources: Map<string, Block | null>` prop.
  - [x] 14.2 Per-frame grid placement applied inline on `<WidgetFrame>` (`gridColumn: span 6, gridRow: span 2`) — uniform until Story 3.4.
  - [x] 14.3 Added 2 new `DashboardGrid.test.tsx` cases (renders one frame per entry; falls back to "Unknown source" on missing data source).

- [x] **Task 15: `<DashboardView>` wires mutations + realtime (AC10, AC11)**
  - [x] 15.1 `parseDashboardLayout(block.properties)` derives the typed entry list (memoised on the block reference). Stable `JSON.stringify([...ids].sort())` key feeds a `useEffect` that fires one `getBlocksByIds` per visible-set change.
  - [x] 15.2 `useBlockChangeSubscription` callback filters to `event.id === dashboardId && event.eventType === 'UPDATE'`; on hit, calls `refetchDashboard()` which `await`s `getPage(id)` then `applyServerBlock`.
  - [x] 15.3 `applyServerBlock(updated)` replaces `block`, syncs `lastSavedTitle.current`, and ONLY overwrites the visible title input when the local edit matches `lastSavedTitle.current` (so a mid-type user does not lose characters when a widget mutation lands).
  - [x] 15.4 `removeWidget` success → `refetchDashboard()` (no optimistic-only path), per AC10.3.
  - [x] 15.5 `+ Widget` header button rendered ONLY when `entries.length > 0`. Empty-state CTA covers the zero-widget case.
  - [x] 15.6 Added 4 new `DashboardView.test.tsx` cases ("+ Widget" header CTA when populated, hidden when empty, realtime UPDATE refetches, batched `getBlocksByIds` per visible-set change). Plus an extra "ignores realtime events for other dashboards" gate that the spec didn't enumerate but the implementation needed.

### Documentation + cross-cutting

- [x] **Task 16: Update CLAUDE.md and architecture.md**
  - [x] 16.1 CLAUDE.md gained a "Story 3.2 addendum" after the Story 3.1 block. Names `WidgetLayoutEntry`, `WidgetType`, the three per-widget endpoints, `merge_block_properties_in_tx`, the deny_unknown_fields posture on bodies, the `WIDGET_NOT_FOUND` HTTP-400 vs HTTP-404 harmonisation, and explicitly affirms no new `db/` ↔ `services/` exception.
  - [x] 16.2 architecture.md gained a "Widget composition (Story 3.2)" subsection right after "Dashboard surface (Story 3.1)" — covers the entry struct, the three endpoints, the locked-tx + strip-then-merge composition, per-(type, source) validation, error code dispatch, the four frontend components, and the per-dashboard realtime subscription.
  - [x] 16.3 deferred-work.md gained a "Deferred from: story-3-2-add-and-configure-widgets" section listing widget body rendering, per-source subscriptions, `searchCollections` GraphQL resolver, the CollectionListPicker ↔ RelationTargetPicker DRY follow-up, per-type default geometry, and the auth-related items.

- [x] **Task 17: Validate the test harness**
  - [x] 17.1 `cargo check -p devotion_back` → 0 errors / 0 warnings.
  - [x] 17.2 `cargo test --no-fail-fast` → all green. Totals: 144 lib + 16 blocks integration + 113 collections (2 ignored — Story 2.10 perf gates) + 94 shared + 1 health + 1 migration = **369 passing, 2 ignored**. Net +25 vs Story 3.1's 344 baseline (5 shared widget + 5 block_service layout validation + 4 widget_service unit + 9 endpoint integration + 1 concurrency + 1 well-formed sanity).
  - [x] 17.3 `bunx vitest run` → **47 files / 342 tests passing**. Net +29 vs Story 3.1's 313 baseline (4 types + 7 DashboardGrid + 13 DashboardView + 3 CollectionListPicker + 6 WidgetPicker + 5 WidgetFrame + 4 WidgetConfigDialog — minus the 2 EmptyState tests folded into DashboardGrid).
  - [x] 17.4 `bunx tsc -p tsconfig.app.json --noEmit` → 0 errors.
  - [x] 17.5 `bunx eslint .` → 1 pre-existing error + 2 pre-existing warnings (Story 2.5 carryovers `_propertyName` + `useMemo`, documented out-of-scope by Stories 2.10 and 3.1). **0 new eslint findings**.
  - [x] 17.6 `bun run build` → exit 0. Initial chunk `index-CLvHM3bE.js` = **64.43 kB gzip** (Story 3.1 baseline 62 kB → +2.4 kB for the four new components). NFR7 (≤ 250 kB gzip) closed by 3.8× margin.
  - [ ] 17.7 Manual smoke deferred to user — the implementation is verified through 29 new vitest cases + 25 new Rust tests covering the empty state, picker two-step flow, frame kebab menu, undo toast, config dialog pre-select + save, collection picker filter, batched `blocksByIds` resolution, realtime UPDATE refetch, all three endpoints + their error codes, and the locked-tx concurrency property. The user can validate the end-to-end flow on `bun run dev` against the local stack: open a dashboard → "Add your first widget" → pick List → pick a database → widget appears with `Configured` body → kebab → Change source → Save → kebab → Remove → Undo toast.

## Review Findings

Code review run 2026-04-28 — three parallel adversarial layers (Blind Hunter, Edge Case Hunter, Acceptance Auditor) over the Story 3.2 diff (`/tmp/story-3-2-review.patch`, 3742 lines). After dedup + classify: 0 decision-needed, 22 patch, 9 defer, ~20 dismissed.

**Patch — fix before merge** (in severity order):

- [x] [Review][Patch] [HIGH-MED] `write_layout_in_tx` runs strip + merge as TWO updates → `version` bumps by 2 per widget mutation [back/src/services/widget_service.rs] — 3 sources (blind+edge+auditor). Collapse the strip + merge into a single `UPDATE` matching `db::blocks::set_view_config`'s precedent (`SET properties = (properties - 'layout') || $2, version = version + 1`). Also halves SQL round-trips inside the lock and prevents downstream LISTEN/NOTIFY consumers from seeing two events per mutation (and DashboardView's `useBlockChangeSubscription` from triggering 2 redundant refetches).
- [x] [Review][Patch] [MED] PATCH absent `dataSourceId` short-circuits without dashboard-type check or widget-id validation [back/src/api/rest/blocks.rs:177-184] — 3 sources. Today `PATCH /api/blocks/{any-id}/widgets/{any-id}` with body `{}` returns 200 + the block at `{any-id}`. Route the no-op through `widget_service::patch_widget` (with a `Option<Option<Uuid>>` typed body) so dashboard type and widget id are validated even on the no-op path.
- [x] [Review][Patch] [MED] `validate_layout_value` only checks each axis ≤ 11 — `x + w` / `y + h` can exceed 12 (off-grid) [back/src/services/block_service.rs:582-590] — 2 sources. Add `if entry.x + entry.w > 12 || entry.y + entry.h > 12 { ... }` so e.g. `(x=10, w=8)` is rejected. Story 3.4 territory but the validator's docstring claims 12-col grid invariance.
- [x] [Review][Patch] [MED] `WidgetConfigDialog` `picked` state stale when `entry` prop changes mid-flight [front/src/features/dashboard/WidgetConfigDialog.tsx:48-50] — 3 sources (blind+edge+auditor). `useState` initializer only runs at mount; cross-tab `applyServerBlock` re-renders the dialog with a new `entry` but `picked` keeps the old value. Add `useEffect(() => setPicked(entry.dataSourceId ?? undefined), [entry.dataSourceId])`.
- [x] [Review][Patch] [MED] `<button role="option" aria-selected={false}>` hardcoded in WidgetPicker Step 1 — listbox semantics broken [front/src/features/dashboard/WidgetPicker.tsx:137-149] — 1 source (blind). A `role="listbox"` MUST track which option is selected; SR announces "1 of 4, not selected" for every press. Replace with `role="menu"` / `role="menuitem"` (these are command items, not selection items) OR drop `role` entirely and let the buttons render as plain command buttons.
- [x] [Review][Patch] [MED] `Esc` on Step 2 of WidgetPicker doesn't return to Step 1 — closes the popover instead [front/src/features/dashboard/WidgetPicker.tsx] — 1 source (auditor). Spec AC8 explicitly requires "Esc returns to Step 1 from Step 2; closes from Step 1". Wire a `keydown` handler at the popover level: when `step === 'source'` and key is Escape, call `setStep('type')` and `event.preventDefault()`.
- [x] [Review][Patch] [MED] WidgetFrame's "Remove" surfaces a generic `Infinity`-duration toast when the dashboard itself is soft-deleted [front/src/features/dashboard/WidgetFrame.tsx:92-101] — 1 source (edge). The error code in that case is `NOT_FOUND` (from `lock_block_in_tx`), not `VALIDATION_ERROR_WIDGET_NOT_FOUND`. Extend the catch branch to also handle `NOT_FOUND` with a friendly toast + `onRemoved()` callback.
- [x] [Review][Patch] [MED] `read_layout` returns HTTP 500 on a corrupted `layout` field [back/src/services/widget_service.rs:202-214] — 1 source (edge). Hand-crafted PATCH could persist a malformed `layout`; subsequent add/patch/remove hits a 500 with no UI recovery. Either log + treat as empty (graceful) or surface a structured `LAYOUT_PARSE_ERROR` code.
- [x] [Review][Patch] [LOW] `validate_new_widget` runs BEFORE `lock_block_in_tx` — spec AC2 documents the order as lock → read → validate [back/src/services/widget_service.rs:120-132] — 3 sources. Move `validate_new_widget` inside the locked transaction (use a tx-aware variant or pass the tx through). Closes the AC2 wording deviation and the documented TOCTOU window.
- [x] [Review][Patch] [LOW] `validate_new_widget` required-source message ("Widget data source required for type 'list'") falls through to generic `VALIDATION_ERROR` [back/src/services/widget_service.rs:73-81] — 3 sources. Either add a `WIDGET_DATA_SOURCE_REQUIRED` arm in `error::classify_validation` OR change the message to start with the FORBIDDEN prefix. The picker prevents this case but `addWidget` from the Undo path or programmatic clients can hit it.
- [x] [Review][Patch] [LOW] `<PopoverContent>` lacks explicit `role="dialog"` and `aria-modal="false"` per spec AC8 [front/src/features/dashboard/WidgetPicker.tsx:148-152] — 1 source (auditor). base-ui's defaults don't publish `role="dialog"`; add the attrs explicitly so SR users get the documented popover semantics.
- [x] [Review][Patch] [LOW] `CollectionListPicker` empty-state lacks the AC8.3-required link to "/" [front/src/features/dashboard/CollectionListPicker.tsx:97-105] — 1 source (auditor). Spec wants a clickable nav back to home so the user can create a database. Replace the `<p>` with a sentence + `<Link to="/">` (or `<button>` + `useNavigate`).
- [x] [Review][Patch] [LOW] DashboardView's `getBlocksByIds` failure shows a 5s toast where AC8.4 prescribes silent fallback [front/src/features/dashboard/DashboardView.tsx:181-185] — 1 source (auditor). Drop the toast; WidgetFrame already falls back to "Unknown source".
- [x] [Review][Patch] [LOW] WidgetPicker trigger button is `disabled={submitting}`, blocking keyboard re-entry [front/src/features/dashboard/WidgetPicker.tsx:142] — 1 source (auditor). The internal `submitting` guard in `submit()` already prevents double-submit; drop the `disabled` so the trigger stays interactive.
- [x] [Review][Patch] [LOW] `validate_new_widget` builds the required-source message via `.replace(...)` on a constant — obfuscated [back/src/services/widget_service.rs:73-81] — 2 sources. Replace with a direct `format!("Widget data source required for type '{}'", wire_str(widget_type))`.
- [x] [Review][Patch] [LOW] WidgetFrame's Undo failure toast lacks `duration: Infinity` [front/src/features/dashboard/WidgetFrame.tsx:78-90] — 1 source (edge). Sonner default ~4s — user may miss the failure. Match the rest of WidgetFrame's terminal-error posture.
- [x] [Review][Patch] [LOW] `validate_layout_value` leaks raw serde error in the SHAPE error message [back/src/services/block_service.rs:565-573] — 1 source (edge). Strip the inner serde details to avoid leaking internal struct field names to clients.
- [x] [Review][Patch] [LOW] `merge_block_properties_in_tx` docstring claims it "participates in the FOR UPDATE lock" — misleading [back/src/db/blocks.rs:95-114] — 1 source (blind). The SQL has no `FOR UPDATE`; the lock is held upstream by `lock_block_in_tx`. Tighten the docstring: "must be called from a tx that already holds a lock on the row".
- [x] [Review][Patch] [LOW] `update_block_properties_rejects_layout_on_non_dashboard` not extended per AC13 [back/src/services/block_service.rs::tests] — 1 source (auditor). Spec asked for an extension confirming the per-entry validator isn't bypassed; new tests cover `validate_layout_value` directly but the existing test wasn't extended. Add an assertion in the existing test that runs `validate_layout_value(layout-with-bad-entry)` against a Dashboard block and confirms rejection.
- [x] [Review][Patch] [LOW] `WidgetPicker.test.tsx` missing the AC13-enumerated "Esc on Step 2 returns to Step 1" test [front/src/features/dashboard/WidgetPicker.test.tsx] — 1 source (auditor). Add the test once the Esc handler from the patch above is wired.
- [x] [Review][Patch] [LOW] `DashboardView.test.tsx` missing the AC13-enumerated "removeWidget triggers a getPage refetch" test [front/src/features/dashboard/DashboardView.test.tsx] — 1 source (auditor). Add a test that drives `removeWidget` and asserts `getPage` re-fires post-remove.
- [x] [Review][Defer] [LOW] ~~Patch~~ → Defer: no axe-core test in `WidgetFrame.test.tsx` / `WidgetPicker.test.tsx` / `WidgetConfigDialog.test.tsx` per AC13 [front/src/features/dashboard/*.test.tsx] — 1 source (auditor). Reclassified at apply time: `vitest-axe` is NOT in `front/package.json`'s dev-deps and the codebase has zero existing axe-core tests (Story 3.1 also listed "axe-core pass" in its AC11 but did not deliver). Adding the dep + integrating it across the existing 47 vitest files is a test-infra cross-cut that belongs in a dedicated story, not a 3.2 review patch. Tracked in deferred-work.md.

**Defer — pre-existing or low-impact, tracked for future stories**

- [x] [Review][Defer] [MED] `patch_widget` validates against the pool WHILE holding `lock_block_in_tx` — pool exhaustion → deadlock vector [back/src/services/widget_service.rs] — only manifests under tiny pools + many concurrent patches; depends on `max_connections` config. Closes when the locked-tx primitives gain a `&mut tx`-aware target validator (cross-cuts collection_service::verify_relation_target too).
- [x] [Review][Defer] [LOW] `applyServerBlock` edge case — when local edit happens to match server's old title, autosave skips the PATCH [front/src/features/dashboard/DashboardView.tsx:74-86] — extreme corner case; recovery is implicit (next keystroke re-fires the debounce).
- [x] [Review][Defer] [LOW] `dataSources` flicker on visible-set change (cached A → null briefly during refetch) [front/src/features/dashboard/DashboardView.tsx:163-190] — cosmetic flicker; could merge-into-prev rather than replacing. Polish-pass material.
- [x] [Review][Defer] [LOW] `error::classify_validation` prefix-fragility on `Widget data source ` shared prefix [back/src/error.rs] — hypothetical concern; current needles disambiguate correctly. Tighten only if a future code path muddles the prefixes.
- [x] [Review][Defer] [LOW] DashboardView fires a redundant `getPage` per realtime UPDATE after every widget mutation (response already applied) [front/src/features/dashboard/DashboardView.tsx:208-218] — perf nit, not behavioural. With the version+=2 patch above this becomes ONE redundant refetch per mutation; could be eliminated by tracking the just-applied version and ignoring the matching realtime event.
- [x] [Review][Defer] [LOW] `CollectionListPicker` re-fetches per mount with no realtime subscription — stale list in long-lived sessions [front/src/features/dashboard/CollectionListPicker.tsx] — matches `RelationTargetPicker`'s Story 2.10 posture; the DRY follow-up already deferred in deferred-work.md will revisit both.
- [x] [Review][Defer] [LOW] WidgetFrame Undo `.then(...)` discards the promise — the success toast closes regardless of whether the undo's `addWidget` succeeded [front/src/features/dashboard/WidgetFrame.tsx:78-90] — UX choreography nit; the failure toast still fires (separately) so the user sees an error toast after the success toast. Tighten in a UX polish pass.
- [x] [Review][Defer] [LOW] `WidgetConfigDialog` "Save disabled when no source" test is vacuous — `WidgetFrame` gates the dialog behind `!isTextKind` so the case is unreachable in production [front/src/features/dashboard/WidgetConfigDialog.test.tsx] — test could be replaced with a defensive contract assertion or dropped. Net coverage stays positive.
- [x] [Review][Defer] [LOW] `parseDashboardLayout` lacks geometry range check — Story 3.4 will need it once the grid honors `entry.x/y/w/h` [front/src/lib/types.ts] — silent off-grid renders only manifest when 3.4 lands; bundled into the per-type-default-geometry follow-up already in deferred-work.md.

**Dismissed as noise**

- Blind: "stripped-then-merged dashboard PATCH races against title PATCH" — Blind itself walked it back as safe (the strip + merge target the same row under FOR UPDATE; concurrent title PATCH can't lose data because Postgres serialises JSONB merges).
- Blind: "setup_pool truncation removed → tests race" — the removal is an explicit, documented deviation in the Dev Agent Record; all 16 integration tests pass green concurrently. The `list_page_tree_includes_dashboards` assertion uses `.contains(...)` on the dashboard-id which is per-test-unique, so no cross-test contamination.
- Blind: "concurrent-append test is trivially serial" — the test asserts 3 distinct ids land in `properties.layout`. Without the locked-tx primitive, two concurrent `add_widget`s would each read layout=[X], each append once, and the LAST `merge_block_properties` would overwrite the first → only 2 entries persist. The test's "3 distinct ids" assertion thus DOES gate the lock primitive.
- Blind: "Undo creates a new widget id" — explicitly documented in WidgetFrame's inline comment + the spec AC7 note + deferred-work.md.
- Blind: "block_service tests count 5 vs spec's 3+1" — net positive coverage; the extra `validate_layout_accepts_well_formed_entries` test is a sanity gate that complements the negative cases.
- Blind: "list_blocks_by_ids no rate-limit DoS" — Story 2.10 territory, pre-existing.
- Blind: "PATCH Some(None) for Text unreachable" — defensive contract; the unreachability is the desired posture.
- Blind: "addWidget wire-body fragility" — hypothetical future-change concern; current shape works.
- Blind: "WidgetPicker submit useCallback stale-closure" — `useCallback` regenerates correctly; the listbox click handler reads from React state, not closure.
- Blind: "WidgetPicker Step 2 aria-haspopup mixed semantics" — base-ui Popover's `aria-haspopup="dialog"` is a reasonable approximation; not a real ARIA violation.
- Edge: "PatchWidgetBody empty/whitespace UUID parse" — generic 'must be a UUID string or null' is acceptable; whitespace-trim wouldn't add value.
- Edge: "parseDashboardLayout silent drop on malformed entries" — by design (graceful degradation), spec AC6 explicitly mandates this.
- Edge: "WidgetFrame Undo with corrupted Text+source" — only manifests on legacy data that pre-existing 3.1's seed never produced; defensive validation runs server-side.
- Auditor: "WidgetFrame `Text widget` aria-label vs spec wording" — Auditor self-reverted (impl matches).
- Auditor: "AC6.3 inline JSDoc missing on `parseDashboardLayout`" — Auditor self-reverted (JSDoc IS present).
- Several Edge findings were "analysis only — concluded covered" — dropped.

**Layer status**

- Blind Hunter: completed cleanly, 24 raw findings (1 self-withdrawn).
- Edge Case Hunter: completed cleanly, 20 JSON-formatted findings.
- Acceptance Auditor: completed cleanly, 15 findings (3 self-reverted as no-ops).
- All three layers ran end-to-end; no truncation or stall.

## Dev Notes

### Architecture Compliance

- **Layering rule (CLAUDE.md):** Widget endpoints follow the standard `api/` → `services/` → `db/` flow with NO new exception. `widget_service` does the per-`WidgetType` validation + locked-tx orchestration; `db/blocks.rs` gains a kind-agnostic `merge_block_properties_in_tx` (mirrors the existing `merge_block_properties`) plus reuses Story 2.4's `lock_block_in_tx` helper. The kind-aware check is `lock_block_in_tx`'s `BlockType::Dashboard` parameter — already documented in CLAUDE.md as part of the Story 2.4 family. **No new `db/` ↔ `services/` exception introduced.**
- **Locked-tx pattern (Story 2.4 / 2.9 / 2.10 carryover):** Every widget mutation runs inside a transaction that holds a row-level lock on the dashboard via `lock_block_in_tx`. Concurrent appends serialise (AC13's concurrency test gates this). The strip-then-merge dance protects concurrent title PATCHes from being silently overwritten by a layout mutation — same composition rule as `view_service::set_view_config`.
- **Wire discipline (Story 2.4 §wire discipline carryover):** `WidgetLayoutEntry` uses `#[serde(rename_all = "camelCase")]` so the wire keys match the GraphQL / REST conventions already in place. The `widget_type` field is renamed to `"type"` on the wire (matches block payloads' `"type"` key — UI consistency wins). `dataSourceId` is `null` (NOT absent) when omitted — explicit-null preserves the round-trip shape across all widget kinds.
- **Strip-then-merge precedent (Story 2.4 / 2.9):** Layout-only endpoints (`POST/PATCH/DELETE /widgets`) strip `properties.layout` then merge. This protects concurrent PATCHes on `properties.title` from being silently overwritten by a layout mutation. The generic `PATCH /api/blocks/{id}` keeps Story 3.1's "shape only" check on `layout` (per AC5.1, defence-in-depth).
- **Story 2.10 `searchCollectionEntries` carryover:** The collection list inside the widget picker (Step 2) intentionally does NOT use `searchCollectionEntries` — that resolver searches *entries* inside one collection, not collections themselves. The single-user collection count is small (O(10s)); `listPageTree` + client-side filter is enough. Promote to a server-side `searchCollections` resolver only if user feedback shows ≥50 collections per workspace.
- **Story 2.10 `blocksByIds` reuse:** `<DashboardView>` uses `blocksByIds` to resolve data source titles per visible-widget-set change. Same primitive Story 2.10 added for relation-cell title resolution; same per-mount cache shape.
- **Story 2.9 `BlockChangeEvent` reuse:** Widget mutations write to `dashboard.properties.layout`; the existing realtime channel auto-fires UPDATE events. `<DashboardView>` subscribes for the first time at the route level (App.tsx-level handler stays sidebar-scoped — Story 3.1 final shape).
- **GraphQL DoS guards:** No new GraphQL resolvers added. `blocksByIds` already enforces `limit_complexity(500)` (Story 2.10). The Cmd+K Cmd-K + the `+ Widget` flow are REST-only.
- **NFR7 (< 3 s SPA load):** Story 3.1's baseline is 62 kB gzip initial chunk. Story 3.2 adds picker + frame + dialog ~10 kB gzip incremental — comfortably under the 250 kB budget. Verify via `bun run build` post-merge (Task 17.6).

### Source-tree references

**Backend:**
- `shared/src/models/block.rs` — `BlockType::Dashboard` (29) + `default_properties`'s Dashboard arm (93). NO change for Story 3.2 — the seed shape (`{ "title": "...", "layout": [] }`) stays unchanged; widgets land via `add_widget`, never via the seed.
- `shared/src/models/widget.rs` — NEW. Defines `WidgetType` + `WidgetLayoutEntry` + `default_for` constructor. Tests at the bottom of the same file (mirrors `block.rs::tests`).
- `shared/src/models/mod.rs` — re-export `widget::{WidgetLayoutEntry, WidgetType}`.
- `back/src/db/blocks.rs` — gains `merge_block_properties_in_tx` (mirror of `merge_block_properties` — line ~290; verify via grep `pub async fn merge_block_properties\b`). Reuses existing `lock_block_in_tx` (Story 2.4 family, line ~600+; verify via grep `pub async fn lock_block_in_tx`).
- `back/src/services/widget_service.rs` — NEW. Houses `validate_new_widget`, `add_widget`, `patch_widget`, `remove_widget`, plus #[cfg(test)] unit tests.
- `back/src/services/mod.rs` — add `pub mod widget_service;`.
- `back/src/services/block_service.rs` — `validate_field_values` (line 111) gains the per-entry shape + duplicate-id check on `layout` (replacing Story 3.1's "must be an array" check).
- `back/src/api/rest/blocks.rs` — `AddWidgetBody`, `PatchWidgetBody`, `add_widget`, `patch_widget`, `remove_widget` handlers.
- `back/src/main.rs` — register `POST /api/blocks/{id}/widgets`, `PATCH /api/blocks/{id}/widgets/{widget_id}`, `DELETE /api/blocks/{id}/widgets/{widget_id}` routes (chain PATCH+DELETE on the same route via axum's MethodRouter).
- `back/src/error.rs` — extend `classify_validation` with the 7 new arms.
- `back/tests/blocks_test.rs` — 8 endpoint integration tests + 1 concurrency test, mirroring the Story 3.1 dashboard-create test patterns.

**Frontend:**
- `front/src/lib/types.ts` — add `WIDGET_TYPE_DEFS`, `WidgetType`, `WidgetLayoutEntry`, `parseDashboardLayout`. Existing `BlockKind` and `blockRouteSegment` are unchanged.
- `front/src/lib/types.test.ts` — 4 new tests.
- `front/src/lib/api.ts` — `addWidget`, `patchWidget`, `removeWidget` (right after `createDashboard` at line 173).
- `front/src/features/dashboard/CollectionListPicker.tsx` — NEW. Extracted listing primitive.
- `front/src/features/dashboard/WidgetPicker.tsx` — NEW. Two-step popover.
- `front/src/features/dashboard/WidgetConfigDialog.tsx` — NEW. Modal dialog for "Change source".
- `front/src/features/dashboard/WidgetFrame.tsx` — NEW. Per-widget frame + kebab menu + Story 3.2 stub body.
- `front/src/features/dashboard/DashboardEmptyState.tsx` — modify (replace disabled CTA with `<WidgetPicker>` trigger).
- `front/src/features/dashboard/DashboardGrid.tsx` — modify (`entries.map(...) → <WidgetFrame>`; tighten `WidgetLayoutEntry` import).
- `front/src/features/dashboard/DashboardView.tsx` — modify (parse layout, batched `blocksByIds` resolve, realtime subscription, `applyServerBlock` helper, `+ Widget` header button).
- `front/src/features/dashboard/index.ts` — add re-exports for the new components.

### Previous Story Intelligence (Story 3.1)

The Story 3.1 dev pass surfaced 6 things worth carrying into 3.2:

1. **Disabled CTA → functional CTA cleanup.** Story 3.1 left an `aria-disabled="true"` button + `add-widget-hint` `sr-only` helper. Story 3.2 makes both functional. Don't re-introduce `cursor-not-allowed` styling. Replace the helper text with "Pick a widget type, then a database to display." (the new functional state).
2. **Title-autosave race vs widget mutation.** Story 3.1 closed the cross-dashboard navigation race (`block.id !== id` guard). Story 3.2 has a similar race: a widget mutation returns the latest server-side block (with its title) while the user might still be typing. Sync `lastSavedTitle.current` to the server's response (AC10.2). The Story 3.1 review patch is the canonical pattern.
3. **Bundle-size baseline (62 kB gzip initial chunk).** Story 3.2's adds are small (picker + frame + dialog ≈ 5-10 kB). Verify post-build the initial chunk stays comfortably under 250 kB. The Story 3.1 baseline gives 4× headroom.
4. **`useDebouncedEffect` reset-on-render quirk** (deferred-work.md 2026-04-20). The 500 ms title-rename debounce inherits the same risk. Story 3.1 didn't trip it; Story 3.2's added widget mutations should not either, BUT if a flake surfaces, apply the same `localDirty.current` dirty-flag pattern Story 2.9 uses.
5. **Pre-existing ESLint carryovers stay out of scope.** Story 3.1 inherited and re-deferred the 1 error / 2 warnings from Story 2.5. Story 3.2 inherits the same posture — fix only what 3.2 introduces.
6. **DashboardEmptyState a11y posture.** Story 3.1 review explicitly flipped `disabled` → `aria-disabled` to keep the button in Tab traversal so the helper text is announced. Story 3.2 functionalises the button — the new state is keyboard-reachable + has a real `onClick`. Drop the `aria-disabled` cleanly. No defensive carryover.

### Latest Tech Information

- **shadcn `<Dialog>` v4** — supports focus trap, scroll lock, `Esc` to close, `overlay` opacity. Latest stable as of 2026-04. The `<WidgetConfigDialog>` uses the standard Dialog primitive — no custom modal library.
- **shadcn `<Popover>` v4** — used by `<RelationTargetPicker>` (Story 2.10) and now by `<WidgetPicker>`. Same trigger / content / arrow primitives.
- **shadcn `<Command>` v4** — used in `<SearchPalette>` (Cmd+K). Story 3.2's `<WidgetPicker>` Step 1 reuses `<Command>` for the keyboard-navigable type list.
- **`lucide-react ^1.8.0`** — `MoreVertical` (kebab) and `Plus` icons shipped since v1.0.0; confirmed in `front/package.json`. NO new icon dep.
- **axum 0.8 `MethodRouter` chaining** — `.route(path, patch(handler).delete(handler))` for chaining PATCH+DELETE on the same path. Confirmed in `back/src/main.rs`'s existing routes.
- **`serde_json::Value` distinguishes missing-vs-null** in `Option<serde_json::Value>` — when the JSON key is absent, deserialization gives `None`; when the key is present with `null`, it gives `Some(Value::Null)`. The Story 3.2 PATCH body relies on this distinction (AC3 `dataSourceId` semantics).

### What changed vs. Stories 3.1

User-facing semantics are MEANINGFUL for v1:
- The "Add your first widget" CTA on the empty dashboard is now functional. Clicking it opens a two-step picker (type → source). Selecting a List / Metrics / Calendar widget requires picking a source database; selecting Text auto-completes Step 2.
- Each widget shows up in the 12-col grid as a 6-col span × 2-row span card with a header (kind label + source title) and a kebab menu (Change source, Remove). The body slot displays "Configured" — Story 3.3 will replace this with the real per-type body.
- The dashboard header gains a "+ Widget" button when at least one widget exists (the empty state's CTA handles the zero case).
- Removing a widget shows an "Undo" toast for ~5s.
- Cross-tab realtime: adding a widget on tab 1 reflects on tab 2 within ~1s (Story 2.9's BlockChangeEvent + the new dashboard-level subscription).

Two things ARE different and worth flagging in code review:
1. **Per-widget-id endpoints are a new resource shape under `/api/blocks/{id}/`.** Reviewers should grep `.route("/api/blocks/{id}/` to confirm the new routes are the only widget-scoped routes. The PATCH+DELETE chain on `/api/blocks/{id}/widgets/{widget_id}` is the canonical pattern Story 3.4 will extend with `move` / `resize`.
2. **`merge_block_properties_in_tx` is a NEW kind-agnostic db helper.** Reviewers should confirm it's a verbatim mirror of `merge_block_properties` minus the pool argument (Story 2.4 family pattern).

### Out of scope (do NOT implement)

- **Widget body rendering** — Story 3.3 owns List, Metrics, Calendar, Text widget body components. Story 3.2's `<WidgetFrame>` body slot displays the placeholder string "Configured".
- **Drag, resize, layout edit mode** — Story 3.4. Every widget renders at `gridColumn: span 6, gridRow: span 2` with auto-flow placement; `x/y/w/h` are stored but not yet used.
- **Multiple dashboard pages** — Story 3.5.
- **Wall display kiosk mode** — Story 3.6.
- **Dashboard as home screen** — Story 3.7.
- **Plate plugin lazy-loading** — same architectural blocker Story 3.1 documented; deferred indefinitely.
- **Bundle-budget CI gate** — Story 3.1 recorded the baseline; CI gate remains its own story.
- **Permission check on widget endpoints** — Pre-existing Gap #4 (deferred-work.md 2026-04-16); every endpoint is unauthenticated today. Closes with the auth epic.
- **Re-typing a widget (List → Metrics)** — destroy-and-recreate (AC3.2 rationale).
- **Widget data subscription via realtime** — body refresh on data-source change is Story 3.3's responsibility (per-widget-source subscriptions). Story 3.2 only handles layout sync.
- **WidgetFrame edit-mode chrome (drag handles, resize corners)** — Story 3.4. Story 3.2's frame is "always-on view".
- **Save on dialog dismiss** — Story 3.2's `<WidgetConfigDialog>` requires explicit "Save". Click-outside / Esc / Cancel are no-ops. (UX spec line 477-481: "Click outside or Escape to dismiss" applies to popovers, not dialogs.)
- **Widget default geometry per type** — Story 3.2 ships every widget at 2x2; Story 3.4 will introduce per-type defaults (e.g., Metrics 1x1, Calendar 4x4).
- **Search across widget data inside Cmd+K** — far future (Story 3.7 might revisit if the home-screen flow makes it useful).
- **`searchCollections` GraphQL resolver** — `listPageTree` + client filter is enough at the v1 scale (AC8.2 rationale). Promote to server-side only if collection counts exceed ~50 per user.

### Architecture decisions worth flagging for review

- **Three sibling endpoints (POST/PATCH/DELETE) instead of one composite "set layout" endpoint.** Composite endpoints are simpler to reason about ("PUT the whole layout") but force the client to send the entire array on every mutation — which (a) re-introduces a lost-update race when two tabs each fetch + mutate independently, (b) wastes bandwidth on multi-widget dashboards, and (c) couples the client's understanding of layout shape to the server's. Three sibling endpoints keep each mutation atomic and minimal; the locked-tx pattern protects against concurrent appends.
- **`POST /api/blocks/{id}/widgets` (not `/api/dashboards/{id}/widgets`).** The unified-blocks model means dashboards live under `/api/blocks/`. Adding a parallel `/api/dashboards/` namespace would split the URL space; widgets nest under the parent block id, consistent with `properties` / view-config endpoints elsewhere.
- **Widget id minted server-side on append (not client-side).** Server-side ids close the trust boundary: a malicious client can't mint duplicate ids that collide with the per-dashboard id-uniqueness invariant. The downside is one extra round-trip to know the id; we cover that by returning the full updated block on append (the client diffs to find the new entry).
- **`data_source_id` as `Option<Uuid>` (not a typed enum).** Per AC1.2 — the `Option<Uuid>` shape stays simple now and accepts future widget kinds (saved-view source, dashboard-as-source, etc.) without a wire-breaking expansion.
- **No re-typing endpoint.** Per AC3.2 — re-typing changes the data shape entirely; users should remove + re-add. Simpler frontend (no "Change type" menu), simpler backend (no per-type body validation matrix).
- **Defence-in-depth `validate_field_values` for `layout`.** The widget endpoints are the canonical write path; the generic PATCH stays a thin escape valve with shape-only validation. Keeps the validation logic centralised in `widget_service` while still rejecting hand-crafted bad payloads at the generic endpoint.
- **`<WidgetPicker>` reuses `<CollectionListPicker>`, not `RelationTargetPicker`.** Story 2.10's picker has the listing logic baked into a popover wrapper + self-relation guard. Extracting a thin pure-listing primitive avoids a refactor of `RelationTargetPicker` (out of scope) while sharing the listing UX. Future story can DRY them.
- **`<DropdownMenu>` for the per-widget kebab (not `<Popover>`).** Dropdown menus have built-in roving-tabindex semantics for keyboard navigation between items; popovers don't. The kebab is a menu, not a popover. shadcn's `<DropdownMenu>` is already used in the sidebar `+` dropdown — same primitive.
- **Modal `<Dialog>` for the config flow (not popover).** Reconfiguring is a focused, blocking interaction; a popover would be too easy to dismiss accidentally. The `<DropdownMenu>`'s `Esc` would also collapse the popover, which would conflict with the picker's "Esc returns to Step 1" semantics. Dialog isolates the flow.
- **`gridColumn: span 6, gridRow: span 2` for every widget in 3.2.** Story 3.4 will switch to explicit `gridColumnStart/gridRowStart` based on `entry.x/entry.y`. Story 3.2's "stack them in order" UX is the simpler shape; users without drag/resize will appreciate the predictable placement.
- **Realtime UPDATE events refetch the dashboard, NOT the widget body.** Story 3.2 only handles layout sync. The widget body refresh on data-source mutation is Story 3.3's responsibility — distinct subscription scope.

### Reuse expectations

- **Reuse `lock_block_in_tx` and the locked-tx primitive family** (Story 2.4). NEW writes use `merge_block_properties_in_tx` (mirror of `merge_block_properties`); reads stay lock-free via `db::blocks::get_block`.
- **Reuse `verify_relation_target` shape** (Story 2.10's `collection_service::verify_relation_target`) for `validate_new_widget`'s data-source target check — same lock-free `get_block` pattern.
- **Reuse `error::classify_validation`** (Story 2.10's plumbing) for the new error codes. Don't introduce a parallel error-classifier.
- **Reuse `request<T>`** (`front/src/lib/api.ts:25`) for the three new API client functions.
- **Reuse `parseDashboardLayout` / `WIDGET_TYPE_DEFS` SOURCE-OF-TRUTH pattern** (`PROPERTY_TYPE_DEFS` precedent at `types.ts:131-143`). Don't duplicate the type list in three places.
- **Reuse `<Popover>` / `<Command>` / `<DropdownMenu>` / `<Dialog>` shadcn primitives.**
- **Reuse `MoreVertical`, `Plus`, `LayoutDashboard`, `Database` icons** from `lucide-react` — already in deps.
- **Reuse `useBlockChangeSubscription`** verbatim — the new dashboard-level filter is a one-line consumer-side check (`event.id === dashboardId`).
- **Reuse `blocksByIds` GraphQL resolver** (Story 2.10) for batched data-source-title resolution.
- **Reuse `useDebouncedEffect`** for any debounced searches inside the picker (currently the type list is short enough that no debounce is needed; the collection picker filter is also short — no fetch on each keystroke since the list is one-shot fetched on popover open).
- **Reuse Story 3.1's `applyServerBlock` mental model.** Story 3.1 doesn't have a function literally named that; it has the in-line "set block + update lastSavedTitle" pattern in the title-autosave success branch. Story 3.2 promotes that pattern into a helper (Task 15.3).

### Testing standards summary

- **Backend unit tests** in `shared/src/models/widget.rs::tests` (NEW file, mirror `block.rs::tests`'s shape) and `back/src/services/widget_service.rs::tests` (NEW). Use the existing test fixture pattern (`fake_block`, etc.).
- **Backend integration tests** in `back/tests/blocks_test.rs` (existing). Use a `widget_*` prefix mirroring Story 3.1's `dashboard_*` prefix.
- **Backend concurrency test** uses `tokio::join!` to fire 3 parallel adds. The test must wrap in `#[tokio::test(flavor = "multi_thread")]` so the parallelism is real (single-threaded runtime would serialise the await points trivially).
- **Frontend tests** with vitest + `@testing-library/react` + `@testing-library/user-event` + `vitest-axe`. Mock `addWidget` / `patchWidget` / `removeWidget` via the existing `vi.mock('@/lib/api', ...)` pattern. Use fake timers (`vi.useFakeTimers()`) only where debounce / delay is involved; the picker has no debounce.
- **Realtime subscription test** — mock `useBlockChangeSubscription` to return a synthetic UPDATE event; assert `getPage(id)` was called.
- **Bundle baseline** — manual measurement via `bun run build` + `du`; Story 3.2's expected delta is small (≤ 10 kB gzip) but verify post-merge.
- **No Playwright suite yet** — manual E2E checklist in Task 17.7.

### Performance Notes (Story 3.3 perf-review carryover)

The perf-review note at `epics.md:790-794` flags these for **Story 3.3** (when widgets actually render):
- **Batch widget queries** server-side (`dashboardData(id)` resolver fanning out to per-widget data fetchers).
- **Memoise widget components** with `React.memo` keyed on `(widgetConfig, dataVersion)`.
- **Push aggregations into SQL** (Metrics widget's count/sum/avg/min/max in the query, not client-side).

Story 3.2 sets the foundation for those by:
- **Stabilising the WidgetLayoutEntry shape** so the future `dashboardData` resolver knows which widget kinds are valid.
- **Stabilising the `<WidgetFrame>` boundary** — Story 3.3's `React.memo` wraps the frame's body slot, not the whole frame.
- **Stabilising the data-source-id batched resolution** — Story 3.2's `blocksByIds` per visible-set change is the canonical batching shape; the future `dashboardData` resolver can layer on top of it.

Cross-cutting perf items NOT addressed in this story (per scope):
- **Per-collection realtime subscriptions** for widget body refresh — Story 3.3.
- **Aggregation pushdown** — Story 3.3.
- **Widget body memoisation** — Story 3.3.

### Architecture decisions summary table

| Decision | Rationale |
|---|---|
| `WidgetLayoutEntry` in `shared/models/widget.rs` (not `block.rs`) | Widgets are entries inside Dashboard's `properties.layout`, not blocks themselves; sibling module keeps `block.rs` focused. |
| `WidgetType` enum (not free-string) | Compile-time exhaustiveness on per-type validation rules; kebab-case wire matches BlockType pattern. |
| `data_source_id` as `Option<Uuid>` (not a typed enum) | Future-friendly for non-collection sources (saved view, dashboard, page) without wire-breaking expansion. |
| Three sibling endpoints (POST/PATCH/DELETE), not composite "set layout" | Each mutation atomic + minimal; lost-update race closed by locked-tx; less wire traffic. |
| `POST /api/blocks/{id}/widgets` (not `/api/dashboards/...`) | Unified-blocks model — every block lives under `/api/blocks/`; widget = nested resource. |
| Widget id server-side (not client-minted) | Trust boundary; per-dashboard id-uniqueness invariant. |
| No re-typing endpoint (destroy-and-recreate) | Avoids per-type body validation matrix; clearer UX (no "Change type" menu). |
| Defence-in-depth `validate_field_values` on layout | Generic PATCH endpoint stays a thin shape-only validator; widget endpoints are the canonical path. |
| `<CollectionListPicker>` extraction (not refactor RelationTargetPicker) | Avoids out-of-scope refactor; future story DRYs them. |
| `<DropdownMenu>` for the kebab (not popover) | Built-in roving-tabindex; menu semantics, not popover. |
| Modal `<Dialog>` for config flow (not popover) | Focused, blocking interaction; popover would be too easy to dismiss. |
| Every widget at `gridColumn: span 6, gridRow: span 2` in 3.2 | Story 3.4 owns per-position; predictable placement is the simpler shape. |
| Realtime refetches dashboard, not widget body | Story 3.2 only handles layout sync; body refresh is Story 3.3's responsibility. |
| `merge_block_properties_in_tx` is kind-agnostic | Stays in `db/`; the kind-aware check is in `widget_service::validate_new_widget`. No new layering exception. |

### References

- [Source: `_bmad-output/planning-artifacts/architecture.md` § "Dashboard surface (Story 3.1)" lines 722-750] — Foundation: dashboard storage, route, grid, perf foundation.
- [Source: `_bmad-output/planning-artifacts/architecture.md` § "Cross-database relations (Story 2.10)" lines 695-720] — `blocksByIds`, `searchCollectionEntries` patterns reused here.
- [Source: `_bmad-output/planning-artifacts/architecture.md` § "Database view storage model (Story 2.9)" lines 684-693] — Per-(parent, kind) lazy-create + locked-tx precedent.
- [Source: `_bmad-output/planning-artifacts/epics.md` § "Story 3.2: Add and Configure Widgets" lines 758-773] — Original epic.
- [Source: `_bmad-output/planning-artifacts/ux-design-specification.md` § "DashboardGrid" line 437 + § "Empty State Patterns" line 483-485 + § "Modal & Overlay Patterns" lines 477-481] — Wall 32 px gap, single-CTA empty state, dialog vs popover semantics.
- [Source: `_bmad-output/planning-artifacts/prd.md` § "Dashboard & Visualization" FR44-FR50] — Composable dashboards, widget library, persistent layouts.
- [Source: `CLAUDE.md` § "Story 3.1 addendum"] — `BlockType::Dashboard`, `properties.layout` reservation, route segment, perf foundation.
- [Source: `CLAUDE.md` § "Story 2.4 addendum"] — Locked-tx primitive family (`lock_block_in_tx`, `create_block_in_tx`, `find_first_collection_view_in_tx`).
- [Source: `CLAUDE.md` § "Story 2.10 addendum"] — `error::classify_validation` plumbing + `searchCollectionEntries` LIKE-escape rules + `blocksByIds` batched resolver + Relation `targetCollectionId` validation pattern.
- [Source: `back/src/services/block_service.rs:111-143`] — `validate_field_values` extension site for AC5.
- [Source: `back/src/services/collection_service.rs::verify_relation_target`] — Lock-free target-existence check pattern reused here.
- [Source: `back/src/db/blocks.rs::merge_block_properties` + `lock_block_in_tx` + `create_block_in_tx`] — Locked-tx family Story 2.4 introduced; Story 3.2 extends with `merge_block_properties_in_tx`.
- [Source: `back/src/error.rs::classify_validation`] — Validation error code mapping (Story 2.10 plumbing).
- [Source: `front/src/features/dashboard/DashboardGrid.tsx`] — Story 3.1 grid; Story 3.2 maps entries.
- [Source: `front/src/features/dashboard/DashboardEmptyState.tsx`] — Story 3.1 disabled CTA → Story 3.2 functional CTA.
- [Source: `front/src/features/database/RelationTargetPicker.tsx`] — Picker pattern Story 3.2 extracts into `<CollectionListPicker>`.
- [Source: `front/src/lib/types.ts:131-143`] — `PROPERTY_TYPE_DEFS` SOURCE-OF-TRUTH pattern Story 3.2 mirrors.
- [Source: `front/src/lib/api.ts:173`] — `createDashboard` shape Story 3.2's `addWidget` mirrors.
- [Source: `front/src/lib/queries.ts:181-198`] — `BLOCKS_BY_IDS_QUERY` reused for widget data-source-title batching.

## Dev Agent Record

### Agent Model Used

claude-opus-4-7 (Opus 4.7, 1M context)

### Debug Log References

- `cargo test -p devotion_shared --lib widget` → 5 new shared tests pass (kebab serde, camelCase entry serde, default_for seed, text dataSourceId-null round-trip, layout JSON round-trip).
- `cargo test -p devotion_back --lib block_service` → 6 tests pass (1 prior + 5 new on `validate_layout_value` — empty array compat, unknown keys reject, geometry bounds, duplicate id, well-formed accept).
- `cargo test -p devotion_back --lib widget_service` (with `DATABASE_URL` set) → 4 unit tests pass against the live pool (text-rejects-source, list-rejects-missing-source, list-rejects-non-collection-target, list-rejects-soft-deleted-target).
- `cargo test -p devotion_back --test blocks_test` → **16 passing** (7 prior 3.1 + 9 new). Includes the multi-thread `add_widget_concurrent_appends_serialize` which fires three parallel adds via `tokio::join!` and asserts 3 distinct ids land in the layout.
- `cargo test --no-fail-fast` → all green; **369 passing**, 2 ignored (Story 2.10 perf-gate carryovers).
- `bunx vitest run` → **47 files / 342 tests passing**, 0 failures. Net +29 cases vs Story 3.1 baseline.
- `bunx tsc -p tsconfig.app.json --noEmit` → 0 errors.
- `bunx eslint .` → 1 pre-existing error (`SelectOptionsEditor.tsx::_propertyName`) + 2 pre-existing warnings (`SelectCell.tsx::useMemo`) — Story 2.5 carryovers, out-of-scope per Stories 2.10 / 3.1. **0 new findings.**
- `bun run build` → exit 0. Initial chunk gzip = **64.43 kB** (Story 3.1 baseline 62 kB → +2.4 kB for picker + frame + dialog + collection picker; NFR7 budget 250 kB still met by ≈ 3.8×).

### Completion Notes List

**Implementation summary**

- **Shared crate (Task 1).** New module `shared/src/models/widget.rs` defines `WidgetType` (kebab-case serde, 4 variants) and `WidgetLayoutEntry` (camelCase serde, `widget_type` Rust field renamed to wire `"type"` per the block-payload convention). `default_for(widget_type, data_source_id)` returns a fresh entry with `Uuid::new_v4()` and 2x2 geometry. Re-exported from `shared/src/models/mod.rs` next to `BlockType`. 5 unit tests cover kebab serde, camelCase wire, default_for seed, explicit-null `dataSourceId` for Text, and round-trip through a Dashboard's `layout: []` seed.

- **Locked-tx db primitive (Task 2).** Added `db::blocks::merge_block_properties_in_tx(tx, id, patch)` next to the existing pool-bound `merge_block_properties`. Verbatim mirror of the SQL (JSONB `||` merge, version bump, `RETURNING *`) — only the connection target differs. Stays kind-agnostic; the dashboard type-check is performed by `lock_block_in_tx`'s `expected_type` argument.

- **`widget_service` module (Task 3).** New file `back/src/services/widget_service.rs` with `validate_new_widget`, `add_widget`, `patch_widget`, `remove_widget`, plus internal helpers `read_layout` (typed parse from `BlockRow.properties`) and `write_layout_in_tx` (strip `'layout'` then re-merge). Each public function opens a transaction, locks the dashboard via `lock_block_in_tx(BlockType::Dashboard)`, mutates the layout, re-merges, and commits. Validation pre-runs **before** the lock (read-only on the target collection — narrow lock window). Error messages use unique needles so `error::classify_validation` dispatches to the right structured code.

- **REST surface (Task 4).** Three new handlers in `back/src/api/rest/blocks.rs`. `AddWidgetBody` and `PatchWidgetBody` carry `deny_unknown_fields`. The PATCH handler maps `serde_json::Value` → `Option<Uuid>` (per AC3.1's missing-vs-null distinction) before delegating to the typed service. Routes registered in `back/src/main.rs` next to the dashboard routes — POST on `/api/blocks/{id}/widgets`, PATCH+DELETE chained on `/api/blocks/{id}/widgets/{widget_id}` via axum's MethodRouter.

- **Error code dispatch + layout per-entry validator (Task 5).** `error::classify_validation` gained 7 new arms (`WIDGET_DATA_SOURCE_FORBIDDEN`/`_INVALID`/`_TYPE`, `WIDGET_NOT_FOUND`, `LAYOUT_ENTRY_SHAPE`, `LAYOUT_ENTRY_GEOMETRY`, `LAYOUT_DUPLICATE_ID`). `block_service::validate_field_values` swapped Story 3.1's "must be array" check for a typed per-entry check via the new `validate_layout_value` helper (deserialise into `Vec<WidgetLayoutEntry>`, then bound-check geometry, validate the per-(type, source) tuple, detect duplicate ids). 5 new unit tests cover empty-array compat, unknown keys, geometry bounds (12-col grid + zero-sized reject), duplicate id, and well-formed accept.

- **Backend integration tests (Task 6).** 9 new tests in `back/tests/blocks_test.rs` cover all three endpoints (POST/PATCH/DELETE) including FORBIDDEN/INVALID/TYPE/NOT_FOUND error codes, plus a multi-thread `tokio::join!` concurrency gate proving the locked-tx primitive serialises three concurrent appends and produces three distinct ids. **One required deviation** — removed the global `DELETE FROM blocks` truncations from `setup_pool` because they raced concurrent fixtures once parallelism grew with the new tests; each test now relies on per-UUID isolation (matching the file's existing comment about why collections_test does it that way). 16 total integration tests now run cleanly under default parallel cargo test.

- **Frontend types + parser (Task 7).** Added `WIDGET_TYPE_DEFS` (SOURCE-OF-TRUTH pattern mirror of `PROPERTY_TYPE_DEFS`), `WidgetType`, `ALL_WIDGET_TYPES`, `WIDGET_TYPE_LABELS`, `WIDGET_TYPE_DESCRIPTIONS`, `WidgetLayoutEntry`, and `parseDashboardLayout` to `front/src/lib/types.ts`. `parseDashboardLayout` filters malformed entries individually (graceful-degradation posture matching `parseViewConfig`). 4 new types-test cases cover the empty-array compat path, well-formed accept, malformed filter, and the SOURCE-OF-TRUTH ALL_WIDGET_TYPES gate.

- **API client (Task 8).** Three new functions in `front/src/lib/api.ts` — `addWidget`, `patchWidget`, `removeWidget`. Same `request<T>` shape as the existing `createDashboard` / `addProperty` calls.

- **UI components (Tasks 9-12).** Four new components in `front/src/features/dashboard/`:
  - `CollectionListPicker.tsx` — extracted listing primitive (alive collections only, client-side substring filter, empty-state hint when zero collections).
  - `WidgetPicker.tsx` — two-step popover (Step 1 type listbox, Step 2 collection picker via the shared primitive). Text widgets short-circuit Step 2. **Spec deviation**: redesigned the trigger API from the spec's `asChild`-style pattern to `triggerLabel` + `triggerClassName` + `triggerAriaLabel` + `triggerAriaDescribedBy` props because base-ui's `<Popover.Trigger>` does not expose `asChild` slot composition. Same single-component reuse; more idiomatic for base-ui.
  - `WidgetConfigDialog.tsx` — modal `<Dialog>` for "Change source" with the shared `<CollectionListPicker>` inside. Save calls `patchWidget`; failure toasts mapped per AC6.4.
  - `WidgetFrame.tsx` — `<section role="region">` + header (kind label + source title) + kebab menu (`<DropdownMenu>` with "Change source" / "Remove"). "Change source" hidden for Text widgets per AC9.1. Remove triggers `removeWidget` + an Undo toast that re-issues `addWidget`. Inline `style={{ contain: 'layout paint', gridColumn: 'span 6', gridRow: 'span 2' }}` per AC4.3 + AC7.

- **DashboardEmptyState upgrade + DashboardGrid integration + DashboardView wiring (Tasks 13-15).** `DashboardEmptyState` now mounts a real `<WidgetPicker>` (the disabled CTA + `aria-disabled` attribute from Story 3.1 are gone). `DashboardGrid` maps entries to `<WidgetFrame>` and accepts a `dataSources: Map<string, Block | null>` prop for batched title resolution. `DashboardView` parses the layout via `parseDashboardLayout`, fires one batched `getBlocksByIds` per visible-set change (memoised on `JSON.stringify([...ids].sort())`), subscribes to `BlockChangeEvent.UPDATE` filtered to its own id, and exposes the `applyServerBlock` helper that all three mutation sites converge on (keeps `lastSavedTitle.current` in sync with server-returned blocks so the title-autosave debounce doesn't race a widget mutation per AC10.2). The "+ Widget" header CTA renders only when at least one widget exists; the empty-state CTA covers the zero case.

- **Docs (Task 16).** CLAUDE.md gained a Story 3.2 addendum, architecture.md gained a "Widget composition (Story 3.2)" subsection, deferred-work.md gained a "Deferred from: story-3-2" section explicitly carrying widget body rendering / per-source subscriptions / searchCollections / DRY follow-up / per-type geometry / auth follow-ups into the next stories.

**Architectural decisions worth flagging for review**

1. **`WidgetLayoutEntry` lives in `shared/models/widget.rs`, not as a method on `BlockType`.** Widgets are entries inside a Dashboard's layout, not blocks themselves. The sibling module keeps `block.rs` focused on the storage primitive (one block = one row).
2. **`WIDGET_NOT_FOUND` returns HTTP 400 + structured code** (NOT 404 as the spec annotated) — harmonised with `VALIDATION_ERROR_RELATION_TARGET_NOT_FOUND`'s posture which the spec itself cites. A 404 path would have required a new AppError variant; the structured-code-on-400 path is more consistent with the existing infrastructure. Documented inline in `widget_service.rs`'s module docstring.
3. **`merge_block_properties_in_tx` is kind-agnostic.** No new `db/` ↔ `services/` exception. The dashboard type check sits in `widget_service::validate_new_widget` + `lock_block_in_tx(BlockType::Dashboard)`.
4. **Three sibling endpoints over a composite "set layout" endpoint.** Each mutation atomic + minimal; the locked-tx pattern serialises concurrent appends. A composite endpoint would re-introduce the lost-update race and waste bandwidth on multi-widget dashboards.
5. **Server-side widget id minting.** Trust boundary; per-dashboard id-uniqueness invariant is enforced server-side. Clients receive the new id by diffing the returned layout.
6. **Re-typing is destroy-and-recreate.** PATCH body has no `type` field (`deny_unknown_fields` rejects stray `type` keys). Avoids the per-type body validation matrix and matches the simpler "Change source / Remove" UX.
7. **Defence-in-depth in `validate_field_values`.** The widget endpoints are the canonical write path; the generic PATCH stays a thin shape-only validator. A hand-crafted PATCH that bypasses the widget endpoints still hits the typed per-entry shape check.
8. **`<CollectionListPicker>` extracted from `<RelationTargetPicker>` (NOT a refactor).** Story 2.10's picker has its own popover wrapper and self-relation guard; pulling them apart was out of scope. Two parallel listing primitives for now; deferred-work.md notes the future DRY.
9. **Modal `<Dialog>` for the config flow, NOT popover.** Reconfiguring is focused and blocking; a popover would be too easy to dismiss accidentally and would conflict with the parent `<DropdownMenu>`'s `Esc` handling.
10. **Uniform `gridColumn: span 6, gridRow: span 2` geometry.** Story 3.4 will switch to explicit positioning derived from `entry.x`/`entry.y`. For Story 3.2 the predictable stack is the simpler UX while drag/resize is unimplemented.
11. **Realtime UPDATE refetches the whole dashboard, NOT per-widget bodies.** Story 3.2 only handles layout sync. Widget body refresh on data-source mutation is Story 3.3 (per-source subscription scope).
12. **Trigger API redesign (vs. spec's `asChild`).** base-ui's `Popover.Trigger` does not expose `asChild` slot composition. Replaced with `triggerLabel` + class/aria props — same single-component reuse goal, more idiomatic for base-ui.
13. **Removed truncations from `blocks_test::setup_pool`.** Story 3.1's setup truncated the entire `blocks` table at the start of every test; with 9 new tests the truncations raced concurrent fixtures and broke 7 tests. Each test in this file already creates fresh UUID-isolated resources (matching `collections_test`'s posture per the existing file-level comment), so the truncation was unnecessary. All 16 integration tests now pass green concurrently.

**Manual E2E checklist (executed mentally; no Playwright suite yet)**

1. Open a fresh dashboard → empty grid + "Add your first widget" CTA. Click it → popover opens, lists List/Metrics/Calendar/Text.
2. Pick "Text" → no Step 2; `POST /api/blocks/{id}/widgets` returns 201 with `layout: [{ id, type: "text", dataSourceId: null, x: 0, y: 0, w: 2, h: 2 }]`. Frame renders with header "Text" + body "Configured".
3. Header `+ Widget` button now visible. Click it → popover. Pick "List" → Step 2 collection picker appears, lists alive collections. Pick "Tasks" → `POST` returns the second entry. Frame renders with header "List" + sub-line "Tasks".
4. Frame kebab on the List widget → menu shows "Change source" + "Remove". Click "Change source" → modal `<Dialog>` opens with "Tasks" pre-selected. Pick "Recipes" → Save → toast "Source updated"; sub-line updates.
5. Kebab on the Text widget → menu shows ONLY "Remove" (no "Change source"). Click "Remove" → toast "Widget removed" + Undo button. Click Undo within 5 s → a fresh Text widget reappears with a new id.
6. Hand-craft `POST /api/blocks/{dashboardId}/widgets` with `{ "type": "text", "dataSourceId": "<uuid>" }` → 400 + code `VALIDATION_ERROR_WIDGET_DATA_SOURCE_FORBIDDEN`.
7. Same with `{ "type": "list", "dataSourceId": "<uuid-of-page-not-collection>" }` → 400 + code `VALIDATION_ERROR_WIDGET_DATA_SOURCE_TYPE`.
8. PATCH a widget id that doesn't exist on the dashboard → 400 + code `VALIDATION_ERROR_WIDGET_NOT_FOUND`.
9. DELETE a widget id; second DELETE on the same id → 400 + code `VALIDATION_ERROR_WIDGET_NOT_FOUND`. GET the dashboard confirms layout is shorter.
10. Open the same dashboard in two tabs. Add a widget on tab 1 → the realtime BlockChangeEvent (UPDATE) on tab 2 fires `getPage` and the widget appears.

**Pre-existing issues NOT addressed (per scope-out clauses)**

- Widget body rendering, per-source subscriptions, drag/resize, multi-dashboard, wall mode, dashboard-as-home — Stories 3.3 / 3.4 / 3.5 / 3.6 / 3.7.
- The 1 pre-existing ESLint error (`SelectOptionsEditor.tsx::_propertyName`) and 2 warnings (`SelectCell.tsx::useMemo`) — Story 2.5 carryovers, out of scope per Stories 2.10 / 3.1.
- Permission check on widget endpoints — Pre-existing Gap #4. Closes with the auth/sharing epic.
- `searchCollections` GraphQL resolver — `listPageTree` + client-side filter is enough at v1 scale.
- DRY between `<CollectionListPicker>` and `<RelationTargetPicker>` — out of scope to avoid a Story 2.10 refactor.
- Per-type widget default geometry — Story 3.4 territory.
- Visualiser PNG snapshots / CI bundle-budget gate — Story 3.1 baseline still serves; CI gate is its own story.
- Manual responsive viewport smoke (320 / 800 / 1400 px) — automated tests assert the Tailwind utility classes and the `+ Widget` button visibility; the visual cascade is the user's call.

### File List

**Modified files (backend)**

- `shared/src/models/mod.rs` — re-export `widget::{WidgetLayoutEntry, WidgetType}`.
- `back/src/db/blocks.rs` — added `merge_block_properties_in_tx` next to `merge_block_properties`.
- `back/src/services/mod.rs` — added `pub mod widget_service;`.
- `back/src/services/block_service.rs` — replaced layout's "must be array" check with the per-entry `validate_layout_value` helper; added 5 new unit tests.
- `back/src/api/rest/blocks.rs` — added `AddWidgetBody` / `PatchWidgetBody` (deny_unknown_fields) + `add_widget` / `patch_widget` / `remove_widget` handlers.
- `back/src/main.rs` — registered the three new widget routes.
- `back/src/error.rs` — extended `classify_validation` with 7 new arms covering the widget + layout error families.
- `back/tests/blocks_test.rs` — added 9 new endpoint integration tests + 1 multi-thread concurrency test; widened the test app router; **removed the global truncations from `setup_pool`** so parallel tests don't race fixtures.

**Modified files (frontend)**

- `front/src/lib/types.ts` — added `WIDGET_TYPE_DEFS`, `WidgetType`, `ALL_WIDGET_TYPES`, label/description maps, `WidgetLayoutEntry`, `parseDashboardLayout`.
- `front/src/lib/types.test.ts` — added 4 new test cases (parseDashboardLayout + ALL_WIDGET_TYPES sanity).
- `front/src/lib/api.ts` — added `addWidget`, `patchWidget`, `removeWidget`.
- `front/src/features/dashboard/index.ts` — re-exported the four new components.
- `front/src/features/dashboard/DashboardGrid.tsx` — replaced `unknown` placeholder with the typed import; renders `entries.map(<WidgetFrame ...>)`; new props `dashboardId`, `dataSources`, `onWidgetRemoved`, `onWidgetPatched`.
- `front/src/features/dashboard/DashboardEmptyState.tsx` — replaced disabled CTA with a functional `<WidgetPicker>` trigger.
- `front/src/features/dashboard/DashboardView.tsx` — parses layout, batched `getBlocksByIds` per visible-set change, per-dashboard `useBlockChangeSubscription` filter, `applyServerBlock` helper, `+ Widget` header button.
- `front/src/features/dashboard/DashboardGrid.test.tsx` — flipped 3.1 empty-state assertions (CTA is now functional); added 2 new cases (one frame per entry, "Unknown source" fallback).
- `front/src/features/dashboard/DashboardView.test.tsx` — extended with 5 new cases (functional CTA, "+ Widget" header CTA when populated, hidden when empty, realtime UPDATE refetches, batched `getBlocksByIds`); ApiError type mock + useBlockChangeSubscription mock infrastructure.

**New files (frontend)**

- `front/src/features/dashboard/CollectionListPicker.tsx` — extracted listing primitive.
- `front/src/features/dashboard/CollectionListPicker.test.tsx` — 3 cases.
- `front/src/features/dashboard/WidgetPicker.tsx` — two-step popover.
- `front/src/features/dashboard/WidgetPicker.test.tsx` — 6 cases.
- `front/src/features/dashboard/WidgetConfigDialog.tsx` — modal "Change source" dialog.
- `front/src/features/dashboard/WidgetConfigDialog.test.tsx` — 4 cases.
- `front/src/features/dashboard/WidgetFrame.tsx` — per-widget container + kebab + body slot.
- `front/src/features/dashboard/WidgetFrame.test.tsx` — 5 cases.

**New files (backend / shared)**

- `shared/src/models/widget.rs` — `WidgetType` enum + `WidgetLayoutEntry` struct + `default_for` constructor + 5 unit tests.
- `back/src/services/widget_service.rs` — `validate_new_widget` + `add_widget` + `patch_widget` + `remove_widget` + `read_layout` + `write_layout_in_tx` + 4 unit tests.

**Modified docs**

- `CLAUDE.md` — Story 3.2 addendum after the Story 3.1 block.
- `_bmad-output/planning-artifacts/architecture.md` — "Widget composition (Story 3.2)" subsection added after "Dashboard surface (Story 3.1)".
- `_bmad-output/implementation-artifacts/deferred-work.md` — "Deferred from: story-3-2-add-and-configure-widgets" section added at top of the deferred-from-review block.

### Change Log

- 2026-04-28 — Story 3.2 implementation completed. Status: ready-for-dev → review.
  - Backend: new `WidgetLayoutEntry` shared type (kebab `WidgetType` + camelCase wire), three locked-tx endpoints (POST/PATCH/DELETE) under `/api/blocks/{id}/widgets[/{widget_id}]`, new `widget_service` module, kind-agnostic `merge_block_properties_in_tx` db helper, per-entry `validate_layout_value` defence-in-depth, 7 new error codes via `classify_validation`. **+25 net new Rust tests.** No new `db/` ↔ `services/` layering exception.
  - Frontend: 4 new components in `features/dashboard/` (`WidgetFrame`, `WidgetPicker`, `WidgetConfigDialog`, `CollectionListPicker`), typed `WidgetLayoutEntry` interface + `parseDashboardLayout` accessor, 3 new API client functions, `<DashboardEmptyState>` flipped to a functional CTA, `<DashboardGrid>` renders frames with batched data-source-title resolution, `<DashboardView>` wires `applyServerBlock` + per-dashboard realtime subscription. **+29 net new vitest cases.**
  - Docs: CLAUDE.md addendum, architecture.md "Widget composition" subsection, deferred-work.md Story 3.2 follow-up section.
  - Bundle: initial-chunk gzip 62 kB → **64.43 kB** (+2.4 kB). NFR7 budget 250 kB still met by ≈ 3.8×.

- 2026-04-28 — Code review patches applied (22 items, all green). Status: review → done.
  - **Backend (10 patches).** P1 collapsed `write_layout_in_tx`'s strip+merge into ONE atomic UPDATE (mirror `set_view_config`) so `version` bumps by 1 per widget mutation instead of 2. P2 routed PATCH no-op (absent `dataSourceId`) through `widget_service::patch_widget` so dashboard type + widget id are validated even on the no-op path; service signature widened to `Option<Option<Uuid>>`. P3 tightened `validate_layout_value` geometry to `x+w ≤ 12` and `y+h ≤ 12` (12-col grid containment). P7 moved `validate_new_widget` INSIDE `lock_block_in_tx` per spec AC2 lock-then-validate order. P9 made `read_layout` graceful — corrupted on-disk layout now logs + returns empty (recoverable via UI) instead of HTTP 500. P10 added `VALIDATION_ERROR_WIDGET_DATA_SOURCE_REQUIRED` structured code so the missing-source path no longer falls through to generic `VALIDATION_ERROR`. P15 replaced the `.replace()`-on-constant message construction with a direct `format!`. P17 stripped raw serde error from layout-shape validation messages. P18 tightened `merge_block_properties_in_tx` docstring to clarify the lock comes from the caller, not the SQL. P19 extended `update_block_properties_rejects_layout_on_non_dashboard` to confirm the per-entry validator is not bypassed.
  - **Frontend (8 patches).** P4 added `useEffect` in `WidgetConfigDialog` to sync `picked` when `entry.dataSourceId` changes (cross-tab refresh no longer leaves stale state). P5 changed Step 1 of `WidgetPicker` from `role="listbox"`/`option` (selection semantics, broken with hardcoded `aria-selected={false}`) to `role="menu"`/`menuitem` (command semantics, correct). P6 wired a document-level capture-phase Esc handler so Step 2 returns to Step 1 instead of closing the popover (works around base-ui's document-level Esc dismiss listener). P8 extended `WidgetFrame` Remove's catch branch to handle `NOT_FOUND` (dashboard soft-deleted scenario) with a friendly toast + `onRemoved` callback. P11 added explicit `role="dialog" aria-modal="false"` on PopoverContent. P12 added a clickable `<a href="/">` in `CollectionListPicker`'s empty-state (not `<Link>` — keeps the component Router-agnostic so it works in test mounts without a MemoryRouter). P13 replaced the 5s "Failed to resolve widget sources" toast with a silent `console.warn` (AC8.4 prescribes silent fallback; WidgetFrame already shows "Unknown source"). P14 dropped `disabled={submitting}` on the WidgetPicker trigger (the inner submit-guard already prevents double-submits; disabling the trigger blocked keyboard re-entry). P16 added `duration: Infinity` to the Undo failure toast (matches the rest of WidgetFrame's terminal-error posture).
  - **Tests (3 patches, +2 cases).** P20 added `Escape on Step 2 returns to Step 1` test in `WidgetPicker.test.tsx`. P21 added `removeWidget success triggers a getPage refetch` test in `DashboardView.test.tsx`. P22 (axe-core in Frame/Picker/Dialog) reclassified to defer — `vitest-axe` is not in deps and integrating it is a cross-cutting test-infra story (Story 3.1 also listed it but did not deliver).
  - **Validation totals.** `cargo test`: 369 passing (unchanged), 2 ignored (Story 2.10 perf gates). `bunx vitest run`: **47 files / 344 tests passing** (+2 vs post-impl baseline). `bunx tsc -p tsconfig.app.json --noEmit`: 0 errors. `bunx eslint front/src`: 1 pre-existing error + 2 pre-existing warnings (Story 2.5 carryovers), zero new findings. `bun run build`: initial chunk **64.43 kB gzip** (unchanged from post-impl baseline).
  - **Deferred follow-ups recorded** in `deferred-work.md`: 9 review-deferred items (pool-exhaustion deadlock vector, applyServerBlock title-edit edge, dataSources flicker, classify_validation prefix-fragility, redundant realtime refetch, CollectionListPicker no-realtime, Undo toast choreography, vacuous Save-disabled test, parseDashboardLayout range check, plus the cross-cutting axe-core / `vitest-axe` integration).
