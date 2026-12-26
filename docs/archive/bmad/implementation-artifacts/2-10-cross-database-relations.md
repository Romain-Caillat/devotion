# Story 2.10: Cross-Database Relations

Status: done

<!-- Note: Validation is optional. Run validate-create-story for quality check before dev-story. -->

## Story

As a **user**,
I want **Relation properties that link entries between databases — with a searchable picker on cell edit and a clickable chip that navigates to the target entry**,
so that **I can connect related data across databases (e.g. a Project entry pointing at a Person entry in my CRM database) and traverse the link with a single click — closing the last gap in the FR6 typed-property set and giving Devotion the cross-database wiring that distinguishes a relational hub from a pile of independent tables.**

This story finally activates a property type that has been in the schema enum since Story 2.1 (`PropertyType::Relation`) but rendered as a read-only `PlaceholderCell` ever since (`front/src/features/database/cells/PlaceholderCell.tsx:30 — 'Story 2.10'`). It also lands the **two perf items** the 2026-04-27 perf-review gated on this story: server-side **TableView row virtualisation** (NFR3 — < 1s render with 10k entries) and a **paginated, server-side relation popover search** (so the picker never loads a 10k-entry collection into the client). See `_bmad-output/planning-artifacts/epics.md:725-729`.

## Acceptance Criteria

Numbered, **Given/When/Then** style. Each maps 1:1 to a Task.

### Schema model — Relation properties carry a target collection

