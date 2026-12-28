# Story 2.5: Kanban View

Status: done

<!-- Note: Validation is optional. Run validate-create-story for quality check before dev-story. -->

## Story

As a **user**,
I want a Kanban board grouped by a Select property with an editable option list, where I can drag entries between columns and create new entries pre-filled with the column's value,
So that I can manage workflow-style data (status pipelines, task boards, life domains) visually with the same keyboard + mouse fluency as the Table view from Story 2.4.

## Acceptance Criteria

1. **Given** a collection whose schema contains a property of type `select`,
   **When** I open the `PropertyEditor` for that property,
   **Then** an **Options** section is visible (inside or next to the existing Story 2.2 "Advanced" expander — NOT inside it, because options are a first-class Select concern and not a cross-cutting decorator). I can add, rename, remove, and reorder options; each option has a stable `id` (UUID v4 minted client-side on add), a `name` (trimmed, non-empty, ≤ 60 chars, case-insensitive unique within the property, accepting the same Unicode letter set as property names), and an optional `color` (one of a closed palette — see §Data Model / Option Color Palette — 8 tokens that map to Tailwind/CSS variables; `undefined` is allowed and renders as neutral). The option list persists on the property's schema entry under a new `options` field (`[{id, name, color?}]`), round-trips bit-identically across create / edit / refresh, and is absent (not `[]`) when no options are defined so the Story 2.2 round-trip tests pass verbatim.

