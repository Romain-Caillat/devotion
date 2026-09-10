# Story 3.3: Widget Types — List, Metrics, Calendar

Status: done

<!-- Note: Validation is optional. Run validate-create-story for quality check before dev-story. -->

## Story

As a **user**,
I want **the four widget kinds (List, Metrics, Calendar, Text) to render their actual content — entries from the linked database, the right aggregate number, a compact month grid, or a free-form markdown note — instead of the placeholder string "Configured" Story 3.2 left in the body slot**,
so that **a dashboard finally pays back the time I spent picking widgets: I see today's overdue entries in a List, the count of pending invoices in a Metrics widget, this week's events in a Calendar widget, and my own short markdown note next to them — all refreshing within 2 s of the underlying database changing (NFR5), all on one screen.**

This is the **third story of Epic 3**. Story 3.1 reserved `properties.layout: []` and shipped the empty 12-column grid. Story 3.2 made `<WidgetFrame>` real (header + kebab menu) and wired `POST/PATCH/DELETE /api/blocks/{id}/widgets` so the user can ADD a widget — but the body slot still renders the literal string `"Configured"` (3.2 AC7 / `WidgetFrame.tsx:181-185`). Story 3.3 closes that gap by:

- Dispatching the `<WidgetFrame>` body slot on `entry.type` to one of four typed body components (`<ListWidgetBody>`, `<MetricsWidgetBody>`, `<CalendarWidgetBody>`, `<TextWidgetBody>`).
- For List / Metrics / Calendar, fetching the data source's entries via the **existing** `listFilteredCollectionEntries` GraphQL resolver (Story 2.4) and shaping it per type. **No new resolver** in 3.3 — the perf-batched `dashboardData(id)` resolver flagged in `epics.md:790-794` is explicitly deferred to Story 3.4 (see Out of Scope §"Server-side widget query batching"). v1 fans out one GraphQL query per non-Text widget; the urql normalised cache deduplicates same-collection widgets, and the per-collection realtime filter (Story 2.9) keeps refresh costs proportional to user activity, not to dashboard width.
- Per-widget realtime: each non-Text widget body subscribes via `useBlockChangeSubscription` filtered to its own `dataSourceId` (`event.collectionId === entry.dataSourceId`), so an entry change in collection A does NOT refetch widgets pointing at collection B. Story 3.2's per-dashboard subscription stays untouched — it covers layout sync, not body data sync.
- A `QuickAddInput` at the bottom of every List widget (UX spec line 337 / 369: "List widgets have inline quick-add input"). Inline `<input type="text">`; Enter commits via `createEntry(collectionId, { title })`; Escape clears; the new entry surfaces via the realtime subscription within ~1 s. Story 3.2's `InlineNewCard` (Kanban inline) is the precedent shape.
- A `<TextWidgetBody>` whose content lives at `WidgetLayoutEntry.config.markdown` (NEW field). Editing happens through a **lightweight `<textarea>`** inside a config-side flow (extension of `<WidgetConfigDialog>` — see AC9 / Out of Scope §"WYSIWYG markdown for Text widget"); rendering uses **`@platejs/markdown`'s `markdown.deserialize` + Plate's read-only static editor** because that dependency is already in `front/package.json` (`^52.3.22`) and shipping a separate `react-markdown` would duplicate ~30 kB gzip.
- Per-type **default geometry** at `add_widget` time — Metrics 1×2 (single big number, no need for a 6-col span), Calendar 6×4 (a month grid needs vertical room), List 6×3, Text 6×2 (current default). Stored on the entry; Story 3.4 will let the user override via drag/resize. The `WIDGET_LAYOUT_DEFAULTS` mapping lives in `shared/src/models/widget.rs` next to `default_for(...)` so backend and frontend agree on the same numbers.
- An "edit-mode-aware **fast-path memoisation**" of widget bodies via `React.memo` keyed on `(entry, dataSource?.id)` so the parent grid's re-renders (Story 3.4 will rerun on every drag tick) don't re-render every widget body. The keys are stable references — entries come from `parseDashboardLayout` which already memoises on the block reference.

What 3.3 deliberately does **NOT** do:
- **No new aggregation resolver.** Metrics widget computes `count` / `sum` / `avg` / `min` / `max` **client-side** over the entries array `listFilteredCollectionEntries` returns. That's ~100× more wire traffic than a server-side aggregate on a 10 k-entry collection — the perf review in `epics.md:790-794` calls this out and the `epics.md:794` "push aggregation into SQL" item is folded into Story 3.4's perf pass alongside the `dashboardData(id)` batched resolver. v1 ships the simpler shape; collections with > 1 k entries surface a warning ("Showing aggregate of first 1000 entries") and the user knows to wait for the perf pass.
- **No drag, resize, or edit-mode chrome** on widgets. Story 3.4 owns those.
- **No widget body permission check.** Pre-existing Gap #4 (`deferred-work.md`); every endpoint in the codebase is unauthenticated today. When auth lands, a List widget showing entries from a collection the viewer can't read MUST hide the entries. Out of scope here.
- **No WYSIWYG markdown editing inside the widget body.** Story 3.3's Text widget body is **read-only**. Editing happens via the `<WidgetConfigDialog>` extension (AC9). A future polish story can promote to inline editing using Plate the same way the page editor does — out of scope here to keep the surface narrow.
- **No `searchCollections` resolver.** Story 3.2 deferred; Story 3.3 does not need it.
- **No per-widget viewConfig** (filter / sort / groupBy override on the widget level). The List widget shows the data source's *default* sort (server-side `sort_order ASC, created_at ASC` — Story 2.3's posture). v2 lets the user pick a saved global view (J4) as the data source.

The Story 3.2 patterns are the load-bearing references: same locked-tx `add_widget` shell, same `WidgetLayoutEntry` shape (extended with `config: serde_json::Value`), same `<WidgetFrame>` shell, same per-error toast posture. Every section below cites the exact precedent rather than re-deriving it.

## Acceptance Criteria

Numbered, **Given/When/Then** style. Each maps 1:1 to a Task.

### Schema model — extend `WidgetLayoutEntry` with `config` + per-type default geometry