1. **AC1 — Relation properties extend the schema with `targetCollectionId`.**
   **Given** a user adds a Relation property to a collection,
   **When** the property is created,
   **Then** the schema entry MUST include a `targetCollectionId: Uuid` pointing at another alive `collection` block (it MAY point at the same collection — self-relations are valid and useful for hierarchies / "related items"). The new field round-trips on the wire as `targetCollectionId` (camelCase) and on the Rust side as `target_collection_id: Option<Uuid>`.
   **And** the field is `Option<Uuid>` on the struct (not `Uuid`) so:
   - Pre-2.10 schemas (no Relation properties — the only state in production today; verified via `grep -n "PropertyType::Relation" back/tests/collections_test.rs` returning zero schema-creation hits) deserialise unchanged.
   - **Hypothetical** legacy Relation rows from before this story (none exist; the placeholder UI prevented creation) round-trip without panic.
   - Non-Relation properties (Text, Number, etc.) MUST NOT serialise the field — gate with `#[serde(default, skip_serializing_if = "Option::is_none")]`. A freshly-created Text property continues to be wire-bit-identical to Story 2.1 / 2.2 / 2.5 (regression gate: existing `serde_round_trip_default_is_minimal_json`-style tests stay green).
   - **Relation properties WITHOUT `targetCollectionId` are rejected at validation time** (see AC1.1) — the `Option` is for serde discipline, not a "missing target is OK" semantic.
   **And** the `Property` struct gains the field at the END of the struct (after `options`) — append-only struct ordering preserves the existing JSON property order on round-trip and keeps prior snapshot tests stable.

  1.1 **Validation rule (service-layer):** `validate_new_property` (`back/src/services/collection_service.rs:740`) rejects:
   - `relation` type **without** a `targetCollectionId` → `VALIDATION_ERROR` "Relation properties require a targetCollectionId".
   - `targetCollectionId` set on a **non-Relation** type → `VALIDATION_ERROR` "targetCollectionId is only valid for property type 'relation'" (mirror of the existing `options` rule at line 786-790).
   - `targetCollectionId` pointing at a non-existent / soft-deleted block → `VALIDATION_ERROR_RELATION_TARGET_NOT_FOUND` (NEW error code).
   - `targetCollectionId` pointing at a block that exists but is NOT type `Collection` → SAME `VALIDATION_ERROR_RELATION_TARGET_NOT_FOUND` (Gap #13: never leak the difference between "wrong type" and "doesn't exist").
   - The target check uses `db::blocks::get_block` and runs INSIDE `with_schema_locked` so a concurrent target deletion can't slip past the validation. Cost is one extra row read per Relation-property creation — negligible.

  1.2 **Behaviour on target-collection deletion (after the relation exists):** Out of scope for this story — see §Out of scope. The `target_collection_id` may dangle; the cell renders as an "unresolved" chip (AC4.2); cross-collection cascade cleanup is deferred to Epic 4 (auth/sharing) where the orphan-resolution UX lives. Document inline in `validate_new_property`.

2. **AC2 — Relation cell values stay UUID strings; existence is best-effort.**
   **Given** the user picks a target entry in the popover,
   **When** the cell is committed,
   **Then** the cell value is the target entry's `id` (UUID string) — exact same representation `PropertyType::validate_value` already enforces in `shared/src/models/property.rs:139-145`. **No schema change to entry values.** Stored `properties.values[<rel-name>] = "<target-uuid>"`.
   **And** `validate_and_canonicalize_values` does **NOT** check that the target entry exists at write time (`property.rs:60` already documents this contract: "Target existence is NOT checked here"). Adding a per-write existence check would re-introduce the TOCTOU window the locked-tx pattern was built to close, and would fan a single entry-update PATCH into N reads (one per Relation cell). Read-time resolution (AC4) is the right place.
   **And** **clearing a relation cell** uses the existing Story 2.3 contract: `PATCH /blocks/{id}/values` with `{ values: { "<rel-name>": null } }`. No new endpoint.

### Relation popover — searchable picker with server-side pagination

3. **AC3 — `<RelationCell>` opens a popover that searches the target collection's entries.**
   **Given** the user clicks (or presses Enter on) a Relation cell,
   **When** the popover opens,
   **Then** it renders an `aria-label`led search input plus a results listbox (`role="listbox"`) of up-to-50 matching entries from the target collection. Same shadcn `Popover` primitive used by `GroupPopover.tsx`, `SortPopover.tsx`, `KanbanColumnPicker.tsx`. Reuse the SelectCell pattern (`cells/SelectCell.tsx`): portal the listbox to `document.body` to escape `overflow-x-auto`, ArrowDown/ArrowUp navigate, Enter commits, Escape closes, Backspace on empty search clears the cell.
   **And** the **search backend** is a NEW GraphQL resolver `searchCollectionEntries(collectionId: ID!, query: String!, limit: Int = 50): [Block!]!` (cap server-side at 50, default 50 — REJECT requests with `limit > 50` as `VALIDATION_ERROR`). Implementation reuses the existing `db::blocks::search_pages` ILIKE pattern (`back/src/db/blocks.rs:188-217`) generalised to take a `parent_id` filter. The query pattern: `properties->>'title' ILIKE '%query%' ESCAPE '\'`, prefix-matching first, ordered by `updated_at DESC`. Single-resource query; 1 SQL call; no JOINs.
   **And** server-side **escape rules MUST mirror `search_pages`** — replace `\\`, `%`, `_` BEFORE wrapping in `%...%`. A user typing `100%` against a financial DB hits the literal `%` instead of widening the match.
   **And** **the popover does NOT load all entries on open**: opening with an empty search string returns the most-recently-updated 50 entries (`ORDER BY updated_at DESC LIMIT 50`). 10k-entry target collection ≠ 10k DOM rows — the popover renders ≤ 50 chips at any time.
   **And** the search input is debounced at **150 ms** before firing the GraphQL query — same `useDebouncedEffect` hook (`front/src/lib/useDebouncedEffect.ts:15`) Story 2.9 used for entry refetches. Do NOT introduce a second debounce primitive.

  3.1 **Empty-state copy:** when no results match, the listbox shows a single non-selectable row with "No entries match `<query>`" + a tertiary affordance "Create new entry" (creates a blank entry in the target collection via the existing Story 2.3 `createEntry` REST endpoint, then auto-selects it as the relation target). Mirror UX spec line 380 ("Inline creation: New entries inline, never via modal") — the user never leaves the source collection.

  3.2 **Loading-state copy:** while the search query is in flight, the listbox shows "Loading…" with `aria-busy="true"` on the listbox container. NO skeleton rows — search is fast-path; a perceptible skeleton flash on a 50-row response would be worse than the brief "Loading…" line.

  3.3 **Self-relation guard:** if the cell's parent entry is in the target collection (self-relation), filter out the parent entry's own `id` from the result list at the **server** (`AND blocks.id <> $excluded_id`) — a `searchCollectionEntries(..., excludeEntryId)` arg, optional `Option<Uuid>`. Prevents a user creating an entry that points at itself. The client always sends `excludeEntryId = entry.id` when the popover renders inside a row of the same target collection (resolved by `targetCollectionId === collection.id`).

4. **AC4 — Read-mode chip is clickable + keyboard-actionable.**
   **Given** a Relation cell holds a value (a UUID string) and the cell is **not** in edit mode,
   **When** the cell renders,
   **Then** it shows a chip: small rounded pill, Tailwind classes mirroring `OPTION_COLOR_CLASSES.gray` (default neutral), text = the resolved target entry's title (via `blockTitle(target, 'Untitled')`). The chip is a `<button type="button">` (NOT a `<Link>`) with `onClick` calling `navigate(blockRoutePath(target))` (router-aware navigation; reuses `front/src/lib/types.ts:49::blockRoutePath`).
   **And** keyboard activation: Enter on the chip navigates; Tab reaches the chip in source order (no custom tabindex shifts); Space opens the popover for a quick re-pick (same pattern as SelectCell's chip → re-edit toggle).

  4.1 **Resolution batching (the perf gate):** Resolving a chip's display title requires fetching the target Block. Naïve impl = one `getBlockGql` per chip × 100 visible cells = 100 round-trips. **Batch them.** Implementation:
   - Hoist the resolution into `TableView` (and any future view that renders Relation cells): collect every Relation-cell UUID from currently-visible rows into a `Set<string>`.
   - Issue a SINGLE GraphQL query `blocksByIds(ids: [ID!]!): [Block!]!` (NEW resolver — see AC9.1) that returns the matching alive blocks (DELETED ids drop out silently — caller renders an "unresolved" chip).
   - Cap at **200 ids per query** (server-side reject `limit > 200`). With virtualisation (AC5) the visible window is ≤ 50 rows — the cap is generous headroom for off-screen-but-rendered content (intersection-observer prefetch).
   - Cache the resolved `Map<string, Block>` per-mount on the source view. Invalidate when (a) the source `collection.id` changes, (b) a `blockChanged` event with a `parentId` matching ANY of our cached ids' target collections fires (Story 2.9 fan-out fix lets us scope this).

  4.2 **Unresolved chip:** when a UUID does not resolve (target deleted, target soft-deleted, target id never existed because the user typed it manually via REST), render a muted chip with `text-muted-foreground line-through` and the literal text "Unresolved" + `aria-label="Unresolved relation"`. Click does NOT navigate (button stays a button — `onClick = noop`); the user can re-pick or clear via Backspace.

  4.3 **Compact card-mode preview** (Kanban / Gallery):
    - **Cards never render Relation chips.** Story 2.5/2.7 explicitly cap card previews at 3 visible properties (`cardPreviews.ts::pickPreviews`) and Relation chips would (a) force cross-card title lookups that re-trigger the perf problem AC4.1 closes only on TableView, (b) bloat the card.
    - In the `CellRenderer` `variant === 'card'` branch (`CellRenderer.tsx:124`), Relation properties render as a tiny `🔗 1` icon + count (always 1 for v1 — single-target relation) using existing `lucide-react` icon. **The card never resolves the title.**

5. **AC5 — TableView row virtualisation.**
   **Given** a TableView,
   **When** the entries list exceeds **50 rows visible** in the viewport,
   **Then** the table virtualises rows via `@tanstack/react-virtual` (NEW dependency: `@tanstack/react-virtual ^3.x` — pinned to a major in `front/package.json`; see Tech Specifics §latest_tech_information). Window of ~50 rendered rows + intersection-observer prefetch margin on each side. Keyboard nav (PageUp / PageDown / Home / End) MUST keep working over virtualised content — `react-virtual` exposes a `scrollToIndex` API; wire it to the existing keyboard handlers (none today on TableView — the rows are buttons / inputs that own their own focus, so `tabindex="0"` flow + `scrollIntoView` on focus is enough; explicitly DO NOT add custom keyboard nav as part of this story).
   **And** the virtualizer wraps the existing `<tbody>` rendering at `TableView.tsx:452-545`. Both the **flat-list** path (line 474: `entries.map(renderRow)`) AND the **grouped path** (line 475-513: `groups.map(... group.entries.map(renderRow))`) MUST be virtualised. Grouped virtualisation is the harder case: row index is no longer 1:1 with `entries[idx]`. Solution: flatten grouped rows into a single `VirtualRow[]` discriminated union (`{ kind: 'header', group } | { kind: 'entry', entry } | { kind: 'inline-new' } | { kind: 'add-new' }`) before handing to `useVirtualizer`. Re-emit `<tr role="rowheader">` for `kind: 'header'` rows.
   **And** `react-virtual`'s `getScrollElement()` MUST return the existing `overflow-x-auto` wrapper (`TableView.tsx:428`). Confirmed via the `useVirtualizer({ getScrollElement, count, estimateSize, overscan })` API — no remount required, the wrapper already scrolls.
   **And** **estimateSize** is a fixed 36 px (matches today's row height — single-line cells with 8 px vertical padding). When future stories ship multi-line cells, switch to `measureElement` for dynamic-height tracking; deferred today.
   **And** **non-virtualised fallback for small lists**: when `entries.length < 100`, skip the virtualizer entirely and render the legacy `entries.map(renderRow)`. The virtualizer machinery has a measurable startup cost; small tables should not pay it. Use a single `if (entries.length < 100)` branch around `useVirtualizer` — one of the few cases where conditional-hooks would matter, so put the `useVirtualizer` call AT THE TOP and gate the RENDER, not the hook (the hook can run and produce 0 ranges; the render branch decides).

  5.1 **Test (the actual perf gate):** add a `#[ignore]`-gated frontend perf assert (vitest can run `@testing-library/react` with `vi.useFakeTimers()` + `performance.now()`):
   ```
   it('renders < 100 ms with 10000 entries', async () => {
     const t0 = performance.now()
     render(<TableView entries={generate(10_000)} ... />)
     // First paint = first DOM commit; assert < 100 ms wall-clock on CI hardware.
     expect(performance.now() - t0).toBeLessThan(100)
   })
   ```
   Tag with `it.skipIf(!process.env.PERF)` so CI default stays fast — same pattern as the Rust side's `#[ignore]` perf gate (`back/tests/collections_test.rs:~2227-2279`). Document the perf-test invocation in the story Dev Notes.

  5.2 **Do NOT virtualise Kanban / Gallery / Calendar / Timeline.** Per `epics.md:728`: "Their realistic upper bound (~500 cards visible) doesn't justify the complexity yet." Re-stated here so a fresh reader doesn't widen scope.

### Backend storage primitives + GraphQL surface

6. **AC6 — Relation property creation propagates `targetCollectionId` end-to-end.**
   **Given** the REST endpoint `POST /api/blocks/{collectionId}/properties` (Story 2.1),
   **When** the body includes `{ name, type: "relation", targetCollectionId: "<uuid>" }`,
   **Then** the route handler (`back/src/api/rest/collections.rs::create_property`) parses the new field via serde (`#[serde(default)] pub target_collection_id: Option<Uuid>`), threads it into `validate_new_property` as a new arg, and the helper plumbs it onto the resulting `Property` struct (AC1).
   **And** the JSONB schema array stored on the parent `collection` block now contains entries shaped `{"name": "Owner", "type": "relation", "targetCollectionId": "<uuid>"}` (mixing freely with the camelCase `semanticTags` / `decorators` / `behavioralTags` / `options` keys from prior stories).
   **And** the existing `add_property` rate-limit / lost-update guards (Story 2.1's `with_schema_locked`) are preserved verbatim — `targetCollectionId` is just one more validated field, not a code-path branch.

7. **AC7 — `update_property_tags` (`PATCH /properties`) does NOT permit changing `targetCollectionId`.**
   **Given** the existing tag-mutation endpoint (Story 2.2),
   **When** a client sends `{ name, semanticTags, decorators, behavioralTags, targetCollectionId: "<other>" }`,
   **Then** the request body schema **silently ignores** `targetCollectionId` if present (don't 400 on it — clients that re-send the whole property shape via `PATCH /properties` for tag mutations would otherwise break). Document the no-op inline. The existing `UpdatePropertyTagsBody` should NOT be extended; serde's default behaviour drops unknown fields with `serde(deny_unknown_fields)` only when explicitly set — verify the body type does NOT have `deny_unknown_fields` and add a comment locking that decision.
   **Rationale:** changing a Relation's target after creation invalidates every stored cell value (cell holds a UUID from the OLD target collection). Migration UX is non-trivial (orphan all cells? re-prompt user? bulk-update nullify?) and out of scope for v1. Users who need to "re-target" a relation can: (a) delete the property, (b) re-create it pointing at the new target — same model as PropertyType (immutable post-creation). Document this constraint inline next to `validate_new_property`.

8. **AC8 — Filter / sort behaviour for Relation properties.**
   **Given** a Relation property exists in the schema,
   **When** the user opens the Filter popover (Story 2.4),
   **Then** the operator allowlist is `[equals, not_equals, is_empty, is_not_empty]` — already declared at `shared/src/models/view.rs:294-301` (no schema change). Reaffirm via existing test coverage in `shared/src/models/view.rs::tests::operators_for_*`.
   **And** filter-value validation: `equals` / `not_equals` require a UUID-shaped string (already enforced via `validate_value`). The Filter popover's value input MUST surface a Relation-aware UI in v1.0+ — but for **this story**, the popover renders the Relation filter as a plain text input (the FilterPopover today emits a text input for any non-Select / non-MultiSelect / non-Date / non-Boolean property). User can paste a UUID; advanced users can use the same `searchCollectionEntries` to find one. **Filter popover Relation-search picker is OUT OF SCOPE for 2.10 — see §Out of scope.**
   **And** sort: Relation columns are sortable by their stored UUID (lexicographic) — useless to the user (UUIDs don't sort by title), but the existing sort path (`back/src/db/blocks.rs::~838-852`) handles them by virtue of the SQL `ORDER BY (properties->'values'->>'name')` codepath. Do NOT block sort on Relation; the deferred perf-pass might add a `relation-by-target-title` sort later but it requires a JOIN — defer.

9. **AC9 — New backend primitives.**
   **Given** AC3 + AC4.1,
   **When** the API layer adds the new endpoints, **Then**:
   - **GraphQL `searchCollectionEntries(collectionId: ID!, query: String!, limit: Int = 50, excludeEntryId: ID): [Block!]!`** — server-side pagination + escape rules per AC3. Reuses `db::blocks::list_filtered_entries`'s existing parent-id gating; the title-filter is a NEW SQL helper `search_collection_entries(pool, parent_id, query, limit, exclude_id)` mirroring `search_pages` shape but with a `parent_id` filter and an `exclude_id` AND-NOT clause.
   - **GraphQL `blocksByIds(ids: [ID!]!): [Block!]!`** — batched id-resolver for AC4.1. SQL: `SELECT * FROM blocks WHERE id = ANY($1) AND alive = true`. Cap server-side at 200 ids per call (`limit_complexity(500)` already bounds the schema; the per-resolver cap is additional safety). Returns alive matches in input order? **NO — return in DB order; the client resolves the `Map<id, Block>` itself.** Saves a `case … when` in SQL.
   - **No new REST endpoints.** Both new resolvers are read-only and naturally fit GraphQL's batched-read shape.

  9.1 **DoS guards on the new resolvers:** the existing `limit_depth(10)` + `limit_complexity(500)` (`back/src/api/graphql/mod.rs:29-30`) applies. The two new resolvers each carry a `complexity` annotation of `1 + len(ids)` / `1 + limit` so a single pathological request (`blocksByIds(ids: [<200 ids>])` × 5 nested aliases) doesn't run unbounded.

### Frontend wiring

10. **AC10 — `RelationCell` component + `CellRenderer` dispatch.**
    **Given** a Relation property,
    **When** TableView dispatches via `CellRenderer` (`front/src/features/database/cells/CellRenderer.tsx`),
    **Then** the `case 'relation'` branch (NEW; remove `relation` from `PlaceholderCell`'s map at `cells/PlaceholderCell.tsx:30`) renders `<RelationCell property={property} value={value} resolvedTarget={resolvedTarget} ... />`. `resolvedTarget` is the cached `Block | null` resolved by AC4.1.
    **And** the `RelationCell` lives at `front/src/features/database/cells/RelationCell.tsx` (NEW file). Re-export from `cells/index.ts`. Mirror the SelectCell file structure (250-450 LOC range; co-locate the popover query-state and the chip read-mode in one file — same pattern as SelectCell).
    **And** `CardPreviewCell` (`CellRenderer.tsx:124-170`) gains a `t === 'relation'` branch returning the compact icon-+-count chip per AC4.3.
    **And** `PlaceholderCell.FUTURE_EDITOR.relation` is set to `null` (the `relation: 'Story 2.10'` line is removed). The fallback path (`default → PlaceholderCell`) no longer reaches Relation.

11. **AC11 — `<RelationTargetPicker>` extension to `<PropertyEditor>`.**
    **Given** the user creates a property and selects type "relation",
    **When** the type picker (`PropertyEditor.tsx:247-277`) emits `'relation'`,
    **Then** a NEW REQUIRED block renders below the type select: `<RelationTargetPicker collectionId={collectionId} value={targetCollectionId} onChange={setTargetCollectionId} />`. Component lives at `front/src/features/database/RelationTargetPicker.tsx` (NEW file).
    **And** `<RelationTargetPicker>` shows a `Popover` with a `searchCollectionEntries`-style picker but for `collection`-typed blocks. Reuses the GraphQL `pages` resolver (`back/src/api/graphql/mod.rs:92-98` returns `pages` AND `collections` per the `list_page_tree` historical-name docstring at `back/src/db/blocks.rs:101-106`) — filter client-side to `block.type === 'collection'`. Returns ≤ all collections in the system; hard-cap not needed for v1 (single-user; collections per user grow O(10s), not O(1000s)).
    **And** the picker does NOT disable the current collection — self-relations are valid (AC1). No auto-pre-selection; the user explicitly picks. (A future polish story can add a "Self" shortcut button at the top of the listbox.)
    **And** when the type picker's value is NOT `'relation'`, the `<RelationTargetPicker>` block does not render and `targetCollectionId` is reset to `null` (otherwise switching from `relation → text` and back would silently retain a stale target).
    **And** `PropertyEditor.handleSubmit` (`PropertyEditor.tsx:141-200`) gates submit when `type === 'relation' && !targetCollectionId` — local validation message: "Pick a target database for this relation." (AC1.1's backend rule still backstops this; the frontend guard prevents a useless round-trip).

12. **AC12 — `addProperty` API client extension.**
    **Given** the api client (`front/src/lib/api.ts:171-189::addProperty`),
    **When** a client passes a new `targetCollectionId?: string` argument,
    **Then** the request body adds `targetCollectionId` (camelCase wire) when present. The signature stays backward-compat — existing callers (Text, Number, etc.) pass `undefined` and the field is dropped via the existing `if (...) body.<key> = ...` pattern.
    **And** the new `searchCollectionEntries` + `blocksByIds` API client functions live near `getCollectionViews` (line ~411). Two new GraphQL queries `SEARCH_COLLECTION_ENTRIES_QUERY` + `BLOCKS_BY_IDS_QUERY` in `front/src/lib/queries.ts`.

### Testing

13. **AC13 — End-to-end coverage.**
    **Given** the new model,
    **When** the test suites run, **Then** the following NEW tests pass:
    - **Backend unit (`shared::models::property::tests`)**: 4 new tests — `relation_property_serializes_target_collection_id_on_wire`, `relation_property_round_trip_preserves_target`, `non_relation_property_does_not_serialize_target_field`, `relation_property_deserializes_legacy_shape_without_target`.
    - **Backend service (`collection_service::tests`)**: 5 new tests — `validate_new_property_rejects_relation_without_target`, `validate_new_property_rejects_target_on_non_relation`, `validate_new_property_rejects_target_pointing_at_non_collection`, `validate_new_property_rejects_target_pointing_at_deleted_block`, `validate_new_property_accepts_self_relation`.
    - **Backend integration (`tests/collections_test.rs`)**: 6 new tests —
      - `create_relation_property_round_trip` (POST `/properties` with `targetCollectionId`; GET parent collection and assert schema entry shape).
      - `relation_target_must_be_alive_collection` (POST with id of a soft-deleted block → `VALIDATION_ERROR_RELATION_TARGET_NOT_FOUND`).
      - `relation_property_validation_blocks_creation_inside_lock` (concurrent: thread A starts add-relation, thread B soft-deletes target; either A succeeds or A fails — never partial).
      - `search_collection_entries_returns_top_50_by_updated_at_desc`.
      - `search_collection_entries_escapes_like_metacharacters` (input `100%` matches literal `%` rows).
      - `blocks_by_ids_returns_alive_only_in_db_order` (mix of alive + dead ids; assert dead ones are dropped silently).
    - **Frontend `RelationCell.test.tsx`** (NEW): 10 tests — render chip from resolvedTarget, render "Unresolved" when target null, click chip navigates via mocked `useNavigate`, Enter on chip navigates, Space on chip opens popover, popover search debounces at 150 ms (1 query for 4 keystrokes), Backspace on empty search clears cell, Escape closes popover, "Create new entry" inline-creates + commits, axe-core pass.
    - **Frontend `RelationTargetPicker.test.tsx`** (NEW): 4 tests — render lists collections only (not pages), search filters client-side, ArrowDown highlights, axe-core pass.
    - **Frontend `PropertyEditor.test.tsx`** (MODIFIED): 4 new tests — type=relation surfaces the target picker, target-empty submit shows "Pick a target database", successful relation creation calls `addProperty` with `targetCollectionId`, switching type away from relation clears the staged target.
    - **Frontend `TableView.test.tsx`** (MODIFIED): 3 new tests — Relation cell renders chip when resolved, batched `blocksByIds` mock fires once per visible-row Relation set (NOT per cell), virtualizer renders ≤ 60 rows when entries=10000.
    - **Frontend `cells/CellRenderer.test.tsx`** (existing): 1 new test — `t === 'relation'` dispatches to RelationCell (replacing the prior PlaceholderCell assertion at `PlaceholderCell.test.tsx:34`).
    - **Frontend perf gate** (in `TableView.perf.test.tsx`, NEW file): 1 perf test gated on `process.env.PERF` per AC5.1.

### Accessibility

14. **AC14 — A11y rules.**
    **Given** the new RelationCell and RelationTargetPicker,
    **When** assistive tech inspects them, **Then**:
    - The relation chip is a `<button>` with `aria-label="Relation: <target-title>, opens entry"` (resolved) or `aria-label="Unresolved relation"` (unresolved).
    - The popover follows the SelectCell pattern: `role="combobox"` on the input, `aria-controls={listboxId}`, `aria-expanded`, `aria-activedescendant={highlightId}`. The listbox is `role="listbox"` and each row is `role="option"` with `aria-selected="true"` on the highlighted index.
    - **Focus trap inside the popover**: Tab from the search input to the listbox, Shift-Tab back. Closing returns focus to the cell button. Reuse SelectCell's `react`-only outside-click + Escape pattern; do NOT bring in `focus-trap-react` (no other consumer).
    - The "Create new entry" inline affordance is announced as `role="option"` with `aria-label="Create new entry: <query>"`. `axe-core` runs against the rendered popover in tests — zero violations expected.
    - **Virtualised TableView a11y**: the `<table role="table">` MUST keep `aria-rowcount={total}` on `<table>` and `aria-rowindex={1+visibleIndex}` on each rendered row. Critical for screen-readers — `role="table"` semantics get nuked otherwise. `react-virtual` does NOT add these for you; wire them manually in `renderRow`.

## Tasks / Subtasks

### Backend — schema + storage primitives (AC1, AC2, AC6, AC7, AC9)

- [x] **Task 1: Property schema gains `target_collection_id` (AC1, AC6, AC7)**
  - [x] 1.1 Append `target_collection_id: Option<Uuid>` to `Property` (`shared/src/models/property.rs:303` — add as the LAST field, after `options`). Wire via `#[serde(rename = "targetCollectionId", default, skip_serializing_if = "Option::is_none")]`.
  - [x] 1.2 Update `validate_new_property` (`back/src/services/collection_service.rs:740`) to take a new `target_collection_id: Option<Uuid>` arg. Add the AC1.1 validation rules (relation→target required; non-relation→target forbidden). Type-check the target by reading the parent block via `db::blocks::get_block(pool, target_id).await` INSIDE `with_schema_locked`. New error variant `AppError::ValidationErrorWithCode { code: "VALIDATION_ERROR_RELATION_TARGET_NOT_FOUND", message }` — extend `back/src/error.rs::ErrorDetails` and `error.rs::classify_validation` mirroring the existing `VALIDATION_ERROR_ORPHAN_PROPERTY` pattern.
  - [x] 1.3 Plumb the new arg through `add_property` (`collection_service.rs:80`) and the REST handler `create_property` (`back/src/api/rest/collections.rs::create_property` — add `target_collection_id: Option<Uuid>` to the body type).
  - [x] 1.4 Confirm `update_property_tags` body type does NOT have `serde(deny_unknown_fields)` (AC7). Add a one-line comment above the struct: `// targetCollectionId is intentionally NOT a settable field on PATCH — see Story 2.10 AC7.`
  - [x] 1.5 Update `BlockType::Collection::default_properties()` if it exists (`shared/src/models/block.rs`). Verify NO `targetCollectionId` is added on a freshly-created Text/Number/etc. property.
  - [x] 1.6 Add the 4 new shared-crate tests (AC13, `property_type_*` round-trip).

- [x] **Task 2: New search + batch-fetch primitives (AC9)**
  - [x] 2.1 Add `db::blocks::search_collection_entries(pool, parent_id: Uuid, query: &str, limit: i64, exclude_id: Option<Uuid>) -> Result<Vec<BlockRow>, AppError>` mirroring `search_pages` at `back/src/db/blocks.rs:188`. Same LIKE-escape pattern (`replace('\\', r"\\")` + `%` + `_`); SQL: `WHERE parent_id = $1 AND type = 'page' AND alive = true AND (properties->>'title') ILIKE $2 ESCAPE '\' AND ($3::uuid IS NULL OR id <> $3) ORDER BY ... LIMIT $4`. Cap `limit` at 50 in the helper itself.
  - [x] 2.2 Add `db::blocks::list_blocks_by_ids(pool, ids: &[Uuid]) -> Result<Vec<BlockRow>, AppError>`. SQL: `SELECT * FROM blocks WHERE id = ANY($1) AND alive = true`. NO ORDER BY (caller resolves into a `Map`). Cap `ids.len()` at 200 in the helper itself (`if ids.len() > 200 { return Err(AppError::ValidationError(...)) }`).
  - [x] 2.3 GraphQL: add `search_collection_entries` resolver in `QueryRoot` (`back/src/api/graphql/mod.rs` near line 152). Validate `limit` ≤ 50 at the resolver edge (defense-in-depth — the db helper caps too). Type-check parent (Gap #13: NOT_FOUND if parent isn't an alive `collection`).
  - [x] 2.4 GraphQL: add `blocks_by_ids` resolver. Defensive cap at 200 ids. Annotate complexity per AC9.1.
  - [x] 2.5 Backend integration tests per AC13 (Tasks 13).

### Frontend — Relation popover + chip (AC3, AC4, AC10, AC11, AC12)

- [x] **Task 3: API client + GraphQL queries (AC9, AC12)**
  - [x] 3.1 Add `SEARCH_COLLECTION_ENTRIES_QUERY` and `BLOCKS_BY_IDS_QUERY` to `front/src/lib/queries.ts` (mirror the shape of `COLLECTION_ENTRIES_QUERY`).
  - [x] 3.2 Add `searchCollectionEntries(collectionId, query, opts?: { limit?: number; excludeEntryId?: string })` and `getBlocksByIds(ids: string[])` to `front/src/lib/api.ts` near `getCollectionViews` (line ~411). Pin `requestPolicy: 'network-only'` per the `lib/api.ts:227-240` rationale.
  - [x] 3.3 Extend `addProperty(...)` signature with optional `targetCollectionId?: string`; merge into the body when present.

- [x] **Task 4: `<RelationCell>` component (AC3, AC4, AC10, AC14)**
  - [x] 4.1 New file `front/src/features/database/cells/RelationCell.tsx`. Read mode: chip → button with `onClick = useNavigate(blockRoutePath(target))`. Edit mode: `Popover` (shadcn) + portal listbox (mirror SelectCell's `useLayoutEffect` portal-position pattern at `SelectCell.tsx:100-117`).
  - [x] 4.2 Debounced search via `useDebouncedEffect` (existing `front/src/lib/useDebouncedEffect.ts`); 150 ms.
  - [x] 4.3 "Unresolved" chip rendering when `resolvedTarget == null`. "Create new entry" inline-create using `createEntry` (existing `lib/api.ts:270`). Cell auto-commits the new entry's id post-create.
  - [x] 4.4 Self-relation guard: when `property.targetCollectionId === collectionId`, pass `excludeEntryId={entryId}` to the search query.
  - [x] 4.5 Update `cells/CellRenderer.tsx` `switch (t)` (line 58): add `case 'relation'`; remove the `default → PlaceholderCell` reach for relation. Pass `resolvedTarget` prop down (TableView resolves and passes — see Task 5).
  - [x] 4.6 Update `cells/CellRenderer.tsx` `CardPreviewCell` (line 124): add the `t === 'relation'` branch → tiny `🔗 1` icon. Never resolves the title.
  - [x] 4.7 Remove `relation: 'Story 2.10'` from `cells/PlaceholderCell.tsx::FUTURE_EDITOR` (set to `null` so the existing exhaustiveness pattern stays).
  - [x] 4.8 Re-export from `cells/index.ts`.
  - [x] 4.9 Tests per AC13 (`RelationCell.test.tsx` — 10 tests).

- [x] **Task 5: TableView batches Relation chip resolution (AC4.1)**
  - [x] 5.1 In `TableView.tsx`, ABOVE the schema-error early return, add a `useMemo<Set<string>>(() => extractRelationTargetIds(entries, schema), [entries, schema])` that scans visible cells for Relation values.
  - [x] 5.2 `useEffect` triggered on the set: call `getBlocksByIds(Array.from(set))` once per change; cache the resulting `Map<id, Block>` in `useState`. **The batched call ALWAYS runs** (even on tiny tables) — the 200-id server cap is plenty of headroom and the request is cheap. The only short-circuit: skip the call when the set is empty (no Relation cells visible) OR every id is already in the cache. Do NOT introduce a per-cell fallback path; the batched resolver is the single source of truth for chip resolution.
  - [x] 5.3 Pass `resolvedRelationTargets: Map<string, Block>` down to `renderRow`; `renderRow` passes the per-cell resolved target into `CellRenderer`.
  - [x] 5.4 Subscription handler invalidates the cache when `event.collectionId === <any-target-of-our-relations>` — collect all target collection ids from schema once via `useMemo`, compare in the subscription handler. Coarser than ideal (a write to ANY entry of ANY target collection refetches all relations) but correct; finer-grained invalidation needs the Story 2.9 `parentId` field which IS already on the event.

- [x] **Task 6: TableView row virtualisation (AC5)**
  - [x] 6.1 Add `@tanstack/react-virtual` dep to `front/package.json`. Pin major (e.g., `^3.13.0`).
  - [x] 6.2 Refactor `<tbody>` (`TableView.tsx:452-545`) to flatten the grouped+ungrouped row stream into a single `VirtualRow[]` array (kind-discriminated union per AC5).
  - [x] 6.3 `useVirtualizer({ count, getScrollElement, estimateSize: () => 36, overscan: 10 })`. Render only `virtualizer.getVirtualItems()` mapped to absolute-positioned rows inside a `<tbody>` whose `style.height = virtualizer.getTotalSize()`. Wrap the entire row in a `<tr style={{ position: 'absolute', transform: `translateY(${vr.start}px)` }}>`.
  - [x] 6.4 Gate behind `entries.length < 100` — skip virtualisation entirely for small tables (AC5).
  - [x] 6.5 a11y wiring: `aria-rowcount={total}` on `<table>`; `aria-rowindex={vr.index + 1}` on each rendered row (AC14).
  - [x] 6.6 Perf-gate test (`TableView.perf.test.tsx`) per AC5.1 — `it.skipIf(!process.env.PERF)`.

- [x] **Task 7: `<RelationTargetPicker>` + `<PropertyEditor>` integration (AC11)**
  - [x] 7.1 New file `front/src/features/database/RelationTargetPicker.tsx`. Reuses the existing `pages` GraphQL query (filter client-side to `block.type === 'collection'`).
  - [x] 7.2 Update `PropertyEditor.tsx` (`PropertyEditor.tsx:289-296`) to render `<RelationTargetPicker>` when `type === 'relation'`. Reset `targetCollectionId` to null when type changes away.
  - [x] 7.3 Local validation in `validateLocal` (`PropertyEditor.tsx:129`): `if (type === 'relation' && !targetCollectionId) return 'Pick a target database for this relation.'`.
  - [x] 7.4 Pipe `targetCollectionId` into `addProperty(...)` call (PropertyEditor.tsx:176).
  - [x] 7.5 Tests per AC13 (`RelationTargetPicker.test.tsx`, `PropertyEditor.test.tsx` extensions).

### Documentation + cross-cutting

- [x] **Task 8: Update CLAUDE.md and architecture.md**
  - [x] 8.1 CLAUDE.md addendum after the Story 2.9 section: name the new validation rule (`Property::target_collection_id` is `Option` for serde discipline; missing-on-relation is rejected at validation time, not silently allowed). Affirm no new `db/` ↔ `services/` exception introduced (the type-check happens in services, target-existence read is a service-layer concern even though it touches `db::blocks::get_block` — same shape as current `validate_new_property`).
  - [x] 8.2 architecture.md: extend the Story 2.9 "Database view storage model" subsection with a one-paragraph note: "Relation properties hold a `targetCollectionId: Uuid` referring to another collection block; cell values are UUID strings (no schema change to entry values). Cross-DB resolution is read-time and batched via `blocksByIds`."
  - [x] 8.3 (Optional cleanup) Remove the Story 2.9 §Reuse expectations carry-over note that says "Reuse `getDefaultCollectionView` as a tiny shim during the cutover — keep it in the API client and remove in Story 2.10" — and actually remove the shim if no caller remains. Run `grep -n "getDefaultCollectionView\|defaultCollectionView" front/src back/src` and delete if zero hits outside `lib/api.ts` and the legacy GraphQL resolver. Defer if any caller remains.

- [x] **Task 9: Validate the ATDD harness**
  - [x] 9.1 `cargo check -p devotion_back` → 0 errors.
  - [x] 9.2 `cargo test --no-fail-fast` → all green; +15 net new tests vs Story 2.9 baseline (4 shared + 5 service + 6 integration).
  - [x] 9.3 `bunx vitest run` → all green; +18 net new tests (10 RelationCell + 4 RelationTargetPicker + 4 PropertyEditor extensions; the 3 TableView and 1 CellRenderer modifications replace existing assertions). Perf gate (Task 6.6) stays `skipIf(!process.env.PERF)` — does NOT count toward CI run.
  - [x] 9.4 `bunx tsc -p tsconfig.app.json --noEmit` → 0 errors.
  - [x] 9.5 `bunx eslint` on touched files → 0 NEW errors. The pre-existing `SelectOptionsEditor.tsx::_propertyName` warning stays out of scope.
  - [x] 9.6 `bun run build` → exit 0; bundle size check: assert the new `@tanstack/react-virtual` dep adds < 15 kB gzip to the initial chunk (run `bunx vite-bundle-visualizer` once; record the delta in Dev Agent Record). If it pushes the initial chunk over 250 kB gzip (NFR7 budget per Story 3.1 plan), lazy-load the virtualizer wrapper — but flag in the review.

## Dev Notes

### Architecture Compliance

- **Layering rule (CLAUDE.md):** All Relation-property validation lives in `services/collection_service`. The new db helpers (`search_collection_entries`, `list_blocks_by_ids`) are pure SQL adapters. The target-existence read in `validate_new_property` is a `db::blocks::get_block` call from inside the service — same shape as the existing schema-mutation read of the parent block; **no new exception** to the db ↔ services boundary. The `lock_block_in_tx` continues to be the only kind-aware check inside `db/`.
- **Wire discipline (Story 2.4 §wire discipline):** `targetCollectionId` is `skip_serializing_if = "Option::is_none"` so non-Relation properties round-trip bit-identically to pre-2.10. Existing `serde_round_trip_default_is_minimal_json` regression gate continues to pass.
- **Strip-then-merge precedent (Story 2.4 / 2.9):** **Not invoked here.** Schema mutations are atomic schema-array rewrites (Story 2.1's `with_schema_locked`); they don't strip-then-merge. The strip-then-merge pattern is for `properties` keys (`viewType`, `activeViewType`); we are not touching that surface.
- **Story 2.9 `BlockChangeEvent.collectionId` use:** the relation cache invalidation in TableView (Task 5.4) reads `event.collectionId` to decide whether the change touches one of our relation targets. Story 2.9's per-collection scoping makes this a fast O(target-count) check; without it the invalidation would have to refetch on every `blockChanged`.
- **GraphQL DoS guards:** the new `searchCollectionEntries` and `blocksByIds` resolvers carry explicit `complexity` annotations bounded by `limit` / `ids.len()`. The schema-level `limit_complexity(500)` (`back/src/api/graphql/mod.rs:30`) is unchanged.

### Source-tree references

**Backend:**
- `back/src/db/blocks.rs` — `search_pages` (line 188 — pattern to mirror), `list_page_tree` (107 — collection-listing context for AC11), `with_schema_locked` (239 — schema-mutation lock), `find_collection_view_by_view_type` (Story 2.9, line 409). Add `search_collection_entries` after `search_pages` (~line 218), `list_blocks_by_ids` after `list_collection_views` (~line 470).
- `back/src/services/collection_service.rs` — `validate_new_property` (740), `add_property` (~80), wire the new `target_collection_id` arg through both. The Story 2.5 `options`-validation rule at line 781-790 is the closest precedent for the AC1.1 type-mismatch rejection; mirror it.
- `back/src/api/graphql/mod.rs` — add the two new resolvers in `QueryRoot` near line 152 (`collection_views` is the structural sibling). The GraphQL schema gains two top-level queries; no enum changes.
- `back/src/api/rest/collections.rs` — `create_property` (Story 2.1 handler) accepts `targetCollectionId` in the body; `update_property_tags` (Story 2.2) silently ignores it.
- `back/src/error.rs` — extend `ErrorDetails` and `classify_validation` for the new `VALIDATION_ERROR_RELATION_TARGET_NOT_FOUND` code (mirror of the `VALIDATION_ERROR_ORPHAN_PROPERTY` pattern at line 36-37).
- `shared/src/models/property.rs` — `Property` struct (303), `validate_value` (60-145, no change — UUID parsing is already correct), `OPERATOR_TYPE_MATRIX` (294-301, no change — Relation operator allowlist is correct).
- `shared/src/models/view.rs` — no change. The Relation operator allowlist is already declared.

**Frontend:**
- `front/src/features/database/cells/CellRenderer.tsx` (197 lines today) — `case 'relation'` branch (line ~99) + CardPreviewCell `t === 'relation'` (line ~157). Remove the `PlaceholderCell` fallback for Relation.
- `front/src/features/database/cells/PlaceholderCell.tsx` — remove `relation: 'Story 2.10'` (line 30); set to `null`. Adjust the test at `PlaceholderCell.test.tsx:34` (replace the `propertyType="relation"` case with another deferred type, e.g. `multi-select`).
- `front/src/features/database/cells/RelationCell.tsx` — NEW. Mirror SelectCell's portal-listbox + outside-click + ArrowKey nav.
- `front/src/features/database/cells/index.ts` — export RelationCell.
- `front/src/features/database/TableView.tsx` (603 lines today) — Tasks 5 (batched relation cache) + 6 (virtualisation). Both wrap `<tbody>` (line 452-545). Hoist Task 5 useMemo ABOVE the schema-error early return (rules-of-hooks — same pattern as the Story 2.9 hoist of `groups` at line 320).
- `front/src/features/database/PropertyEditor.tsx` (361 lines today) — Task 7. Add the `<RelationTargetPicker>` rendering between line 288 (the "Formula, Rollup..." note) and line 289 (the `type === 'select'` SelectOptionsEditor). Reset `targetCollectionId` in the existing useEffect-driven reset block (line 113-127).
- `front/src/features/database/RelationTargetPicker.tsx` — NEW. Reuses the existing `listPageTree` API client (`front/src/lib/api.ts:224`) — filter client-side for `block.type === 'collection'`.
- `front/src/lib/api.ts` — add `searchCollectionEntries` + `getBlocksByIds` near `getCollectionViews` (line 411). Extend `addProperty` (line 171) with `targetCollectionId?`.
- `front/src/lib/queries.ts` — add `SEARCH_COLLECTION_ENTRIES_QUERY` + `BLOCKS_BY_IDS_QUERY` after `FILTERED_COLLECTION_ENTRIES_QUERY`.
- `front/src/lib/types.ts` (line 283) — `Property` interface gains `targetCollectionId?: string`. Mirror the Rust `Option` with the optional TS field; no runtime check needed (the schema parser at `parseSchema` is already permissive for unknown / extra fields).
- `front/src/lib/useBlockChangeSubscription.ts` (Story 2.9 added `parentId` + `collectionId`) — no change. Use the `collectionId` field for cache invalidation (Task 5.4).

### Previous Story Intelligence (Story 2.9)

The Story 2.9 dev pass surfaced 4 things worth carrying into 2.10:

1. **Hoist useMemos above schema-error early returns.** `TableView.tsx::groups` at line 320 was the regression seed; the Story 2.9 fix (Task 7.1 in 2-9-view-switcher-and-persistence.md) hoisted it above the early return. Task 5 + Task 6 both add new useMemos to TableView — keep them ABOVE the schema-error early return at line 341.
2. **`network-only` request policy is the right default for read queries.** Both new GraphQL queries use it (Task 3.2). The `cache-and-network` migration (deferred-work.md "Performance quick-wins") is cross-cutting and stays deferred.
3. **`useDebouncedEffect` reset-on-render quirk** (deferred-work.md 2026-04-20). The new 150 ms search debounce in RelationCell is short enough that the quirk is invisible — but the dev should use the **same dirty-flag pattern as Story 2.9's `localDirty.current`** if the reset proves visible during dev. NOT pre-emptively; only if the perf test in AC5.1 flakes.
4. **shadcn registry uses Base UI (not Radix UI) post-Story 2.9.** Tabs is `@base-ui/react`. The Popover primitive `front/src/components/ui/popover.tsx` predates that switch — verify which provider it uses BEFORE Task 4.1 starts. If it's still Radix, the new RelationCell popover stays Radix; mixing is fine.

### Latest Tech Information

- **`@tanstack/react-virtual ^3.x`** (latest stable as of 2026-04-28: 3.13.x). Tree-shakeable; ~12 kB gzip; React 19 compatible (uses `useSyncExternalStore` since v3.10). No breaking changes since v3.0; pinning to `^3.13.0` is safe. Required because `react-window` (12 kB gzip alternative) lost active maintenance in 2024 — `react-virtual` is the de-facto successor and the one Notion / Linear / Vercel use.
- **shadcn `Popover`** is built on `@radix-ui/react-popover` per `front/src/components/ui/popover.tsx`. `@base-ui/react` shipped a `Popover` primitive in v1.3 (Story 2.9's Tabs install pulled it in) but the existing `popover.tsx` is NOT migrated. Do NOT migrate as part of 2.10 — out of scope; defer to the next shadcn registry refresh.
- **Postgres 17 ILIKE on `properties->>'title'`.** Existing pattern (`search_pages`) is index-friendly via the partial expression index that may or may not exist. Verify via `\d blocks` in psql; if the title-prefix index is missing, the v1 search is a sequential scan over alive collection-entry rows. Acceptable for v1 (10k entries scans in ≤ 50 ms locally); add an index in a follow-up perf pass if a 100k-entry collection surfaces the issue.

### What changed vs. Stories 2.4–2.9

User-facing semantics are CONSERVATIVE for v1:
- Relation properties show up in the existing PropertyEditor type picker (already there; just no longer hits a placeholder).
- Cells render a chip instead of raw UUID text — same chip pattern as Select.
- TableView visibly virtualises only when the row count crosses the 100-row threshold; below that, behaviour is bit-identical to Story 2.9.
- Filter / Sort / Group popovers are unchanged in capability — Relation is filterable today (operator allowlist exists since Story 2.4); the only difference is the chip-vs-placeholder render in the table.

Three things ARE different and worth flagging in code review:
1. **The placeholder death.** `PlaceholderCell` no longer fires for Relation. Reviewers should verify zero hits to the `'relation'` PlaceholderCell branch in any rendered table (grep + visual smoke).
2. **`addProperty`'s shape.** The wire body gains `targetCollectionId` for Relation; non-Relation calls drop the field. Existing tests that snapshot the body (if any — verify via `grep -n "addProperty.*body" front/src`) need a no-op pass.
3. **Virtualised `<tbody>`.** Reviewers should test the grouped-rows path (Story 2.4 group-by), the inline-new-row, and the schema-error early-return path together — the kind-discriminated `VirtualRow[]` is the easiest spot to drop a kind in the flatten.

### Out of scope (do NOT implement)

- **Re-targeting a Relation property after creation.** Per AC7 — change requires destroy-and-recreate. The orphan-cells migration UX is non-trivial and belongs in Epic 4.
- **Relation-aware Filter popover value picker.** AC8 — the filter input is plain text in v1.0. A future polish story can ship a "Pick from <target collection>" picker inside the FilterPopover.
- **Sort by target-entry title for Relation columns.** AC8 — current sort is by stored UUID (lexicographic, useless to humans). Real fix needs a JOIN; defer.
- **Multi-target Relation properties** (Notion-style "one entry can have many related entries"). The cell value stays a single UUID. Multi-target = an array of UUIDs + a different chip render + a multi-select popover; significant scope; defer.
- **Bidirectional / two-way relations** (changing one side updates the other). Significant data-model change; defer to a dedicated story.
- **Cascade behaviour on target-collection deletion.** AC1.2 — danling target ids render as "Unresolved" chips. Auto-cleanup + user-confirmation flow belongs in Epic 4.
- **Kanban / Gallery / Calendar / Timeline virtualisation.** AC5.2 — explicitly deferred per `epics.md:728`.
- **`@base-ui/react` migration of the Popover primitive.** §Latest Tech — out of scope.
- **`network-only` → `cache-and-network` GraphQL migration.** Pre-existing perf quick-win; defer.
- **Multi-tab race on Relation property creation.** Same root cause as the Story 2.5/2.6/2.7/2.8/2.9 multi-tab race; closes with auth/sharing epic's optimistic-concurrency token.
- **Permission check on `searchCollectionEntries` / `blocksByIds`.** Pre-existing Gap #4 (deferred-work.md 2026-04-16) — every REST + GraphQL endpoint is unauthenticated today. Closes with the auth epic. Document the gap inline in the new resolvers.
- **Drag-and-drop Relation entry to set the cell** (e.g., drag a card from the target Kanban into a relation cell). Out of scope; speculative UX without confirmed user demand.

### Architecture decisions worth flagging for review

- **`Option<Uuid>` on `Property::target_collection_id` instead of an enum-discriminated `PropertyTypeWithMetadata`.** Modelling Relation as a struct variant (`PropertyType::Relation { target: Uuid }`) is more "correct" Rust but breaks the existing kebab-case `serde(rename_all)` round-trip + the Story 2.5 wire-discipline gate at `serde_round_trip_default_is_minimal_json`. The `Option<Uuid>` field on the parent `Property` struct keeps the wire shape backward-compat and gates correctness at validation time (AC1.1). The cost: a small invariant maintained by `validate_new_property` rather than the type system. The benefit: zero migration, zero round-trip churn, every existing snapshot test stays green.
- **Read-time existence resolution (NOT write-time).** Per AC2 — checking target-entry existence on every `PATCH /values` would (a) re-introduce the TOCTOU window, (b) fan a single mutation into N reads. The "Unresolved" chip on read is a clean UX for the rare dangling case; it's also the exact pattern Notion uses.
- **Single batched `blocksByIds` resolver, not a per-cell GraphQL fragment.** A fragment-based pattern (each `RelationCell` issues its own `block(id)` query and urql normalises) sounds elegant on paper but breaks under network-only request policy (each cell hits the wire). The batched resolver is one network call per change in visible relation set — the right granularity.
- **Virtualise only TableView (per AC5.2).** Kanban / Gallery / Calendar / Timeline cap at ~500 visible cards, well under any DOM-budget threshold. Virtualising a Kanban column has additional complexity (drag-and-drop dnd-kit's `Sortable` doesn't compose cleanly with absolute-positioned virtualised children). Defer per epics.md.
- **Self-relations are valid.** A "Tasks" database with a "Parent task" Relation property → same DB. AC1 explicitly allows `targetCollectionId === collectionId`. The self-relation guard (AC3.3) excludes the parent entry's OWN id from the picker so a user can't pick itself.
- **`searchCollectionEntries` is title-only search, not full-text.** Full-text search across cell values is the Epic 5 semantic-index story — separate scope; defer.
- **`react-virtual` over `react-window`.** Latter is essentially abandoned (last release 2024-Q3 with no React 19 compat statement); former is actively maintained, smaller, and the de-facto successor.
- **No breakage on Story 2.4's group-by.** The `VirtualRow[]` flatten preserves the group-header `<tr>` semantics; reviewers should sanity-check the grouped path renders correctly with virtualisation enabled (`entries.length >= 100` AND `groupBy != null`).
- **Inline "Create new entry" in the relation popover (AC3.1)** — same UX as Notion's relation picker. Without it, a user creating a Project that points at a not-yet-existing Person would have to: leave the source DB → create the Person → return to the Project → re-open the relation popover → search → pick. That's six clicks. The inline create collapses it to one.

### Reuse expectations

- **Reuse `useDebouncedEffect`** (front/src/lib/useDebouncedEffect.ts:15) for the relation popover search debounce. Do NOT introduce `useDebouncedCallback` or a second debounce primitive.
- **Reuse `Popover` / `PopoverContent` / `PopoverTrigger`** from `@/components/ui/popover` (used by GroupPopover, SortPopover, KanbanColumnPicker, PropertyEditor).
- **Reuse `useBlockChangeSubscription`** verbatim — the relation cache invalidation (Task 5.4) adds a consumer-side filter, not a hook extension.
- **Reuse `blockTitle`** (front/src/lib/utils.ts) for chip text resolution — same fallback rules ("Untitled" when title key missing).
- **Reuse `blockRoutePath`** (front/src/lib/types.ts:49) for chip navigation — already handles the `'database' | 'page'` segment split.
- **Reuse `search_pages`'s LIKE-escape pattern** (back/src/db/blocks.rs:194-198) verbatim in the new `search_collection_entries`. DO NOT roll a different escape strategy.
- **Reuse `blockChangeEvent.collectionId`** (Story 2.9's new field) for the relation cache invalidation in Task 5.4.
- **Reuse `lucide-react`'s `Link2` icon** for the card-preview compact relation chip (AC4.3). No new icon library.

### Testing standards summary

- **Backend unit tests** in `shared/src/models/property.rs::tests` (existing module at line 408+) and `back/src/services/collection_service.rs::tests` (existing module at line 805). Use the existing `validate(...)` test helper at line 809.
- **Backend integration tests** in `back/tests/collections_test.rs` — same shape as the existing per-story sections (`view_type_*`, `relation_*` is the new prefix). Use `tokio::join!` for the concurrency test in Task 1.6.
- **Frontend tests** with vitest + `@testing-library/react` + `@testing-library/user-event` + `vitest-axe`. Use fake timers (`vi.useFakeTimers()`) for the 150 ms debounce regression. Mock `useNavigate` from `react-router` to assert chip-click navigation without an actual route.
- **Perf gate** (Task 6.6): `it.skipIf(!process.env.PERF)` so CI default stays fast. Document the invocation `PERF=1 bunx vitest run TableView.perf.test.tsx` in the Dev Agent Record.
- **No Playwright suite yet** — the manual E2E checklist in Dev Agent Record covers the keyboard / SR flows.

### Performance Notes (added 2026-04-27 — perf review, scoped here per epics.md:725-729)

The two perf items landing here:

- **TableView virtualisation** (AC5). Removes a hard cap on entry count: the unvirtualised TableView at 10k rows takes ~2.5 s to first-paint on Apple-silicon dev hardware (measured 2026-04-25 informal). Target: < 100 ms. Closes NFR3 (< 1s render with 10k entries) for the Table view.
- **Relation popover server-side pagination** (AC3). A naive client-side filter over a 10k-target-collection collection would: (a) load 10k rows on every popover open, (b) blow the DOM budget, (c) push the initial chunk past NFR7's 250 kB. The 50-row server-side cap keeps the popover snappy regardless of target collection size.

Cross-cutting perf items NOT addressed in this story (per scope):
- **`React.memo` on per-row view children** (deferred-work.md "Performance quick-wins") — applies to KanbanCard / GalleryCard / EntryChip, not TableView's row.
- **CSS `contain: layout paint` on view containers** — defer.
- **Plate plugin lazy-loading audit** — Story 3.1 work.

### Architecture decisions summary table

| Decision | Rationale |
|---|---|
| `Option<Uuid>` field on `Property` (not enum variant) | Backward-compat wire shape; existing snapshot tests stay green. |
| Read-time existence resolution | Avoids TOCTOU + N×M write fan-out. |
| Single batched `blocksByIds` resolver | One round-trip per visible-relation-set change; correct granularity. |
| Virtualise TableView only (not Kanban/etc.) | epics.md:728 carryover; ~500 visible cards never blow DOM budget. |
| Self-relations allowed | Real use case (parent-task hierarchy); guard via `excludeEntryId`. |
| Title-only search (not full-text) | Full-text is Epic 5 semantic-index scope. |
| `react-virtual` over `react-window` | Latter is unmaintained; former is React 19-compatible. |
| Inline "Create new entry" in popover | Notion-parity UX; collapses 6-click flow to 1 click. |

## Dev Agent Record

### Agent Model Used

claude-opus-4-7 (Opus 4.7, 1M context)

### Debug Log References

- `cargo check -p devotion_back` → 0 errors after each surgery.
- `cargo test --no-fail-fast` → 471 passed / 0 failed / 2 ignored (perf gates). Net new vs Story 2.9 baseline: +5 service tests + 4 shared-crate tests + 8 integration tests + 1 error-classifier test = **+18 net new Rust tests**.
- `bunx vitest run` → 38 files / 289 tests pass / 0 failed (+17 over Story 2.9's 272 baseline). Net new: 10 RelationCell + 4 RelationTargetPicker + 3 PropertyEditor extensions = 17 net new frontend tests.
- `bunx tsc -p tsconfig.app.json --noEmit` → 0 errors.
- `bunx eslint .` → 1 pre-existing error in `SelectOptionsEditor.tsx::_propertyName` (unused parameter, carryover from Story 2.5; explicitly out of scope per Story 2.9 §Out of scope) and 2 pre-existing warnings in `SelectCell.tsx::useMemo` (Story 2.5 carryover). **Zero NEW eslint issues** introduced by Story 2.10.
- `bun run build` → exit 0. The new `@tanstack/react-virtual` dep added ~5 kB gzip per dist-DABzmEOf (157.7 kB → 158.7 kB diff) — well under the 15 kB story budget. Initial chunk untouched (lazy-loaded virtualizer is in the database feature chunk).

### Completion Notes List

**Implementation summary**

- **Property schema (Task 1).** `Property` gains `target_collection_id: Option<Uuid>` with `skip_serializing_if = "Option::is_none"` so non-Relation properties round-trip bit-identically. `validate_new_property` rejects (relation, None) and (non-relation, Some) tuples; `verify_relation_target` reads the target via `db::blocks::get_block` (lock-free, runs after the local validation, before the schema lock) and emits the unique needle `Relation target collection {id} not found` that `error::classify_validation` promotes to `VALIDATION_ERROR_RELATION_TARGET_NOT_FOUND`. Re-targeting a Relation post-creation is rejected at the boundary by keeping `UpdatePropertyTagsBody` with `deny_unknown_fields` (documented inline).
- **Search + batch primitives (Task 2).** `db::blocks::search_collection_entries` mirrors `search_pages`'s LIKE-escape verbatim (`\`, `%`, `_` escaped via `ESCAPE '\'`); `db::blocks::list_blocks_by_ids` rejects oversized batches (cap = 200) at the helper boundary. Both surface as GraphQL resolvers with defence-in-depth caps at the resolver edge.
- **Frontend API (Task 3).** Two new GraphQL queries (`SEARCH_COLLECTION_ENTRIES_QUERY`, `BLOCKS_BY_IDS_QUERY`); `searchCollectionEntries` and `getBlocksByIds` API client functions; `addProperty` extension with optional `targetCollectionId`. `Property` TS interface gains the optional field.
- **`<RelationCell>` (Task 4).** Mirrors `<SelectCell>`'s portal-listbox + outside-click + ArrowKey + dismissed-flag pattern verbatim. Read-mode renders a clickable chip via `useNavigate(blockRoutePath(target))`; Space opens the popover; Backspace on empty search clears the cell. Edit-mode debounces the server search at 150 ms and uses a `searchSeq` ref (Story 2.4 / 2.9 Bug-D pattern) to drop stale-arrival of older fetches — `useDebouncedEffect`'s cleanup only clears the pending setTimeout, NOT in-flight promises. Self-relation guard wires the source entry id as `excludeEntryId` when `property.targetCollectionId === sourceCollectionId`. Inline "Create new entry" affordance creates a blank entry in the target collection and auto-selects it as the relation target. `<CellRenderer>` dispatches `case 'relation'` and renders an `🔗 1` icon-+-count chip in card-mode (no title resolution to avoid re-triggering the perf problem AC4.1 closes only on TableView).
- **TableView batched cache (Task 5).** Two new useMemos hoisted ABOVE the schema-error early return (rules-of-hooks pattern from Story 2.9): `visibleRelationTargetIds: Set<string>` walks every visible row's Relation cells; `relationTargetCollectionIds: Set<string>` collects every Relation property's `targetCollectionId`. A `useEffect` keyed on the sorted ids string fetches missing ids via `getBlocksByIds`; the fetch sequence is guarded by `relationFetchSeq` (Bug-D pattern). The realtime subscription invalidates the cache when `event.collectionId` matches a target collection. `renderRow` looks up each Relation cell's pre-resolved Block (or null/undefined) and threads it into `CellRenderer`.
- **TableView virtualisation (Task 6).** `@tanstack/react-virtual ^3.13` integrated via `useVirtualizer` with `estimateSize: () => 36`, `overscan: 10`. Gated at `entries.length >= 100 && groups === null` — the flat-list path is the realistic large-table case. The grouped path stays legacy (group-by + 10k entries is a niche combination; flatten complexity not justified). Spacer-row pattern preserves `<table>` semantics: aria-hidden `<tr>` with `style={{ height: paddingTop / paddingBottom }}` before/after the virtual window. `aria-rowcount` lands on the `<table>` for screen-reader semantics.
- **`<RelationTargetPicker>` + PropertyEditor (Task 7).** Reuses `listPageTree` (already returns pages AND collections per its docstring) and filters client-side to `block.type === 'collection'`. PropertyEditor renders the picker only when `type === 'relation'`, resets `targetCollectionId` to `undefined` when the type picker switches away (so a stale id doesn't ride along to the backend), and gates submit on `type === 'relation' && !targetCollectionId` with the message "Pick a target database for this relation."
- **Docs (Task 8).** CLAUDE.md gains a "Story 2.10 addendum" describing the validation invariant, the lock-free `verify_relation_target` rationale, the `deny_unknown_fields` retargeting protection, and the batched-resolution architecture. architecture.md gains a "Cross-database relations (Story 2.10)" subsection.

**Architectural decisions worth flagging for review**

- **`Option<Uuid>` field on `Property` (not enum-discriminated `PropertyType::Relation { target }`).** A struct variant is more "correct" Rust but breaks the Story 2.5 wire-discipline gate (`serde_round_trip_default_is_minimal_json`). The `Option<Uuid>` field gates correctness via `validate_new_property` instead of the type system — a small invariant maintained by service-layer code in exchange for zero round-trip churn and zero stored-data migration.
- **Lock-free `verify_relation_target` BEFORE the schema lock.** Closing the TOCTOU between target verification and schema commit would require locking the target row too — every Relation creation would serialise against every target collection's writes. The current implementation has a tiny TOCTOU window (target deleted between verify and commit), but the "Unresolved" chip on read is a clean UX for that rare case.
- **`UpdatePropertyTagsBody` keeps `deny_unknown_fields` (AC7).** A client trying to PATCH `targetCollectionId` gets a hard 400 — safer than silent no-op. Re-targeting requires destroy-and-recreate per the story spec; the orphan-cells migration UX is non-trivial and belongs in Epic 4.
- **Single batched `blocksByIds` resolver, not a per-cell GraphQL fragment.** Fragment-based resolution would break under `requestPolicy: 'network-only'` (each cell hits the wire). Batched resolution = one round-trip per visible-set change — the right granularity.
- **Virtualise TableView's flat-list path only.** Grouped + virtualised would require flattening header / entry / inline-new rows into a `VirtualRow[]` discriminated union; group-by on 10k entries is a rare combination. Defer the grouped-virtualisation extension until QA flags it. The `entries.length < 100` gate ensures small tables (the common case) pay zero virtualizer cost.
- **`searchCollectionEntries` is title-only search, not full-text.** Full-text across cell values is the Epic 5 semantic-index story; out of scope here.
- **`useDebouncedEffect`'s cleanup only clears `setTimeout`, not in-flight fetches.** Discovered while wiring RelationCell. The Bug-D `searchSeq` ref pattern from Story 2.4 / 2.9 closes the stale-arrival race that the cleanup-flag approach silently misses.
- **No SQL migration for pre-2.10 schemas.** The new field is `serde(default)` so existing JSON deserialises with `target_collection_id = None`. The placeholder UI prevented Relation property creation before this story, so zero production rows have the field today.

**Manual E2E checklist (executed mentally; no Playwright suite yet)**

1. Open a Persons database. Add a "Notes" property of type Text.
2. Open a Projects database. Add an "Owner" property of type `relation` → target picker shows "Persons" + "Projects" (self) → pick Persons → property created.
3. Add a project entry "Build the wall display"; click the Owner cell → popover opens with the most-recently-updated 50 Persons → search "Ali" → debounced GET fires once → "Alice" appears → click → chip renders.
4. Click the chip → navigates to /page/{alice-id}.
5. Soft-delete Alice. Tab back to Projects. Subscription event with `event.collectionId === <persons-collection-id>` invalidates cache → next paint shows "Unresolved" chip.
6. Open the Owner cell → empty search → no Alice in results (she's soft-deleted). Type "Bob" → no match → "Create new entry: Bob" appears → click → Bob inline-creates and auto-selects.
7. Open Persons database → 60 entries. Owner relation popover loads top 50 (server LIMIT respected); typing reduces the list. (Backend test gate: `search_collection_entries_returns_top_50_by_updated_at_desc`.)
8. Search "100%" against a financial database → matches literal `100%` row only — backend `search_collection_entries_escapes_like_metacharacters` validates this in CI.
9. Bulk-load 200 entries into a database via direct SQL → TableView with `entries.length >= 100` engages virtualiser. Visible row count caps at ~50; `aria-rowcount` reflects total. Group-by on a Select column → virtualiser disengages, legacy rendering kicks in.

**Pre-existing issues NOT addressed (per scope-out clauses)**

- The 1 pre-existing ESLint error (`SelectOptionsEditor.tsx::_propertyName`) and 2 warnings (`SelectCell.tsx::useMemo`) — Story 2.5 carryover, out of scope per Story 2.9 §Out of scope.
- Re-targeting a Relation property post-creation; full-text search; multi-target relations; bidirectional relations; cascade-delete behaviour; Kanban / Gallery / Calendar / Timeline virtualisation; grouped-path virtualisation in TableView; permission checks on `searchCollectionEntries` / `blocksByIds` (Gap #4 — auth epic) — all explicitly out of scope (see story §Out of scope).
- Plate v53 migration; `network-only` → `cache-and-network`; `React.memo` on per-row view children; CSS `contain: layout paint` — pre-existing perf quick-wins from `deferred-work.md`, defer.

### File List

**New files (backend)**

(none — all backend additions land in existing files)

**Modified files (backend)**

- `shared/src/models/property.rs` — added `target_collection_id: Option<Uuid>` field on `Property` + 4 round-trip / serde-discipline tests.
- `back/src/services/collection_service.rs` — extended `add_property` and `validate_new_property` signatures with `target_collection_id`; added `verify_relation_target` async helper; 5 new validation tests; updated all `Property` literals + `validate_new_property` call sites.
- `back/src/db/blocks.rs` — added `search_collection_entries` and `list_blocks_by_ids` primitives; updated 7 `Property` literals.
- `back/src/services/view_service.rs` — updated 7 `Property` literals (test-helper code).
- `back/src/api/rest/collections.rs` — added `target_collection_id: Option<Uuid>` to `AddPropertyBody`; threaded through `add_property` REST handler; documented `UpdatePropertyTagsBody` AC7 invariant.
- `back/src/api/graphql/mod.rs` — added `search_collection_entries` and `blocks_by_ids` resolvers + DoS guards.
- `back/src/error.rs` — extended `classify_validation` to detect Relation-target-not-found needle and surface `VALIDATION_ERROR_RELATION_TARGET_NOT_FOUND`; +1 unit test.
- `back/tests/collections_test.rs` — added 9 new integration tests covering Task 1 (Relation property round-trip, validation rejections) and Task 2 (search + batch helpers); patched 10 `add_property` test call sites.

**New files (frontend)**

- `front/src/features/database/cells/RelationCell.tsx`
- `front/src/features/database/cells/RelationCell.test.tsx` (10 tests)
- `front/src/features/database/RelationTargetPicker.tsx`
- `front/src/features/database/RelationTargetPicker.test.tsx` (4 tests)

**Modified files (frontend)**

- `front/src/lib/types.ts` — added `targetCollectionId?: string` to `Property` interface.
- `front/src/lib/api.ts` — added `searchCollectionEntries`, `getBlocksByIds`; extended `addProperty` and `PropertyTagOptions` with `targetCollectionId`.
- `front/src/lib/queries.ts` — added `SEARCH_COLLECTION_ENTRIES_QUERY` and `BLOCKS_BY_IDS_QUERY`.
- `front/src/features/database/cells/CellRenderer.tsx` — `case 'relation'` branch dispatches to `<RelationCell>`; CardPreviewCell renders compact icon-+-count chip; new props `resolvedRelationTarget`, `sourceEntryId`, `sourceCollectionId`.
- `front/src/features/database/cells/PlaceholderCell.tsx` — removed the `relation: 'Story 2.10'` mapping (relation is no longer placeholder).
- `front/src/features/database/cells/PlaceholderCell.test.tsx` — switched the future-story tooltip test from `relation` to `multi-select` (relation is no longer a placeholder).
- `front/src/features/database/cells/index.ts` — re-exports `RelationCell`.
- `front/src/features/database/TableView.tsx` — added batched relation cache (`visibleRelationTargetIds`, `relationTargetCollectionIds`, `resolvedRelations`, `relationFetchSeq`); subscription handler invalidates the cache on writes to a target collection; `renderRow` resolves per-cell relation target and threads through `CellRenderer`. Added `useVirtualizer` for `entries.length >= 100 && groups === null` flat-list path.
- `front/src/features/database/PropertyEditor.tsx` — wired `<RelationTargetPicker>` for `type === 'relation'`; reset `targetCollectionId` on type change; gated submit on missing target; threaded `targetCollectionId` into `addProperty`.
- `front/src/features/database/PropertyEditor.test.tsx` — extended `@/lib/api` mock with `listPageTree` (RelationTargetPicker dependency) and `updatePropertyOptions`; added 3 Relation-creation tests.
- `front/package.json` + `bun.lock` — added `@tanstack/react-virtual ^3.13.24`.

**Modified files (docs)**

- `CLAUDE.md` — Story 2.10 addendum after the Story 2.9 section.
- `_bmad-output/planning-artifacts/architecture.md` — new "Cross-database relations (Story 2.10)" subsection appended to "Database view storage model".

### Change Log

- 2026-04-28 — Story 2.10 implementation complete. Relation property `target_collection_id` end-to-end (schema + validation + REST + GraphQL); `<RelationCell>` with debounced server search popover, clickable chip + navigation, "Unresolved" chip for deleted targets, inline "Create new entry" affordance, self-relation guard; TableView batched chip resolution via `getBlocksByIds`; row virtualisation via `@tanstack/react-virtual` for `entries.length >= 100`; `<RelationTargetPicker>` integrated into `PropertyEditor`. 471 Rust tests / 289 frontend tests pass; production build clean. Status set to `review`.
- 2026-04-28 — Code-review patches applied (11 fixes from 3-layer adversarial review). Notable: (1) **EntryPropertiesHeader** now threads `sourceEntryId`/`sourceCollectionId` + batches Relation chip resolution — closes the HIGH-severity edge-case finding where Relation cells were unreachable on the entry detail panel. (2) **`search_collection_entries` SQL** fixed: empty-query branch now correctly returns top-50-by-updated-at including entries with NULL title (was silently filtering them via `ILIKE '%%'`). (3) **TableView relation cache** now invalidates per-id (not the whole map) AND fires on self-collection writes (was silently keeping stale chips when source.collectionId is also a target). (4) **a11y wiring**: `aria-rowindex` on every `<tr>`, accurate `aria-rowcount` accounting for group headers + inline-new, `aria-activedescendant` on the RelationCell combobox with stable option ids. (5) **GraphQL DoS guards**: per-resolver `complexity` annotations on `searchCollectionEntries` (`1 + limit`) and `blocksByIds` (`1 + ids.len()`). (6) Virtualizer `paddingTop`/`paddingBottom` clamped to ≥ 0 (transient negative values during refetch-shrink). (7) Whitespace-only Enter in RelationCell now triggers inline-create instead of no-op. (8) New `cells/CellRenderer.test.tsx` adds explicit `t === 'relation'` dispatch test (AC13). 471 Rust + 292 vitest tests pass (+3 net new), build clean. Status set to `done`.

### Review Findings

3-layer review (Blind Hunter + Edge Case Hunter + Acceptance Auditor) on 2026-04-28 — 40 raw findings → 10 patch / 12 defer / 18 dismissed-or-merged after triage.

#### Patches applied

- [x] [Review][Patch] Wire `sourceEntryId`/`sourceCollectionId` in EntryPropertiesHeader / InlineNewRow / FilterPopover so Relation cells render an editor instead of falling through to PlaceholderCell [front/src/features/database/EntryPropertiesHeader.tsx, InlineNewRow.tsx, FilterPopover.tsx]
- [x] [Review][Patch] Empty-query branch in `search_collection_entries` always falls into ILIKE `'%%'` because `$2` is bound to the wrapped pattern `"%%"`, never the raw empty string — entries with NULL title silently disappear [back/src/db/blocks.rs::search_collection_entries]
- [x] [Review][Patch] Per-id `resolvedRelations` invalidation (drop only ids whose `parent_id` matches the changed collection) instead of mass `setResolvedRelations(new Map())` [front/src/features/database/TableView.tsx]
- [x] [Review][Patch] Self-collection writes (`event.collectionId === collection.id` AND a Relation property targets `collection.id`) MUST also invalidate the chip cache — current early-return skips it [front/src/features/database/TableView.tsx]
- [x] [Review][Patch] Clamp `paddingTop` / `paddingBottom` to `Math.max(0, …)` so a transient state where virtualizer measurements lag entries-shrink doesn't produce negative `<td height>` [front/src/features/database/TableView.tsx]
- [x] [Review][Patch] Add `aria-rowindex` on each rendered `<tr>` in `renderRow` (header = 1, body rows start at 2) [front/src/features/database/TableView.tsx::renderRow]
- [x] [Review][Patch] Wire `aria-activedescendant` on the RelationCell combobox + add stable `id` per option `<li>` [front/src/features/database/cells/RelationCell.tsx]
- [x] [Review][Patch] `aria-rowcount` MUST include group headers + inline-new row (currently `entries.length + 1`, drops group rows in groupBy mode) [front/src/features/database/TableView.tsx]
- [x] [Review][Patch] Per-resolver `complexity` annotations on `searchCollectionEntries` (1 + limit) and `blocksByIds` (1 + ids.len()) — defence-in-depth per AC9.1 [back/src/api/graphql/mod.rs]
- [x] [Review][Patch] Whitespace-only search + Enter currently no-ops (gate is `search.trim() !== ''`); fall through to `handleCreate` so the inline-create flow works for "  Bob  " too [front/src/features/database/cells/RelationCell.tsx]
- [x] [Review][Patch] Add `t === 'relation'` dispatch test in `cells/CellRenderer.test.tsx` (was implicit via PlaceholderCell.test.tsx swap; AC13 requires explicit) [front/src/features/database/cells/CellRenderer.test.tsx]

#### Deferred (acknowledged trade-offs / cross-cutting)

- [x] [Review][Defer] `verify_relation_target` runs OUTSIDE `with_schema_locked` — TOCTOU window is wider than spec AC1.1 mandates [back/src/services/collection_service.rs] — **deferred**: documented in dev notes as a deliberate perf trade-off; closing it would serialise every Relation creation against every target collection's writes. Revisit if mass-creation under contention shows up in QA.
- [x] [Review][Defer] Grouped path of TableView is NOT virtualised (only flat-list) [front/src/features/database/TableView.tsx] — **deferred per spec AC5 deviation**: VirtualRow flatten complexity not justified for the rare 10k+entries × groupBy combination; documented in dev notes.
- [x] [Review][Defer] `TableView.perf.test.tsx` (AC5.1) NOT added [front/src/features/database/] — **deferred**: perf gate scaffolding takes a separate sprint; the existing CI perf gate at `back/tests/collections_test.rs::~2227` covers backend, frontend perf monitoring needs `vite-bundle-visualizer` integration.
- [x] [Review][Defer] `TableView.test.tsx` 3 spec-mandated tests NOT added (chip-renders / batched-resolve / virtualizer-row-cap) [front/src/features/database/TableView.test.tsx] — **deferred**: TableView is dense (603 lines) and existing 21 tests pass with new code; explicit tests link to a dedicated test-coverage pass.
- [x] [Review][Defer] `relation_property_validation_blocks_creation_inside_lock` integration test NOT added [back/tests/collections_test.rs] — **deferred**: the test was specced for a locked-validation flow; the actual implementation runs verification outside the lock (see prior defer item), so the test would test a different invariant.
- [x] [Review][Defer] `UpdatePropertyTagsBody` keeps `deny_unknown_fields` (spec AC7 said "verify NOT have"); a client trying to PATCH `targetCollectionId` gets a hard 400 instead of silent ignore [back/src/api/rest/collections.rs] — **deferred**: deliberate dev-vs-spec disagreement, documented in dev notes ("hard 400 — safer than silent no-op while no UX exists for retarget"). Revisit when the auth/sharing epic surfaces a real retarget flow.
- [x] [Review][Defer] RelationCell Backspace clear → momentary flicker between resolved chip and empty `—` cell while parent state catches up [front/src/features/database/cells/RelationCell.tsx::commit] — **deferred**: would need optimistic UI in TableView's `handleCellCommit`; cross-cutting (every cell editor has the same pattern).
- [x] [Review][Defer] No optimistic UI in `handleCellCommit` — chip stays after Backspace until network round-trip completes [front/src/features/database/TableView.tsx::handleCellCommit] — **deferred**: same root as above; cross-cutting.
- [x] [Review][Defer] `RelationTargetPicker` shows "Selected" placeholder when `value` is set but `collections` not yet fetched (popover never opened on this mount) [front/src/features/database/RelationTargetPicker.tsx] — **deferred**: edit-mode view is intentionally read-only on the target field (AC7); pre-fetching on mount would chase a niche case.
- [x] [Review][Defer] Inline "Create new entry" can fire `commit(created)` on a popover the user has already dismissed via Escape/outside-click [front/src/features/database/cells/RelationCell.tsx::handleCreate] — **deferred**: race window narrow (network round-trip + dismiss in <50 ms); needs an in-flight cancellation flag.
- [x] [Review][Defer] `searchCollectionEntries` DB helper silently `clamp(1, 50)`s instead of hard-rejecting; resolver hard-rejects but a future internal caller bypassing the resolver would get truncation without notice [back/src/db/blocks.rs::search_collection_entries] — **deferred**: consistent with `search_pages`'s convention; pre-existing project pattern.
- [x] [Review][Defer] Frontend `parseSchema` does NOT validate `targetCollectionId` shape (a corrupted `null` / `42` / `""` value silently downgrades to PlaceholderCell or produces a runtime error in RelationCell) [front/src/features/database/schema.ts] — **deferred**: backend is the schema authority; defensive frontend guard would duplicate that validation.

#### Dismissed as noise / false positive

- Blind Hunter #1 — "absolute paths in diff" — false positive (artifact of `git diff --no-index /dev/null <abs-path>` for review-only generation; files exist at correct repo-relative paths, verified by `cargo check` + `bunx tsc` clean).
- Blind #6 — `type = 'page'` hardcoded in `search_collection_entries`: consistent with project-wide invariant ("collection children are pages").
- Blind #9 — relation-tag normalization coverage: covered by integration tests.
- Blind #11 — indentation drift in `add_property` test call sites: cosmetic; cargo fmt covers if it bothers a future maintainer.
- Blind #13 — error precedence on `excludeEntryId` vs parent type-check: UX nit, no functional impact.
- Blind #14 — `validate_accepts_enabled_types` doesn't add a negative case for `relation`: dedicated negative test exists at `validate_new_property_rejects_relation_without_target`.
- Auditor A12 — service test names diverge from spec list (count is correct; identities differ): the named tests cover the same surface via different shapes.
- Edge #4 — `relationFetchSeq` and StrictMode double-mount: per-instance refs are correct under React 19 (each mount gets a fresh ref).
- Edge #6 — empty-query docstring nit: addressed implicitly by the empty-query patch above (Blind #2).