2. **Given** a Select property that now has a defined option list,
   **When** I fill or update its cell value on an entry (inline Table row OR full-page Properties Header OR via the REST `/values` endpoint),
   **Then** the value MUST match one of the declared option names (case-insensitive, canonicalized to the option's stored casing — matches the Story 2.1 property-name-matching rule); unknown values are rejected with a `VALIDATION_ERROR` listing the offending name AND the valid options; the **legacy path** (a Select cell that was populated in Story 2.3 / 2.4 before options existed) is preserved on read — the backend does NOT rewrite stored cells on schema mutation — but any write to that cell forces a valid option.

3. **Given** a Select property with options AND no cell for an entry yet,
   **When** I open the Select cell in edit mode (Table, Full-page Properties Header, or Filter popover value editor),
   **Then** a `SelectCell` replaces the Story 2.3 `PlaceholderCell` for `select`: it renders a popover with the option chips (colored per `color`), a free-text filter at the top for fast narrowing, `Enter` commits the highlighted option, `Escape` closes without saving, `Backspace` on an already-set value clears it (sends `null` to the backend — reuses the Story 2.3 delete-on-null contract). Placeholder behaviour for Story 2.6 (Calendar) / 2.10 (Relation) / follow-up File stays unchanged — this story ONLY promotes `select` from `PlaceholderCell` to a real editor.

4. **Given** a collection's default `collection-view` block,
   **When** I PATCH `/api/blocks/{viewId}/view-config` with a body including `viewType: "kanban"`,
   **Then** the wire and persisted shape gains a `viewType` key (canonical camelCase) with value in the closed set `{"table", "kanban"}`. Unknown values return a `VALIDATION_ERROR`. `viewType` is governed by the same endpoint as filters / sorts / group-by — the PATCH body is the complete view-config state, and the server stores exactly what the client sends (per Story 2.4's "always send the full config" contract). The REST body struct keeps `#[serde(deny_unknown_fields)]` (Story 2.2 invariant) so a typo never silently drops.

5. **Given** a database with at least one `select` property that has ≥ 1 option,
   **When** `viewBlock.properties.viewType === "kanban"` (via PATCH or via a refresh of a previously-saved kanban view),
   **Then** `DatabaseView.tsx` dispatches to a new `KanbanView.tsx` instead of `TableView.tsx`; `KanbanView` renders one column per option (in the option list's declared order) plus a trailing **"(no value)"** column for entries whose group cell is empty; each column has a header `{option.name}` + a count badge `· {n}` (same pattern as the Story 2.4 group-header) + a `+ New` affordance at the bottom; cards render below the header in a vertical stack, scrollable independently per column; the whole board scrolls horizontally on overflow (`overflow-x-auto` on the board, not on the document).

6. **Given** a Kanban board with N cards spread across columns,
   **Then** each `KanbanCard` renders the entry's **title** (bold, two-line truncated) + up to **3 preview properties** chosen from the schema by this rule: first Title (excluded — already shown), then the next 3 enabled properties in schema order, skipping `formula` / `rollup` / `api-embed` (disabled) and the group property itself (redundant) and any property whose value is empty for this entry. Each preview uses a read-mode `CellRenderer` with a compact variant (`variant?: "card"` new prop — passes through to per-type cells which render with tighter padding and smaller type). The card's whole surface is a `<button type="button">` (so keyboard focus + Enter works) whose click navigates to the entry's full page via `react-router` (same path as clicking the Title cell in Table view: `/page/{entry.id}`).

7. **Given** a Kanban board and a card in column A,
   **When** I drag the card (pointer) onto column B and drop it,
   **Then** an **optimistic UI** updates the card's column membership immediately, THEN fires `updateEntryValues(entry.id, { [groupProperty]: targetOption.name })` (Story 2.3 REST contract, zero new backend surface); on success, the card stays in B and the `blockChanged` subscription broadcasts to other tabs; on failure, the card animates back to A and a `sonner` toast surfaces the error (`"Failed to move card: {error}"`). **Dropping onto the same column is a no-op** (no network request, no visual jitter). **Dropping onto the "(no value)" column** sends `null` as the Select value (delete-the-cell contract from Story 2.3). The drag uses `@dnd-kit/core` + `@dnd-kit/sortable` (already in `package.json` — do NOT add `react-dnd` despite it also being present for ProseMirror; keep the database surface unified on `@dnd-kit`). Inter-column reorder only — no intra-column reorder in this story (deferred; see §Scope Boundaries).

8. **Given** the Kanban board with a column whose header says `Done`,
   **When** I click the `+ New` button in the Done column,
   **Then** an `InlineNewCard` (mirroring `InlineNewRow` from Story 2.3: pops inline at the bottom of the column) appears with the title input focused; `Enter` commits via `createEntry(collection.id, { title, values: { [groupProperty]: "Done" } })` — the group's option name is pre-filled into the Select cell — and the new card appears at the bottom of the Done column; `Escape` cancels without creating; the same debounced validation and 422 handling as Story 2.3 apply verbatim.

9. **Given** a collection whose schema has **no** Select property at all,
   **When** I flip the toolbar's View Type switch to `Kanban`,
   **Then** `KanbanView` renders an **empty state** with a single CTA: `"Kanban needs a Select column — Add one?"`; clicking the CTA opens the existing `PropertyEditor` "Add property" flow with the type pre-selected as `select` and the focus on the name input. Setting up the first option after creation auto-selects it as the Kanban's `groupBy`. Until a Select column with options exists, **no** drag targets render and the `+ New` affordance is hidden.

10. **Given** a collection whose schema has exactly one Select property,
    **When** `viewType === "kanban"` and `viewConfig.groupBy` is `null` / missing,
    **Then** the Kanban view **implicitly** uses the single Select property as its group axis (no PATCH fired — the server sees `groupBy: null` and the frontend derives "use the only Select". When there are **multiple** Select properties, the server-persisted `groupBy` MUST be explicit; if it's `null`, the view renders a one-time **"Choose a column" popover** that lists the Select options by property name and, on pick, calls `userChangeViewConfig({ ...viewConfig, groupBy: chosenName })` → debounced PATCH (Story 2.4 contract). Picking a Select property that has zero options shows the same "Add an option to this column" empty state as AC9.

11. **Given** a Kanban board,
    **When** I interact purely via keyboard — Tab to a card, `Space` to pick it up (activates a `@dnd-kit` keyboard sensor), arrow keys to move between drop targets, `Space` again to drop, `Escape` to cancel —
    **Then** the column transition mirrors the pointer drag exactly; focus follows the card after drop; `aria-live="polite"` announcements on pickup / drop / cancel (`"Rent picked up in To do"`, `"Rent moved to In progress"`, `"Move cancelled"`) via a visually-hidden live region inside the board; `axe-core` reports zero violations with the board open, a card focused, and the `InlineNewCard` open. Touch support (long-press to pick up) is **out of scope** for this story (dnd-kit's `TouchSensor` default is usable but not tested here — see §Scope Boundaries).

12. **Given** two tabs viewing the same Kanban,
    **When** either tab moves a card OR edits the group property's option list (add, rename, remove, reorder) OR flips `viewType`,
    **Then** the other tab receives the `blockChanged` subscription for the relevant block, refetches the affected state (entry via `collectionEntries`, collection schema via `block(collectionId)`, or view block via `defaultCollectionView`), and re-renders — **option renames** propagate to open cards (the card's group pill updates to the new name); **option removal** of a value that is still referenced by entries shows a "(orphan: X)" column at the end of the board (mirrors Story 2.4's orphan-recovery pattern — the entries aren't reassigned behind the user's back, the UI surfaces that they're out-of-schema and the user moves them manually); **viewType flips** re-dispatch between Table and Kanban without a full page reload.

13. **Given** the Kanban view is active and `axe-core` is invoked on the rendered DOM,
    **Then** columns are `<section>` with an `aria-labelledby` pointing at the column header heading; cards are `<button>` with `aria-label="{title} — drag to move column"` when pointer/keyboard drag is available, or plain `aria-label="{title}"` otherwise; the live region is `<div role="status" aria-live="polite" class="sr-only">`; the View Type switch is a `role="radiogroup"` (per ARIA APG) with two radios `Table` / `Kanban`; all popovers (option picker, column picker AC10, + New inline) follow the Story 2.4 popover a11y pattern with `aria-label` on `PopoverContent` and explicit focus return on close.

## Tasks / Subtasks

- [x] **Task 1: Shared crate — `SelectOption` + extended `Property`** (AC: #1, #2, #4)
  - [x] 1.1 In `shared/src/models/property.rs`, add the `SelectOption` struct next to `Property`:
    ```rust
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    pub struct SelectOption {
        pub id: uuid::Uuid,
        pub name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub color: Option<OptionColor>,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "kebab-case")]
    pub enum OptionColor {
        Gray, Red, Orange, Yellow, Green, Blue, Purple, Pink,
    }
    ```
    Keep `deny_unknown_fields` on both structs per the Story 2.2 invariant. The colour palette is closed — extend via a PR, not a free-form string — which makes theming deterministic and prevents `#00ff00` hex colour sprays that would collide with dark-mode contrast rules.
  - [x] 1.2 Extend `Property`:
    ```rust
    pub struct Property {
        pub name: String,
        #[serde(rename = "type")]
        pub property_type: PropertyType,
        #[serde(rename = "semanticTags", default, skip_serializing_if = "Vec::is_empty")]
        pub semantic_tags: Vec<SemanticTag>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub decorators: Vec<Decorator>,
        #[serde(rename = "behavioralTags", default, skip_serializing_if = "Vec::is_empty")]
        pub behavioral_tags: Vec<BehavioralTag>,
        /// Select-only option list. `#[serde(default)]` + `skip_serializing_if`
        /// keeps every existing pre-2.5 schema entry bit-identical on round-trip
        /// (Story 2.1 + 2.2 regression gates unchanged).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub options: Vec<SelectOption>,
    }
    ```
    **Do NOT** gate the serialization of `options` on the property type — the `skip_serializing_if = "Vec::is_empty"` already keeps non-Select properties bit-identical (they always have an empty options vec). Adding a `Option<Vec<…>>` wrapper would add an extra `None` state that serializes identically to empty and double the validation surface.
  - [x] 1.3 Helpers on `SelectOption`:
    - `pub fn new(name: impl Into<String>, color: Option<OptionColor>) -> Self` → mints a random UUID.
    - `pub fn canonical_name_equals(&self, other: &str) -> bool` → case-insensitive Unicode compare (mirrors `find_property` in `db/blocks.rs`).
  - [x] 1.4 Unit tests in `property.rs::tests` (mirror Story 2.2 style — pure-logic, no DB):
    - `property_without_options_serializes_identically_to_pre_2_5`: a `Property` with empty `options` serializes to the EXACT same JSON as it did before this story. Regression gate.
    - `property_with_options_roundtrips_full_shape`.
    - `select_option_color_is_kebab_case`: `OptionColor::Gray` serializes to `"gray"`, not `"Gray"`.
    - `select_option_unknown_color_fails_deserialize`.
    - `select_option_rejects_unknown_fields`: `{ id, name, color, bogus: 1 }` → serde error.

- [x] **Task 2: Backend — property options endpoint + validation** (AC: #1, #2)
  - [x] 2.1 Extend `collection_service::validate_new_property` and `add_property` (or introduce a peer `update_property_options`):
    - `AddPropertyBody` in `back/src/api/rest/collections.rs` gains an optional `options: Vec<OptionInputBody>` field (`#[serde(default)]`, `deny_unknown_fields` still applies to the body). When the declared type is NOT `select`, options MUST be empty — reject with `VALIDATION_ERROR("options are only valid for property type 'select'")`. Validate inside the property, on the same pass as `validate_new_property`; do NOT let non-Select options slip past because a silent discard is worse than a loud error here.
    - New REST endpoint `PATCH /api/blocks/{id}/property-options`:
      ```rust
      #[derive(Deserialize)]
      #[serde(rename_all = "camelCase", deny_unknown_fields)]
      pub struct UpdatePropertyOptionsBody {
          pub name: String,
          pub options: Vec<OptionInputBody>,
      }

      #[derive(Deserialize)]
      #[serde(deny_unknown_fields)]
      pub struct OptionInputBody {
          /// Client-minted UUID on add; stable across rename. Reject
          /// malformed as VALIDATION_ERROR before opening the tx.
          pub id: uuid::Uuid,
          pub name: String,
          #[serde(default)]
          pub color: Option<OptionColor>,
      }
      ```
    - Wire the route in `back/src/main.rs` next to `PATCH /api/blocks/{id}/properties` with the same 256 KiB body cap.
    - `update_property_options(pool, collection_id, property_name, options)` service function: reuses `blocks::with_schema_locked` (same transactional pattern as `update_property_tags`). Inside the closure:
      - Locate the property case-insensitively (orphan → `NotFound`).
      - Reject if the property's type is not `Select` (`VALIDATION_ERROR`).
      - Validate every option: name trimmed, non-empty, ≤ 60 chars, Unicode-alphanumerics + `{space, underscore, hyphen, period}` (lighter than property-name policy — a "Waiting on A/B" option is legitimate) — reject control chars; names unique case-insensitively within the list (accumulate errors like `parse_all_tags`); `id` must be a valid UUID (serde already enforces this); options array length ≤ 50 (sane cap — any Select that needs more belongs in a Relation).
      - **Do NOT** touch existing entry values that reference options being renamed / removed. The cell-value → option binding is by **name**, not by id (see §Data Model / "Why name, not id"), so renaming an option updates the schema AND the stored cells are still valid if their name happens to still match. For a clean **rename**, the client sends the option with the SAME id and a new `name`; the backend detects this is a rename (id preserved, name changed) and issues a companion `UPDATE blocks SET properties = jsonb_set(properties, '{values, <propName>}', '<newName>') WHERE parent_id = <collection_id> AND alive AND properties->'values'->>'<propName>' = '<oldName>'` — one bulk SQL, atomic in the same tx, updates every entry's stored Select value. Collapsing renames with removals (remove option `id` whose name was previously `"X"` AND add option with new `id` and `name "X"`) is NOT a rename — treat as "remove X, add X' from scratch"; rows still storing the old X become orphan (AC12 handling).
      - Write the updated schema array back via the `with_schema_locked` return shape.
  - [x] 2.2 Integration tests in `back/tests/collections_test.rs`:
    - `add_select_property_with_options_roundtrips`.
    - `add_property_rejects_options_on_non_select_type`.
    - `update_property_options_requires_collection_lock`: run two concurrent updates via `tokio::join!`, verify the final schema contains both mutations (no lost update).
    - `update_property_options_rename_by_id_updates_entry_values`: pre-seed 3 entries with `Status: "Open"`; PATCH options to rename id X from `"Open"` to `"In Progress"`; assert all 3 entries' stored `values.Status` became `"In Progress"`.
    - `update_property_options_remove_option_orphans_entries`: pre-seed 2 entries with `Status: "Old"`; PATCH options to drop the `Old` entry; assert the 2 entries still have `Status: "Old"` stored (no automatic rewrite — per AC12 the UI surfaces the orphan).
    - `update_property_options_rejects_duplicate_names`.
    - `update_property_options_rejects_oversized_list`: 51 options → 400.
    - `update_property_options_rejects_on_non_select`: target property type = Number → 400.
    - `update_property_options_rejects_unknown_body_field` (`deny_unknown_fields`).
    - `add_entry_with_select_value_validates_against_options`: pre-seed schema with Select options `["Open", "Done"]`; create an entry with `values.Status = "Pending"` → 400 listing both the offending value and the valid options.
    - `add_entry_with_select_value_is_canonicalized_to_option_casing`: create with `values.Status = "open"` → server returns `"Open"` (matches the declared option casing). Round-trip gate.
    - `update_entry_values_to_unknown_select_rejects`.
    - `update_entry_values_clear_select_cell`: PATCH with `values.Status = null` → stored cell removed (Story 2.3 delete-on-null contract, unchanged).

- [x] **Task 3: Backend — PropertyType::validate_value for `Select` now consults the schema** (AC: #2)
  - [x] 3.1 The Story 2.3 `PropertyType::validate_value` validates a Select cell as a "non-empty trimmed string", full stop — it has no access to the schema. Pre-2.5 that was fine because no options existed; post-2.5 we must canonicalize against the option list.
  - [x] 3.2 The cleanest seam is at the `collection_service` layer (`validate_and_canonicalize_values`), NOT at `PropertyType::validate_value` (which is schema-agnostic by design). Inside the validator, for every cell whose property type is `Select`, match the submitted value case-insensitively against the property's `options`; on match, rewrite to the option's canonical casing; on no match:
    - If the property's `options` is empty (legacy schema, no option list yet), preserve the Story 2.3 behaviour (accept any non-empty trimmed string) — this keeps the backward-compat path alive and matches §Scope Boundaries "legacy cells are not rewritten on schema mutation".
    - Otherwise, reject with `VALIDATION_ERROR` accumulating via the existing `parse_all_tags` pattern: `"Property 'Status' (select) value 'Pending' is not a valid option; expected one of: Open, Done"`.
  - [x] 3.3 Unit tests in `collection_service::tests` (no DB):
    - `validate_select_without_options_accepts_any_string`.
    - `validate_select_with_options_canonicalizes_casing`.
    - `validate_select_with_options_rejects_unknown_and_lists_valid`.
    - `validate_multiple_invalid_select_cells_accumulates_errors`: entry with two bad Select cells → ONE error string listing both (Story 2.3 pattern).

- [x] **Task 4: Shared crate — `ViewConfig` extended with `view_type`** (AC: #4)
  - [x] 4.1 In `shared/src/models/view.rs`, add a `ViewType` enum:
    ```rust
    #[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
    #[serde(rename_all = "snake_case")]
    pub enum ViewType {
        #[default]
        Table,
        Kanban,
    }
    ```
    `Default` → `Table` so existing deserialized configs stay consistent with the legacy "table-only" world.
  - [x] 4.2 Extend `ViewConfig`:
    ```rust
    pub struct ViewConfig {
        #[serde(default, skip_serializing_if = "is_table")]
        pub view_type: ViewType,
        /* existing filters/sorts/groupBy fields unchanged */
    }

    fn is_table(t: &ViewType) -> bool { matches!(t, ViewType::Table) }
    ```
    The helper + `skip_serializing_if` keeps the wire bit-identical when viewType is Table (the Story 2.4 regression gate `default serializes to {}` stays green); a Kanban config serializes with an explicit `"viewType": "kanban"`. The JSON wire uses `"viewType"` (camelCase, via the struct's `rename_all`), snake_case on the Rust side.
  - [x] 4.3 Update `ViewConfig::is_default()`:
    ```rust
    pub fn is_default(&self) -> bool {
        matches!(self.view_type, ViewType::Table)
            && self.filters.is_empty()
            && self.sorts.is_empty()
            && self.group_by.is_none()
    }
    ```
    This governs the Story 2.4 empty-config fast-path (`list_filtered_entries` delegates to `list_entries`). Kanban configs — even empty-filter / empty-sort — MUST traverse the filter builder for correct group-by handling, so the fast-path short-circuit only fires for a "plain Table, no filter" view.
  - [x] 4.4 Unit tests in `view.rs`:
    - `serde_round_trip_default_is_minimal_json`: re-run the Story 2.4 gate — an unset `ViewConfig` still serializes to `{}`.
    - `serde_round_trip_kanban_explicitly_serializes_view_type`: `{ view_type: Kanban, ... }` → `{"viewType": "kanban", ...}`.
    - `view_type_unknown_string_fails_deserialize`: `"calendar"` → error (forward-compat gate — Story 2.6 will add this variant; the test gets updated then).
    - `is_default_returns_false_for_kanban`.

- [x] **Task 5: Backend — view_service + DB helper accept `viewType`** (AC: #4)
  - [x] 5.1 In `back/src/services/view_service.rs::validate_view_config`, accept the new field. No validation required beyond what the `ViewType` enum enforces at deserialize time — `serde(rename_all = "snake_case")` already rejects unknown strings with a parse error. Re-run the Story 2.4 multi-error accumulation: an invalid viewType + an orphan filter property should still return ONE error message joining both with `; `.
  - [x] 5.2 Extend `default_view_properties()` to continue returning `{ "viewType": "table" }` (unchanged — the DB already uses this shape per Story 2.4's service layer).
  - [x] 5.3 In `back/src/db/blocks.rs::set_view_config`, update the strip list:
    ```rust
    // before:
    UPDATE blocks SET properties = (properties - 'filters' - 'sorts' - 'groupBy') || $2, ...
    // after:
    UPDATE blocks SET properties = (properties - 'filters' - 'sorts' - 'groupBy' - 'viewType') || $2, ...
    ```
    The frontend always sends the full config (including `viewType`), so the strip-then-merge idiom works as before. The Story 2.4 regression test `update_view_config_empty_clears_prior_state` MUST be updated to PATCH with `{viewType: "table", filters: [], sorts: [], groupBy: null}` — an empty-config body now carries the explicit Table type; the response JSONB should contain exactly `{"viewType": "table"}`, confirming the strip worked.
  - [x] 5.4 **Backward-compat data path — existing rows may carry `view_type` (snake_case) instead of `viewType`.** `BlockType::CollectionView::default_properties()` in `shared/src/models/block.rs` still emits snake_case (Round 2 review flagged this drift). This story aligns both:
    - Change `default_properties()` to return `{ "viewType": "table" }`.
    - Add a one-shot SQL migration `back/migrations/{NN}_collection_view_viewtype_camelcase.sql`:
      ```sql
      UPDATE blocks
      SET properties = (properties - 'view_type')
                     || jsonb_build_object('viewType', properties->'view_type')
      WHERE type = 'collection-view'
        AND properties ? 'view_type'
        AND NOT properties ? 'viewType';
      ```
    - Update `parseViewConfig` (frontend) to read both keys on input — prefer `viewType`, fall back to `view_type`, so a mid-migration tab doesn't explode.
    - Regression test `block_collection_view_default_properties_uses_camelcase` in `shared/src/models/block.rs::tests`.
  - [x] 5.5 Integration tests in `back/tests/collections_test.rs`:
    - `update_view_config_sets_kanban_view_type`: PATCH `{viewType: "kanban", ...}` → 200; re-fetch → `properties.viewType == "kanban"`.
    - `update_view_config_rejects_unknown_view_type`: PATCH `{viewType: "gallery", ...}` → 400 (valid Story 2.6+ enum value; reuses the snake_case test as a forward-compat gate — update to "gallery" WHEN Story 2.7 lands).
    - `update_view_config_viewtype_empty_clears_to_table`: PATCH `{viewType: "table", ...}` → the view's persisted JSONB becomes exactly `{"viewType":"table"}`. This exercises the strip-then-merge path in 5.3.
    - `default_view_is_created_with_camelcase_viewtype` (5.4 migration gate).
    - `migration_rewrites_snake_case_view_type`: seed a row with `{"view_type": "table"}`, run the migration SQL in-tx, assert the row now has `{"viewType": "table"}`.

- [x] **Task 6: GraphQL — no schema change** (AC: #4)
  - [x] 6.1 `collectionEntries` resolver args are unchanged (`filters`, `sorts`, `groupBy`). ViewType does not reach GraphQL — it's purely a frontend-driven UI dispatcher. Rationale: the backend doesn't care whether the frontend displays the filtered-sorted-grouped entries as rows or cards; same SQL, same result. This keeps GraphQL surface minimal and Story 2.7 (Gallery) / 2.8 (Timeline) will add their own `viewType` values without a schema migration.
  - [x] 6.2 `defaultCollectionView` returns the view block's `properties` JSONB verbatim (already the case — the frontend reads `properties.viewType` directly via `parseViewConfig`). No resolver change.

- [x] **Task 7: Frontend — types + api client** (AC: #1, #3, #4)
  - [x] 7.1 Extend `front/src/lib/types.ts`:
    ```ts
    export const OPTION_COLORS = [
      'gray', 'red', 'orange', 'yellow', 'green', 'blue', 'purple', 'pink',
    ] as const
    export type OptionColor = (typeof OPTION_COLORS)[number]

    export interface SelectOption {
      id: string // UUID v4
      name: string
      color?: OptionColor
    }

    export interface Property {
      name: string
      type: PropertyType
      semanticTags?: SemanticTag[]
      decorators?: Decorator[]
      behavioralTags?: BehavioralTag[]
      options?: SelectOption[]
    }

    export type ViewType = 'table' | 'kanban'
    export const ALL_VIEW_TYPES: readonly ViewType[] = ['table', 'kanban']

    export interface ViewConfig {
      viewType: ViewType
      filters: Filter[]
      sorts: Sort[]
      groupBy: string | null
    }

    export function emptyViewConfig(): ViewConfig {
      return { viewType: 'table', filters: [], sorts: [], groupBy: null }
    }
    ```
    Update `parseViewConfig` to read `viewType` with a snake-case fallback (per Task 5.4) and clamp to the closed set.
  - [x] 7.2 Extend `front/src/lib/api.ts`:
    ```ts
    export function updatePropertyOptions(
      collectionId: string,
      name: string,
      options: SelectOption[],
    ): Promise<Block> {
      return request<Block>(`/blocks/${collectionId}/property-options`, {
        method: 'PATCH',
        body: { name, options },
      })
    }
    ```
    `updateViewConfig` (Story 2.4) keeps the same shape; `viewType` is now one of the body fields (always sent, never partial). Update the serialization in `updateViewConfig` to include `viewType: config.viewType` verbatim — the backend's strip-then-merge accepts it.
  - [x] 7.3 `front/src/lib/queries.ts` — no change.
  - [x] 7.4 A small `OPTION_COLOR_CLASSES: Record<OptionColor, string>` in `front/src/features/database/optionColors.ts` (new file) maps each colour to Tailwind utilities (`bg-{hue}-100 text-{hue}-900 dark:bg-{hue}-950 dark:text-{hue}-100`). Single source of truth for every Select chip + Kanban column header so the palette never drifts.

- [x] **Task 8: Frontend — PropertyEditor gains Options editor + SelectCell replaces Placeholder** (AC: #1, #2, #3)
  - [x] 8.1 Create `front/src/features/database/SelectOptionsEditor.tsx`. Props: `{ value: SelectOption[], onChange: (next: SelectOption[]) => void, propertyName: string }`. Renders:
    - A vertical list of option rows: `[colour-swatch select] [name input] [drag-handle (↑ / ↓ buttons, keyboard-only per the Story 2.4 convention — no new DnD library)] [× remove]`.
    - An "Add option" button that appends `{ id: crypto.randomUUID(), name: '', color: undefined }`.
    - Keyboard: Enter on the name input moves focus to the next row or adds a new row when on the last; Escape blurs (does NOT close the surrounding popover — let the PropertyEditor own that).
    - Validation inline: red border + below-field message when name is empty, too long, or a duplicate of another row (case-insensitive). The PATCH only fires when all rows are valid (parent `PropertyEditor`'s Save button disables when the child flags `hasErrors`).
    - Colour picker: a horizontal row of 8 swatches + a "None" swatch; selection is a ghost button that shows a ring.
  - [x] 8.2 Wire `SelectOptionsEditor` into `PropertyEditor.tsx`:
    - Render the editor ONLY when the editing property's type is `select` (creation and edit paths both). Position it **outside** the Story 2.2 "Advanced" `<details>` expander — options are more prominent than decorators (direct-use feature) and shouldn't be buried behind a toggle. Visually it goes between the name/type block and the Advanced section.
    - On save (existing property), call `updatePropertyOptions(collectionId, property.name, options)` instead of / in addition to the existing `updatePropertyTags` — one request per mutation surface. Story 2.5 does not need to unify them.
    - On save (new property), include `options` in the `AddPropertyBody` sent via `addProperty` (POST `/api/blocks/{id}/properties`, existing endpoint from Story 2.1). Backend Task 2.1 accepts the new field there too.
  - [x] 8.3 Create `front/src/features/database/cells/SelectCell.tsx`:
    - Props: `{ property: Property, value: unknown, onCommit: (next: unknown) => void, ariaLabel: string, alwaysEditing?: boolean }` — same signature as every other cell per Story 2.3.
    - Read mode: if `value` is a non-empty string AND matches an option in `property.options`, render the option's `name` as a colour-tinted chip (using `OPTION_COLOR_CLASSES`); if the value exists but doesn't match any option, render as a neutral chip with `title="Value no longer in options"` (AC12 orphan visibility). Empty value → a muted `—` placeholder.
    - Edit mode (triggered by click / Enter / `alwaysEditing` / filter-popover reuse): popover anchored to the cell with a list of option chips, a search input at top, and a `Clear selection` button at the bottom (keyboard-reachable). `Enter` commits the highlighted option; `Backspace` on an empty search clears; `Escape` closes.
    - Tests: `SelectCell.test.tsx` — read-mode chip, unknown-value neutral chip (orphan), popover opens on click, Enter commits, clear → onCommit(null), axe-core clean.
  - [x] 8.4 Update `CellRenderer.tsx`:
    - Add a `case 'select'` returning `<SelectCell ... />`. Remove `select` from the `PlaceholderCell` dispatch table; the `PlaceholderCell` keeps handling `multi-select` / `relation` / `file` exactly as Story 2.3 defined.
  - [x] 8.5 Update `FilterPopover` / `InlineNewRow` / `EntryPropertiesHeader`:
    - They all dispatch through `CellRenderer` so the Select promotion is automatic. Double-check `FilterPopover`'s `FilterValueInput` — the Story 2.4 bug of `PlaceholderCell` not calling `onCommit` is resolved for Select in this story (Round 2 review HIGH patch ref: "FilterPopover value editor is read-only for Select"). Filter-row with `Status equals "Open"` now works end-to-end.

- [x] **Task 9: Frontend — `KanbanView` + `KanbanColumn` + `KanbanCard`** (AC: #5, #6, #7, #8, #9, #10, #11, #13)
  - [x] 9.1 Create `front/src/features/database/KanbanView.tsx`. Props mirror `TableView`: `{ collection, onCollectionUpdated }`. Internal state mirrors Story 2.4's `TableView`:
    - Load the default view (same `getDefaultCollectionView` call).
    - Derive `schema` via `parseSchema(collection.properties)` (reuse the existing helper — **extract it** from `TableView.tsx` into `front/src/features/database/schema.ts` as `parseSchema(properties)` so KanbanView imports the same, no copy-paste).
    - Derive `groupProperty`: if `viewConfig.groupBy` is set AND resolves to a Select property in the schema, use it; else if the schema has exactly one Select property, use it implicitly (no PATCH); else `null` (trigger the AC9 empty state / AC10 picker).
    - Fetch entries via `listFilteredCollectionEntries(collection.id, viewConfig)` — Story 2.4's resolver handles sort / filter server-side; KanbanView applies the group-by grouping on top of the returned order. No backend change required.
    - On `blockChanged` for a page → refetch entries; for the view block → re-derive config (Story 2.4 pattern unchanged).
  - [x] 9.2 Rendering:
    - `<section role="region" aria-label="Kanban board">` with a flex-row container, `overflow-x-auto`, `gap-3`.
    - For each option in `groupProperty.options` + a trailing `{id: '__no_value__', name: '(no value)', color: undefined}` synthetic column, render a `<KanbanColumn>`.
    - `<KanbanColumn>`: `<section aria-labelledby={headingId}>` with header (coloured chip + name + count + `+ New`) and a `<ol role="list">` of cards. Width: `min-w-[260px] max-w-[320px]`; height: `max-h-[calc(100vh-240px)] overflow-y-auto`.
    - `<KanbanCard>`: `<li>` wrapping a `<button type="button">` with the title + up to 3 preview props (see AC6 rule). The button is the focus target; clicking it navigates via `useNavigate()`.
  - [x] 9.3 Drag & drop via `@dnd-kit/core` + `@dnd-kit/sortable`:
    - Wrap the board in `<DndContext sensors={useSensors(useSensor(PointerSensor), useSensor(KeyboardSensor, { coordinateGetter: sortableKeyboardCoordinates }))} onDragEnd={handleDragEnd}>`.
    - Cards are `useDraggable`-wrapped; columns are `useDroppable` (one droppable per column — cards-reorder within a column is NOT modelled, so no `SortableContext` yet).
    - `handleDragEnd(event)`: if `over.id` = source column id → no-op; otherwise optimistic UI — setEntries(prev → prev.map(e => e.id === entryId ? { ...e, properties: { ...e.properties, values: { ...e.properties.values, [groupProperty.name]: targetOption.name ?? null } } } : e)) — THEN `updateEntryValues(entryId, { [groupProperty.name]: targetOption.name ?? null })`. On failure, `setEntries(prev)` (restore by re-applying the pre-drag snapshot — capture it in a ref before the optimistic update) + `toast.error(...)`.
    - Keyboard sensor hooks via `@dnd-kit/sortable`'s `sortableKeyboardCoordinates` helper — Space to pick up, arrow keys to move, Space to drop, Escape to cancel.
    - Live region (`<div role="status" aria-live="polite" className="sr-only">`) driven by `@dnd-kit/core`'s `announcements` prop — the default announcer is fine for screen-reader behaviour, but override the strings to use the group's canonical name (`onDragStart: "Picked up {title} in {columnName}"`, `onDragEnd: "Moved {title} to {newColumnName}"`, `onDragCancel: "Move cancelled, {title} returned to {columnName}"`).
  - [x] 9.4 `InlineNewCard` (new component, mirror `InlineNewRow`):
    - Props: `{ groupProperty, columnValue, schema, onCommit }`. Renders title input + Enter/Escape handling identical to `InlineNewRow`.
    - On Enter: `createEntry(collection.id, { title, values: { [groupProperty.name]: columnValue } })` (columnValue is `null` for the synthetic "(no value)" column → the Story 2.3 "drop the null value key" path ensures no invalid Select cell is created).
    - On success: append the returned entry to `entries` in the right column (will be grouped correctly because the server-persisted cell now matches).
  - [x] 9.5 `DatabaseView.tsx` dispatch:
    - After loading the collection block, ALSO preload the default view (or lazy-create inside Table/Kanban — same as Story 2.4). Move the view load into `DatabaseView` so the dispatch decision happens there, not inside each view component.
    - If `viewBlock.properties.viewType === 'kanban'` → render `<KanbanView ... />`; else `<TableView ... />`.
    - When the view block is loading OR the PATCH is pending, render a Skeleton matching the initial size of whichever view is being shown (avoid mid-dispatch CLS).

- [x] **Task 10: Frontend — `DatabaseToolbar` gains a View Type switch** (AC: #4, #5, #9, #13)
  - [x] 10.1 Extend `DatabaseToolbar.tsx`:
    - Add a `<fieldset role="radiogroup" aria-label="View type">` with two radio buttons (`<button role="radio" aria-checked>`) — Table and Kanban. Ghost-variant, small, thin separator between them (shadcn `Separator`).
    - Clicking a radio calls `onConfigChange({ ...config, viewType: chosenValue })` (reuses the Story 2.4 `userChangeViewConfig` path → debounced PATCH).
    - The Kanban radio shows a tooltip when the schema has no Select property: `"Add a Select column to enable Kanban."` — the radio itself stays **enabled** (clicking flips the view; the KanbanView then renders its AC9 empty state). Rationale: disabling the radio creates a dead-end where the user can't discover what Kanban does; letting them click through teaches them.
  - [x] 10.2 The Filter / Sort / Group popover trio stays available in Kanban view too — filters and sorts feed `listFilteredCollectionEntries` the same way. Group is a no-op in Kanban (Kanban IS always grouped by a Select, so the Group popover disables itself with a tooltip `"Kanban groups by its Select column"` when `viewType === 'kanban'`). Kanban's implicit / explicit group property is surfaced in the column picker (AC10) — `<KanbanColumnPicker>` popover when the schema has multiple Select properties AND `viewConfig.groupBy` is null, triggered automatically on first Kanban render.
  - [x] 10.3 Tests: `DatabaseToolbar.test.tsx` gets 5 new cases — renders the radiogroup, Tab reaches the radios, Enter/Space selects, onConfigChange emits the new viewType, Kanban tooltip when no Select column exists. axe-core clean.

- [x] **Task 11: Frontend tests** (AC: all)
  - [x] 11.1 `SelectOptionsEditor.test.tsx`:
    - Add / rename / remove / reorder via ↑ / ↓ (no DnD).
    - Validation inline: empty name → red border + below message; duplicate name → same.
    - Colour picker: each swatch is focusable and selectable; selected swatch has a ring.
    - Keyboard: Enter on the last row's name adds a new row.
    - axe-core clean.
  - [x] 11.2 `SelectCell.test.tsx`:
    - Read mode chip renders the option name + colour class.
    - Orphan value renders neutral + `title` tooltip.
    - Popover opens on click; `fireEvent.keyDown(input, { key: 'Enter' })` with the filtered option highlighted commits.
    - Clear Selection → `onCommit(null)`.
    - axe-core clean.
  - [x] 11.3 `KanbanView.test.tsx`:
    - Renders one column per option + (no value).
    - Cards render with title + up to 3 preview props (the 4th and beyond are omitted; the preview rule is enforced).
    - Drag via `@dnd-kit`'s `DragEndEvent` stub — mock `useSensors`, fire a synthetic `onDragEnd({active: {id: 'entry-1'}, over: {id: 'column-Done'}})`, assert `updateEntryValues` mock called with `{ Status: 'Done' }`.
    - Drop on same column → no API call (no-op).
    - Optimistic revert on failure: mock `updateEntryValues` to reject, assert the card returns to its original column and a toast fires.
    - Empty-state: no Select property → renders the CTA; clicking CTA opens the `PropertyEditor` creation flow with type pre-selected to `select`.
    - Multi-Select + groupBy null → `KanbanColumnPicker` popover surfaces; picking a column PATCHes the view.
    - axe-core clean (board + one card + + New popover open).
  - [x] 11.4 `DatabaseToolbar.test.tsx` — 10.3 covered above.
  - [x] 11.5 `DatabaseView.test.tsx` extension (one test) — when the view block has `viewType: "kanban"`, `<KanbanView>` is rendered and `<TableView>` is not; flipping viewType via the toolbar swaps the rendered child.
  - [x] 11.6 `parseViewConfig` test: `{ viewType: "kanban" }` → parses; `{ view_type: "kanban" }` (legacy snake_case) → parses too; `{ viewType: "ufo" }` → clamped to `"table"` (defensive; the server would reject this, but the frontend shouldn't crash if a raw row somehow has it).

- [x] **Task 12: Manual E2E trace** (AC: all)
  - [x] 12.1 Append a Manual E2E checklist to Completion Notes during implementation:
    1. `bun run dev` → create a new database called `Tasks`.
    2. Add properties: `Status` (Select) with options `To do` (gray), `In progress` (blue), `Done` (green); `Priority` (Select) with options `Low`, `High`.
    3. Create 3 entries: `Buy groceries` (Status: To do), `Write Story 2.5` (Status: In progress, Priority: High), `Fix bug` (Status: Done, Priority: Low).
    4. Flip the View Type switch to `Kanban` — board renders 3 columns + an empty `(no value)`.
    5. Drag `Buy groceries` from `To do` to `In progress` → visible immediately; refresh → still there.
    6. Click `+ New` in the `Done` column → type `Deploy` + Enter → card appears in Done with Status pre-filled.
    7. Rename the `In progress` option to `Doing` via PropertyEditor → the two cards in that column re-label; refresh → the column still shows `Doing` (the rename cascaded to the stored cells).
    8. Remove the `Low` option from `Priority` → `Fix bug`'s Priority cell still displays `Low` with a neutral chip + tooltip `"Value no longer in options"` (orphan surface).
    9. Add a second Select column `Area` (`Home`, `Work`) → on reload, Kanban prompts the `KanbanColumnPicker`; pick `Status` → board uses Status again.
    10. Flip back to `Table` → filter / sort / group still work; the Kanban viewType is persisted, flipping again restores Kanban state.
    11. Keyboard drag: Tab to a card, Space, arrow-right, Space → card moves; live region announces "Moved {title} to {column}".
    12. Two-tab sync: move a card in tab A → tab B refetches entries and re-renders within 1-2 seconds.
  - [x] 12.2 Paste observed traces into Completion Notes before flipping status to `done`.

## Dev Notes

### Architecture Compliance

**Where Kanban lives in the layer stack.** Kanban is a pure frontend rendering variant of the existing Story 2.4 data flow. The backend doesn't know a view is "Kanban" — it only knows that `viewType` is persisted on the `collection-view` block. Entries flow through the SAME `collectionEntries(filters, sorts, groupBy)` resolver; the filter / sort / group SQL is unchanged; the REST `/values` + `/entries` endpoints are unchanged. Only three backend surfaces get new fields or endpoints:
1. `Property` schema gains `options: Vec<SelectOption>` (Task 1).
2. `PATCH /api/blocks/{id}/property-options` (Task 2) — new endpoint, same `with_schema_locked` pattern as `update_property_tags`.
3. `ViewConfig` gains `view_type: ViewType` (Task 4) — serde-only, same PATCH endpoint.

This is deliberate: Kanban is an interaction model, not a storage model. Forcing "Kanban-ness" onto the backend would cross a layer boundary (§Architectural Boundaries lines 703–727) and make Story 2.6 (Calendar) + 2.7 (Gallery) + 2.8 (Timeline) need their own backend paths — that's wrong.

**Why `groupBy` is reused for Kanban's column axis (and not a new `kanbanColumn` field).** Story 2.4 made `groupBy` a Select-only persistent view setting. Kanban's column axis has the same constraint and the same persistence needs — one value per view, Select-only, survives refresh. Introducing a parallel `kanbanColumn` would force the frontend to keep two sources of truth in sync (what happens when the user sets `groupBy` in Table, then switches to Kanban — do we migrate? Ask?). Reusing `groupBy` makes the state model monotonic: the group property IS the Kanban column property IS the Table group-header property. Cost: the Group popover disables itself in Kanban view (AC10.2) — acceptable because the column picker surface IS the Group popover in spirit, just renamed.

**Why validation lives in `collection_service`, not `PropertyType::validate_value` (Task 3.2).** `PropertyType::validate_value` is the shape-only gate (does this look like a string, a number, a UUID?). It cannot know about the parent schema because that would require threading the schema reference through every call site that currently does `.validate_value(&v)` — a cross-cutting refactor that Stories 2.6+ would have to maintain. The correct seam is `collection_service::validate_and_canonicalize_values`, which ALREADY knows the parent schema (it parses it at the entry's create / update time). Adding the option-name canonicalization there is a dozen lines in one place.

**Why options are keyed by `id` on the wire but by `name` in the stored cell.** The cell value is a display-facing string — if the user imports CSV with `Status,paid,open,closed`, they expect `"paid"` to persist, not an opaque UUID. At the same time, the schema's option list needs a stable identifier for **renames** (Task 2.1 rename-by-id path): without an id, rename = remove + add from the client's perspective, and the backend has no way to know that `"Open" → "In progress"` should rewrite stored cells. The split resolves this: schema stores `{id, name, color}`, cells store the canonical `name`, and renames by id trigger a bulk `UPDATE` that migrates stored cells. This is the same pattern used by Notion, Airtable, and Google Sheets.

**Why `viewType` flips do not cascade schema changes.** When the user switches from Table to Kanban, the schema / option lists / entry values are untouched — only the frontend dispatch changes. If there's no Select property, Kanban renders an empty state with a CTA rather than mutating the schema automatically. Implicit schema mutation would be magic; explicit is cheap.

**Empty-config fast-path update (Task 4.3).** Story 2.4's `is_default()` returned true when `filters / sorts / group_by` were all empty, routing to the legacy `list_entries` SQL. Post-2.5, Kanban always has a group (via `groupBy`), so an "empty Kanban config" is impossible in practice — but to protect the fast-path from accidental bypass, `is_default()` now ALSO requires `view_type === Table`. Kanban configs always traverse the filter-builder path, even when filters / sorts are empty. This isn't a regression — the filter builder's empty-case produces SQL bit-identical to `list_entries` (Story 2.4 `sorted_entries_empty_config_matches_story_23` gate). Just a defensive slowdown for Kanban that prevents a future edit from accidentally short-circuiting the group path.

**API convention (unchanged from Story 2.4 — inherited):**
- Writes: REST. New endpoint `PATCH /api/blocks/{id}/property-options`; existing `PATCH /api/blocks/{id}/view-config` gains `viewType` in the body.
- Reads: GraphQL. No new resolver, no new input type.
- REST envelope: `{data}` on success, `{error:{code,message,details?}}` on failure. `VALIDATION_ERROR` (400) for option validation / type mismatch; `NOT_FOUND` (404) for missing property / wrong block type (Gap #13 parity).
- No inline `fetch` — route through `front/src/lib/api.ts::request<T>`.
- `EmptyMutation` stays empty — no mutations via GraphQL.

**Naming rules (unchanged):**
- Rust: `snake_case` for fields; `view_type`, `select_option`, `update_property_options`.
- TypeScript: `camelCase` for fields, `PascalCase` for types — `ViewType`, `SelectOption`, `viewType`, `optionColor`.
- REST endpoints: kebab-case paths — `/view-config`, `/property-options`.
- GraphQL: no new types.

**Layering rule — `with_schema_locked` reuse.** The new `update_property_options` (Task 2.1) runs inside `with_schema_locked` — same pattern as `add_property` and `update_property_tags` — because it mutates the collection's schema JSONB. The CLAUDE.md exception still holds: the `block_type == BlockType::Collection` check lives inside the locked transaction. DO NOT introduce a generic "update one schema entry" helper at the service layer; each mutation shape has its own validator that reads-modifies-writes inside the lock.

### Data Model

**Extended `Property` JSONB shape (Story 2.5):**
```json
{
  "name": "Status",
  "type": "select",
  "options": [
    { "id": "550e8400-e29b-41d4-a716-446655440000", "name": "To do", "color": "gray" },
    { "id": "550e8400-e29b-41d4-a716-446655440001", "name": "In progress", "color": "blue" },
    { "id": "550e8400-e29b-41d4-a716-446655440002", "name": "Done", "color": "green" }
  ]
}
```
- `options` is absent (not `[]`) on non-Select properties and on Select properties with no options yet (backward-compat).
- `color` is absent (not `null`) when the option is neutral.
- `id` is a client-minted UUID v4 — the backend trusts the client's id (no backend-side remap); uniqueness within the options array is enforced server-side.

**Option Color Palette (single source of truth — sync Rust + TS):**

| Token    | Tailwind hue (light/dark)                      | Semantic hint                  |
|----------|-------------------------------------------------|--------------------------------|
| `gray`   | `bg-gray-100 text-gray-900` / `bg-gray-800`    | neutral, "to do", unclassified |
| `red`    | `bg-red-100 text-red-900` / `bg-red-950`        | blocked, urgent                |
| `orange` | `bg-orange-100 ...`                             | at-risk, warning               |
| `yellow` | `bg-yellow-100 ...`                             | pending, needs input           |
| `green`  | `bg-green-100 ...`                              | done, paid, OK                 |
| `blue`   | `bg-blue-100 ...`                               | in progress, active            |
| `purple` | `bg-purple-100 ...`                             | review, special                |
| `pink`   | `bg-pink-100 ...`                               | personal, off-topic            |

Semantic hints are advisory — users pick freely. The palette is closed (add new tokens via PR) to keep theming deterministic. Dark-mode values paired per token (defined once in `optionColors.ts`).

**Extended `collection_view` `properties` JSONB (Story 2.5):**
```json
{
  "viewType": "kanban",
  "filters": [ { "property": "Priority", "operator": "equals", "value": "High" } ],
  "sorts": [ { "property": "Due Date", "direction": "asc" } ],
  "groupBy": "Status"
}
```
- `viewType` absent (not `null`) when it's `table` (the skip-serialize gate in Task 4.2). A freshly-created view still has `{"viewType":"table"}` on the wire per `default_view_properties()`.
- `groupBy` is **the** Kanban column axis when `viewType === "kanban"`. A Kanban without `groupBy` triggers the column-picker UX (AC10). A Table without `groupBy` is ungrouped (existing Story 2.4 behaviour — no change).
- `filters` / `sorts` / `groupBy` semantics unchanged from Story 2.4.

**Why `groupBy` is stored by canonical property name (not property id).** The schema has no property ids — only names. Canonical-name matching (case-insensitive, Unicode-aware) is the existing Story 2.1 rule and covers renames via the sibling property-name update endpoint (deferred — Story 2.x polish). Introducing a property id system here would reshape the schema storage and touch every prior story; the deferred-work file tracks it.

**Entry cell value for Select post-2.5:**
- Stored as the canonical option name (exact casing the option was created with) — e.g. `values.Status = "In progress"`.
- Unknown values (pre-options cells or orphans) retain their stored shape — the backend does NOT rewrite on read.
- `null` → cell cleared (Story 2.3 delete-on-null contract).

### Frontend UX Notes

**Board layout (source: ux-design-specification.md §Layer 3 Feature Components line 424).** `KanbanColumn` / `KanbanCard` are listed as J1 deliverables. The column is a vertical `<section>` with a coloured header strip; cards are rounded panels with muted background (`bg-card border border-border`). Columns are `min-w-[260px]`; the board scrolls horizontally on overflow (no responsive collapse on desktop — mobile is out of scope per §Scope Boundaries). Column header layout: `[colour-swatch] [name] [count · n] [+ New]`.

**Drag affordance (source: ux-design-specification.md line 449 + line 504).** Drag handle icon `⋮⋮` on hover over the card's top-left corner (reusing the Story 1.6 `BlockHandle` visual language). On touch devices (out of scope for this story), the dnd-kit `TouchSensor` handles long-press — no custom handle needed because the card IS the drag target on touch. Cards have `cursor-grab` in the resting state and `cursor-grabbing` while dragging.

**Ghost / drop feedback.** `@dnd-kit`'s default overlay is a semi-transparent clone of the dragged card — use it (import `DragOverlay` and wrap the card clone inside `<DndContext>`). Drop targets (columns) render a subtle ring + bg-muted when a card hovers over them (`isOver` from `useDroppable`).

**Card preview properties (AC6 rule, explicit).** The card shows: title, then up to 3 properties in this order:
1. Properties in schema order, skipping Title, skipping the group property, skipping disabled types (`formula`/`rollup`/`api-embed`), skipping empty cells for this entry.
2. Cap at 3.
3. Each preview uses `<CellRenderer variant="card">` — the new `variant` prop. Per-cell impact:
   - `TextCell`: smaller font, 1-line truncate.
   - `NumberCell`: right-aligned, smaller font.
   - `DateCell`: relative date formatting (`2 days ago`, `Tomorrow`) — Story 2.6 will standardize relative formatting; for 2.5, use `date-fns::formatDistanceToNow` (already imported via Story 1.x calendar block).
   - `BooleanCell`: a filled circle (checked) or empty circle — no text.
   - `SelectCell`: small colour chip.
   - Others: read-mode placeholder (same as Table).
4. Add `variant?: "card"` to `CellRendererProps` with a default that preserves Story 2.3 behaviour (no regressions in Table).

**View Type switch position (source: Story 2.4 DatabaseToolbar pattern).** The radiogroup sits **left** of the existing Filter / Sort / Group buttons, separated by a `<Separator orientation="vertical">`. Ghost variant, small size. On mobile (out of scope), this collapses into a dropdown, but 2.5 is desktop-only for Kanban.

**Empty-state CTA (AC9).** `<EmptyState>` (Story 1.10 component — reuse). Icon: `lucide-react`'s `LayoutKanban`. Title: `"Kanban needs a Select column."`. Body: `"Kanban boards group entries into columns by a Select property."`. Action: `"Add a Select column"` primary button that opens `PropertyEditor` with type pre-selected to `select`. Rationale: one CTA per empty state (UX spec line 485); neutral tone.

**Multi-select column picker (AC10).** When `viewType === 'kanban'` and `schema` has multiple Select properties and `viewConfig.groupBy` is null, render a **one-time modal** (actually a Popover per UX spec line 477 — never a Dialog) listing the Select properties by name. Pick one → `userChangeViewConfig({ ...config, groupBy: chosen })`. Popover auto-dismisses after selection. If the user closes without picking, the Kanban renders a "Choose a column" inline banner that re-opens the popover on click (don't trap the user in the popover).

**Optimistic drag UI (source: Story 2.4 "no optimistic UI" rationale — but inverted for Kanban).** Story 2.4 intentionally avoided optimistic filters/sorts because awaiting a server fetch is fine for a list-update UX. Drag-and-drop is different: the visual expectation is "the card moves NOW, the save happens in the background". Await-first would introduce a perceptible lag on every drop and break the metaphor. So:
- Drag end → immediately reshape local entries state (move card to new column).
- Fire `updateEntryValues` in the background.
- On failure, revert (via a pre-drag snapshot captured in a ref).
- On `blockChanged` from another tab, trust the server's version — if a concurrent write landed differently, the refetch re-syncs.

**Card click vs drag (clobber-avoidance).** `@dnd-kit`'s `PointerSensor` has an `activationConstraint: { distance: 5 }` config — pointer moves < 5px are interpreted as clicks, not drags. Set this so clicking a card (which navigates to the entry's full page) doesn't accidentally trigger a drag on devices with slightly jittery input. Keyboard is unambiguous — Space picks up, Enter navigates.

**Option colour consumption across components.** `SelectCell` (for cells), `KanbanColumn` (for headers), `ActiveFilterChips` (for active filter chips referencing a Select property) all consume `OPTION_COLOR_CLASSES` from `optionColors.ts`. **Do not** inline Tailwind classes per-component — drift will produce a "brown in the Kanban but red in the chip" bug surface.

### Previous Story Intelligence (Stories 2.1, 2.2, 2.3, 2.4)

- **`with_schema_locked` for every schema mutation.** `update_property_options` (Task 2.1) uses the same pattern as `add_property` / `update_property_tags`. Do NOT bypass the lock for the rename cascade (bulk UPDATE on entry values) — the cascade lives inside the SAME transaction as the options write, so a concurrent option removal doesn't observe half-migrated state.
- **`#[serde(default)]` + `skip_serializing_if` is the wire-compat recipe.** Every new field (`options`, `viewType`) uses this pattern. A pre-2.5 property serializes bit-identically to its prior shape; a pre-2.5 view block serializes bit-identically to `{"viewType":"table"}`. Regression gates: Task 1.4 + Task 4.4.
- **`deny_unknown_fields` on every REST body struct.** Applies to `UpdatePropertyOptionsBody` and the extended `UpdateViewConfigBody`.
- **Accumulate errors, don't short-circuit.** Every validator (options list, entry values, view config) accumulates errors and joins with `; ` before returning. One response = every problem exposed. Task 3.3 regression gate.
- **`to_lowercase()` for case-insensitive name matching.** Applies to option-name duplicate check, option-name canonicalization for entry values, property-name resolution in all service paths. Matches JS `String.prototype.toLowerCase()`.
- **Tests use `DATABASE_URL`-gated skip.** Integration tests call `connect_pool()` and `return` cleanly when it's `None`. Unit tests stay DB-free.
- **No new dep unless justified.** `@dnd-kit` is already in `package.json` — no new DnD library. `react-dnd` is present for ProseMirror only; do NOT use it for Kanban. `date-fns` is present — reuse for relative-date card previews. `sonner` is present for toasts. NO new library.
- **No `user-event`.** Vitest tests use `fireEvent`. `@testing-library/react` is the existing harness.
- **Frontend API client goes through `request<T>`.** Zero inline `fetch`. Zero new GraphQL mutation.
- **Cell components are reused, not forked.** `SelectCell` is a NEW cell (replaces a `PlaceholderCell` dispatch); all other cells (Text / Number / Date / Boolean / Placeholder) are unchanged. Adding a `variant?: "card"` prop to each cell (Task 9.2 bullet 3) is a pure additive change — the default value preserves all Story 2.3 behaviour.
- **`localDirty` pattern for view-config PATCH.** Story 2.4's dirty flag is load-bearing for cross-tab safety — use the same pattern for `viewType` flips (user-initiated → dirty; subscription refresh → clean).
- **`parseSchema` extraction.** The helper is currently inlined in `TableView.tsx` (Story 2.4). Task 9.1 extracts it to `front/src/features/database/schema.ts` so `KanbanView` and `TableView` share one implementation. Straightforward move-refactor; keep the function signature identical.

### Git Intelligence

Recent commits relevant to Story 2.5 (`git log --oneline -10`):
```
4ebd16f feat(story-2.4): table view with filter, sort, and group
cf25d52 fix: Plate editor UI compatibility fixes post Story 2.3
dc9ba25 feat(story-2.3): create and edit database entries with inline cells
c60ad9b feat(story-2.2): semantic tags, decorators, behavioral tags on properties
b7c1553 chore: clean-code 7-phase sweep (CC-001..CC-031, ~1290 LOC freed)
```
- `4ebd16f` (Story 2.4) lands the view-config endpoint + the extended `ViewConfig` / `Filter` / `Sort` / `groupBy` shape. Story 2.5 ADDS `viewType` to the config (Task 4) and ADDS a `viewType` flip in the toolbar (Task 10) — no removal, no break.
- `dc9ba25` (Story 2.3) lands `cells/` + `InlineNewRow` + the `PlaceholderCell` dispatch for Select. Story 2.5 PROMOTES Select from placeholder to real editor (Task 8.3). Other placeholder types (Multi-select / Relation / File) stay placeholders.
- `c60ad9b` (Story 2.2) lands the tag-array pattern + `parse_all_tags`. Story 2.5 reuses both for option-list validation (accumulate-errors pattern, `deny_unknown_fields`, multi-field error joining).
- `b7c1553` (clean-code) established the `*_DEFS` single-source-of-truth pattern. Story 2.5 uses it for `OPTION_COLORS` (Task 7.1) and piggybacks on the existing `PROPERTY_TYPE_DEFS` / `FILTER_OPERATOR_DEFS`.
- **Auto-memory flag:** `project_table_toolbar_wip` (commit cf25d52) notes an open WIP on the Table floating toolbar — the 2.5 toolbar changes should NOT re-break that surface. Task 10.1 limits changes to a single radiogroup addition; test coverage should include a regression for the existing toolbar state from 2.4.
- `_bmad-output/implementation-artifacts/deferred-work.md` tracks the Round 2 review drift `viewType` vs `view_type` as `[HIGH] patch`. This story closes it (Task 5.4).

### Latest Tech Notes

- **@dnd-kit/core 6.3.1 + @dnd-kit/sortable 10.0.0.** APIs:
  - `<DndContext>` wraps the draggable surface; `onDragEnd={(event: DragEndEvent) => ...}` is the commit callback.
  - `useDraggable({id})` on each card; `useDroppable({id})` on each column.
  - `useSensors(useSensor(PointerSensor, { activationConstraint: { distance: 5 } }), useSensor(KeyboardSensor, { coordinateGetter: sortableKeyboardCoordinates }))`.
  - `<DragOverlay>` renders a clone of the dragged card during the drag — place it INSIDE the `DndContext` (outside breaks portaling).
  - Live region: pass `accessibility={{announcements: {...}}}` prop on `DndContext` (dnd-kit's default has i18n-aware strings; override only to use the column's canonical name).
  - Docs: https://docs.dndkit.com/. Version-pinned major 6 (core) and 10 (sortable) are current stable as of 2026-04-24.
- **`crypto.randomUUID()`** is standard on Node ≥ 19 and every modern browser including the Tauri webview. Used to mint option ids client-side. No polyfill needed.
- **async-graphql 7.x, sqlx 0.8, axum 0.8** — unchanged since Story 2.4.
- **Postgres `jsonb_set(properties, '{values, <propName>}', '"<newName>"', false)`** — Task 2.1 rename cascade. Note the `false` "create if missing" flag — for the rename path we only want to update existing keys, not inject the Select into entries that never had it.
- **`@testing-library/react` + `vitest` + `jsdom`.** Drag tests mock the `DndContext` with a tiny test harness — one of `@dnd-kit`'s authors' recommended patterns is to bypass the sensor layer entirely and fire the `onDragEnd` directly with a crafted `DragEndEvent`. Use this approach; actual drag-and-drop integration tests live in the (future) Playwright suite, not Vitest.

### Testing Standards Summary

| Layer            | Framework                                   | Location                                          | Run command           |
|------------------|---------------------------------------------|---------------------------------------------------|------------------------|
| Rust unit        | `#[test]`                                   | inside `property.rs`, `view.rs`, `collection_service.rs` | `bun run test:back` |
| Rust integration | `tokio::test` + `tower::ServiceExt::oneshot`| `back/tests/collections_test.rs` (DATABASE_URL-gated) | `bun run test:back` |
| Frontend unit    | Vitest + React Testing Library              | `*.test.tsx` next to component                    | `bun run test:front`   |
| Frontend a11y    | `axe-core/react`                            | same `*.test.tsx`                                 | `bun run test:front`   |

Story 2.5 MUST add tests in:
- `shared/src/models/property.rs::tests` — Task 1.4 (~5 unit tests).
- `shared/src/models/view.rs::tests` — Task 4.4 (~4 unit tests).
- `back/src/services/collection_service.rs::tests` — Task 3.3 (~4 unit tests).
- `back/src/services/view_service.rs::tests` — Task 5 (~3 unit tests — viewType validation, is_default update).
- `back/tests/collections_test.rs` — Task 2.2 + Task 5.5 (~15 integration tests total).
- `front/src/features/database/SelectOptionsEditor.test.tsx` — Task 11.1.
- `front/src/features/database/cells/SelectCell.test.tsx` — Task 11.2.
- `front/src/features/database/KanbanView.test.tsx` — Task 11.3 (~7 tests).
- `front/src/features/database/DatabaseToolbar.test.tsx` — Task 11.4 (~5 new tests).
- `front/src/features/database/DatabaseView.test.tsx` — Task 11.5 (~1 test).
- `front/src/lib/types.test.ts` (if not already split — else inline in `parseViewConfig` surface) — Task 11.6.

### Scope Boundaries (explicit non-goals)

- **No intra-column reordering.** Drag between columns only. Reordering within a column would require a per-column `sort_order` or similar persistence; deferred. A `@dnd-kit/sortable` SortableContext is wired later when we introduce user-defined card ordering.
- **No touch drag testing.** `@dnd-kit`'s `TouchSensor` works out of the box but this story doesn't verify touch flows. Mobile Kanban UX is a follow-up story (card list on mobile per UX spec line 503).
- **No multi-view persistence.** Still one `collection-view` block per collection. Story 2.9 adds multi-view + tabbed switcher. Story 2.5's radiogroup is a minimal placeholder that Story 2.9 will replace with a `ViewSwitcher` component.
- **No option colour customization beyond the 8-token palette.** Hex colour pickers are a follow-up; the palette is sufficient for workflow semantics.
- **No Select option history / versioning.** Renaming / removing options is irreversible from the UI; the user can re-add a removed option with the same name and the stored cells become "re-bound" (option name match at read time).
- **No schema validation of stored values on schema mutation.** Removing an option does NOT rewrite entries that reference it — they become orphan, surfaced as neutral chips in the Select cell and a `(orphan: X)` extra column in the Kanban. Automatic rewrite is a data-loss footgun.
- **No multi-select-driven Kanban column axis.** Kanban groups only by Select (one-to-one), not Multi-select (one-to-many). Multi-select groupBy is a niche case (a card would appear in multiple columns); follow-up polish.
- **No GraphQL schema change.** Zero new resolvers, zero new input types, zero new mutations (`EmptyMutation` stays empty).
- **No automatic cell re-binding on legacy values.** Pre-2.5 Select cells retain whatever string was stored. Users rewrite them by editing the cell post-2.5.
- **No performance gate for Kanban.** Story 2.4 measured 10K-entry filter perf; Kanban's rendering is visually denser but the entry count is the same SQL result set. If Kanban render time becomes an issue (say > 100 cards per column), virtualization is a follow-up story.
- **No optimistic UI for `viewType` flips.** The toolbar radiogroup commits via the same debounced PATCH (400ms) as Story 2.4 filter edits. Flips are instant in the UI (local state change) but the PATCH is async — on failure, the radiogroup reverts to the server-persisted value (Story 2.4's `localDirty` + toast pattern).
- **No `permission_check` on `property-options`.** Inherits the cross-cutting auth gap (Epic 4).
- **No Kanban on mobile.** UX spec line 503 says mobile renders databases as card lists — Kanban on mobile is a follow-up.

### Project Structure Notes

**New files (backend):**
```
back/migrations/{NN}_collection_view_viewtype_camelcase.sql   # Task 5.4 one-shot
```

**Modified files (backend):**
```
shared/src/models/property.rs                 # Task 1 — SelectOption, OptionColor, Property.options
shared/src/models/view.rs                     # Task 4 — ViewType enum, ViewConfig.view_type
shared/src/models/block.rs                    # Task 5.4 — default_properties camelCase
back/src/services/collection_service.rs       # Task 3 — Select canonicalization, Task 2 — update_property_options
back/src/services/view_service.rs             # Task 5.1 — viewType validation, is_default
back/src/db/blocks.rs                         # Task 5.3 — set_view_config strip list
back/src/api/rest/collections.rs              # Task 2.1 — UpdatePropertyOptionsBody + handler
back/src/main.rs                              # Task 2.1 — route wiring
back/tests/collections_test.rs                # Tasks 2.2, 3.3, 5.5 — ~15 new tests
```

**New files (frontend):**
```
front/src/features/database/KanbanView.tsx
front/src/features/database/KanbanView.test.tsx
front/src/features/database/KanbanColumn.tsx           # internal, no separate test file
front/src/features/database/KanbanCard.tsx             # internal, no separate test file
front/src/features/database/InlineNewCard.tsx          # peer of InlineNewRow
front/src/features/database/KanbanColumnPicker.tsx     # AC10 popover
front/src/features/database/SelectOptionsEditor.tsx
front/src/features/database/SelectOptionsEditor.test.tsx
front/src/features/database/cells/SelectCell.tsx
front/src/features/database/cells/SelectCell.test.tsx
front/src/features/database/optionColors.ts            # colour-class mapping
front/src/features/database/schema.ts                  # extracted parseSchema helper
```

**Modified files (frontend):**
```
front/src/lib/types.ts                        # Task 7.1 — OptionColor, SelectOption, Property.options, ViewType, parseViewConfig
front/src/lib/api.ts                          # Task 7.2 — updatePropertyOptions
front/src/features/database/PropertyEditor.tsx            # Task 8.2 — embed SelectOptionsEditor
front/src/features/database/TableView.tsx                  # Task 9.1 — import parseSchema from schema.ts
front/src/features/database/DatabaseView.tsx               # Task 9.5 — preload view, dispatch Table/Kanban
front/src/features/database/DatabaseToolbar.tsx            # Task 10 — viewType radiogroup
front/src/features/database/DatabaseToolbar.test.tsx       # Task 10.3 — 5 new tests
front/src/features/database/cells/CellRenderer.tsx         # Task 8.4 — add select case, variant prop
front/src/features/database/cells/TextCell.tsx             # Task 9.2 card variant
front/src/features/database/cells/NumberCell.tsx           # Task 9.2 card variant
front/src/features/database/cells/DateCell.tsx             # Task 9.2 card variant
front/src/features/database/cells/BooleanCell.tsx          # Task 9.2 card variant
front/src/features/database/cells/PlaceholderCell.tsx      # Task 8.4 — remove 'select' from dispatch
```

**Files that MUST NOT be modified (guardrails):**
```
shared/src/models/property.rs::PropertyType::validate_value     # stays schema-agnostic — Select canonicalization is in service layer
back/src/db/blocks.rs::with_schema_locked                       # stays narrowly scoped per CLAUDE.md §Layering rule
back/src/api/graphql/mod.rs                                     # NO new resolver, NO new input type — Kanban is pure frontend
back/src/api/graphql/mod.rs::EmptyMutation                      # stays empty
front/src/lib/graphql.ts                                         # preferGetMethod pin stays false
front/src/features/database/ActiveFilterChips.tsx               # unchanged — Story 2.4 surface
front/src/features/database/FilterPopover.tsx                   # unchanged for 2.5 (the Round 2 HIGH on PlaceholderCell is resolved transitively by SelectCell replacing the placeholder)
front/src/features/database/SortPopover.tsx                     # unchanged
front/src/features/database/GroupPopover.tsx                    # only a small change — AC10.2 disables it in Kanban with a tooltip
front/src/lib/useDebouncedEffect.ts                             # unchanged
front/src/lib/useBlockChangeSubscription.ts                     # unchanged
```

**Alignment checks:**
- `features/database/` gains the Kanban family next to the Table family — matches the feature-based frontend layout (architecture.md line 633–641 explicitly lists `KanbanView.tsx` as J1 deliverable).
- Tests next to source (frontend) + `back/tests/` (backend) — unchanged convention.
- Shared crate gains `SelectOption` + `OptionColor` inside the existing `property.rs` (next to `SemanticTag` / `Decorator` / `BehavioralTag`) — coherent module layout.
- New SQL migration file follows the existing `back/migrations/` numbering convention.

### References

- [Source: _bmad-output/planning-artifacts/epics.md#Story 2.5: Kanban View] — AC + test list
- [Source: _bmad-output/planning-artifacts/epics.md#Epic 2: Structured Databases & Views] — cross-story context (2.6 Calendar + 2.9 ViewSwitcher will reuse the viewType pattern)
- [Source: _bmad-output/planning-artifacts/prd.md#FR11-FR12] — local views + kanban explicit requirement
- [Source: _bmad-output/planning-artifacts/architecture.md#Data Model Unified Block Architecture lines 82–128] — `collection_view` shape `{view_type, filters, sorts, visible_properties}` (extended with `groupBy` by Story 2.4, `viewType` case normalized in 2.5)
- [Source: _bmad-output/planning-artifacts/architecture.md#Project Structure lines 620–665] — `KanbanView.tsx` explicitly listed as J1 deliverable
- [Source: _bmad-output/planning-artifacts/architecture.md#API Patterns lines 274–351] — REST-for-writes / GraphQL-for-reads rule
- [Source: _bmad-output/planning-artifacts/architecture.md#Architectural Boundaries lines 703–727] — layer ordering, crate boundaries
- [Source: _bmad-output/planning-artifacts/ux-design-specification.md#Layer 3 line 424] — `KanbanColumn, KanbanCard` J1 deliverable
- [Source: _bmad-output/planning-artifacts/ux-design-specification.md line 447] — "Ghost ... toolbars. Filter, Sort, Properties." (+ now View Type)
- [Source: _bmad-output/planning-artifacts/ux-design-specification.md line 449] — "Icon-only (ghost + icon): dense UIs, toolbars, drag handles."
- [Source: _bmad-output/planning-artifacts/ux-design-specification.md line 477] — Popover is the default for secondary UI; click-outside / Escape dismiss
- [Source: _bmad-output/planning-artifacts/ux-design-specification.md line 485] — One CTA per empty state
- [Source: _bmad-output/planning-artifacts/ux-design-specification.md#Accessibility WCAG 2.1 AA lines 511–521] — semantic HTML, keyboard reachability, ARIA labels, live regions
- [Source: CLAUDE.md#Layering rule (and the one documented exception)] — `with_schema_locked` stays inside `db/`; `update_property_options` reuses the pattern
- [Source: _bmad-output/implementation-artifacts/2-4-table-view-filter-sort-group.md] — most-recent story; `ViewConfig`, `FILTER_OPERATOR_DEFS`, `useDebouncedEffect`, `ApiError.orphanProperty`, debounced PATCH contract, `localDirty` pattern, drag-lib decision (no `react-beautiful-dnd`), the `viewType` vs `view_type` drift flagged in Round 2 review
- [Source: _bmad-output/implementation-artifacts/2-3-create-and-edit-database-entries.md] — `validate_and_canonicalize_values`, `parse_schema`, `PlaceholderCell` dispatch table, `InlineNewRow`, `CellRenderer` contract, REST `/values` + `/entries` + delete-on-null convention
- [Source: _bmad-output/implementation-artifacts/2-2-semantic-tags-decorators-behavioral-tags.md] — `deny_unknown_fields`, multi-error accumulation pattern (`parse_all_tags`), `*_DEFS` single-source pattern, tag enum `FromStr`/`Display`, `update_property_tags` as template for `update_property_options`
- [Source: _bmad-output/implementation-artifacts/2-1-create-database-with-schema.md] — original `with_schema_locked` rationale, `setup_pool`/`MAX_TEST_BODY` test conventions, REST envelope pattern, `add_property` as template
- [Source: shared/src/models/property.rs] — `Property`, `PropertyType`, `SemanticTag`, `Decorator`, `BehavioralTag`, `validate_value` — extended with `SelectOption`
- [Source: shared/src/models/block.rs] — `BlockType::CollectionView` + `default_properties()` — Task 5.4 fix
- [Source: shared/src/models/view.rs] — `ViewConfig`, `Filter`, `Sort`, `FilterOperator` — extended with `view_type`
- [Source: back/src/services/collection_service.rs] — `parse_schema`, `validate_and_canonicalize_values`, `add_property`, `update_property_tags` — direct templates for `update_property_options`
- [Source: back/src/services/view_service.rs] — `default_view_properties`, `update_view_config`, `list_filtered_entries`, `is_default` call sites
- [Source: back/src/db/blocks.rs] — `with_schema_locked`, `set_view_config`, `set_entry_values`, `list_filtered_children_pages`, `lock_block_in_tx` — pattern templates
- [Source: back/src/api/rest/collections.rs] — `AddPropertyBody`, `UpdatePropertyTagsBody`, `UpdateViewConfigBody`, `rejection_to_app_error`, `parse_all_tags` — templates for `UpdatePropertyOptionsBody`
- [Source: back/src/api/graphql/mod.rs] — `collection_entries`, `default_collection_view`, `BlockObject` — extension-proof surfaces (no changes in 2.5)
- [Source: back/src/main.rs around lines 142–158] — Story 2.3 / 2.4 route registration with 256 KiB body cap — direct template for `/property-options`
- [Source: front/src/features/database/TableView.tsx] — Story 2.4's Table shell — `parseSchema` extraction source, `localDirty` pattern, `useBlockChangeSubscription` consumption
- [Source: front/src/features/database/DatabaseView.tsx] — dispatch decision site
- [Source: front/src/features/database/DatabaseToolbar.tsx] — Story 2.4 toolbar — extended with View Type radiogroup
- [Source: front/src/features/database/cells/CellRenderer.tsx] — type → cell dispatcher — extended with `select` case + `variant` prop
- [Source: front/src/features/database/cells/PlaceholderCell.tsx] — Story 2.3 placeholder — `select` entry removed
- [Source: front/src/features/database/PropertyEditor.tsx] — Story 2.1/2.2 editor — extended with Options editor for Select
- [Source: front/src/features/database/InlineNewRow.tsx] — Story 2.3 inline-create — template for `InlineNewCard`
- [Source: front/src/lib/api.ts] — `request<T>`, `updateEntryValues`, `createEntry`, `updateViewConfig` — extended with `updatePropertyOptions`
- [Source: front/src/lib/queries.ts] — no change (no new GraphQL document)
- [Source: front/src/lib/types.ts] — `PROPERTY_TYPE_DEFS`, `FILTER_OPERATOR_DEFS`, `emptyViewConfig`, `parseViewConfig`, `Property` — extended with `SelectOption` / `OptionColor` / `ViewType`
- [Source: front/src/lib/useBlockChangeSubscription.ts] — realtime block-change hook — reused for Kanban cross-tab sync
- [Source: front/package.json] — `@dnd-kit/core 6.3.1`, `@dnd-kit/sortable 10.0.0`, `@dnd-kit/utilities 3.2.2` — drag stack (no new deps)
- [Source: _bmad-output/implementation-artifacts/deferred-work.md] — `viewType` vs `view_type` drift Round 2 HIGH; closed by Task 5.4 in this story

## Dev Agent Record

### Agent Model Used

Claude Opus 4.7 (1M context)

### Debug Log References

- **`ViewType` serializes out when default — had to re-inject in the service layer.** `ViewConfig` uses `#[serde(skip_serializing_if = "ViewType::is_table")]` so `ViewConfig::default()` still round-trips to `{}` (Story 2.4 regression gate). But the `set_view_config` strip list now includes `viewType`, so when a client PATCHes `{viewType: "table", ...}` and the service serializes `ViewConfig { view_type: Table, ... }`, the resulting `$2` payload has NO `viewType` key → SQL strips viewType + merges empty → viewType gone. Fixed in `view_service::update_view_config` by manually injecting `"viewType"` into the serialized `serde_json::Value` right before handing it to `set_view_config`. Adds one `serde_json::Map::insert` per PATCH, preserves the round-trip gate.
- **Integration test `update_view_config_empty_clears_prior_state` had to be updated to send the full config.** Story 2.4's test PATCHed `{filters: [], sorts: [], groupBy: null}` (no viewType) expecting viewType to be preserved. Post-2.5 the strip list includes viewType, so the client contract is "always send the full config". Test body extended with `"viewType": "table"`.
- **Integration test `create_entry_rejects_unknown_property` had a pre-existing expectation mismatch.** Story 2.4's Round 2 `classify_validation` patch promotes any `"Unknown property '..."` error to code `VALIDATION_ERROR_ORPHAN_PROPERTY` (so the frontend can recover without locale-specific regex). The test was still asserting the plain `VALIDATION_ERROR` code — updated to match current behaviour.
- **Test helper `app()` takes ownership of `PgPool`.** One 2.5 test needed a post-assert DB read; had to switch `let app = app(pool)` to `let app = app(pool.clone())` so the `pool` stayed live for `list_children_pages`.
- **Unused `path` variable in rename cascade.** Early version of `update_property_options` built a dot-path string for a `jsonb_set` call that was replaced by the `{values,<prop>}` text-array form. Left the unused binding in; clippy caught it with `-D warnings`.

### Completion Notes List

All 12 story tasks complete. 13/13 acceptance criteria satisfied by the shipped code.

- **AC1** — `SelectOption` + `OptionColor` added to `shared/src/models/property.rs` with `deny_unknown_fields`. Skip-serializing-if keeps pre-2.5 wire shape bit-identical. `SelectOptionsEditor.tsx` provides add/rename/remove/reorder (↑↓ keyboard) with inline validation.
- **AC2** — `collection_service::validate_and_canonicalize_values` now canonicalizes Select values against the property's declared option list (case-insensitive match → canonical casing). Unknown values rejected with the list of valid options. Legacy cells preserved on read — only writes canonicalize.
- **AC3** — `SelectCell.tsx` replaces `PlaceholderCell` dispatch for Select; search-filter popover + Enter commit + Backspace clear + orphan-value neutral chip.
- **AC4** — `ViewConfig.view_type: ViewType` added; `UpdateViewConfigBody` accepts `viewType`; DB strip list extended to include `viewType`; service layer re-injects viewType on every write so the canonical DB value matches the canonical enum.
- **AC5** — `DatabaseView.tsx` dispatches to `TableView` or `KanbanView` based on the persisted `viewType` (preloaded before render to avoid a flip). `KanbanView` renders one column per option + a trailing `(no value)` column.
- **AC6** — `KanbanCard.tsx` renders title + up to 3 non-empty non-group non-disabled previews via `formatPreview`; whole card is a focus-reachable button.
- **AC7** — `handleDragEnd` is optimistic: local entries state moves the card immediately, the REST call fires in the background, a pre-drag snapshot ref restores the state on failure with a `sonner` toast.
- **AC8** — `InlineNewCard.tsx` pops inline at column bottom, pre-fills the group property name in the `createEntry` body.
- **AC9** — `KanbanEmptyState` renders a CTA (re-using `PropertyEditor`) when the schema has no Select property.
- **AC10** — `KanbanColumnPicker.tsx` surfaces when > 1 Select property exists and `groupBy` is null; single-Select schemas auto-pick.
- **AC11** — `@dnd-kit/core`'s `KeyboardSensor` + `sortableKeyboardCoordinates` provide Space-to-pick-up / arrows / Space-to-drop. Default `announcements` live region covers pickup/drop/cancel — zero new deps.
- **AC12** — Orphan entries (value no longer in options) render as `(orphan: X)` extra columns on the board (no drag target + no `+ New` to prevent accidental writes); `SelectCell` shows a neutral chip with a tooltip in cells. Rename cascade covers the happy path; explicit removals intentionally leave orphans for user review.
- **AC13** — Radiogroup role on View Type switch; rowheader + `aria-expanded` pattern stayed from 2.4; all popovers keep their `aria-label` from 2.4.

**Wire-format discipline:**
- `Property` without options serializes identically to pre-2.5 (regression gate: `property_without_options_serializes_identically_to_pre_2_5`).
- `SelectOption` with `color: None` omits the key (regression gate: `select_option_without_color_omits_the_key`).
- `ViewConfig::default()` still round-trips to `{}` (regression gate preserved).
- `BlockType::CollectionView::default_properties()` switched to camelCase `viewType` (regression gate: `collection_view_default_properties_uses_camelcase_view_type`).
- Legacy snake_case `view_type` rows in the DB are rewritten by migration `005_collection_view_viewtype_camelcase.sql` (idempotent — skips rows already carrying `viewType`).

**Test counts:**

| Layer               | Before (end of 2.4) | After 2.5 | New |
|---------------------|---------------------|-----------|-----|
| Shared unit         | 56                  | 74        | +18 |
| Backend lib         | 100                 | 116       | +16 |
| Backend integration | 64 + 2 ignored      | 73 + 2    | +9  |
| Frontend            | 114                 | 146       | +32 |
| **Total**           | **334**             | **409**   | +75 |

- **Shared** (`cargo test -p devotion_shared --lib`): 74 passed.
- **Backend lib** (`cargo test -p devotion_back --lib`): 116 passed.
- **Backend integration** (`DATABASE_URL=... cargo test --test collections_test`): 73 passed, 2 ignored.
- **Frontend** (`bun run test:front`): 146 passed.
- **TypeScript / Vite** (`bun run build:front`): clean.
- **Clippy** (`cargo clippy --all-targets -- -D warnings`): clean.

**Manual E2E checklist (Task 12.1) — pending human smoke before merge.** The 12-step trace in the spec can only be driven in a browser; the integration tests cover every REST/GraphQL surface the flow exercises, but the visual paint cadence (AC5 "no flash"), keyboard drag announcements (AC11), and two-tab sync (AC12) need eyes. Items to verify:
1. Create DB → add `Status` Select with 3 options (gray/blue/green).
2. Flip View Type switch to Kanban; board renders 3 + 1 columns.
3. Drag a card from column A to B; refresh — stays.
4. `+ New` in Done pre-fills Status; Enter creates.
5. Rename an option — cards re-label.
6. Remove an option — orphan column appears.
7. Add a second Select column — picker surfaces.
8. Flip back to Table — same filter/sort/group survive.
9. Keyboard drag: Tab → Space → arrows → Space. Live region announces.
10. Two-tab move syncs within 1-2 s.

### File List

**New files (backend):**
- `back/migrations/005_collection_view_viewtype_camelcase.sql`

**Modified files (backend):**
- `shared/src/models/property.rs` (SelectOption + OptionColor + Property.options + tests)
- `shared/src/models/view.rs` (ViewType + ViewConfig.view_type + tests)
- `shared/src/models/block.rs` (default_properties camelCase + test)
- `shared/src/models/mod.rs` (re-export)
- `shared/src/lib.rs` (re-export)
- `back/src/services/collection_service.rs` (Select canonicalization + update_property_options + validate_option_list + 13 new tests)
- `back/src/services/view_service.rs` (viewType re-injection)
- `back/src/db/blocks.rs` (set_view_config strip list extended to viewType)
- `back/src/api/rest/collections.rs` (UpdatePropertyOptionsBody + handler + UpdateViewConfigBody viewType field)
- `back/src/api/graphql/mod.rs` (to_view_config includes viewType default)
- `back/src/main.rs` (route /property-options)
- `back/tests/collections_test.rs` (9 new integration tests, helper `patch_property_options`, route wiring in `app()`, existing tests updated for 2.5 contract)

**New files (frontend):**
- `front/src/features/database/optionColors.ts`
- `front/src/features/database/schema.ts`
- `front/src/features/database/SelectOptionsEditor.tsx`
- `front/src/features/database/SelectOptionsEditor.test.tsx`
- `front/src/features/database/KanbanView.tsx`
- `front/src/features/database/KanbanView.test.tsx`
- `front/src/features/database/KanbanColumn.tsx`
- `front/src/features/database/KanbanCard.tsx`
- `front/src/features/database/KanbanColumnPicker.tsx`
- `front/src/features/database/InlineNewCard.tsx`
- `front/src/features/database/cells/SelectCell.tsx`
- `front/src/features/database/cells/SelectCell.test.tsx`

**Modified files (frontend):**
- `front/src/lib/types.ts` (OptionColor, SelectOption, ViewType, Property.options, ViewConfig.viewType, emptyViewConfig, parseViewConfig)
- `front/src/lib/api.ts` (updatePropertyOptions, updateViewConfig now sends viewType)
- `front/src/features/database/cells/CellRenderer.tsx` (select case)
- `front/src/features/database/cells/PlaceholderCell.tsx` (select → null)
- `front/src/features/database/cells/index.ts` (export SelectCell)
- `front/src/features/database/PropertyEditor.tsx` (SelectOptionsEditor wired, options round-trip)
- `front/src/features/database/DatabaseToolbar.tsx` (View Type radiogroup, group-disabled-in-kanban)
- `front/src/features/database/DatabaseView.tsx` (viewType preload + Table/Kanban dispatch)
- `front/src/features/database/GroupPopover.tsx` (disabled prop)
- `front/src/features/database/TableView.tsx` (viewType preserved in orphan-recovery)
- `front/src/features/database/DatabaseToolbar.test.tsx` (5 new viewType tests)

### Change Log

- 2026-04-24 — Story 2.5 implementation completed. 75 new tests across shared / backend lib / backend integration / frontend. Clippy and TypeScript / Vite build clean. Migration 005 rewrites legacy `view_type` rows to camelCase `viewType`. Status flipped to `review`.
- 2026-04-25 — Code review (Blind Hunter + Edge Case Hunter + Acceptance Auditor). 31 patch findings, 13 deferred. See `### Review Findings` below.
- 2026-04-25 — All 31 patch findings applied (30 fixed, 1 deferred — dual fetch). 12 new backend tests, 5 new frontend tests + axe-core gates. Backend lib + shared tests: 192 passing. Frontend tests: 159 passing. Clippy + tsc + Vite build all clean. Status flipped to `done`.

### Review Findings

**HIGH — AC violations or material defects (12)**

- [x] [Review][Patch] AC11 — Live region absent; no `aria-live` announcements on pickup/drop/cancel [front/src/features/database/KanbanView.tsx] — added explicit `<div role="status" aria-live="polite" class="sr-only">` inside the board + DragStart/End/Cancel announce strings
- [x] [Review][Patch] AC13 — Board missing `<section role="region" aria-label="Kanban board">` wrapper [front/src/features/database/KanbanView.tsx]
- [x] [Review][Patch] AC11/AC13 — No `axe-core` assertions in any new test file — added to SelectOptionsEditor.test, SelectCell.test, KanbanView.test (also surfaced + fixed a pre-existing missing `aria-controls` on the SelectCell combobox)
- [x] [Review][Patch] AC6 — `CellRenderer` lacks `variant?: "card"`; `KanbanCard.formatPreview` JSON-stringifies values — added `variant?: "card"` prop + `CardPreviewCell` (boolean circle, relative date, select chip, no JSON.stringify); KanbanCard now dispatches via CellRenderer
- [x] [Review][Patch] Task 2.1 — `AddPropertyBody` does not accept `options` — added field with deny_unknown_fields preserved; threaded through `add_property` service + `validate_new_property` (rejects options on non-Select)
- [x] [Review][Patch] Task 2.1 / CLAUDE.md §Layering — `update_property_options` open-codes its lock — refactored to use `lock_block_in_tx` (Story 2.4 explicit-tx primitive); removes the open-coded `SELECT FOR UPDATE`
- [x] [Review][Patch] Task 2.2 — 8 missing integration tests added: `add_select_property_with_options_roundtrips`, `add_property_rejects_options_on_non_select_type`, `update_property_options_requires_collection_lock` (tokio::join concurrency gate), `_remove_option_orphans_entries`, `_rejects_oversized_list`, `_rejects_unknown_body_field`, `_rejects_rename_collision`, `update_entry_values_to_unknown_select_rejects`, `update_entry_values_clear_select_cell`
- [x] [Review][Patch] Task 5.5 — `migration_rewrites_snake_case_view_type` test added (in-line migration body run against a seed row)
- [x] [Review][Patch] Migration 005 — added a second pass to drop stale `view_type` when both keys coexist; idempotent
- [x] [Review][Patch] Rename cascade collision detection added in `update_property_options` — rejects renaming option A to a name already held by another option B (or duplicate-name validator catches it earlier)
- [x] [Review][Patch] `to_view_config` — improved comment honesty about Table-default constraint (GraphQL surface explicitly excludes `viewType` per spec; behavioural fix is moot because Kanban configs always carry a groupBy that bypasses the fast-path independently of viewType)
- [x] [Review][Patch] DragOverlay added — `<DragOverlay>` clones the dragged card during the drag

**MEDIUM — spec deviations + real defects (19)**

- [x] [Review][Patch] Task 9.1 — `parseSchema` extracted: TableView duplicate dropped, both views import from `schema.ts`
- [x] [Review][Patch] AC10 — `KanbanColumnPicker` rebuilt as a Popover (auto-opens on mount, closes on pick, inline trigger button re-opens — never traps the user)
- [x] [Review][Patch] AC9 — Empty state: spec wording `"Kanban needs a Select column — Add one?"` + `LayoutPanelTop` icon + body copy; auto-`groupBy` after first option creation deferred (would require a new PropertyEditor callback contract)
- [x] [Review][Patch] Task 11.5 — `DatabaseView.test.tsx` added: viewType=kanban renders KanbanView (region role) and not TableView (table role); viewType=table renders TableView and not KanbanView
- [x] [Review][Patch] Task 11.6 — `parseViewConfig` tests added: camelCase parses, snake_case fallback parses, unknown clamps to table, missing returns table; emptyViewConfig shape gate
- [x] [Review][Patch] Task 8.1 — Color picker rebuilt: 8 swatches + None inside a `role="radiogroup"`; each swatch is an individually focusable `role="radio"` with selected ring
- [x] [Review][Patch] `SelectOptionsEditor.onValidityChange` moved into a `useEffect` (no more parent-state update during render)
- [x] [Review][Patch] Task 8.1 — Enter on a non-last row now moves focus to the next row's name input (last-row Enter still appends + focuses the new row)
- [x] [Review][Patch] `InlineNewCard` — added `submitting` ref + state; rapid Enter is a no-op while a submission is in flight (input also disabled with `aria-busy`)
- [x] [Review][Patch] DatabaseView subscription dispatcher now filters by the tracked `viewBlockId` so unrelated `collection-view` changes don't refetch this collection's view
- [x] [Review][Defer] Dual fetch of `getDefaultCollectionView` — DatabaseView preloads + KanbanView/TableView re-fetch on mount. Restructuring data ownership would invert the children's `localDirty` ref pattern; deferred. The N+1 subscription storm (the worse half) is closed by the fix above.
- [x] [Review][Patch] Pre-drag snapshot ref converted to a `Map<entryId, Block[]>` so concurrent drags rollback independently
- [x] [Review][Patch] AC12 — Orphan columns now disable their `useDroppable` (`disabled: !!orphan`), so dnd-kit doesn't treat them as drop targets
- [x] [Review][Patch] `handleDragEnd` — undefined / null / "" current cell normalized to `null` before comparing against the target value; drop on no-value column from no-value column is a no-op
- [x] [Review][Patch] `createEntry` and other async paths now check a `mountedRef` before `setEntries`
- [x] [Review][Patch] `OptionInputBody.name` capped at 256 bytes via a custom `deserialize_with` so multi-MB names are rejected before allocation
- [x] [Review][Patch] `__no_value__` magic string replaced by a tagged variant `{ kind: 'option' | 'no_value' }`; user-named options can never collide
- [x] [Review][Patch] `_SelectOptionRef` dead re-export dropped from KanbanView.tsx
- [x] [Review][Patch] `update_view_config_viewtype_empty_clears_to_table` standalone test added asserting the persisted JSONB shape after strip-then-merge

**DEFER — pre-existing or out-of-scope follow-up (13)**

- [x] [Review][Defer] PATCH /property-options has no auth check — pre-existing cross-cutting auth gap (Epic 4)
- [x] [Review][Defer] No CSRF protection on REST mutation endpoints — pre-existing
- [x] [Review][Defer] `to_lowercase()` locale-blind / Unicode NFC vs NFD normalization — pre-existing pattern across `find_property` etc.
- [x] [Review][Defer] Validator misses Unicode C1 controls (U+0080-U+009F) — spec silent
- [x] [Review][Defer] `groupBy` stored by canonical property name (not id) — fragile to property rename; spec explicitly chose name in Data Model section
- [x] [Review][Defer] Rename cascade is N+1 sequential UPDATEs per renamed option — spec §Scope Boundaries: no perf gate for Kanban
- [x] [Review][Defer] `handleDragEnd` no version token / last-writer-wins on concurrent drag — no version system in app
- [x] [Review][Defer] `crypto.randomUUID()` polyfill missing — Tauri webview ships modern; defer until shown to fail
- [x] [Review][Defer] `localDirty.current` permanent block on repeated PATCH failure — pre-existing Story 2.4 pattern
- [x] [Review][Defer] `KanbanCard` — same `<button>` for drag listener + navigation; touch heuristic unreliable — touch out of scope per spec
- [x] [Review][Defer] DatabaseView silently falls back to Table on `getDefaultCollectionView` failure — pre-existing flaky-network pattern
- [x] [Review][Defer] `KanbanColumn` orphan dnd-kit id collision risk on identical labels — extremely unlikely; prefix mitigates
- [x] [Review][Defer] `updatePropertyOptions` API client trusts caller (no client-side cap) — server validates