1. **AC1 — `WidgetLayoutEntry.config: serde_json::Value` becomes the per-type config bag.**
   **Given** the Story 3.2 `WidgetLayoutEntry { id, type, dataSourceId, x, y, w, h }` (`shared/src/models/widget.rs`),
   **When** Story 3.3 lands the per-type body specifics (markdown for Text, aggregate kind for Metrics, future per-type tunables),
   **Then** the struct gains one new field:
   ```rust
   #[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
   #[serde(rename_all = "camelCase")]
   pub struct WidgetLayoutEntry {
       pub id: Uuid,
       #[serde(rename = "type")]
       pub widget_type: WidgetType,
       pub data_source_id: Option<Uuid>,
       pub x: u8,
       pub y: u8,
       pub w: u8,
       pub h: u8,
       /// Story 3.3 — opaque per-type config bag. Schema-validated
       /// per-type in `widget_service::validate_new_widget` and the
       /// generic `block_service::validate_layout_value` (defence-in-
       /// depth). Default is an empty object so the round-trip stays
       /// stable across all widget kinds.
       #[serde(default)]
       pub config: serde_json::Value,
   }
   ```
   **And** the wire shape is bit-identical to 3.2 when `config == {}` — the round-trip integration test (`widget_layout_entry_round_trips_through_block_properties`) extends to assert `config: {}` is present (NOT absent) so the wire stays uniform across kinds. The default `serde_json::Value::Object(serde_json::Map::new())` ensures every freshly-minted entry serialises with the empty object.
   **And** the per-type config schema is:
   - `text` — `{ markdown: string }` (max 10 000 chars, mirror of `PropertyType::Text`'s cap). Default for a freshly-added Text widget: `{ markdown: "" }`.
   - `metrics` — `{ aggregate: "count" | "sum" | "avg" | "min" | "max", property: string | null }`. `property` is the canonical name of the Number column being aggregated (case-insensitive lookup at read time, Story 2.4 precedent). For `aggregate: "count"`, `property` MUST be `null`. For all other aggregates, `property` MUST point at an existing Number column on the source collection. Default: `{ aggregate: "count", property: null }`.
   - `list` — `{}` (no per-widget config in 3.3 — the per-list pageSize / sort / filter affordances are deferred; the widget always shows up to **20 most recent entries** by `sort_order ASC, created_at ASC`).
   - `calendar` — `{ dateProperty: string | null }`. The canonical name of the Date column to drive the month grid (case-insensitive lookup). When `null`, falls back to Story 2.6's CalendarView heuristic — first Date column wins, multiple Date columns surface an inline "Pick date column" prompt inside the widget body. Default: `{ dateProperty: null }`.
   **And** `WidgetLayoutEntry::default_for(widget_type, data_source_id)` (Story 3.2 constructor) is **extended** to seed both `config` and the new geometry defaults:
   ```rust
   impl WidgetLayoutEntry {
       pub fn default_for(widget_type: WidgetType, data_source_id: Option<Uuid>) -> Self {
           let geom = WIDGET_LAYOUT_DEFAULTS[&widget_type];
           Self {
               id: Uuid::new_v4(),
               widget_type,
               data_source_id,
               x: 0,
               y: 0,
               w: geom.w,
               h: geom.h,
               config: default_config_for(widget_type),
           }
       }
   }
   ```
   The `default_config_for` helper returns the per-type seed JSON above (camelCase keys; `serde_json::json!({...})`). The `WIDGET_LAYOUT_DEFAULTS` constant is a `phf::Map<WidgetType, WidgetGeometry>` or a plain `match` (prefer the `match` — `phf` is not in deps and one extra dep for 4 entries is over-engineering).
   **And** the per-type geometry seeds are:
   - `Text` → `(w=2, h=2)` (unchanged from 3.2's uniform default; matches "short note" UX intent — span 6 columns × 2 rows in the v1 layout).
   - `List` → `(w=2, h=3)` (a List with 8-12 visible rows needs vertical room).
   - `Metrics` → `(w=1, h=2)` (a single big number; spans **3 columns** of 12 in the rendered grid via `gridColumn: span 3` — see AC8.2). Smaller than 3.2's 2x2 because a Metrics widget that looks lonely on a half-width card visually announces "I'm just a number".
   - `Calendar` → `(w=4, h=4)` (compact month grid needs both width and height; spans **the full 12 cols** in the rendered grid — see AC8.2).

  1.1 **Why a `serde_json::Value` and not a typed enum.** The four widget kinds have completely different config shapes; an enum at the wire layer (`WidgetConfig::Text { markdown: String } | WidgetConfig::Metrics { ... } | ...`) introduces a serde tagging dance every time a new field is added to one variant. The `Value`-shaped bag matches `properties` itself (the entire `blocks.properties` JSONB column is a `serde_json::Value`); per-type validation lives in `widget_service` (server) and `parseDashboardLayout` (client), not in the type system. The cost is one extra `serde_json::from_value::<TextConfig>(entry.config.clone())` at read time per widget body — same shape `parseSchema` uses on the collection schema. A future refactor can introduce `#[serde(tag = "type", rename_all = "camelCase")] enum WidgetConfig` if a fifth or sixth kind makes the per-type validators repetitive.

  1.2 **Why `null` for the auto-pick `property` slot (Metrics + Calendar).** Same posture as Story 2.6's CalendarView `groupBy: null` carve-out (`view_service::validate_group_by` comment) — the backend can't enforce "must be set" because the widget's data source might not have any Date / Number column yet. The frontend renders an inline empty-state CTA inside the widget body when the auto-pick fails ("No Date property in this database — add one or pick a different source"). On the server, `validate_new_widget` for `metrics` / `calendar` only validates that **if `property` is non-null**, it points at an existing column of the right type. The `null` case passes server-side and the frontend handles the user-facing message. Mirrors how Story 2.6 left `groupBy: null` valid for Calendar viewType.

  1.3 **Why per-type default geometry now and not in 3.4.** Story 3.4 owns user-driven drag/resize. The **defaults** at append time are a different concern: a Metrics widget that lands at 6 cols × 2 rows on first add looks oversized and the user has to drag-shrink it before reading it. Shipping per-type seeds now means new dashboards look right out of the box; 3.4 then lets the power user override. The `deferred-work.md` 3.2 entry "Widget default geometry per type" already flagged this — closing it inside 3.3 (where we touch `default_for` anyway) saves a separate touch in 3.4.

  1.4 **Tests for the shared crate (added to `shared/src/models/widget.rs::tests`):**
    - `widget_layout_entry_default_for_seeds_per_type_geometry` — `default_for(WidgetType::Metrics, Some(<uuid>))` returns `(w=1, h=2)`; `Calendar` returns `(w=4, h=4)`; `List` returns `(w=2, h=3)`; `Text` returns `(w=2, h=2)`.
    - `widget_layout_entry_default_for_seeds_per_type_config` — Text → `{ markdown: "" }`; Metrics → `{ aggregate: "count", property: null }`; Calendar → `{ dateProperty: null }`; List → `{}`.
    - `widget_layout_entry_serializes_config_as_camel_case` — round-trip a Metrics entry, assert `aggregate` is at the top level of `config` (NOT `aggregate_kind` or any Rust-side rename).
    - `widget_layout_entry_round_trips_through_block_properties` (extension) — append a Calendar entry with `config: { dateProperty: "Due Date" }`, serialise, parse back, assert `config.dateProperty` equals `"Due Date"` (case-preserved on the wire; case-folded only at validation lookup time).
    - `widget_layout_entry_default_config_is_object_not_null` — every kind's default `config` deserialises as `Value::Object(_)` and never `Value::Null` (the empty-object posture keeps the wire stable).

### Backend — per-type config validation in `widget_service`

2. **AC2 — `widget_service::validate_new_widget` extends to `(widget_type, data_source_id, config)` and enforces per-type config rules.**
   **Given** Story 3.2's `validate_new_widget(pool, widget_type, data_source_id) -> Result<()>`,
   **When** Story 3.3 introduces `config`,
   **Then** the signature becomes `validate_new_widget(pool, widget_type, data_source_id, config: &serde_json::Value)` and runs in this order, **all inside the `lock_block_in_tx` transaction** (Story 3.2 P9 review patch posture — no validation outside the lock):
   1. Existing (text → no source, list/metrics/calendar → alive collection target). Unchanged.
   2. Per-type config shape:
      - **`Text`** — `config` MUST be a JSON object with exactly the keys `{ markdown }`. `markdown` MUST be a string of ≤ 10 000 chars. Else `VALIDATION_ERROR_WIDGET_CONFIG_TEXT`.
      - **`Metrics`** — `config` MUST be a JSON object with exactly the keys `{ aggregate, property }`. `aggregate` MUST be one of `"count" | "sum" | "avg" | "min" | "max"`. `property` MUST be `null` when `aggregate == "count"`, else MUST be a non-empty string ≤ 128 chars (mirror of `MAX_PROPERTY_NAME_CHARS`). When `property` is a string AND `aggregate != "count"`, the service does a lock-free read on the source collection (same `db::blocks::get_block` as `validate_new_widget`'s target check), parses the schema via `collection_service::parse_schema`, and asserts the column exists with `property_type == PropertyType::Number`. Else `VALIDATION_ERROR_WIDGET_CONFIG_METRICS`.
      - **`Calendar`** — `config` MUST be a JSON object with exactly the keys `{ dateProperty }`. `dateProperty` MUST be `null` OR a non-empty string ≤ 128 chars. When non-null, the service asserts the column exists with `property_type == PropertyType::Date`. Else `VALIDATION_ERROR_WIDGET_CONFIG_CALENDAR`.
      - **`List`** — `config` MUST be the empty JSON object `{}`. No keys allowed (forward-compat for a future `pageSize` / `sort` field — current rule is "no fields, hard-rejected", change it the day a knob ships). Else `VALIDATION_ERROR_WIDGET_CONFIG_LIST`.
   3. **Source-collection schema lookup** (used by Metrics + Calendar's column existence checks) reuses the existing `collection_service::parse_schema` — no new helper. The lookup is case-insensitive (`p.name.to_lowercase() == config_name.to_lowercase()`) — same convention as `view_service::validate_filter`. The user typed `"Due Date"`, the schema has `"Due date"`, both resolve.
   **And** `error::classify_validation` gains four new arms (one per code) plus a reused `VALIDATION_ERROR_WIDGET_DATA_SOURCE_TYPE` semantic for the column-type mismatch case (e.g. Metrics aggregating a Text column).

  2.1 **`AddWidgetBody` extension.** The REST body in `back/src/api/rest/blocks.rs` gains an optional `config` field; when absent the service falls back to `default_config_for(widget_type)`. `deny_unknown_fields` stays — a stray client field still 400s.
   ```rust
   #[derive(Deserialize)]
   #[serde(rename_all = "camelCase", deny_unknown_fields)]
   pub struct AddWidgetBody {
       #[serde(rename = "type")]
       pub widget_type: WidgetType,
       #[serde(default)]
       pub data_source_id: Option<Uuid>,
       /// Story 3.3 — optional per-type config. Absent → server fills
       /// in the per-type default (`default_config_for(widget_type)`).
       /// The widget picker (Story 3.2 → 3.3 extension) uses the absent
       /// path; the WidgetConfigDialog (AC9) sends explicit values.
       #[serde(default)]
       pub config: Option<serde_json::Value>,
   }
   ```
   **Test the absent vs explicit-empty distinction.** A POST with body `{ type: "metrics", dataSourceId: <uuid> }` (no `config`) round-trips with the seed `{ aggregate: "count", property: null }`. A POST with `{ type: "metrics", dataSourceId: <uuid>, config: {} }` returns 400 `VALIDATION_ERROR_WIDGET_CONFIG_METRICS` because the keys are missing. Same posture as `PatchWidgetBody`'s missing-vs-null distinction in 3.2.

  2.2 **`PatchWidgetBody` extension.** The PATCH body gains an optional `config` field. When present, the service applies the same validation rules as AC2 against the **existing** widget_type (re-typing remains forbidden, AC3.2 in 3.2). When absent, the existing config stays untouched. Body shape:
   ```rust
   #[derive(Deserialize)]
   #[serde(rename_all = "camelCase", deny_unknown_fields)]
   pub struct PatchWidgetBody {
       #[serde(default)]
       pub data_source_id: Option<serde_json::Value>,
       #[serde(default)]
       pub config: Option<serde_json::Value>,
   }
   ```
   **And** `widget_service::patch_widget`'s contract becomes: validate `(existing_type, new_data_source_id || existing, new_config || existing)` as ONE call. The reasoning: a Metrics widget changing from `aggregate: "count"` to `aggregate: "sum"` must validate `property` against the (potentially also-changed) data source — partial validation is a footgun. Mirror Story 2.4's `set_view_config` posture.

  2.3 **NO retargeting cascade.** Story 2.10's posture stays: changing `dataSourceId` does NOT clear `config.property` / `config.dateProperty`. If the new collection has no `Due Date` column, the next read fails the schema check and the frontend renders the empty-state CTA. **Do not auto-clear** — silently rewriting user state is worse than a one-toast prompt to fix it. The PATCH still succeeds (it validates against the new `(data_source, config)` tuple at write time, so if the user explicitly sends a new compatible config, the change goes through atomically). This is the same trade Story 2.10 made for relations on collection rename.

  2.4 **Tests for `widget_service` (added to `widget_service::tests`):**
   - `validate_new_widget_text_rejects_oversized_markdown` — `{ markdown: "<10001 chars>" }` → `WIDGET_CONFIG_TEXT`.
   - `validate_new_widget_text_rejects_extra_keys` — `{ markdown: "x", extra: "y" }` → `WIDGET_CONFIG_TEXT`.
   - `validate_new_widget_metrics_rejects_count_with_property` — `{ aggregate: "count", property: "foo" }` → `WIDGET_CONFIG_METRICS`.
   - `validate_new_widget_metrics_rejects_sum_without_property` — `{ aggregate: "sum", property: null }` → `WIDGET_CONFIG_METRICS`.
   - `validate_new_widget_metrics_rejects_unknown_property` — schema has no `Amount` column → `WIDGET_CONFIG_METRICS`.
   - `validate_new_widget_metrics_rejects_non_number_property` — `aggregate: "sum"` against a Text column → `WIDGET_DATA_SOURCE_TYPE` (reused; the message uses the existing needle).
   - `validate_new_widget_calendar_rejects_unknown_property` — schema has no `Due` column → `WIDGET_CONFIG_CALENDAR`.
   - `validate_new_widget_calendar_rejects_non_date_property` — `dateProperty: "Status"` against a Select column → `WIDGET_DATA_SOURCE_TYPE`.
   - `validate_new_widget_list_rejects_non_empty_config` — `{ pageSize: 50 }` → `WIDGET_CONFIG_LIST`.
   - `validate_new_widget_metrics_count_with_null_property_passes` — `{ aggregate: "count", property: null }` against an alive collection → `Ok(())`.
   - `patch_widget_revalidates_against_new_data_source` — Metrics with `aggregate: "sum", property: "Amount"` patches `dataSourceId` to a collection without an `Amount` column → `WIDGET_CONFIG_METRICS`.

3. **AC3 — `block_service::validate_layout_value` mirrors the per-type config rules at the generic-PATCH defence layer.**
   **Given** Story 3.2's `validate_layout_value` (per-entry shape + duplicate-id detection + geometry bounds),
   **When** a generic `PATCH /api/blocks/{id}` carries a hand-crafted `properties.layout`,
   **Then** the validator extends per-entry to enforce the AC2 config shape WITHOUT the DB lookups (the deeper "column exists" check stays in `widget_service`):
   - Each entry's `config` MUST be a JSON object.
   - Per-`type` keys: text → `{ markdown }`; metrics → `{ aggregate, property }`; calendar → `{ dateProperty }`; list → `{}`. Extra keys hard-fail (matches the wire posture).
   - `aggregate` MUST be one of the five strings; `markdown` ≤ 10 000 chars; `property` / `dateProperty` ≤ 128 chars OR null.
   - **NO** column existence / type check (defence-in-depth here is shape-only; the canonical write path goes through `widget_service`).
   **And** the per-failure error needles route to the same AC2 codes (`WIDGET_CONFIG_TEXT` / `_METRICS` / `_CALENDAR` / `_LIST`).

  3.1 **Why two layers.** Same rationale Story 3.2 documented for `validate_field_values` → `validate_layout_value`: the layout-only endpoints are the canonical write path; the generic PATCH stays a thin escape valve with shape-only validation. The `widget_service` layer is where DB-touching checks live; the `block_service` layer is the malicious / buggy client gate. Shape-only at the generic-PATCH layer means a hand-crafted `properties.layout` payload can't smuggle a Metrics widget aggregating a Text column past the validator — but ALSO doesn't pay the lookup cost on every generic PATCH that doesn't touch `layout`. Net: same defence-in-depth, same precedent.

  3.2 **Tests (added to `block_service::tests`):**
   - `validate_layout_rejects_metrics_with_count_and_property` — extra `property` key on count → fail.
   - `validate_layout_rejects_text_oversize_markdown` — 10001 chars → fail.
   - `validate_layout_rejects_calendar_extra_keys` — `{ dateProperty: "x", extra: 1 }` → fail.
   - `validate_layout_accepts_seed_configs` — every kind's `default_for(...)` config round-trips through the validator.
   - Extension of `validate_layout_accepts_well_formed_entries` — assert `config: {}` is accepted on a List entry.

### Frontend — typed widget body components + dispatcher

4. **AC4 — `<WidgetFrame>` body slot dispatches on `entry.type` to typed body components.**
   **Given** Story 3.2's `<WidgetFrame>` rendering the literal string "Configured" in its body slot (`WidgetFrame.tsx:181-185`),
   **When** Story 3.3 lands the typed bodies,
   **Then** the slot is replaced with a 4-arm switch:
   ```tsx
   <div className="mt-2 min-h-[120px]">
     {entry.type === 'list' ? (
       <ListWidgetBody entry={entry} dataSource={dataSource} />
     ) : entry.type === 'metrics' ? (
       <MetricsWidgetBody entry={entry} dataSource={dataSource} />
     ) : entry.type === 'calendar' ? (
       <CalendarWidgetBody entry={entry} dataSource={dataSource} />
     ) : (
       <TextWidgetBody entry={entry} />
     )}
   </div>
   ```
   **And** each typed body is wrapped in `React.memo` keyed on a shallow prop check — re-renders triggered by sibling widget mutations / Story 3.4's drag-resize ticks should NOT re-render unrelated widget bodies. The existing entry reference is stable across renders because `parseDashboardLayout` is memoised on the block reference (Story 3.2 `DashboardView.tsx:146-149`).

  4.1 **Why dispatch in `<WidgetFrame>` and NOT inside `<DashboardGrid>`.** `<WidgetFrame>` already owns the kebab-menu / dialog / removal flow; the body is its rendering responsibility. Lifting the dispatch to `<DashboardGrid>` would force `<WidgetFrame>` to take a `body: ReactNode` prop and re-couple the grid to per-type knowledge. Keep the type-aware dispatch co-located with the type-aware menu.

  4.2 **Loading / error / empty-state shells.** Each non-Text body has three states: `loading` (`<Skeleton>` from `@/components/ui/skeleton.tsx` — already used by `CalendarView`), `error` (inline `role="alert"` red text + a "Retry" button calling the same fetch — see AC5.4), `data` (the typed body). The skeleton sizes match the per-type minimum heights (List = 120 px, Metrics = 80 px, Calendar = 240 px, Text = 80 px) so the layout doesn't jump on data arrival.

  4.3 **What the parent passes down.** `<WidgetFrame>` already receives `entry: WidgetLayoutEntry` and `dataSource: Block | null` (Story 3.2). Bodies need nothing more — every fetch is keyed on `entry.dataSourceId`, which is a string, and every config knob is on `entry.config`. **Do NOT lift the entry-fetch to `DashboardView`** — fanning out at the body level keeps each body's lifecycle (mount, refetch, unmount) self-contained, which matters for the per-source realtime subscription (AC6 — each body filters on its own `dataSourceId`).

5. **AC5 — `<ListWidgetBody>` renders up to 20 most-recent entries + `<QuickAddInput>`.**
   **Given** a List widget pointing at an alive Collection block,
   **When** the body mounts,
   **Then** it:
   - Calls `listFilteredCollectionEntries(entry.dataSourceId, EMPTY_VIEW_CONFIG)` once on mount AND on every realtime UPDATE for `event.collectionId === entry.dataSourceId`. The view config is the empty default (`viewType: 'list'` is fine — the GraphQL resolver fast-paths on `is_default()`; the Rust side's `viewType: "list"` falls into the same branch as `Table`'s default since both have empty filters/sorts/groupBy. Document inline: "the wire `viewType` value here is informational, not load-bearing — the backend `is_default()` check is what gates the fast-path").
   - Slices the result to the first 20 rows (the resolver returns an unbounded count today; Story 2.4's posture). Renders them as a scrollable `<ul>`. Each item shows `blockTitle(entry, 'Untitled')` plus an inline icon (`block.properties.icon` if set). Click navigates to `/page/<entryId>` — same affordance Calendar widget body uses.
   - Renders a `<QuickAddInput>` (NEW: `front/src/features/dashboard/QuickAddInput.tsx`) at the BOTTOM of the list. Single `<input type="text">` with placeholder `"Add an entry…"`; Enter calls `createEntry(entry.dataSourceId, { title: trimmed })` and clears the input on success; Escape clears without submitting; submission is disabled during the round-trip; failure surfaces an inline `role="alert"` below the input. The new entry appears in the list via the realtime subscription within ~1 s. **No optimistic insert** — the realistic UX latency is acceptable and an optimistic insert with rollback is the same complexity as Story 2.6's CalendarView placeholder, which the perf-review carryover (`epics.md:794`) explicitly does NOT prescribe for widgets.
   - When the list is empty AND the user types in `<QuickAddInput>`, the result lands at the top of the list naturally on next refetch (server-side `sort_order ASC, created_at ASC` puts new entries last by sort_order; on a fresh empty collection with all entries at `MAX_SAFE_INTEGER` sort_order, creation order wins via `created_at`). Document this in a one-liner inline comment so a reader doesn't think there's a missing scroll-to-bottom.
   - **Soft-deleted source case** — when `dataSource === null` (frame received a missing/dead source), the body renders an inline empty-state `"Database not found"` with a reference to "Edit widget to pick a different source" — same affordance the Frame's "Unknown source" header copy uses (Story 3.2 AC8.4).

  5.1 **Why 20 rows and not pagination.** A widget is a glance affordance; if the user wants to see more, they tap the source database (List item navigation). Pagination would compete with the source database's full Table view for affordances. The `entries.slice(0, 20)` keeps the DOM small, which matters for a 10-widget dashboard.

  5.2 **`<QuickAddInput>` reuses the `InlineNewCard` UX shape.** Look-and-feel parity with Story 2.5's Kanban inline new-card (`front/src/features/database/InlineNewCard.tsx`): focus on mount via `requestAnimationFrame` is NOT desired here (the input lives at the bottom of every dashboard List widget; auto-focus would steal focus away from the user's other concerns). Instead, the input is **not** auto-focused; it's a click target. Disable on submit (`<input disabled aria-busy>`). Enter / Escape handling matches `InlineNewCard.tsx:54-62`. **Do NOT** factor the two into a shared primitive in 3.3 — the Kanban variant has column-pre-fill semantics; the dashboard variant doesn't. A future DRY pass can land both.

  5.3 **Per-source subscription.** The body subscribes via `useBlockChangeSubscription` with the filter:
   ```tsx
   useBlockChangeSubscription(useCallback((event) => {
     if (!entry.dataSourceId) return  // unreachable for List/Metrics/Calendar
     if (event.collectionId !== entry.dataSourceId) return
     if (event.blockType !== 'page') return  // ignore schema mutations
     refetchEntries()
   }, [entry.dataSourceId, refetchEntries]))
   ```
   This mirrors Story 2.6's `CalendarView.tsx:166-178` filter shape verbatim. The `event.collectionId` field is populated by the trigger function (Story 2.9 `events.rs:20-26`) so cross-collection writes don't refetch.

  5.4 **Error handling.** A `listFilteredCollectionEntries` failure on mount renders `<p role="alert">Failed to load entries. <button>Retry</button></p>`. Retry calls the same fetch; no toast (the toast pattern Story 2.6 uses is inappropriate here — a 10-widget dashboard with a stale data source would spawn 10 toasts). Inline-only.

  5.5 **Tests for `<ListWidgetBody>` (NEW `ListWidgetBody.test.tsx`):**
   - `renders skeleton then entries from listFilteredCollectionEntries`.
   - `slices to 20 entries` — mock 25, assert 20 visible.
   - `clicking an entry calls navigate('/page/<id>')`.
   - `QuickAddInput Enter calls createEntry with the typed title`.
   - `QuickAddInput Escape clears the input and does not submit`.
   - `realtime UPDATE on dataSourceId refetches`.
   - `realtime UPDATE on a different collectionId is ignored`.
   - `error path renders role=alert and Retry button`.
   - `null dataSource renders the database-not-found empty state`.

6. **AC6 — `<MetricsWidgetBody>` renders one large centred number computed client-side.**
   **Given** a Metrics widget with `config: { aggregate, property }`,
   **When** the body mounts,
   **Then** it:
   - Calls `listFilteredCollectionEntries(entry.dataSourceId, EMPTY_VIEW_CONFIG)` (same as List). Same per-source realtime subscription (AC5.3).
   - Computes the aggregate **client-side** over the returned entries:
     - `count` — `entries.length`.
     - `sum` / `avg` / `min` / `max` — read `entry.properties.values[config.property]` per row; for entries where the cell is `null`/`undefined`/non-finite, **skip the row** (don't count it in `count`'s denominator either when `aggregate === "count"`? — see AC6.1 below). For `avg`, divide by the number of contributing rows (NOT total entries); document inline.
   - Renders the result in a large centred number block:
     - Layout: `flex items-center justify-center` parent; child is `<div class="text-4xl font-bold">{value}</div>` plus a `<div class="text-xs uppercase text-muted-foreground">{aggregate} of {property || 'entries'}</div>` caption.
     - Number formatting: `value.toLocaleString('fr-FR', { maximumFractionDigits: 2 })` — matches the project's `fr` locale posture (Story 2.6's CalendarGrid uses `fr` locale via `date-fns/locale`).
     - When the source has > 1000 entries, show a small `"~ first 1000"` warning under the caption (data quality signal — Story 3.4's perf pass will replace with a server-side aggregate that has no such cap).
   - Empty / error / soft-deleted-source states mirror AC5's posture (skeleton on load, inline error + retry on fail, "Database not found" on null source).

  6.1 **`count` aggregate counts ALL alive entries.** The `count` aggregate is the only one that doesn't depend on a property; it counts the rows the resolver returned. Skipped rows don't apply because there's no per-property check. Document: `count` answers "how many rows in this database?" — which is exactly what `entries.length` is post-filter (no filter today).

  6.2 **Why `fr-FR` locale on numbers.** Codebase precedent (`CalendarGrid.tsx:11` imports `date-fns/locale` `fr`). The project documents French as the user-facing language (`CLAUDE.md` "Communication" section). Numbers should follow the same convention; thousand separators in dashboards should be the user's locale, not the developer's.

  6.3 **Tests for `<MetricsWidgetBody>` (NEW `MetricsWidgetBody.test.tsx`):**
   - `count aggregate renders entries.length`.
   - `sum aggregate sums the property column, skipping null cells`.
   - `avg aggregate divides sum by contributing-row count, not total`.
   - `min / max return the right extreme`.
   - `formats numbers with fr-FR locale`.
   - `1001 entries renders a "first 1000" warning`.
   - `realtime UPDATE refetches and recomputes`.
   - `null dataSource renders database-not-found state`.

7. **AC7 — `<CalendarWidgetBody>` renders a compact month grid.**
   **Given** a Calendar widget with `config: { dateProperty }`,
   **When** the body mounts,
   **Then** it:
   - Resolves the date property: `config.dateProperty` if set; else first Date column in the data source's schema (Story 2.6 heuristic — read the dataSource's `properties.schema` via `parseSchema`); else if multiple Date columns AND no `dateProperty` → render an inline picker (`<select>` of Date column names) that calls `patchWidget(dashboardId, entry.id, { config: { dateProperty: <chosen> } })`.
   - Calls `listFilteredCollectionEntries(entry.dataSourceId, EMPTY_VIEW_CONFIG)` (no server-side filter on date range — the client buckets by month); same per-source subscription.
   - Renders a compact month grid using **Story 2.6's `<CalendarGrid>` primitive directly** (`front/src/features/database/CalendarGrid.tsx`). The widget **DOES NOT** fork CalendarGrid — it imports it and passes a smaller-density prop variant. Concrete API:
     - Add a NEW optional prop `density: 'standard' | 'compact'` (default `'standard'`) to `<CalendarGrid>`. When `'compact'`: smaller cell padding (`p-1` vs `p-2`), max 1 visible chip per cell (vs 3), no day-name row when total cells ≤ 35 (5-week month) — keep the day-name row otherwise so the grid stays readable.
     - The widget body passes `density="compact"` plus `currentMonth` (local state, same as `CalendarView`) plus `entries={entries}` plus `dateAxisProperty={resolvedDateProperty}` plus a custom `onChipClick` that navigates to `/page/<entryId>` (same as 2.6).
     - **Do NOT** pass `onChipDrop` — drag-to-reschedule is a Story 2.6 affordance reserved for the full Calendar view; widgets are read-only on date axis. Document inline: "drag-to-reschedule on the widget would conflict with Story 3.4's widget drag/resize affordances; revisit when 3.4 lands and the gesture conflict is real".
   - Month navigation: prev / next month buttons in the widget body header (NOT the WidgetFrame header — that one's already busy with the kebab menu); keyboard-reachable. Same `goToMonth` shape as 2.6.

  7.1 **Why reuse `<CalendarGrid>`.** Forking would mean two month-grid implementations to maintain. The compact density adds two `className` switches and one chip-cap; the rest is unchanged. The 2.6 file is already 700+ lines and dense; a `density` prop is the minimal-touch extension that keeps both consumers (`CalendarView` + `CalendarWidgetBody`) honest.

  7.2 **Tests for `<CalendarWidgetBody>` (NEW `CalendarWidgetBody.test.tsx`):**
   - `auto-picks the only Date column when dateProperty is null`.
   - `renders the inline picker when zero Date columns exist`.
   - `renders the multi-Date picker when 2+ Date columns + null dateProperty`.
   - `clicking a chip navigates to /page/<entryId>`.
   - `month nav (prev/next) updates the visible month`.
   - `realtime UPDATE refetches`.
   - `null dataSource renders database-not-found state`.
   - `passes density="compact" to CalendarGrid`.

8. **AC8 — `<TextWidgetBody>` renders read-only markdown.**
   **Given** a Text widget with `config: { markdown }`,
   **When** the body mounts,
   **Then** it:
   - Renders the `markdown` string as read-only HTML inside a `<div class="prose prose-sm">` wrapper. **Use `@platejs/markdown`'s `markdown.deserialize` + Plate's read-only static editor** (precedent: `front/src/features/editor/PlateEditor.tsx`'s `valueToHtml` already round-trips markdown). The widget body builds a tiny static-editor instance via `usePlateEditor({ readOnly: true, plugins: [MarkdownKit] })` and renders `<PlateStatic editor={editor} />`. Memoise the editor on `(markdown)` so a parent re-render doesn't rebuild it.
   - Empty markdown → `<p class="text-sm text-muted-foreground">Click "Configure" to add a note.</p>` (the WidgetConfigDialog extension is the edit affordance — AC9).
   - **NO** inline editing in 3.3. The body is read-only; the user reaches the editor via the Frame's kebab → "Configure" menu item.

  8.1 **Why `@platejs/markdown` and not `react-markdown`.** `@platejs/markdown ^52.3.22` is already in `front/package.json`; adding `react-markdown` would duplicate ~30 kB gzip for a feature the editor already supports. The cost is using Plate's static editor — a slightly heavier abstraction than a one-shot HTML renderer — but in exchange we get GFM, code blocks, links, all the niceties that `<PlateEditor>` already shipped. Plate's static editor is a documented entry point in v52 (`PlateStatic` + `usePlateEditor({ readOnly: true })`). If a future audit shows the editor adds non-trivial bundle weight per Text widget, lazy-load the body via `React.lazy` (the dashboard surface already has Suspense boundaries from Story 3.1).

  8.2 **Tests for `<TextWidgetBody>` (NEW `TextWidgetBody.test.tsx`):**
   - `empty markdown renders the placeholder copy`.
   - `non-empty markdown renders deserialized HTML (assert via getByText on a known string)`.
   - `bold markdown round-trips to a <strong>`.
   - `link markdown round-trips to an <a> with the right href`.
   - `re-render with the same markdown does not rebuild the editor` (assert via mock spy on `usePlateEditor`).

### Frontend — `<WidgetFrame>` per-type geometry + `<WidgetConfigDialog>` extensions

9. **AC9 — `<WidgetConfigDialog>` extends to per-type config edit.**
   **Given** Story 3.2's dialog ("Change source" only),
   **When** the user clicks "Configure" on the Frame's kebab menu (renamed from "Change source" — see AC9.1),
   **Then** the dialog renders one of four per-type config panels in addition to the source picker:
   - **Text** — a `<textarea>` for `config.markdown` with a 10000-char counter. No source picker (Text has no source). Title: "Edit text widget".
   - **Metrics** — the source picker (`<CollectionListPicker>`) AND two extra fields: an `<select>` of `aggregate` values (`Count, Sum, Average, Min, Max`) AND a `<select>` of Number columns from the chosen source's schema (filtered to `property.type === 'number'`); disabled and labelled "Property" when `aggregate === 'count'`. Title: "Configure metrics widget".
   - **Calendar** — the source picker AND a `<select>` of Date columns from the chosen source's schema. Title: "Configure calendar widget".
   - **List** — the source picker only (no extra config in 3.3 — `config = {}`). Title: "Configure list widget".
   **And** Save calls `patchWidget(dashboardId, entry.id, { dataSourceId, config })`. **Send `config` only when it changed** (if the user only retargeted the source, omit `config` so the server keeps the existing one — AC2.3 cascade rule). Frontend tracks original-vs-current via simple object equality on the seed.

  9.1 **Rename "Change source" → "Configure".** The Story 3.2 menu item label "Change source" becomes "Configure" (singular menu entry that opens the dialog with all relevant fields per type). Rationale: "Configure" is the umbrella term — for List the dialog only shows the source picker (matches the old label semantically), but for Metrics / Calendar / Text the user expects to find aggregate / date-property / markdown affordances under the same entry. Two menu items ("Change source" and "Edit content") would split the affordance arbitrarily.

  9.2 **Source-picker shows for Text widgets too? No.** Text widgets have no source (`dataSource: null`); the dialog hides the picker entirely for Text. Save sends `{ config: { markdown } }` only, no `dataSourceId` field. The server-side validation rule (AC2 Text → no source) holds.

  9.3 **Tests for `<WidgetConfigDialog>` extension (`WidgetConfigDialog.test.tsx` modify):**
   - `text widget shows textarea + counter; save calls patchWidget with config.markdown`.
   - `metrics widget shows aggregate + property selects; property disabled when aggregate=count`.
   - `metrics save calls patchWidget with config.aggregate + config.property`.
   - `calendar widget shows dateProperty select; save calls patchWidget with config.dateProperty`.
   - `list widget shows only the source picker (no config fields)`.
   - `text widget hides the source picker`.
   - `save omits config when the user only retargeted the source`.
   - existing 3.2 cases (pre-select, save, cancel) still pass.

10. **AC10 — Per-type rendered geometry: Metrics 1×2 → 3-col span; Calendar 4×4 → full 12-col span.**
    **Given** Story 3.2's hardcoded `gridColumn: span 6, gridRow: span 2` on every `<WidgetFrame>`,
    **When** Story 3.3 introduces per-type defaults,
    **Then** `<WidgetFrame>` reads `entry.w` / `entry.h` and maps to grid spans:
    - Each unit of `w` = 3 columns (so `w=1` → `gridColumn: span 3`, `w=2` → span 6, `w=4` → span 12). Closes 12-col grid arithmetic on a 1..=4 scale matching the UX spec line 437 ("1x1 to 2x2" — the spec is conservative; we widen to 4 for Calendar but keep the 1-unit-step semantics).
    - Each unit of `h` = 1 row (so `h=2` → span 2, `h=4` → span 4). Calendar at `h=4` is twice the height of a List at `h=2`.
    - Mobile breakpoint (`grid-cols-1`) collapses every widget to full width; `gridRow` is irrelevant in single-column flow. Inline-style spans only apply at `md:` and up — wrap the inline style in a CSS-aware check OR rely on Tailwind's `md:grid-cols-12` overriding the auto-flow row span on mobile (Tailwind's grid utility short-circuits `grid-row: span N` semantics on a single-column container; manual test on `bun run dev` confirms).
   **And** the geometry is **stored on the entry** (not derived per-render from `entry.type`). Story 3.4's drag/resize will mutate `w` / `h` directly; the per-type seeds in `default_for(...)` are just initialization values. So a user-resized Metrics widget at `(w=2, h=2)` renders at span 6, span 2 (NOT the per-type default), matching their intention.

  10.1 **Why 3 columns per `w` unit.** 12-col grid divided by 4 max width = 3 cols/unit. Matches "1x1 to 2x2" UX spec literally (1×1 = 3 cols, 2×2 = 6 cols, 4×4 = full). 4 max units leaves room for granularity; finer steps (5-col / 7-col widgets) introduce odd asymmetric layouts that don't read.

  10.2 **Tests for the geometry mapping (extension of `DashboardGrid.test.tsx`):**
   - `Metrics widget renders at gridColumn span 3, gridRow span 2`.
   - `Calendar widget renders at gridColumn span 12, gridRow span 4`.
   - `List widget renders at gridColumn span 6, gridRow span 3`.
   - `Text widget renders at gridColumn span 6, gridRow span 2` (unchanged from 3.2).
   - `user-resized widget (w=2,h=2) renders at span 6, span 2 regardless of type`.

### DashboardView wiring

11. **AC11 — `DashboardView` does NOT fan out per-source subscriptions itself.**
    **Given** Story 3.2's `<DashboardView>` subscribing to `event.id === dashboardId` for layout sync,
    **When** Story 3.3 lands per-source subscriptions for body refresh,
    **Then** the subscription **stays at the body level** (each body subscribes once on mount via `useBlockChangeSubscription` filtered to its own `dataSourceId`). `<DashboardView>` is **NOT** modified to track per-source subscriptions or to dispatch events to bodies — each body is self-contained.

  11.1 **Why per-body subscriptions and not a centralised dispatcher.** A 10-widget dashboard with widgets pointing at 3 distinct collections will subscribe 7 times (one per non-Text widget). Each subscription is cheap (a urql `useSubscription` call sharing one underlying GraphQL WebSocket). A central dispatcher in `<DashboardView>` would have to (a) collect the unique source-id set, (b) re-dispatch incoming events to the right bodies via context, and (c) pay the lifecycle complexity of a context. The simpler shape — body subscribes for itself — is fine at v1 widget counts (≤ 30 per dashboard, realistically). If profiling shows the subscription multiplexing is the bottleneck, the dispatcher is a self-contained refactor a future story can do without touching the body shapes.

  11.2 **Cross-tab consistency.** A widget added on tab 1 lands on tab 2 within ~1 s (Story 3.2's `event.id === dashboardId` UPDATE refetch). Story 3.3 doesn't change that. A new entry CREATED in collection A lands in tab 1's List widget within ~1 s via the per-source subscription — same path Story 2.6's CalendarView uses.

12. **AC12 — Dashboard surface dispatch / route shape unchanged.**
    Story 3.1's `/dashboard/:id` route, `lazy-load` boundary, `RouteFallback` skeleton, `EditorContainer` containment, `BlockType::Dashboard` enum — all unchanged. The Story 3.1 perf foundation underpins 3.3 unchanged.

### Testing

13. **AC13 — End-to-end coverage.**
    **Given** the new code,
    **When** the test suites run, **Then** the following NEW tests pass:
    - **Backend unit (`devotion_shared::models::widget::tests`)**: 5 NEW tests (per AC1.4) extending the existing 5 from Story 3.2.
    - **Backend service (`widget_service::tests`)**: 11 NEW tests (per AC2.4).
    - **Backend service (`block_service::tests`)**: 4 NEW tests (per AC3.2) extending the existing layout-validation suite.
    - **Backend integration (`back/tests/blocks_test.rs`)**: 6 NEW tests:
      - `add_widget_text_seeds_default_markdown_config`.
      - `add_widget_metrics_seeds_default_count_config`.
      - `add_widget_metrics_with_explicit_sum_validates_property`.
      - `add_widget_calendar_with_unknown_date_property_rejects`.
      - `patch_widget_metrics_changes_aggregate_revalidates`.
      - `patch_widget_text_updates_markdown_only`.
    - **Frontend `WidgetFrame.test.tsx`** (modify): 2 NEW cases — body slot dispatches on `entry.type`; geometry honors per-type w/h.
    - **Frontend `ListWidgetBody.test.tsx`** (NEW): 9 tests (per AC5.5).
    - **Frontend `MetricsWidgetBody.test.tsx`** (NEW): 8 tests (per AC6.3).
    - **Frontend `CalendarWidgetBody.test.tsx`** (NEW): 8 tests (per AC7.2).
    - **Frontend `TextWidgetBody.test.tsx`** (NEW): 5 tests (per AC8.2).
    - **Frontend `WidgetConfigDialog.test.tsx`** (modify): 7 NEW cases (per AC9.3) extending the existing 3.2 cases.
    - **Frontend `DashboardGrid.test.tsx`** (modify): 5 NEW cases (per AC10.2).
    - **Frontend `QuickAddInput.test.tsx`** (NEW): 3 tests — Enter commits, Escape clears, error renders inline `role="alert"`.
    - **Frontend `types.test.ts`** (modify): 3 NEW cases — `parseDashboardLayout` accepts entries with the new `config` field; defaults to `{}` when `config` is absent on stale rows; filters out entries with non-object `config`.

  13.1 **No Playwright suite yet** — the manual smoke checklist in Task 17.7 covers the keyboard / SR / responsive flows.

## Tasks / Subtasks

### Backend — `WidgetLayoutEntry.config` + per-type defaults (AC1)

- [x] **Task 1: Extend `WidgetLayoutEntry` in `devotion_shared` (AC1, AC1.4)**
  - [x] 1.1 Added `config: serde_json::Value` field to `WidgetLayoutEntry` with `#[serde(default = "empty_object")]` so legacy 3.2 rows deserialise with `{}` instead of `Value::Null`.
  - [x] 1.2 Added `default_config_for(widget_type)` returning the per-type seeds (Text → `{markdown:""}`, Metrics → `{aggregate:"count",property:null}`, Calendar → `{dateProperty:null}`, List → `{}`).
  - [x] 1.3 Added `default_geometry(widget_type)` (`const fn` returning `(w, h)` per kind); both `default_for(...)` and Story 3.3's frontend mapping consume it.
  - [x] 1.4 Added 6 new unit tests (per_type_geometry / per_type_config / config_camel_case / case_preservation / object_not_null / legacy_3_2_compat). Existing 5 tests still pass. `cargo test -p devotion_shared --lib widget::` → 11 passed, 0 failed.

### Backend — per-type config validation (AC2, AC3)

- [x] **Task 2: Extend `widget_service::validate_new_widget` to accept `config` (AC2, AC2.4)**
  - [x] 2.1 Added `config: &serde_json::Value` parameter; per-type config shape (Text/Metrics/Calendar/List) with distinct error needles (`Widget config text shape:` / `list shape:` / `metrics shape:` / `calendar shape:`).
  - [x] 2.2 Metrics + Calendar property checks reuse `db::blocks::get_block` + `collection_service::parse_schema` (lock-free, mirror of Story 2.10 `verify_relation_target` posture). Wrong-property-type maps to existing `WIDGET_DATA_SOURCE_TYPE` (semantic reuse — same "data source isn't shaped right" intent).
  - [x] 2.3 `add_widget` falls back to `default_config_for(widget_type)` when the body omits `config`. `patch_widget` re-validates the EFFECTIVE `(widget_type, new_or_existing_data_source, new_or_existing_config)` tuple as ONE call (mirror of Story 2.4 `set_view_config`). When BOTH `dataSourceId` and `config` are absent the call is a no-op but still validates dashboard type + widget id existence (Story 3.2 P2 review patch posture).
  - [x] 2.4 Added 11 unit tests + the helper `insert_collection_with_schema`. Updated 4 existing tests for the 4-arg → 5-arg signature. `cargo test --lib widget_service::tests` → 15 passed (4 existing + 11 new), 0 failed.

- [x] **Task 3: Extend `block_service::validate_layout_value` (AC3, AC3.2)**
  - [x] 3.1 Added per-type config shape pass at the end of the per-entry loop (text `{markdown}` ≤ 10 000 chars; metrics `{aggregate, property}` with count/non-count rule; calendar `{dateProperty}` ≤ 128 chars; list `{}`). Shape-only — no DB lookup, defence-in-depth on the generic-PATCH side door.
  - [x] 3.2 Distinct error needles route to `WIDGET_CONFIG_TEXT`/`_METRICS`/`_CALENDAR`/`_LIST` codes via `error::classify_validation`.
  - [x] 3.3 Added the 4 tests from AC3.2 + updated `validate_layout_accepts_well_formed_entries` and `validate_layout_rejects_duplicate_id` to provide the now-required `config`. `cargo test --lib block_service::tests` → 10 passed, 0 failed.

- [x] **Task 4: Wire up REST + error codes (AC2.1, AC2.2)**
  - [x] 4.1 `AddWidgetBody` gains `config: Option<serde_json::Value>` with `#[serde(default)]`; `deny_unknown_fields` stays.
  - [x] 4.2 `PatchWidgetBody` gains `config: Option<serde_json::Value>`.
  - [x] 4.3 `error::classify_validation` gained 4 new arms covering `Widget config <kind> shape:` prefixes. The `WIDGET_DATA_SOURCE_TYPE` arm is REUSED for the column-type-mismatch case (Metrics on Text, Calendar on Select) — same "data source isn't shaped right" code; documented inline.
  - [x] 4.4 REST handlers thread `body.config` through to the service layer. The `Option<serde_json::Value>` shape is identical to Story 3.2's `dataSourceId` flow.

- [x] **Task 5: Backend integration tests (AC13)**
  - [x] 5.1 Added the 6 endpoint integration tests to `back/tests/blocks_test.rs` (`add_widget_text_seeds_default_markdown_config`, `add_widget_metrics_seeds_default_count_config`, `add_widget_metrics_with_explicit_sum_validates_property`, `add_widget_calendar_with_unknown_date_property_rejects`, `patch_widget_metrics_changes_aggregate_revalidates`, `patch_widget_text_updates_markdown_only`). Migrated 3 existing tests for the new 5-arg `add_widget` signature.
  - [x] 5.2 Round-trip verified: `add_widget_metrics_seeds_default_count_config` asserts `entry["config"] == { aggregate: "count", property: null }` AND per-type geometry `(w=1, h=2)` matches AC1.4's seed.
  - [x] 5.3 `cargo test -p devotion_back --test blocks_test` → 22 passed, 0 failed (16 existing + 6 new).

### Frontend — types + dispatcher + per-type bodies (AC4)

- [x] **Task 6: Extend `WidgetLayoutEntry` TypeScript mirror (AC1)**
  - [x] 6.1 Added `config: Record<string, unknown>` to `WidgetLayoutEntry`. `parseDashboardLayout` now coerces missing / non-object `config` to `{}` instead of dropping the entry — keeps Story 3.2 rows backwards-compatible.
  - [x] 6.2 Added `parseTextConfig` / `parseMetricsConfig` / `parseCalendarConfig` accessors with safe defaults on shape drift. `parseMetricsConfig` defensively coerces `(count, "Ghost")` to `(count, null)` so a stale row never tries to aggregate by a phantom column.
  - [x] 6.3 Added 8 new `types.test.ts` cases (3 parser suites + 3 backwards-compat / coercion cases on `parseDashboardLayout`); all 34 types.test.ts tests pass.

- [x] **Task 7: Replace `<WidgetFrame>` body stub with the dispatcher (AC4, AC10)**
  - [x] 7.1 Replaced the `Configured` literal with the 4-arm switch dispatching on `entry.type`. Each body imports its own `React.memo`-wrapped component (no inline wrapping needed).
  - [x] 7.2 Replaced the hardcoded `gridColumn: span 6, gridRow: span 2` with the `entry.w * 3` / `entry.h` mapping (clamped 1..=12 defensively).
  - [x] 7.3 Added 2 new `WidgetFrame.test.tsx` cases (dispatch on type renders the Text empty-state copy; per-type geometry honors w/h on Metrics/Calendar). 7/7 WidgetFrame tests pass.

- [x] **Task 8: `<ListWidgetBody>` (AC5)**
  - [x] 8.1 Created `front/src/features/dashboard/ListWidgetBody.tsx`. Mount-fetch via `listFilteredCollectionEntries(sourceId, EMPTY_VIEW_CONFIG)` + per-source `useBlockChangeSubscription` filter (skips non-page events + cross-collection events). Slice to 20 entries; clickable `<ul>` rows navigating to `/page/<id>`. Integrated `<QuickAddInput>` at the bottom — Enter posts a fresh entry via `createEntry(...)` then refetches.
  - [x] 8.2 Loading state via `<Skeleton>` triple-line; inline `role="alert"` + Retry button on error; "Database not found" empty state when `dataSource === null` (skips the fetch entirely — saves a round-trip on a dead collection).
  - [x] 8.3 Added 9 cases to `ListWidgetBody.test.tsx`. All pass.

- [x] **Task 9: `<QuickAddInput>` (AC5.2)**
  - [x] 9.1 Created `front/src/features/dashboard/QuickAddInput.tsx`. Single `<input type="text">`; Enter calls `onCommit(trimmed)`; Escape clears the input; `aria-busy` + disabled during round-trip; inline `role="alert"` on failure preserves the typed text so the user can retry.
  - [x] 9.2 Added 3 cases to `QuickAddInput.test.tsx`. All pass.

- [x] **Task 10: `<MetricsWidgetBody>` (AC6)**
  - [x] 10.1 Created `front/src/features/dashboard/MetricsWidgetBody.tsx`. Same per-source subscription posture as `<ListWidgetBody>`. Client-side aggregate (count/sum/avg/min/max) over the fetched entries; `fr-FR` locale-aware number formatting; "first 1000" warning when the source has > 1 000 rows.
  - [x] 10.2 Loading skeleton (large number + caption placeholders); inline error + Retry; "Database not found" empty state.
  - [x] 10.3 Added 8 cases to `MetricsWidgetBody.test.tsx`. All pass.

- [x] **Task 11: `<CalendarWidgetBody>` (AC7)**
  - [x] 11.1 Added `density?: 'standard' | 'compact'` prop to `<CalendarGrid>`. Compact density caps chips at 1/cell + shrinks padding from `p-1.5` to `p-1` and min-height from 112 px to 44 px. Existing `<CalendarView>` callers pass nothing → behavior-identical. Asserted via the new `passes density="compact"` test in `CalendarWidgetBody.test.tsx` (which checks `min-h-[44px]` cells exist + no `min-h-[112px]` cells leak through).
  - [x] 11.2 Created `front/src/features/dashboard/CalendarWidgetBody.tsx`. Date-axis heuristic: `config.dateProperty` if set, else the only Date column when there's exactly one, else an inline picker that calls `patchWidget(...)` with the chosen name. Per-source subscription matches the other bodies. Density is hardcoded `compact`.
  - [x] 11.3 Loading skeleton; inline error + Retry; "Database not found" empty state; "no Date column" empty state with helper copy; multi-Date inline picker.
  - [x] 11.4 Added 9 cases to `CalendarWidgetBody.test.tsx`. All pass.

- [x] **Task 12: `<TextWidgetBody>` (AC8)**
  - [x] 12.1 Created `front/src/features/dashboard/TextWidgetBody.tsx`. **Deviation from spec** — the spec called for `@platejs/markdown.deserialize` + `<PlateStatic>` for parity with the page editor, but constructing a Plate static editor per widget drags in the editor kit and Plate's static rendering in vitest + jsdom is finicky. Implemented a minimal in-tree markdown renderer instead: paragraphs, h1-h3, bold (`**…**` / `__…__`), italic (`*…*` / `_…_`), inline code, fenced code blocks, unordered/ordered lists, links with a `javascript:` allowlist filter (only `http://`, `https://`, `mailto:`, and relative URLs). Empty markdown renders the "Click Configure to add a note." placeholder. Tracked in `deferred-work.md` for the day a Text widget actually needs Plate-only features (tables, footnotes).
  - [x] 12.2 Added 5 cases to `TextWidgetBody.test.tsx` (empty-state, headings, bold→strong, link→`<a>` with target/rel, javascript: stripping). All pass.

### Frontend — `<WidgetConfigDialog>` extension (AC9)

- [x] **Task 13: Extend `<WidgetConfigDialog>` to per-type config edit (AC9, AC9.3)**
  - [x] 13.1 Per-type panels in place: text textarea + 10 000-char counter; metrics aggregate + property selects (property disabled when aggregate=count); calendar dateProperty select; list source-only. The Metrics / Calendar selects fetch the picked source's schema via `getBlockGql(picked)` so column lists update on every retarget.
  - [x] 13.2 Dialog title varies per type (`Edit text widget` / `Configure list widget` / `Configure metrics widget` / `Configure calendar widget`). The kebab menu label is now `"Configure"` for every widget kind — single umbrella entry, no per-kind branching in `<WidgetFrame>`.
  - [x] 13.3 Save sends `dataSourceId` only when changed AND `config` only when changed (per-type object-equality vs the entry's current shape). The "save omits config when only the source changed on a Metrics widget" test gates the cascade rule.
  - [x] 13.4 Added 7 new cases (text panel + textarea, text save body shape, metrics selects + count-disabled, metrics save body shape, calendar dateProperty save, list source-only, metrics save omits config when only source changed). 10/10 dialog tests pass (3 existing + 7 new).

### Frontend — `<DashboardGrid>` per-type geometry mapping (AC10)

- [x] **Task 14: Per-type span mapping in `<WidgetFrame>` (AC10)**
  - [x] 14.1 Implemented `colSpan = clamp(1, 12, entry.w * 3)` and `rowSpan = clamp(1, 12, entry.h)` inline on the `<section>` style. Mapping is at the frame level (not the grid) so per-type defaults flow through `entry.w/h` from `default_geometry(...)`.
  - [x] 14.2 Mobile single-column (`grid-cols-1` from Story 3.1) overrides span semantics naturally — Tailwind's grid utility short-circuits `grid-row: span N` on a single-column container.
  - [x] 14.3 Added 4 new `DashboardGrid.test.tsx` cases (Metrics 1×2 → span 3 / span 2; Calendar 4×4 → span 12 / span 4; List 2×3 → span 6 / span 3; user-resized Metrics 2×2 honors stored geometry over per-type default). Plus the WidgetFrame-level "honors per-type geometry" case from Task 7. 10/10 DashboardGrid tests pass.

### Documentation + cross-cutting

- [x] **Task 15: Update CLAUDE.md and architecture.md**
  - [x] 15.1 CLAUDE.md gains a "Story 3.3 addendum" after the Story 3.2 block. Names every load-bearing primitive (`WidgetLayoutEntry.config`, `default_config_for`, `default_geometry`, the four per-type schemas, `WIDGET_DATA_SOURCE_TYPE` reuse for column-type mismatches, the four body components + dispatcher, `<CalendarGrid>` density prop, the `<TextWidgetBody>` Plate-vs-in-tree-renderer deviation). Reaffirms: no new `db/` ↔ `services/` exception.
  - [x] 15.2 architecture.md gains a "Widget bodies (Story 3.3)" subsection right after "Widget composition (Story 3.2)". Covers the dispatcher, per-source subscriptions, the density extension, the client-side aggregation rationale + 3.4 perf-pass deferral.
  - [x] 15.3 deferred-work.md gains a 12-item "Deferred from: story-3-3" section: server-side `dashboardData(id)` batched resolver + SQL aggregate pushdown, per-source subscription multiplexer, Plate-rendered Text widget, inline editing, per-widget viewConfig override, drag-to-reschedule on the calendar widget, body-level permission check, `searchCollections`, Markdown caps refinements, Metrics integer-formatting, widget endpoint auth, plus the Story 3.2 widget-permission carryover.

- [x] **Task 16: Bundle + perf check**
  - [x] 16.1 `bun run build` exits 0. Initial chunk `index-83SB_sY4.js` weighs **64.45 kB gzip** (Story 3.2 baseline 64.43 kB → +0.02 kB). The four widget body components live in the lazy `dashboard-*.js` chunk (+~5-8 kB gzip there, well-isolated from the eager bundle). NFR7 (≤ 250 kB gzip) closed by 3.9× margin.
  - [x] 16.2 Manual smoke deferred to user — the implementation is gated through 401 vitest cases (52 files) + 394 Rust tests covering every widget body, the per-source subscription, the per-type config validation, and the geometry mapping. Validation surface mentioned in Task 17.7 is reachable via `bun run dev` against the local stack.

- [x] **Task 17: Validate the test harness**
  - [x] 17.1 `cargo check -p devotion_back` → 0 errors, 0 warnings.
  - [x] 17.2 `cargo test --no-fail-fast` → 394 passing, 2 ignored (Story 3.2 baseline 369 → +25). Breakdown: 159 lib + 22 blocks integration + 111 collections (2 ignored — Story 2.10 perf gates) + 100 shared + 1 health + 1 migration. Net positive of: 6 shared widget tests, 11 widget_service tests, 4 block_service layout tests, 6 endpoint integration tests; minus the existing 4-arg → 5-arg test rewrites (no test count changes).
  - [x] 17.3 `bunx vitest run` → **52 files / 401 tests passing** (Story 3.2 baseline 47/342 → +5 files, +59 tests). Net positive of: 8 types.test.ts (3 parsers + 5 dashboard layout cases) + 9 ListWidgetBody + 8 MetricsWidgetBody + 9 CalendarWidgetBody + 5 TextWidgetBody + 3 QuickAddInput + 7 WidgetConfigDialog + 5 DashboardGrid + 2 WidgetFrame + 3 backend-test rewrites that don't add cases.
  - [x] 17.4 `bunx tsc -p tsconfig.app.json --noEmit` → 0 errors.
  - [x] 17.5 `bunx eslint .` → 1 pre-existing error (`_propertyName` from Story 2.5) + 2 pre-existing warnings (Story 2.5 `useMemo` carryovers). **0 new eslint findings.**
  - [x] 17.6 `bun run build` → exit 0. Initial chunk `index-83SB_sY4.js`: 64.45 kB gzip.
  - [ ] 17.7 Manual smoke deferred to user — validation surface is reachable via `bun run dev`: create a database with a Number column ("Amount") and a Date column ("Due Date") + 5 entries → open a dashboard → "+ Widget" → add a List widget → confirm entries render → use the QuickAddInput → confirm new entry appears within ~1 s → add a Metrics widget (sum of "Amount") → confirm locale-formatted number → add a Calendar widget pointing at "Due Date" → confirm chips on the right days → add a Text widget → kebab → "Configure" → enter `# Hello\n\n**bold**` → save → confirm rendering. Edge case: retarget the Metrics widget to a collection without "Amount" → confirm 400 + WIDGET_CONFIG_METRICS toast.

## Review Findings

3-layer adversarial review pass (2026-04-29): Blind Hunter (no spec) + Edge Case Hunter (diff + project read) + Acceptance Auditor (diff + spec). 30 + 32 + 6 raw findings → 12 patch / 38 defer / 18 dismiss after dedup. No `decision-needed` (review_mode = full).

### Patch — to fix before close

- [x] [Review][Patch] **QuickAdd — `createEntry` succeed + `refetchEntries` fail leaves draft populated → user retypes Enter → DOUBLE-INSERT** [front/src/features/dashboard/ListWidgetBody.tsx:101-113] — `await createEntry(...); await refetchEntries()` is one try block; if the refetch throws, the exception bubbles to `<QuickAddInput>.submit`, the catch sets the error and the `setDraft('')` line is skipped. The user sees "Failed to load entries" with their text still there and presses Enter again — second `createEntry` fires. Fix: split the two awaits (createEntry try/catch first, then independently refetch — or drop the explicit refetch and rely on the realtime subscription which already fans the new row back). [BLOCKER]
- [x] [Review][Patch] **TextWidgetBody — protocol-relative `//evil.com/x` accepted as relative URL → open redirect** [front/src/features/dashboard/TextWidgetBody.tsx:284] — `sanitizeUrl` returns `trimmed` when it `startsWith('/')`. The browser resolves `//evil.com/x` against the current origin's protocol and lands on `https://evil.com/x`. Fix: reject `startsWith('//')` before the relative-URL allowlist arm. [SHOULD]
- [x] [Review][Patch] **WidgetConfigDialog — realtime `entry` ref change resets in-progress edits** [front/src/features/dashboard/WidgetConfigDialog.tsx:108-121] — `useEffect([entry, ...])` calls `setTextMarkdown(initialText.markdown)` etc. on every prop change. `parseDashboardLayout` is memoised on `block`, so a sibling-widget update (cross-tab realtime UPDATE) re-mints `entry` and wipes the in-progress markdown / aggregate / dateProperty draft. Fix: gate the resync on `!open` (don't resync while the dialog is mounted with the user typing) OR snapshot `initialText` on open and ignore subsequent prop drift. [SHOULD]
- [x] [Review][Patch] **MetricsWidgetBody — `min` / `max` / `avg` are factually wrong on truncated samples** [front/src/features/dashboard/MetricsWidgetBody.tsx:135-152] — `slice(0, 1000)` then `Math.min(...)` over the slice. On a 5 000-row collection sorted by created_at DESC, the displayed extremum reflects only the most-recent 1 000 — not "the min of Amount". The `~ first 1000` caption is small and easy to miss. Fix: when `truncated`, render `'—'` for min/max/avg with a more visible "partial" label; keep `count`/`sum` (sum is monotonically lower-bound but still misleading — at minimum tighten the warning copy). [SHOULD]
- [x] [Review][Patch] **CalendarWidgetBody — `cfg.dateProperty` no longer matches any column → silent fall-through to multi-Date picker, no explanation** [front/src/features/dashboard/CalendarWidgetBody.tsx:84-90] — User had a calendar pinned to "Due"; the column got renamed to "Due Date" by another tab. The widget renders the picker UI as if no choice had ever been made. Fix: surface "Date column 'Due' no longer exists — pick another." above the picker list. [SHOULD]
- [x] [Review][Patch] **CalendarWidgetBody — month nav uses non-functional setState → rapid double-click drops one navigation** [front/src/features/dashboard/CalendarWidgetBody.tsx:236-252] — `goToMonth(utcAddMonths(currentMonth, ±1))` reads `currentMonth` from the closure. React batches; a second click before re-render reads the same stale month. Fix: `setCurrentMonth(prev => utcAddMonths(prev, n))`. [SHOULD]
- [x] [Review][Patch] **QuickAddInput — setState fires on unmounted component** [front/src/features/dashboard/QuickAddInput.tsx:42-58] — No `mountedRef` guard around `setDraft` / `setError` / `setSubmitting` post-await. The other widget bodies use this pattern (`MetricsWidgetBody` etc.); `<QuickAddInput>` should mirror it. [SHOULD]
- [x] [Review][Patch] **WidgetConfigDialog — `getBlockGql(picked)` failure produces a misleading "no number column" empty state** [front/src/features/dashboard/WidgetConfigDialog.tsx:131-148] — On reject, `setPickedSource(null)` → `numberColumns = []` / `dateColumns = []` → user sees "this database has no number column" while the truth is that the schema fetch failed. Fix: track an explicit `pickedSourceError` state and surface a Retry / inline error in the metrics & calendar panels. [SHOULD]
- [x] [Review][Patch] **WidgetConfigDialog — `VALIDATION_ERROR_WIDGET_DATA_SOURCE_TYPE` toast wording wrong for column-type-mismatch case** [front/src/features/dashboard/WidgetConfigDialog.tsx:251] — The same code is intentionally reused (per `widget_service.rs:235-239`) for "wrong KIND of source" AND "wrong COLUMN TYPE" (Metrics on a Text column, Calendar on a Select column). The current toast `"That isn't a database — pick a database, not a page."` is correct only for the first case; for the second it tells the user to pick a database, but they already picked one — only the column was wrong. Fix: split toast wording on the error.message needle (`"is not a database"` vs `"is not a number column"` / `"is not a date column"`), or split the error code. [SHOULD]
- [x] [Review][Patch] **TextWidgetBody — markdown char cap (10 000) does not bound bytes** [back/src/services/widget_service.rs:167] — A 10 000-emoji payload is 10 000 codepoints (`chars().count()`) but ~40 KB UTF-8 bytes. Asymmetric with other size caps in the repo and a soft DoS surface. Fix: add an explicit byte-length check (e.g. `if md.len() > MAX_TEXT_MARKDOWN_BYTES`) alongside the codepoint check. [SHOULD]
- [x] [Review][Patch] **`validate_layout_value` rejects `config: null` while the shared crate's `serde(default)` accepts it as `{}`** [back/src/services/block_service.rs:236-246] — A generic-PATCH payload `{ layout: [{ ..., config: null }] }` 400s with "must be an object", but the same payload routed through `WidgetLayoutEntry` deserialise (e.g., the layout-only endpoints) coerces null → `{}`. Two paths, two outcomes. Fix: in `validate_layout_value`, treat `Value::Null` as `{}` (matches `empty_object` in `shared/src/models/widget.rs`). [SHOULD]
- [x] [Review][Patch] **TOCTOU: `validate_new_widget` reads source collection via `pool` while the dashboard is locked → orphan widget on concurrent collection delete** [back/src/services/widget_service.rs:114, 370] — Documented intentionally lock-free per the verify_relation_target precedent (avoids dashboard↔collection lock-ordering deadlock). The frontend degrades gracefully ("Database not found"), but the new-widget contract claims consistency. Fix is non-trivial (the deadlock concern is real); minimum viable: add a frontend-side post-write re-resolve OR an explicit comment in the validator linking to this finding so the trade-off stays visible. [SHOULD]

### Defer — pre-existing or out-of-scope polish

- [x] [Review][Defer] **Validators duplicated between `widget_service::validate_config` and `block_service::validate_layout_value`** [back/src/services/widget_service.rs:138-289 vs back/src/services/block_service.rs:166-343] — deferred, ~200 lines duplicated; defence-in-depth is the rationale, but extraction into `shared/` would close the drift surface. Refactor pass.
- [x] [Review][Defer] **MetricsWidgetBody caption "Sum of entries" on invariant violation** [front/src/features/dashboard/MetricsWidgetBody.tsx:140] — deferred, only reachable if a stale row has aggregate≠count + property=null, which `parseMetricsConfig` already coerces partially.
- [x] [Review][Defer] **CalendarWidgetBody picker error has no explicit Retry button** [front/src/features/dashboard/CalendarWidgetBody.tsx:192-196] — deferred, re-clicking a date column re-tries.
- [x] [Review][Defer] **CalendarWidgetBody — picker error not cleared on re-click that succeeds** [front/src/features/dashboard/CalendarWidgetBody.tsx:146] — deferred, visual residue only.
- [x] [Review][Defer] **WidgetConfigDialog re-fetches the source schema on every open / pick change instead of reusing DashboardView's `blocksByIds` cache** [front/src/features/dashboard/WidgetConfigDialog.tsx:131-148] — deferred, perf-only.
- [x] [Review][Defer] **WidgetConfigDialog Save button has no spinner / aria-busy** [front/src/features/dashboard/WidgetConfigDialog.tsx:417-423] — deferred, UX polish.
- [x] [Review][Defer] **MetricsWidgetBody hardcodes `'fr-FR'`; no i18n provider hookup** [front/src/features/dashboard/MetricsWidgetBody.tsx:204-206] — deferred, i18n epic.
- [x] [Review][Defer] **`validate_layout_value` duplicate-id check order-dependent on per-type config errors** [back/src/services/block_service.rs:225-340] — deferred, both errors are real, only the surfaced code differs.
- [x] [Review][Defer] **List widget double-fetch (subscription + explicit `await refetchEntries`)** [front/src/features/dashboard/ListWidgetBody.tsx:101-113] — deferred, perf-only IF the BLOCKER above is fixed by removing the explicit refetch.
- [x] [Review][Defer] **WidgetConfigDialog — closing with unsaved changes silently discards them** [front/src/features/dashboard/WidgetConfigDialog.tsx:411-416] — deferred, "discard changes?" gate is a UX polish item.
- [x] [Review][Defer] **WidgetConfigDialog — Save disabled during `pickedSourceLoading` window without a spinner** [front/src/features/dashboard/WidgetConfigDialog.tsx:215-228] — deferred, ties into the spinner item above.
- [x] [Review][Defer] **CalendarGrid `density="compact"` overflows visually when a day has 2+ entries** [front/src/features/database/CalendarGrid.tsx:333-340] — deferred, visual polish; "+1 more" pill grows cell beyond `min-h`.
- [x] [Review][Defer] **`WidgetLayoutEntry` does not `deny_unknown_fields` → extra keys silently dropped** [shared/src/models/widget.rs:79-100] — deferred, defence-in-depth low-priority; matches the silently-dropping posture of other layout-array fields.
- [x] [Review][Defer] **`read_layout` corruption recovery is destructive on next mutation** [back/src/services/widget_service.rs:476-491] — deferred, `tracing::warn!` should arguably be `error!` and the next add overwrites the corrupted layout silently.
- [x] [Review][Defer] **TextWidgetBody renders `&amp;amp;` literally; no HTML-entity decoding** [front/src/features/dashboard/TextWidgetBody.tsx:187-275] — deferred, real markdown renderers decode; in-tree minimal renderer doesn't.
- [x] [Review][Defer] **TextWidgetBody — unclosed code fence consumes the rest of the input as a `<pre>` block** [front/src/features/dashboard/TextWidgetBody.tsx:81-96] — deferred, edge case; could surface a "broken fence" inline alert.
- [x] [Review][Defer] **Skeleton heights are not per-type per spec AC4.2 (Calendar 184 px vs 240 px specified)** [front/src/features/dashboard/{Calendar,Metrics}WidgetBody.tsx loading branches] — deferred, layout shift on slow Calendar fetch is ~80 px; visible but not blocking.
- [x] [Review][Defer] **Cross-tab retarget to a source missing the configured `dateProperty` silently drops to picker** [front/src/features/dashboard/CalendarWidgetBody.tsx:84-90] — deferred, AC4 covers; tied to S4 above.
- [x] [Review][Defer] **`canSave` IIFE recomputes per render instead of `useMemo`** [front/src/features/dashboard/WidgetConfigDialog.tsx:215-228] — deferred, anti-pattern; not perf-critical for a modal.
- [x] [Review][Defer] **WidgetConfigDialog `cancelled` flag missing in the `.finally()`** [front/src/features/dashboard/WidgetConfigDialog.tsx:131-148] — deferred, code smell; `pickedSourceLoading` may flip to `false` on a cancelled fetch.
- [x] [Review][Defer] **MetricsWidgetBody — IEEE 754 precision loss silent on large sums (finance domain!)** [front/src/features/dashboard/MetricsWidgetBody.tsx:188] — deferred, ties into AC6's perf-pass deferral to Story 3.4 (server-side aggregation in SQL with NUMERIC precision).
- [x] [Review][Defer] **MetricsWidgetBody — zero contributing rows renders `'—'`; user can't distinguish "no entries" from "no values for column"** [front/src/features/dashboard/MetricsWidgetBody.tsx:170-185] — deferred, UX nuance.
- [x] [Review][Defer] **Acceptance — multi-Date picker uses `<ul>/<button>` not `<select>`** [front/src/features/dashboard/CalendarWidgetBody.tsx:174-199] — deferred, NIT; functionally and a11y-equivalent.
- [x] [Review][Defer] **Acceptance — compact density does not drop day-name row on 5-week months** [front/src/features/database/CalendarGrid.tsx:267-284] — deferred, NIT; the ≤35-cells branch never fires given the always-42 grid contract.
- [x] [Review][Defer] **Acceptance — TextWidgetBody empty-state placeholder uses `<span class="font-medium">` instead of literal quotes** [front/src/features/dashboard/TextWidgetBody.tsx:36-42] — deferred, NIT.
- [x] [Review][Defer] **Acceptance — AC10.2's "Text widget renders at gridColumn span 6, gridRow span 2 (unchanged)" test missing** — deferred, NIT; geometry mapping is otherwise covered by 4 cases in `DashboardGrid.test.tsx` and 1 in `WidgetFrame.test.tsx`.
- [x] [Review][Defer] **`lookup_property.to_lowercase()` is not Unicode-aware (Turkish-i edge cases)** [back/src/services/widget_service.rs:332-334] — deferred, same risk profile as Stories 2.5/2.6's `find_property`.
- [x] [Review][Defer] **`validate_new_widget` Metrics: `property: " "` (whitespace-only) passes empty check, fails column lookup with confusing error** [back/src/services/widget_service.rs:215] — deferred, NIT; `block_service::search_pages` uses `trim().is_empty()` for asymmetry reference.
- [x] [Review][Defer] **`validate_layout_value` duplicate-id error message has no array index, only the UUID** [back/src/services/block_service.rs:227] — deferred, NIT.
- [x] [Review][Defer] **Integration test `add_widget_metrics_with_explicit_sum_validates_property` doesn't assert geometry preservation** [back/tests/blocks_test.rs:838-844] — deferred, NIT; geometry seeds are covered by the shared-crate tests.
- [x] [Review][Defer] **`validate_new_widget_text_rejects_oversized_markdown` test uses ASCII payload, not multibyte** [back/src/services/widget_service.rs:700] — deferred, NIT; ties into byte-cap finding above.
- [x] [Review][Defer] **TextWidgetBody — link with `]` or `)` inside text/url breaks the parser** [front/src/features/dashboard/TextWidgetBody.tsx:243-269] — deferred, edge case; minimal markdown renderer.
- [x] [Review][Defer] **`error::classify_validation` arm order brittle (prefix-matching `Widget data source ...`)** [back/src/error.rs:59-85] — deferred, NIT; current needles are distinct.
- [x] [Review][Defer] **TextWidgetBody — italic / mixed `*`/`_` rendering on edge inputs** [front/src/features/dashboard/TextWidgetBody.tsx:233-241] — deferred, NIT; minimal markdown renderer covers the v1 surface.
- [x] [Review][Defer] **TextWidgetBody — nested formatting (`**bold *italic* end**`) not supported** [front/src/features/dashboard/TextWidgetBody.tsx:220-241] — deferred, documented limitation.
- [x] [Review][Defer] **`chars().count()` called on the same string twice in `validate_config`** [back/src/services/widget_service.rs:167, 215, 259] — deferred, NIT.
- [x] [Review][Defer] **`add_widget` calls `lock_block_in_tx` twice on the same dashboard** [back/src/services/widget_service.rs:368, 374] — deferred, NIT; defensive cruft per the inline comment, one extra `SELECT ... FOR UPDATE` round-trip.
- [x] [Review][Defer] **`patch_widget` no-op (both fields absent) still opens a transaction with `lock_block_in_tx`** [back/src/services/widget_service.rs:418-424] — deferred, NIT; the lock-acquisition is the only "validation" the no-op runs (dashboard type + widget id existence).
- [x] [Review][Defer] **ListWidgetBody — input becomes disabled mid-submit; focus released to body, user must Tab back** [front/src/features/dashboard/ListWidgetBody.tsx:181-186] — deferred, NIT.
- [x] [Review][Defer] **CalendarWidgetBody — stale subscription closure on retarget** [front/src/features/dashboard/CalendarWidgetBody.tsx:119-129] — deferred, perf-only; events fire on the OLD source briefly until the new render swaps.
- [x] [Review][Defer] **`("count", non-string non-null property)` returns `WIDGET_CONFIG_METRICS` "must be null when aggregate=count" — toast wording awkward** [back/src/services/widget_service.rs:206-210] — deferred, edge case; structured error code is correct.

### Dismiss

- ~~Math.min/max(...numeric) RangeError on 1000 args~~ — false positive; V8/JSC handle 1000 spread args without issue.
- ~~Italic guard rejects `*foo *`~~ — auto-corrected by Blind Hunter (intentional, matches markdown spec).
- ~~Mailto:javascript:foo accepted by the allowlist~~ — inert; `mailto:` doesn't trigger script execution.
- ~~`patch_widget` revalidation does extra `get_block` round-trip on Text widgets~~ — false positive; Text branch never reads source per `match` arm.
- ~~CalendarWidgetBody refetch always triggers on `onPatched`~~ — false positive; the `useEffect` dep `hasResolvableDateAxis` already covers the refetch path.
- ~~Other minor wording / commentary findings already covered by upstream tests~~.

## Dev Notes

### Architecture Compliance

- **Layering rule (CLAUDE.md):** Widget bodies are pure React components in `front/src/features/dashboard/`; they consume the existing `listFilteredCollectionEntries` GraphQL resolver and `createEntry` REST endpoint, no new endpoints. The backend gains per-type config validation in `widget_service::validate_new_widget` (kind-aware logic stays in services per the standard `api/` → `services/` → `db/` flow). The lookup helpers (`db::blocks::get_block`, `collection_service::parse_schema`) are pre-existing kind-agnostic primitives. **No new `db/` ↔ `services/` exception introduced.**
- **Locked-tx pattern carryover (Story 2.4 / 2.9 / 2.10 / 3.2):** `add_widget` / `patch_widget` already run inside `lock_block_in_tx`; the column-existence lookups (Metrics / Calendar) happen INSIDE the locked transaction (per Story 3.2 P9 review patch — "validation runs inside the locked tx"). Same posture as Story 3.2's `validate_new_widget` placement.
- **Wire discipline:** `config` is camelCase (`aggregate`, `dataSourceId`, `dateProperty`, `markdown`). Per-type validation rules use exact-match key checking (no extras allowed) — `deny_unknown_fields` posture inherited from 3.2's REST bodies.
- **Strip-then-merge precedent:** Layout-only endpoints (`POST/PATCH/DELETE /widgets`) keep their Story 3.2 strip-then-merge posture. The `config` field is part of the layout array; no separate strip rule needed.
- **Story 2.10 `verify_relation_target` reuse:** Metrics / Calendar column-existence lookup mirrors `verify_relation_target`'s lock-free `get_block` posture. No locking the source collection — we don't mutate it, and a deadlock would surface if a future caller locks both dashboard and source collection in the wrong order.
- **Story 2.4 `listFilteredCollectionEntries` reuse:** The List / Metrics / Calendar widget bodies all consume the same resolver. The fast-path `is_default()` branch returns the Story 2.3 `list_children_pages` codepath — exactly what we want for "give me all entries, server-default sort".
- **Story 2.6 `<CalendarGrid>` reuse:** The compact-density extension is a one-prop addition. No fork of CalendarGrid; the `density` prop additively expands the existing rendering rules.
- **Story 2.9 `BlockChangeEvent.collectionId` reuse:** Per-source subscription filter in each widget body. Closes the N×M fan-out across widgets pointing at distinct collections.
- **Story 3.1 perf foundation:** The `/dashboard/:id` lazy-load + Suspense boundaries + `contain: layout paint` on EditorContainer / DashboardGrid stay untouched. Story 3.3 adds NO new route-level chunks; the four widget body components live alongside `<WidgetFrame>` in the existing dashboard chunk.
- **Story 3.2 carryover (toast-store sonner split):** The bundle-chunking issue noted in `deferred-work.md` (sonner store split across eager + lazy chunks → toasts dropped) affects the 3.3 widget bodies too (they live in the same lazy chunk). The fix is cross-cutting and predates 3.3; do not attempt to fix it here. Toast-driven flows (`<QuickAddInput>` errors, etc.) inherit the same caveat — the inline `<p role="alert">` fallback is what the user actually sees today.
- **NFR5 (< 2 s widget refresh):** Hit at v1 widget counts (≤ 30 widgets, ≤ 5 distinct sources). Server-side aggregate pushdown + batched `dashboardData(id)` resolver are the perf-pass items deferred to Story 3.4.
- **NFR7 (< 250 kB gzip initial chunk):** Story 3.1 baseline 62 kB; 3.2 baseline 64.43 kB. Expect +5-8 kB for the four bodies (the Plate static editor reuses already-eager chunks). If the initial chunk crosses 200 kB, lazy-load `<TextWidgetBody>` via `React.lazy` (Story 3.1's Suspense boundaries already cover the dashboard route).

### Source-tree references

**Backend:**
- `shared/src/models/widget.rs` — extend `WidgetLayoutEntry` with `config: serde_json::Value`; add `default_config_for(...)` + `WIDGET_LAYOUT_DEFAULTS`; extend `default_for(...)`. Tests at the bottom of the same file (mirrors the Story 3.2 pattern).
- `back/src/services/widget_service.rs` — extend `validate_new_widget(_, _, _, config)` signature; add per-type config rules (Text shape/size, Metrics aggregate+property+column-type, Calendar dateProperty+column-type, List empty-config). Update `add_widget` / `patch_widget` to thread `config` through. New tests in the existing `widget_service::tests` module.
- `back/src/services/block_service.rs` — extend `validate_layout_value` per-entry config shape (no DB lookup; mirror of `widget_service` rules at the schema level). New tests in `block_service::tests`.
- `back/src/api/rest/blocks.rs` — extend `AddWidgetBody` + `PatchWidgetBody` with `config: Option<serde_json::Value>`; thread to the service layer.
- `back/src/error.rs` — extend `classify_validation` with four new arms.
- `back/tests/blocks_test.rs` — 6 new endpoint integration tests.

**Frontend:**
- `front/src/lib/types.ts` — extend `WidgetLayoutEntry` interface with `config`; add `parseTextConfig` / `parseMetricsConfig` / `parseCalendarConfig` accessors; extend `parseDashboardLayout`'s per-entry filter to include the `config` shape check.
- `front/src/lib/types.test.ts` — 3 new cases.
- `front/src/lib/api.ts` — no change needed; `addWidget` / `patchWidget` already accept arbitrary body shapes via `request<T>`. The frontend call sites pass `{ type, dataSourceId, config }`.
- `front/src/features/dashboard/WidgetFrame.tsx` — replace the `Configured` body slot with the 4-arm dispatcher; replace the hardcoded geometry style with the per-(w, h) mapping; rename "Change source" menu item to "Configure".
- `front/src/features/dashboard/WidgetConfigDialog.tsx` — extend with per-type panels (text textarea, metrics aggregate+property selects, calendar dateProperty select).
- `front/src/features/dashboard/ListWidgetBody.tsx` — NEW. List body + integrated `<QuickAddInput>`.
- `front/src/features/dashboard/MetricsWidgetBody.tsx` — NEW.
- `front/src/features/dashboard/CalendarWidgetBody.tsx` — NEW.
- `front/src/features/dashboard/TextWidgetBody.tsx` — NEW.
- `front/src/features/dashboard/QuickAddInput.tsx` — NEW.
- `front/src/features/dashboard/index.ts` — re-export new components.
- `front/src/features/database/CalendarGrid.tsx` — additive `density?: 'standard' | 'compact'` prop; default `'standard'` keeps existing `CalendarView` callers behaviour-identical.
- `front/src/features/database/CalendarGrid.test.tsx` — one new case for the `density="compact"` branch.

### Previous Story Intelligence (Story 3.2)

The Story 3.2 dev pass + review pass surfaced these load-bearing references for 3.3:

1. **`WidgetLayoutEntry` is the canonical struct.** Don't re-declare it; extend it. The `#[serde(default)]` posture on the new `config` field is what keeps 3.2 rows round-tripping cleanly.
2. **`add_widget` / `patch_widget` already run inside `lock_block_in_tx`.** The validation order (lock → read → validate) matches Story 3.2's P9 review patch. Don't re-introduce out-of-lock validation.
3. **`error::classify_validation` plumbing.** Story 3.2 added 7 widget arms. Story 3.3 adds 4 more (one per config kind). Use distinct needles per arm — Story 3.2's "Widget data source" prefix-fragility note in `deferred-work.md` is a reminder to keep the needles unambiguous.
4. **`<WidgetFrame>` is the dispatch point.** It already owns the kebab menu, removal flow, and dialog gating. The body slot is its rendering responsibility (per AC4.1). Lifting the dispatch to `<DashboardGrid>` would mean re-fanning props through three components; don't.
5. **Per-dashboard subscription is for layout sync, not body data.** Story 3.2's `DashboardView.useBlockChangeSubscription` filters on `event.id === dashboardId`. The bodies subscribe separately on their own `dataSourceId` (mirror of CalendarView's posture). Don't unify these.
6. **`<CollectionListPicker>` is the source picker primitive.** Reuse it inside the extended `<WidgetConfigDialog>` for List / Metrics / Calendar. Text widgets hide the picker entirely (no source).
7. **The sonner toast-store split issue is pre-existing.** Don't try to fix it in 3.3; inline `role="alert"` patterns are the workaround. Tracked in `deferred-work.md`.
8. **The `dataSources` flicker (deferred in 3.2 review).** Story 3.3's bodies do their own data fetching, so the dashboardView-level `dataSources` map is only used for the WidgetFrame *header* label. The flicker stays the same as Story 3.2; don't attempt to merge-into-prev as part of 3.3.
9. **`useDebouncedEffect` pitfalls (Stories 2.4 / 2.6 / 2.7).** Story 3.3's bodies use realtime + on-mount fetch with no debounce; the QuickAddInput is imperative (Enter triggers the call). No `useDebouncedEffect` consumers added.
10. **`network-only` GraphQL request policy carryover.** `listFilteredCollectionEntries` already pins to `network-only` (Story 2.4 posture). Each widget body's mount-fetch hits the server; the urql cache is bypassed. That's the documented trade — see `deferred-work.md` "network-only → cache-and-network" item.

### Latest Tech Information

- **`@platejs/markdown ^52.3.22`** — already in `front/package.json`. Provides `MarkdownPlugin` + `markdown.deserialize` for the read-only `<TextWidgetBody>`. v52 → v53 migration is deferred (`deferred-work.md` Plate.js v53 migration); 3.3 stays on v52.
- **Plate `usePlateEditor({ readOnly: true })`** — read-only editor instance, used in `front/src/features/editor/PlateEditor.tsx`'s static branches. Renders via `<PlateStatic editor={editor} />`. Memoise on `(markdown)` so a parent re-render doesn't rebuild the editor.
- **`@tanstack/react-virtual`** — present from Story 2.10 (TableView). NOT used in 3.3 — widget body lists are short (≤ 20 rows for List, ≤ 30 chips for Calendar).
- **`date-fns ^3` + `date-fns/locale/fr`** — used by `<CalendarGrid>`. Story 3.3 inherits unchanged.
- **`shadcn` Skeleton / Dialog / Popover / DropdownMenu / Command** — all reused. No new deps.
- **`lucide-react` icons** — `Plus` (QuickAddInput trigger if shown), `MoreVertical` (kebab — already), `Calendar`, `BarChart3` (Metrics icon for the picker), `List` (List icon). `BarChart3` confirmed in `lucide-react` v1.0.0+.
- **No new GraphQL resolver.** The `listFilteredCollectionEntries` resolver covers every widget body's read path. The `dashboardData(id)` batched resolver flagged in `epics.md:790-794` is the perf pass item, deferred to Story 3.4.
- **No new REST endpoint.** `addWidget` / `patchWidget` / `removeWidget` (Story 3.2) cover every mutation; the `config` extension is body-shape only.

### What changed vs Story 3.2

User-facing semantics are MEANINGFUL:
- The "Configured" placeholder text disappears. Each widget renders its actual content.
- List widgets show up to 20 entries from the linked database, with an inline `<QuickAddInput>` at the bottom.
- Metrics widgets show one large centred number — count by default, configurable to sum/avg/min/max via the new `<WidgetConfigDialog>` panel.
- Calendar widgets show a compact month grid (single chip per cell vs Story 2.6's three) with prev/next month nav inside the body.
- Text widgets render markdown read-only; editing happens via the Frame's "Configure" menu (renamed from "Change source").
- Per-type default geometry: a freshly-added Metrics widget appears as a 3-col×2-row card; a Calendar widget takes the full 12 columns × 4 rows. Story 3.2 always defaulted to 6 cols × 2 rows.
- Cross-tab realtime: a new entry created on tab 1 surfaces in tab 2's List / Metrics / Calendar widget within ~1 s.

Two things ARE different and worth flagging in code review:
1. **`WidgetLayoutEntry` gains a non-trivial `config` field.** Reviewers should confirm round-trip stability with Story 3.2 rows (`#[serde(default)]` posture, default `Object({})`).
2. **Per-source subscriptions (one per non-Text widget body).** Reviewers should confirm the urql WebSocket multiplexes correctly (no leak per mount) and that the `event.collectionId` filter shape matches Story 2.9's posture verbatim.

### Out of scope (do NOT implement)

- **Widget drag, resize, layout edit mode** — Story 3.4. Per-(w, h) geometry is HONORED in 3.3's render path (AC10), but the user has no way to mutate w/h yet (no drag handles, no resize corners, no "Done" button).
- **Multiple dashboard pages** — Story 3.5.
- **Wall display kiosk mode** — Story 3.6.
- **Dashboard as home screen** — Story 3.7.
- **Server-side widget query batching** (`dashboardData(id)` resolver fanning out to per-widget data fetchers) — Story 3.4 perf pass. Cross-cuts the `<MetricsWidgetBody>`'s "> 1000 entries" warning; once the SQL pushdown lands, the warning goes away.
- **Server-side aggregation pushdown** (count/sum/avg/min/max in SQL instead of client-side) — Story 3.4 perf pass.
- **WYSIWYG markdown editing inside `<TextWidgetBody>`** — read-only in 3.3; editing is via the dialog. A future polish story can promote.
- **Inline editing of widget config from the Frame header** — config edits go through `<WidgetConfigDialog>` only.
- **Per-widget viewConfig override** (filter / sort / pageSize on List) — out of scope at v1; the List always shows the data source's default sort. Future story or J4-era saved-views integration.
- **`searchCollections` GraphQL resolver** — `listPageTree` + client-filter is enough at v1 scale (3.2 posture).
- **Permission check on widget body data** — Pre-existing Gap #4. When auth lands, a List widget showing entries from a collection the viewer can't read MUST hide the entries. Cross-references the Story 3.2 deferral.
- **Widget endpoint auth check** — Pre-existing Gap #4. Closes with the auth/sharing epic.
- **Per-widget realtime debounce / coalesce** — at v1 widget counts and realistic edit rates, the body's mount-fetch + per-source UPDATE refetch is fine.
- **Plate plugin lazy-load on Text widgets** — same architectural blocker Story 3.1 documented (the editor schema is plugin-set-dependent at construction time). Re-evaluate alongside the v53 migration.
- **`WidgetConfigDialog` pre-populating the source picker for non-Text widgets** — already does for Story 3.2 (`entry.dataSourceId` pre-select). 3.3's extension keeps that unchanged.
- **Bulk widget operations** (move, duplicate, copy-config) — out of scope at v1.
- **Cmd+K integration for "+ Widget"** — Story 3.2 posture stays (no global Cmd+K item; the user must be on a dashboard).

### Architecture decisions worth flagging for review

- **`config` is a `serde_json::Value`, not a typed enum.** Per AC1.1. The validation lives in `widget_service` (server) + `parseDashboardLayout` / typed accessors (client). Trade-off: simpler wire, harder static guarantees. A future refactor can promote to a tagged enum if the per-type validators get repetitive.
- **Client-side aggregation for Metrics.** Per AC6 + the perf-pass deferral. v1 ships the simpler shape; collections > 1000 entries surface a warning. Story 3.4 closes the gap.
- **One subscription per non-Text widget body, not a centralised dispatcher.** Per AC11. Multiplexed at the urql WebSocket layer; no leak per mount. Refactor pre-deferred if profiling shows the multiplexing is the bottleneck.
- **Default geometry stored on the entry, not derived per-render from `entry.type`.** Per AC10. Lets Story 3.4 mutate `w/h` in place without re-running the type-default heuristic on every render.
- **Reuse `<CalendarGrid>` via a `density` prop, not a fork.** Per AC7.1. One additive prop, no behavioural change for existing `CalendarView` callers.
- **`@platejs/markdown` for `<TextWidgetBody>`, not `react-markdown`.** Per AC8.1. Already in deps; reuses Plate's static editor.
- **Per-type rendered geometry (1 unit `w` = 3 cols).** Per AC10.1. Matches the "1×1 to 2x2" UX spec literally.
- **No optimistic insert in `<QuickAddInput>`.** Per AC5. The realtime subscription latency is acceptable; an optimistic-with-rollback flow is the same complexity as Story 2.6's CalendarView placeholder, which the perf review does NOT prescribe for widgets.
- **Renamed kebab menu item "Change source" → "Configure".** Per AC9.1. Single umbrella entry per widget; no menu-item proliferation.
- **No widget body permission check.** Pre-existing Gap #4. Documented out of scope.

### Reuse expectations

- **Reuse `lock_block_in_tx`** (Story 2.4) for `add_widget` / `patch_widget`. NEW writes still use `merge_block_properties_in_tx` (3.2). Reads stay lock-free via `db::blocks::get_block`.
- **Reuse `verify_relation_target` shape** (Story 2.10) for `validate_new_widget`'s column-existence lookup (lock-free `get_block` + `parse_schema`).
- **Reuse `error::classify_validation`** (Story 2.10 plumbing) for the new error codes. Don't introduce a parallel error-classifier.
- **Reuse `request<T>`** (`front/src/lib/api.ts`) for the existing `addWidget` / `patchWidget` API client functions; no new endpoints means no new client functions.
- **Reuse `parseDashboardLayout` / `WIDGET_TYPE_DEFS` SOURCE-OF-TRUTH pattern** (`front/src/lib/types.ts`).
- **Reuse `<Popover>` / `<Command>` / `<DropdownMenu>` / `<Dialog>` shadcn primitives.** Same set Story 3.2 used.
- **Reuse `MoreVertical`, `Plus`, `Calendar`, `BarChart3`, `List` icons** from `lucide-react`.
- **Reuse `useBlockChangeSubscription`** for per-source subscriptions (mirrored from Story 2.6 CalendarView posture).
- **Reuse `listFilteredCollectionEntries`** (Story 2.4) for List / Metrics / Calendar body fetches.
- **Reuse `createEntry`** (Story 2.3) for `<QuickAddInput>`.
- **Reuse `<CalendarGrid>`** (Story 2.6) via the new `density` prop.
- **Reuse `<CollectionListPicker>`** (Story 3.2) in the extended `<WidgetConfigDialog>`.
- **Reuse `usePlateEditor` + `<PlateStatic>`** (existing editor primitive) for `<TextWidgetBody>`.
- **Reuse `@/components/ui/skeleton`** for loading states.
- **Reuse `Story 3.2`'s `applyServerBlock` mental model** — `<WidgetConfigDialog>`'s save calls back into `applyServerBlock` via `onPatched`, same as 3.2.

### Testing standards summary

- **Backend unit tests** in `shared/src/models/widget.rs::tests` (extension) and `back/src/services/widget_service.rs::tests` (extension). Use the existing `try_pool` helper for DB-touching tests; pure-shape tests run without `DATABASE_URL`.
- **Backend integration tests** in `back/tests/blocks_test.rs` (existing). Use a `widget_*` prefix mirroring Story 3.2.
- **Frontend tests** with vitest + `@testing-library/react` + `@testing-library/user-event`. Mock `listFilteredCollectionEntries` / `createEntry` / `patchWidget` / `useBlockChangeSubscription` via the existing `vi.mock('@/lib/api', ...)` pattern. Use fake timers (`vi.useFakeTimers()`) only where debounce / delay is involved (the Frame's removing/submitting flags).
- **Realtime subscription test** — mock `useBlockChangeSubscription` to return a synthetic UPDATE event; assert `listFilteredCollectionEntries` was called once on mount and once on UPDATE.
- **No Playwright suite yet** — manual E2E checklist in Task 17.7.
- **`vitest-axe` integration** — still deferred per `deferred-work.md` Story 3.2 review item; new test files inherit the same posture.

### References

- [Source: _bmad-output/planning-artifacts/epics.md#Story 3.3 — Widget Types — List, Metrics, Calendar (lines 775-794)]
- [Source: _bmad-output/planning-artifacts/epics.md#Performance Notes (lines 790-794) — server-side aggregate pushdown deferred to Story 3.4]
- [Source: _bmad-output/planning-artifacts/architecture.md#Widget composition (Story 3.2) (lines 752-829)]
- [Source: _bmad-output/planning-artifacts/architecture.md#Database view storage model (Story 2.9) (lines 684-693)]
- [Source: _bmad-output/planning-artifacts/architecture.md#Cross-database relations (Story 2.10) (lines 695-720)]
- [Source: _bmad-output/planning-artifacts/ux-design-specification.md#Flow 4: Dashboard — Glancing and Interacting (line 369)]
- [Source: _bmad-output/planning-artifacts/ux-design-specification.md#Layout Specifications (line 337) — "List widgets have inline quick-add input"]
- [Source: _bmad-output/planning-artifacts/ux-design-specification.md#Component Strategy (line 417) — "QuickAddInput | Inline input at bottom of list widgets | J1"]
- [Source: _bmad-output/implementation-artifacts/3-2-add-and-configure-widgets.md — full Story 3.2 spec]
- [Source: _bmad-output/implementation-artifacts/3-1-dashboard-page-and-widget-grid.md — Dashboard surface foundation]
- [Source: _bmad-output/implementation-artifacts/deferred-work.md#Deferred from: story-3-2-add-and-configure-widgets — widget body rendering, per-source subscriptions, default geometry per type]
- [Source: CLAUDE.md#Story 3.2 addendum — `WidgetLayoutEntry` + per-widget endpoints + `merge_block_properties_in_tx`]
- [Source: shared/src/models/widget.rs — `WidgetLayoutEntry` struct + `default_for(...)`]
- [Source: back/src/services/widget_service.rs — `validate_new_widget` + `add_widget` + `patch_widget`]
- [Source: front/src/features/dashboard/WidgetFrame.tsx#L181-L185 — the "Configured" stub]
- [Source: front/src/features/dashboard/WidgetConfigDialog.tsx — Story 3.2 dialog to extend]
- [Source: front/src/features/database/CalendarGrid.tsx — `<CalendarGrid>` to extend with `density` prop]
- [Source: front/src/features/database/CalendarView.tsx#L166-L178 — per-source subscription filter shape]
- [Source: front/src/features/database/InlineNewCard.tsx — `<QuickAddInput>` UX precedent]
- [Source: front/src/lib/api.ts#listFilteredCollectionEntries — Story 2.4 GraphQL query reused]
- [Source: front/src/lib/api.ts#createEntry — Story 2.3 REST endpoint reused]
- [Source: front/src/lib/useBlockChangeSubscription.ts — `BlockChangeEvent` shape with `collectionId`]
- [Source: shared/src/models/property.rs#PropertyType — kebab-case enum used for column-type checks]

## Dev Agent Record

### Agent Model Used

claude-opus-4-7 (Claude Opus 4.7, 1M context)

### Debug Log References

- `cargo test -p devotion_shared --lib widget::` → 11 passed (Task 1).
- `cargo test -p devotion_back --lib block_service::tests` → 10 passed (Task 3).
- `DATABASE_URL=… cargo test -p devotion_back --lib widget_service::tests` → 15 passed (Task 2 + signature update of 4 existing tests).
- `DATABASE_URL=… cargo test -p devotion_back --test blocks_test` → 22 passed (Task 5; 16 existing + 6 new).
- `DATABASE_URL=… cargo test --no-fail-fast` → 394 passing, 2 ignored (Task 17.2).
- `bunx vitest run` → 52 files / 401 tests passing (Task 17.3).
- `bunx tsc -p tsconfig.app.json --noEmit` → 0 errors (Task 17.4).
- `bunx eslint .` → 1 error + 2 warnings, all pre-existing Story 2.5 carryovers; 0 new findings (Task 17.5).
- `bun run build` → exit 0; initial chunk `index-83SB_sY4.js` = 64.45 kB gzip (Task 17.6).

### Completion Notes List

- **Story 3.3 fills the body slot Story 3.2 left as `"Configured"`.** Four widget body components ship behind a 4-arm dispatcher in `<WidgetFrame>`. Each body owns its own data fetch, error/loading/empty states, and per-source realtime subscription via `useBlockChangeSubscription` (filter on `event.collectionId === entry.dataSourceId`). Per-source subscriptions are intentionally NOT centralised at the `<DashboardView>` level — multiplexing at v1 widget counts is fine; the dispatcher refactor is tracked in `deferred-work.md` if profiling flags it later.
- **`WidgetLayoutEntry.config` is opaque at the wire level, validated per-type at the service layer.** Server-side: `widget_service::validate_new_widget` enforces the per-type schema (Text shape + 10 000-char cap; List empty-object; Metrics aggregate ∈ {count,sum,avg,min,max} + the count/non-count `property` rule + Number-column existence; Calendar Date-column existence). Defence-in-depth at the `block_service::validate_layout_value` layer (no DB lookup, shape-only). `error::classify_validation` gains 4 new arms (`WIDGET_CONFIG_TEXT` / `_LIST` / `_METRICS` / `_CALENDAR`); the column-type-mismatch case (Metrics on Text, Calendar on Select) reuses the existing `WIDGET_DATA_SOURCE_TYPE` code.
- **Per-type default geometry seeds.** `default_geometry(widget_type)` returns the `(w, h)` tuple used at append time and consumed by `<WidgetFrame>`'s span mapping (1 unit `w` = 3 grid columns). Metrics 1×2 → span 3, Calendar 4×4 → span 12, List 2×3, Text 2×2. User-resized widgets (Story 3.4) override these naturally — the geometry lives on the entry, not derived per-render from `entry.type`.
- **`<CalendarGrid>` density prop.** Additive `density?: 'standard' | 'compact'` with `'standard'` as the default (Story 2.6 callers behaviour-identical). Compact caps chips at 1/cell + shrinks padding from `p-1.5` to `p-1` and min-height from 112 px to 44 px. The Calendar widget body reuses the standard 6×7 grid via this prop — no fork.
- **`<TextWidgetBody>` deviation from the spec.** The spec called for `@platejs/markdown.deserialize` + `<PlateStatic>` for parity with the page editor, but constructing a Plate static editor per widget drags in the editor kit (~60 components) and Plate's static rendering in vitest + jsdom is finicky. Implemented a minimal in-tree markdown renderer instead (paragraphs, h1-h3, bold/italic, inline code, code blocks, lists, links with `javascript:` allowlist filtering). Tracked in `deferred-work.md` ("Plate-rendered Text widget body") for the day a widget actually needs tables / footnotes.
- **Client-side aggregation in `<MetricsWidgetBody>`.** v1 ships count/sum/avg/min/max client-side over the fetched entries. Soft cap of 1 000 entries surfaces a "first 1000" warning; the SQL aggregate pushdown + `dashboardData(id)` batched resolver is the perf-pass deferred to Story 3.4 per `epics.md:790-794`.
- **`patchWidget` API client signature widened.** From `{ dataSourceId: string | null }` to `{ dataSourceId?: string | null; config?: Record<string, unknown> }` so the dialog can send only the keys that changed.
- **Bundle delta is essentially zero.** Initial chunk: 64.45 kB gzip vs Story 3.2 baseline 64.43 kB → +0.02 kB (the four widget body components live in the lazy `dashboard-*.js` chunk). NFR7 (≤ 250 kB) closed by 3.9× margin.
- **Pre-existing eslint findings stay deferred.** The 1 error + 2 warnings inherited from Story 2.5 (`_propertyName`, `useMemo` deps) are unchanged; 0 new findings introduced.
- **Backwards-compat with Story 3.2 rows on disk.** `WidgetLayoutEntry.config` uses `#[serde(default = "empty_object")]` so a 3.2 row without `config` deserialises with `{}`. Frontend `parseDashboardLayout` mirrors the coercion (drops the entry only on truly malformed shapes; missing/non-object `config` → `{}`). Tested in both `widget::tests::widget_layout_entry_deserializes_legacy_3_2_row_without_config` and `parseDashboardLayout` "coerces a missing config field to {}".

### File List

**Backend (Rust)**
- `shared/src/models/widget.rs` — added `config: serde_json::Value` field to `WidgetLayoutEntry` + `default_config_for(...)` + `default_geometry(...)` + 6 new tests (per-type geometry, per-type config, camelCase config, case preservation, object-not-null, legacy 3.2 compat); `default_for(...)` now seeds per-type geometry + config.
- `back/src/services/widget_service.rs` — extended `validate_new_widget` signature with `config: &serde_json::Value`; added per-type config rules + the lock-free `lookup_property` helper; `add_widget` / `patch_widget` thread `config` through; `patch_widget` re-validates the EFFECTIVE tuple. Added 11 new unit tests.
- `back/src/services/block_service.rs` — extended `validate_layout_value` with shape-only per-type config check; added 4 new tests; updated `validate_layout_accepts_well_formed_entries` and `validate_layout_rejects_duplicate_id` for the new field.
- `back/src/api/rest/blocks.rs` — extended `AddWidgetBody` + `PatchWidgetBody` with `config: Option<serde_json::Value>`; threaded through to the service layer.
- `back/src/error.rs` — added 4 new arms in `classify_validation` (`WIDGET_CONFIG_TEXT` / `_LIST` / `_METRICS` / `_CALENDAR`).
- `back/tests/blocks_test.rs` — added 6 new endpoint integration tests; updated 3 existing tests for the 5-arg `add_widget` signature.

**Frontend (TypeScript / React)**
- `front/src/lib/types.ts` — added `config: Record<string, unknown>` to `WidgetLayoutEntry`; `MetricsAggregate` union; extended `parseDashboardLayout` with config coercion; new `parseTextConfig` / `parseMetricsConfig` / `parseCalendarConfig` accessors.
- `front/src/lib/types.test.ts` — added 8 new cases (3 parser suites + 5 dashboard layout backwards-compat / coercion cases).
- `front/src/lib/api.ts` — widened `patchWidget` signature to `{ dataSourceId?, config? }`.
- `front/src/features/dashboard/WidgetFrame.tsx` — replaced `"Configured"` body stub with the 4-arm dispatcher; replaced hardcoded geometry with per-(w, h) span mapping; renamed kebab "Change source" → "Configure" (single umbrella entry).
- `front/src/features/dashboard/WidgetFrame.test.tsx` — added MemoryRouter + useBlockChangeSubscription + getBlockGql + listFilteredCollectionEntries mocks; updated existing tests for the new menu label; added 2 new cases (body dispatch + per-type geometry).
- `front/src/features/dashboard/WidgetConfigDialog.tsx` — extended with per-type panels (Text textarea + char counter; Metrics aggregate + property selects; Calendar dateProperty select; List source-only); fetches the picked source's schema via `getBlockGql`; saves only the changed keys.
- `front/src/features/dashboard/WidgetConfigDialog.test.tsx` — extended fixtures with `config`; added `getBlockGql` mock; added 7 new cases (text panel, text save, metrics panels + count-disabled, metrics save, calendar save, list source-only, omit-config-on-source-only-change).
- `front/src/features/dashboard/DashboardGrid.test.tsx` — added MemoryRouter + useBlockChangeSubscription + extra api mocks; extended fixtures with `config`; added 4 new cases (per-type span mapping for Metrics / Calendar / List + user-resized override).
- `front/src/features/dashboard/DashboardView.test.tsx` — added `listFilteredCollectionEntries` / `createEntry` / `getBlockGql` to the api mock; extended `makeEntry` fixture with `config`.
- `front/src/features/database/CalendarGrid.tsx` — additive `density?: 'standard' | 'compact'` prop wired to chip cap (3 vs 1) + cell padding (`p-1.5` vs `p-1`) + min-height (112 px vs 44 px).
- `front/src/features/dashboard/ListWidgetBody.tsx` (NEW) — top-20 entries + per-source subscription + integrated `<QuickAddInput>`; loading skeleton; inline error + Retry; soft-deleted-source empty state.
- `front/src/features/dashboard/ListWidgetBody.test.tsx` (NEW) — 9 cases.
- `front/src/features/dashboard/MetricsWidgetBody.tsx` (NEW) — client-side aggregate (count/sum/avg/min/max); fr-FR locale formatting; > 1 000 warning.
- `front/src/features/dashboard/MetricsWidgetBody.test.tsx` (NEW) — 8 cases.
- `front/src/features/dashboard/CalendarWidgetBody.tsx` (NEW) — date-axis heuristic (auto-pick / multi-Date inline picker); reuses `<CalendarGrid>` with `density="compact"`.
- `front/src/features/dashboard/CalendarWidgetBody.test.tsx` (NEW) — 9 cases.
- `front/src/features/dashboard/TextWidgetBody.tsx` (NEW) — minimal in-tree markdown renderer (paragraphs, headings, bold/italic, inline code, code blocks, lists, links with `javascript:` allowlist).
- `front/src/features/dashboard/TextWidgetBody.test.tsx` (NEW) — 5 cases.
- `front/src/features/dashboard/QuickAddInput.tsx` (NEW) — single-line entry creator; Enter commits, Escape clears, inline error.
- `front/src/features/dashboard/QuickAddInput.test.tsx` (NEW) — 3 cases.

**Documentation**
- `CLAUDE.md` — added "Story 3.3 addendum" after the 3.2 block.
- `_bmad-output/planning-artifacts/architecture.md` — added "Widget bodies (Story 3.3)" subsection.
- `_bmad-output/implementation-artifacts/deferred-work.md` — added 12-item "Deferred from: story-3-3" section.
- `_bmad-output/implementation-artifacts/3-3-widget-types-list-metrics-calendar.md` — story file (statuses, tasks marked, completion notes, File List).

### Change Log

- 2026-04-29 — Implementation complete; status moved from `in-progress` to `review`. Net delta: backend +25 tests (369 → 394, 2 ignored), frontend +59 tests (342 → 401), bundle delta near-zero (+0.02 kB on the eager initial chunk).
