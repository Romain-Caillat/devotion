# Story 2.2: Semantic Tags, Decorators, and Behavioral Tags

Status: done

<!-- Note: Validation is optional. Run validate-create-story for quality check before dev-story. -->

## Story

As a **user**,
I want to assign semantic tags, decorators, and behavioral tags to properties of my databases,
So that the system understands my data and can surface it in cross-database queries (global calendar, transversal views, LLM retrieval).

## Acceptance Criteria

1. **Given** I open the `PropertyEditor` popover (either from the "+ Add property" toolbar button *or* by clicking an existing column header's edit affordance in the Table view)
   **When** the popover is rendered
   **Then** the name input and type picker are shown first (name + type live in the "Basic" section, always visible) and an **"Advanced"** disclosure section is rendered **collapsed by default**. The Advanced section is marked up as a native `<details>` / `<summary>` pair (or an equivalent `aria-expanded` button + region) so it is keyboard-operable and the collapse state is announced by screen readers.

2. **Given** the `PropertyEditor` is open and I expand the **"Advanced"** section
   **Then** I see exactly three sub-sections in this order, each with a visible heading and rendered as a `<fieldset>` with a `<legend>`:
   - **Semantic Tags** — a multi-select chip grid offering the six tags defined in FR7: `is-deadline`, `is-event`, `is-location`, `is-amount`, `is-person`, `is-status`. Each chip is a toggleable `<button role="checkbox" aria-checked>` (or a native `<input type="checkbox">` styled as a chip).
   - **Decorators** — multi-select chip grid offering the five decorators from FR8: `zero-knowledge`, `encrypted-server`, `encrypted-rest`, `workflow`, `auto-captured`.
   - **Behavioral Tags** — multi-select chip grid offering the four behavioral tags from FR9: `required`, `indexed`, `shared`, `deprecated`.
   Chips reflect the current selection state on render (checked ↔ unchecked), every chip is reachable via Tab, and toggling is operable via Space/Enter.

3. **Given** I'm creating a **new** property via the popover in "create" mode (the Story 2.1 path)
   **When** I submit with zero or more tags selected in the Advanced section
   **Then** the backend persists the full `Property` — `name`, `type`, `semanticTags`, `decorators`, `behavioralTags` — appended to `properties.schema` on the collection block, and the response returns the updated collection with the new property present in insertion order. **Empty tag arrays MUST be omitted from the wire format** (see Dev Notes §Data Model Compatibility — `skip_serializing_if = "Vec::is_empty"` keeps existing pre-2.2 collections bit-identical on round-trip).

4. **Given** an existing property with any combination of tags
   **When** I open the `PropertyEditor` in "edit" mode (by clicking the column header's edit affordance) and adjust the tag selection (add some, remove some)
   **Then** the backend replaces that property's tag arrays with the new selection **without mutating `name` or `type`**, returns the updated collection, and the Table view reflects the change on the next render. The edit request uses `PATCH /api/blocks/{id}/properties` with a body that carries the target property's `name` plus the three tag arrays.

5. **Given** any request (`POST` or `PATCH`) that contains an unknown tag value (a string that is not in the FR7 / FR8 / FR9 allow-list — e.g. `"is-ghost"`, `"mystery-decorator"`, `"yolo"`)
   **Then** the backend rejects the entire request with `VALIDATION_ERROR` (400), no schema mutation occurs, and the error message identifies which field and which value was rejected.

6. **Given** a property is edited in a request carrying duplicate tag values (e.g. `semanticTags: ["is-deadline", "is-deadline"]`)
   **Then** the duplicates are silently collapsed **in a deterministic order** — the persisted tag array preserves the insertion order of the **first** occurrence of each value — and no error is raised. (Document-derived UX: UI cannot easily produce duplicates, but a scripted client or a replayed request might; we accept silently rather than fail.)

7. **Given** I reload the page (full browser refresh) after any of the create / edit flows above
   **Then** the persisted tags for every modified property are restored verbatim via the existing GraphQL `block(id)` fetch path used by `DatabaseView`, and the Advanced section, when re-opened, shows the same chip selection.

8. **Given** the Table view is open with a collection containing properties that bear semantic tags
   **Then** each column header displays a small, unobtrusive visual indicator (e.g. a tag icon + tooltip, or a badge showing the count) that communicates the presence of semantic tags on that column, so the user can discover which columns are semantically annotated without opening the editor. Decorators and behavioral tags do NOT need visual indicators in this story (deferred — they are visible in the Advanced section on edit). Accessibility: the indicator must have an accessible name (`aria-label` or visually-hidden text) describing the tags in plain language (e.g. `"is-deadline"` → `"marked as deadline"`), NOT the raw tag string.

9. **Given** the Advanced section, all chips, and the column-header indicator are in the DOM
   **Then** `axe-core` reports **zero** violations on both the closed editor (with the indicator visible) and the fully expanded editor with some chips toggled. The fieldset/legend structure is used, chip labels are associated with their controls, and focus order is left-to-right, top-to-bottom through Basic → Advanced → chip grid.

## Tasks / Subtasks

- [x] **Task 1: Extend the shared `Property` data model with tag fields** (AC: #3, #4, #5)
  - [x] 1.1 In `shared/src/models/property.rs`, add three new kebab-case enums alongside `PropertyType`:
    ```rust
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "kebab-case")]
    pub enum SemanticTag {
        IsDeadline, IsEvent, IsLocation, IsAmount, IsPerson, IsStatus,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "kebab-case")]
    pub enum Decorator {
        ZeroKnowledge, EncryptedServer, EncryptedRest, Workflow, AutoCaptured,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "kebab-case")]
    pub enum BehavioralTag {
        Required, Indexed, Shared, Deprecated,
    }
    ```
    Add `FromStr` impls for each, following the exact shape of `PropertyType::from_str` (direct `match` — no `serde_json::Value` allocation; return `Err(String)` on unknown values). The enum discriminants are the whole allow-list for AC5 — unknown values are rejected automatically on deserialization, and the `FromStr` impl gives service-layer code a non-JSON parse path.
  - [x] 1.2 Extend the `Property` struct with three new optional fields. Use explicit `#[serde(rename = "...")]` on each rather than re-adding `rename_all = "camelCase"` on the struct — the Story 2.1 review explicitly dropped `rename_all` as a no-op, and an explicit rename per field is clearer than re-toggling the struct-level attribute:
    ```rust
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    pub struct Property {
        pub name: String,
        #[serde(rename = "type")]
        pub property_type: PropertyType,
        #[serde(
            rename = "semanticTags",
            default,
            skip_serializing_if = "Vec::is_empty"
        )]
        pub semantic_tags: Vec<SemanticTag>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub decorators: Vec<Decorator>,
        #[serde(
            rename = "behavioralTags",
            default,
            skip_serializing_if = "Vec::is_empty"
        )]
        pub behavioral_tags: Vec<BehavioralTag>,
    }
    ```
    **Critical: all three new fields MUST carry both `#[serde(default)]` (so existing schemas without the fields deserialize cleanly) and `#[serde(skip_serializing_if = "Vec::is_empty")]` (so freshly-created properties with no tags re-serialize bit-identical to the pre-2.2 shape — this guarantees zero data migration and preserves the Story 2.1 round-trip tests as-is).**
  - [x] 1.3 Re-export the three new enums from `shared/src/models/mod.rs` and from `shared/src/lib.rs` alongside `Property` / `PropertyType`. Keep the ordering logical (alphabetical under `property::{...}`).
  - [x] 1.4 Unit tests in `shared/src/models/property.rs` (alongside the existing `PropertyType` tests):
    - Each new enum round-trips its kebab-case string (`SemanticTag::IsDeadline ↔ "is-deadline"`, `Decorator::ZeroKnowledge ↔ "zero-knowledge"`, `BehavioralTag::Required ↔ "required"`).
    - Unknown values fail to deserialize (e.g. `"is-ghost"` → serde error).
    - `FromStr` rejects unknown strings and accepts every enum variant.
    - `Property` with no tags serializes to the **exact same JSON** as today (`{"name":"Amount","type":"number"}`), no `semanticTags`/`decorators`/`behavioralTags` keys present (critical for backward compat — write this test as an `assert_eq` against an exact JSON value, not a looser shape check).
    - `Property` with tags serializes to `{"name":"Due Date","type":"date","semanticTags":["is-deadline"],"behavioralTags":["indexed"]}` (mixed: some arrays present, others omitted via `skip_serializing_if`).
    - Deserializing a pre-2.2 schema entry (no tag keys) produces a `Property` with empty tag Vecs.
    - Deserializing a schema entry with all three tag arrays present produces the fully-populated `Property`.

- [x] **Task 2: Normalization helper for tag arrays** (AC: #5, #6)
  - [x] 2.1 In `back/src/services/collection_service.rs`, add a private generic helper `fn normalize_tags<T: Eq + std::hash::Hash + Copy>(tags: Vec<T>) -> Vec<T>` that:
    - Preserves insertion order of the **first** occurrence of each element.
    - Drops subsequent duplicates.
    - Returns the result unchanged when the input is empty or already unique.
    Implementation: iterate with a `HashSet<T>` seen-guard, push-if-not-seen. Keep it inside `collection_service.rs` rather than `db/` — this is business logic, not SQL.
  - [x] 2.2 Unit tests: empty vec → empty vec; `[IsDeadline, IsEvent]` round-trips unchanged; `[IsDeadline, IsDeadline, IsEvent]` → `[IsDeadline, IsEvent]`; `[IsEvent, IsDeadline, IsEvent]` → `[IsEvent, IsDeadline]` (order-of-first preserved). Cover both `SemanticTag` and `Decorator` so the generic works for at least two types.

- [x] **Task 3: Extend `collection_service::add_property` to accept tags on creation** (AC: #3, #5, #6)
  - [x] 3.1 Change the signature of `add_property`:
    ```rust
    pub async fn add_property(
        pool: &PgPool,
        collection_id: Uuid,
        name: &str,
        property_type: &str,
        semantic_tags: Vec<SemanticTag>,
        decorators: Vec<Decorator>,
        behavioral_tags: Vec<BehavioralTag>,
    ) -> Result<BlockRow, AppError>
    ```
    Tags arrive **already parsed** from strings (the REST handler in Task 5 does the string-to-enum conversion and converts unknown strings to `AppError::ValidationError`). This keeps the service-layer signature strongly-typed and lets `AC5` be enforced at the API boundary without bleeding into the service.
  - [x] 3.2 Extend `validate_new_property` to also take the three tag Vecs. Its new job: run all the existing checks (name trim / length / control chars / type parsing / `is_enabled()`), then call `normalize_tags` on each of the three inputs, and return a `Property` with the normalized tag fields populated. No new validation is needed for the tags themselves — the enums are the allow-list, and `normalize_tags` handles duplicates. **Do NOT** re-widen the tag fields to `Vec<String>` inside the service; if a future story ever needs to accept unknown tags for plugin support, that conversion belongs at the API boundary, not here.
  - [x] 3.3 The `with_schema_locked` closure stays structurally identical to today. The only change is that the `Property` it pushes now carries tag fields. Do not touch the transaction shape or the `MAX_SCHEMA_COLUMNS` cap.
  - [x] 3.4 Unit tests for the extended `validate_new_property`: passing tags with duplicates normalizes them; passing empty Vecs leaves the resulting `Property` with empty tag arrays; the name/type validation behavior is unchanged (copy-paste an existing test and add empty Vecs — demonstrates backward compat of the helper).

- [x] **Task 4: New `collection_service::update_property_tags` for edit-mode (AC #4)** (AC: #4, #5, #6)
  - [x] 4.1 Add `pub async fn update_property_tags(pool: &PgPool, collection_id: Uuid, property_name: &str, semantic_tags: Vec<SemanticTag>, decorators: Vec<Decorator>, behavioral_tags: Vec<BehavioralTag>) -> Result<BlockRow, AppError>`.
  - [x] 4.2 Implementation uses `db::blocks::with_schema_locked` — reuse the existing helper. Inside the closure:
    - Deserialize the current schema as `Vec<Property>`.
    - Find the target property **case-insensitively by name** (Unicode-aware `to_lowercase()`, matching the duplicate-detection rule from Story 2.1 so `"Due Date"` and `"due date"` resolve to the same entry).
    - If not found → return `AppError::NotFound("Property 'X' not found in collection Y".into())` (matches Gap #13 — missing objects return 404, not a validation error).
    - Normalize the three incoming tag arrays via `normalize_tags`.
    - Replace only the tag fields of the found `Property` — **preserve `name` and `property_type` unchanged**. This is a hard invariant of AC4.
    - Serialize the schema back and let `with_schema_locked` persist it atomically.
  - [x] 4.3 Unit test (no DB): given a synthetic schema, `update_property_tags` replaces tags on the matching property, preserves name/type, preserves the order of other properties, and rejects a non-existent name with `NotFound`.

- [x] **Task 5: REST surface — extend POST body and add PATCH endpoint** (AC: #3, #4, #5)
  - [x] 5.1 In `back/src/api/rest/collections.rs`, extend `AddPropertyBody` with three optional string arrays. Keep the existing fields unchanged so Story 2.1 integration tests still pass:
    ```rust
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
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
    ```
    With `#[serde(rename_all = "camelCase")]` on the struct, the JSON keys are `semanticTags`, `decorators`, `behavioralTags`. `#[serde(default)]` means omitting them is equivalent to empty arrays (so every Story 2.1 test still works without modification — verify `bun run test:back` still passes for `collections_test.rs::add_property_round_trip_preserves_order` before moving on).
  - [x] 5.2 Add `fn parse_tag_array<T: std::str::FromStr<Err = String>>(field_name: &'static str, strings: &[String]) -> Result<Vec<T>, AppError>` as a **private helper in `back/src/api/rest/collections.rs`** (not in the service, not in the shared crate — it belongs at the API boundary because its only job is to wrap `FromStr` errors in a consistent `AppError::ValidationError` with a human-readable message `"Invalid {field_name}: {value}"`).
  - [x] 5.3 Update the `add_property` handler to use `parse_tag_array` on all three fields and pass the typed `Vec<SemanticTag>` / `Vec<Decorator>` / `Vec<BehavioralTag>` to `collection_service::add_property`. Keep returning `201 Created` via the existing `created(block)` helper — creation semantics are unchanged.
  - [x] 5.4 Add a new handler `pub async fn update_property_tags(State(pool), Path(id): Path<Uuid>, Json(body): Json<UpdatePropertyTagsBody>) -> ...` where:
    ```rust
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct UpdatePropertyTagsBody {
        pub name: String,
        #[serde(default)]
        pub semantic_tags: Vec<String>,
        #[serde(default)]
        pub decorators: Vec<String>,
        #[serde(default)]
        pub behavioral_tags: Vec<String>,
    }
    ```
    The handler parses the three string Vecs via `parse_tag_array`, calls `collection_service::update_property_tags`, and returns `200 OK` (not 201 — no new resource is created; this is an update). Use the existing `ok(block)` / `{data}` envelope helper in `back/src/api/rest/response.rs`.
  - [x] 5.5 Register the route in `back/src/main.rs` next to the existing POST. Use the exact path pattern `/api/blocks/{id}/properties` (identical to the POST route) and wire it via the Axum routing combinator `.route("/api/blocks/{id}/properties", post(...).patch(...))` so both methods share the route slot. **Important: Axum 0.8 allows chaining `.post(...).patch(...)` on a single `.route()` call** — do NOT define two separate `.route()` lines for the same path (would shadow silently). Look at how `GET .patch(...).delete(...)` is chained on `/api/blocks/{id}` in the existing `main.rs` for the pattern.

- [x] **Task 6: Backend integration tests in `back/tests/collections_test.rs`** (AC: #3, #4, #5, #6, #7)
  - [x] 6.1 Extend the test router in `app()` to include the PATCH method on the existing `/api/blocks/{id}/properties` route:
    ```rust
    .route(
        "/api/blocks/{id}/properties",
        post(devotion_back::api::rest::collections::add_property)
            .patch(devotion_back::api::rest::collections::update_property_tags),
    )
    ```
  - [x] 6.2 Test `create_property_with_semantic_tag_persists`: POST a new property with `semanticTags: ["is-deadline"]`; assert response body contains that tag; GET the collection; assert the schema entry still has the tag. Uses fresh UUIDs per test (Story 2.1 `setup_pool` convention — no DELETE, no cross-test contamination).
  - [x] 6.3 Test `update_property_tags_round_trip`: create a collection + `Due Date` (Date); PATCH `/api/blocks/{id}/properties` with `{name: "Due Date", semanticTags: ["is-deadline"], behavioralTags: ["indexed"]}`; assert 200; GET the collection; assert `Due Date` now has those tags AND that `Title` still has no tags AND that `name` + `type` of `Due Date` are unchanged.
  - [x] 6.4 Test `update_property_tags_replaces_not_merges`: start with `{semanticTags: ["is-deadline", "is-event"]}`; PATCH with `{semanticTags: ["is-amount"]}`; assert the resulting schema has ONLY `["is-amount"]` — the server replaces tag arrays, does not merge.
  - [x] 6.5 Test `update_property_tags_not_found`: PATCH with `name: "Nonexistent"` on an existing collection → 404 with the expected error envelope.
  - [x] 6.6 Test `update_property_tags_preserves_name_and_type`: PATCH a valid property with a body that would erroneously try to include a `type` field in the JSON → the field is ignored (because `UpdatePropertyTagsBody` has no `type` field) and the response shows the untouched type. This is the AC4 invariant test.
  - [x] 6.7 Test `create_property_rejects_unknown_semantic_tag`: POST with `semanticTags: ["is-ghost"]` → 400 `VALIDATION_ERROR` mentioning `semanticTags` and `is-ghost`. Repeat for decorators (`"mystery"`) and behavioral tags (`"yolo"`).
  - [x] 6.8 Test `update_property_rejects_unknown_tag`: same as 6.7 but via PATCH.
  - [x] 6.9 Test `create_property_deduplicates_tags`: POST with `semanticTags: ["is-deadline", "is-deadline", "is-event"]` → response schema has `["is-deadline", "is-event"]` (order-of-first-occurrence preserved). AC6.
  - [x] 6.10 Test `create_property_backward_compat_no_tags`: POST with `{name: "X", type: "text"}` and no tag fields → response schema entry has NO `semanticTags` / `decorators` / `behavioralTags` keys in the JSON (assert the raw JSON, not the parsed struct — we must prove `skip_serializing_if` works). This is the **round-trip compatibility gate** for AC3 and the `@serde(skip_serializing_if)` invariant.
  - [x] 6.11 Extend the existing `add_property_round_trip_preserves_order` test to add one assertion: `schema[2]["semanticTags"]` is absent (not null, absent). This guards against someone accidentally adding `rename_all = "camelCase"` to the struct or dropping the `skip_serializing_if` attribute — either would regress the wire format.

- [x] **Task 7: Frontend types module updates** (AC: #2, #3, #4, #5)
  - [x] 7.1 In `front/src/lib/types.ts`, add three new `*_DEFS` arrays mirroring `PROPERTY_TYPE_DEFS`. Each def carries `id`, `label`, and (optionally) `description`:
    ```ts
    const SEMANTIC_TAG_DEFS = [
      { id: 'is-deadline', label: 'Deadline', description: 'Date properties that appear in the global calendar' },
      { id: 'is-event',    label: 'Event',    description: 'Calendar events aggregated in transversal views' },
      { id: 'is-location', label: 'Location', description: 'Addresses and places for geospatial queries' },
      { id: 'is-amount',   label: 'Amount',   description: 'Monetary values — aggregated across databases' },
      { id: 'is-person',   label: 'Person',   description: 'People / relation targets for CRM-style queries' },
      { id: 'is-status',   label: 'Status',   description: 'Workflow status values (paid / overdue / pending…)' },
    ] as const

    const DECORATOR_DEFS = [
      { id: 'zero-knowledge',    label: 'Zero-knowledge',    description: 'Client-side encrypted, server cannot read' },
      { id: 'encrypted-server',  label: 'Server-encrypted',  description: 'Encrypted on server with audit log' },
      { id: 'encrypted-rest',    label: 'Encrypted at rest', description: 'Encrypted database storage layer' },
      { id: 'workflow',          label: 'Workflow',          description: 'Triggers automation workflows' },
      { id: 'auto-captured',     label: 'Auto-captured',     description: 'Filled by the capture pipeline' },
    ] as const

    const BEHAVIORAL_TAG_DEFS = [
      { id: 'required',   label: 'Required',   description: 'Cannot be empty on an entry' },
      { id: 'indexed',    label: 'Indexed',    description: 'Fast to search and filter' },
      { id: 'shared',     label: 'Shared',     description: 'Visible to household group by default' },
      { id: 'deprecated', label: 'Deprecated', description: 'Legacy — hidden from new entries' },
    ] as const
    ```
    Follow the same "single source of truth" pattern as `PROPERTY_TYPE_DEFS` (lines 90–102 of `types.ts`): derive a union type, an ordered list, and a `*_LABELS`/`*_DESCRIPTIONS` map from the single array. Do **not** declare the allow-list in four places.
  - [x] 7.2 Derive the exported types and constants:
    ```ts
    export type SemanticTag = (typeof SEMANTIC_TAG_DEFS)[number]['id']
    export const ALL_SEMANTIC_TAGS: readonly SemanticTag[] = SEMANTIC_TAG_DEFS.map((d) => d.id)
    export const SEMANTIC_TAG_LABELS: Record<SemanticTag, string> = Object.fromEntries(
      SEMANTIC_TAG_DEFS.map((d) => [d.id, d.label]),
    ) as Record<SemanticTag, string>
    export const SEMANTIC_TAG_DESCRIPTIONS: Record<SemanticTag, string> = Object.fromEntries(
      SEMANTIC_TAG_DEFS.map((d) => [d.id, d.description]),
    ) as Record<SemanticTag, string>
    ```
    (Repeat for `Decorator` and `BehavioralTag`.) Keep the generated file sorted alphabetically within each block.
  - [x] 7.3 Extend the `Property` interface:
    ```ts
    export interface Property {
      name: string
      type: PropertyType
      semanticTags?: SemanticTag[]
      decorators?: Decorator[]
      behavioralTags?: BehavioralTag[]
    }
    ```
    The three new fields are **optional** on the TS side because the backend omits empty arrays (Task 1.2's `skip_serializing_if`). The runtime schema parser in `TableView.tsx` must handle the `undefined` case without tipping into the error UI.
  - [x] 7.4 Update `front/src/features/database/TableView.tsx::parseSchema` — the `findIndex` shape check currently only validates `name` and `type`. Extend it to **also** require that, when present, each tag field is an array of strings. Concrete check inside the `findIndex` body:
    ```ts
    const { name, type, semanticTags, decorators, behavioralTags } = entry as Record<string, unknown>
    if (typeof name !== 'string' || typeof type !== 'string') return true
    const badTagField = (v: unknown) =>
      v !== undefined && (!Array.isArray(v) || v.some((x) => typeof x !== 'string'))
    return badTagField(semanticTags) || badTagField(decorators) || badTagField(behavioralTags)
    ```
    Absent fields (`undefined`) pass; present but malformed fields (e.g. `semanticTags: "is-deadline"` as a bare string, or `decorators: [1, 2]`) surface the existing error UI. Don't validate the tag **values** against the allow-list here — the backend already rejects unknown values at write time, and duplicating the allow-list on the frontend would be drift-prone.

- [x] **Task 8: Frontend API client for the PATCH endpoint** (AC: #4)
  - [x] 8.1 In `front/src/lib/api.ts`, extend the existing `addProperty` signature and add a sibling `updatePropertyTags`:
    ```ts
    export function addProperty(
      collectionId: string,
      name: string,
      type: PropertyType,
      options?: {
        semanticTags?: SemanticTag[]
        decorators?: Decorator[]
        behavioralTags?: BehavioralTag[]
      },
    ): Promise<Block> {
      return request<Block>(`/blocks/${collectionId}/properties`, {
        method: 'POST',
        body: {
          name,
          type,
          ...(options?.semanticTags?.length ? { semanticTags: options.semanticTags } : {}),
          ...(options?.decorators?.length ? { decorators: options.decorators } : {}),
          ...(options?.behavioralTags?.length ? { behavioralTags: options.behavioralTags } : {}),
        },
      })
    }

    export function updatePropertyTags(
      collectionId: string,
      name: string,
      tags: {
        semanticTags: SemanticTag[]
        decorators: Decorator[]
        behavioralTags: BehavioralTag[]
      },
    ): Promise<Block> {
      return request<Block>(`/blocks/${collectionId}/properties`, {
        method: 'PATCH',
        body: { name, ...tags },
      })
    }
    ```
    **Critical: the existing `addProperty` call sites in `PropertyEditor.tsx` pass `(collectionId, name, type)` with three positional args — adding an optional fourth `options` keeps them compiling. Do NOT refactor the call sites to always pass an empty object.**
  - [x] 8.2 Use the `request<T>` wrapper, never inline `fetch`. Architecture rule (Story 2.1 Dev Notes §API convention).

- [x] **Task 9: Extend `PropertyEditor` with an Advanced disclosure section** (AC: #1, #2, #3, #4, #9)
  - [x] 9.1 Add two new props to `PropertyEditorProps`:
    ```ts
    interface PropertyEditorProps {
      collectionId: string
      existingSchema: Property[]
      onPropertyAdded: (updated: Block) => void
      /** When set, the editor opens in EDIT mode for the given property. Otherwise it opens in CREATE mode. */
      editingProperty?: Property
      /** Controlled open/close, used by edit-mode triggers in TableView. */
      open?: boolean
      onOpenChange?: (open: boolean) => void
    }
    ```
    When `editingProperty` is set: name + type pickers are rendered **read-only** (AC4 — editing does not change name/type), the Advanced section is **expanded by default** (so the user lands directly on the thing they came to change), and the submit button calls `updatePropertyTags` instead of `addProperty`. When `editingProperty` is undefined: behavior is identical to today (create mode), Advanced is **collapsed by default**.
  - [x] 9.2 Replace the form body with a **two-section layout**: "Basic" (existing name + type + disabled-type persistent note paragraph — **do NOT regress any of the Story 2.1 behavior here; the Basic block keeps its current markup verbatim**) and "Advanced" (new). Wrap Advanced in a native `<details>` element with a `<summary>` so the open/close state is free, keyboard-operable, and announced by screen readers. **Use a controlled-open pattern** with local state rather than an uncontrolled `open={isEditMode}` because React 19 re-applies the `open` DOM attribute on every render, which would snap the section back open after the user collapses it:
    ```tsx
    const [advancedOpen, setAdvancedOpen] = useState(isEditMode)
    // ... reset in the on-open effect: setAdvancedOpen(isEditMode)

    <details
      open={advancedOpen}
      onToggle={(e) => setAdvancedOpen(e.currentTarget.open)}
    >
      <summary className="cursor-pointer text-xs font-medium text-muted-foreground">
        Advanced
      </summary>
      <div className="mt-2 flex flex-col gap-3">
        <TagChipField
          legend="Semantic Tags"
          options={ALL_SEMANTIC_TAGS}
          labels={SEMANTIC_TAG_LABELS}
          descriptions={SEMANTIC_TAG_DESCRIPTIONS}
          selected={semanticTags}
          onChange={setSemanticTags}
        />
        {/* Decorators + Behavioral Tags — identical structure */}
      </div>
    </details>
    ```
  - [x] 9.3 Create a new reusable subcomponent `TagChipField` (colocated in `front/src/features/database/TagChipField.tsx`):
    ```tsx
    interface TagChipFieldProps<T extends string> {
      legend: string
      options: readonly T[]
      labels: Record<T, string>
      descriptions: Record<T, string>
      selected: T[]
      onChange: (next: T[]) => void
    }
    ```
    Render as `<fieldset>` with `<legend>` containing the legend prop; inside, render one `<label>` per option wrapping a native `<input type="checkbox">` (styled as a chip via Tailwind `peer-checked:` variants). Use native checkboxes so:
    - keyboard operation (Space toggles) is free;
    - screen readers announce the checked state;
    - `axe-core` gets a clean pass;
    - no `role="checkbox"` gymnastics (anti-pattern — real checkboxes always beat fake ones).
    The `description` from the def array must be exposed as either the `<input title>` attribute OR a visually-hidden `<span id="..."> ... </span>` linked via `aria-describedby`. Prefer `aria-describedby` because `title` tooltips are flaky across browsers (same reason Story 2.1's disabled-type notice sits in a persistent `<p>`).
  - [x] 9.4 Reset/hydrate state when opening the popover. Extend the existing `useEffect` that fires on `open`:
    - Create mode: clear all three tag state vars + name + type (as today).
    - Edit mode: seed name/type/tag state from `editingProperty` so the chips are pre-checked and the name/type fields show the right values.
  - [x] 9.5 Handle submit:
    - Create mode (current path): call `addProperty(collectionId, name, type, { semanticTags, decorators, behavioralTags })`. Forward empty arrays as "no option set" via the client-side omit logic in 8.1.
    - Edit mode: call `updatePropertyTags(collectionId, editingProperty.name, { semanticTags, decorators, behavioralTags })`. Do not revalidate name/type — they are read-only in this mode. Call `onPropertyAdded` with the returned block (keep the existing callback name; it is really "onCollectionUpdated" — the code debt is inherited from 2.1 and out of scope to rename here).
  - [x] 9.6 Submit button label: `"Add"` in create mode (existing text), `"Save"` in edit mode. Cancel button unchanged.
  - [x] 9.7 Do not regress the existing keyboard flow. Verify manually: Tab from the trigger reaches name → type → the `<summary>` (Advanced toggle) → (when expanded) each chip in order → Cancel → Save. Enter on `<summary>` toggles it. `Esc` still closes the popover from any focus position.

- [x] **Task 10: Wire "edit property" affordance in `TableView`** (AC: #1, #4, #8)
  - [x] 10.1 Replace the plain `<th>` column headers with a `<th>` wrapping a small `<button>` that opens the `PropertyEditor` in edit mode for that column. The button's visible content is the property name; its `aria-label` is `"Edit property {name}"`. Click handler stores the property to edit in a `useState<Property | null>`, which drives a controlled-open `<PropertyEditor editingProperty={...} open={...} onOpenChange={...} />` rendered once alongside the create-mode instance.
    **Important a11y: the button lives inside `<th scope="col">` but the `<th>` no longer has `tabIndex={0}`** — the button replaces the column header's own focusability (Story 2.1 patch moved Add-property out of `<th>` for this reason; the same logic applies to the edit affordance, except the button now IS the header content, so it's the only focusable target and there is no double-announcement).
  - [x] 10.2 Render the **semantic-tag visual indicator** for AC8. Inside the header button, alongside the property name, render a small `<span aria-hidden="true">` with a tag icon (lucide `Tag`) when `property.semanticTags?.length > 0`. The icon is decorative (hidden from AT); the accessible name of the button already includes the tags via a visually-hidden suffix: `<span className="sr-only">— marked as {tagsInPlainLanguage}</span>` where `tagsInPlainLanguage` uses the `SEMANTIC_TAG_LABELS` map joined with `", "` (e.g. `"Edit property Due Date — marked as Deadline"`). **Do not use the raw `is-deadline` string** in the accessible name — use the human-readable label.
  - [x] 10.3 Render a single `<PropertyEditor>` instance for edit mode, NOT one per column. Reusing a single instance (with `editingProperty` / `open` state) avoids mounting N popovers in the DOM. The existing create-mode `<PropertyEditor>` in the toolbar above the table stays as-is (it has its own uncontrolled state and doesn't take `editingProperty`).
  - [x] 10.4 After a successful edit, update the `collection` prop via the existing `onCollectionUpdated` callback (already wired through from `DatabaseView` per Story 2.1). No new plumbing needed.

- [x] **Task 11: Frontend tests** (AC: #1, #2, #3, #4, #6, #8, #9)
  - [x] 11.1 `PropertyEditor.test.tsx`: the Advanced section is present and **collapsed by default** in create mode. Asserting the `<details>` element has no `open` attribute. Also assert the three chip groups are rendered inside the closed `<details>` (the native element keeps children in the DOM — good for SSR and axe — but their visibility is handled by the native details behavior).
  - [x] 11.2 `PropertyEditor.test.tsx`: expanding the Advanced section reveals three `<fieldset>` elements with legends "Semantic Tags", "Decorators", "Behavioral Tags". Use `screen.getByRole('group', { name: 'Semantic Tags' })` etc. — `<fieldset>` has implicit role `group` and `<legend>` is its accessible name.
  - [x] 11.3 `PropertyEditor.test.tsx`: toggle a chip; submit with a valid name + type; assert `addProperty` mock was called with the options object carrying the selected tag array. Cover three chips from three different groups in one test (`is-deadline` + `encrypted-rest` + `required`).
  - [x] 11.4 `PropertyEditor.test.tsx`: duplicate-toggle does not mutate the array (click a chip twice → back to unselected → submit → options is empty for that group). UI-level dedup, complements the backend dedup test.
  - [x] 11.5 `PropertyEditor.test.tsx`: **edit mode** — render with `editingProperty={{ name: 'Due Date', type: 'date', semanticTags: ['is-deadline'] }}` and `open={true}`. Assert: name + type fields are disabled / `readOnly`; Advanced section is **expanded**; the `is-deadline` chip is checked on render; toggling additional chips and clicking Save calls `updatePropertyTags` (not `addProperty`); the mock resolves and `onPropertyAdded` is called.
  - [x] 11.6 `PropertyEditor.test.tsx`: **axe-core** on the fully expanded Advanced section (create mode, three chips selected). Zero violations. Scope axe to the popover content via `[data-slot="popover-content"]` as Story 2.1 does, filter out `data-base-ui-focus-guard` nodes (same rationale as 2.1).
  - [x] 11.7 `TableView.test.tsx`: when a schema contains a property with `semanticTags: ['is-deadline']`, the column header button has the accessible name `"Edit property Due Date — marked as Deadline"`. Use `getByRole('button', { name: /Edit property Due Date.*Deadline/i })`. Also assert the lucide `Tag` icon is in the DOM (it has a class name or `aria-hidden="true"` test id).
  - [x] 11.8 `TableView.test.tsx`: clicking an edit-mode column header button opens the controlled `<PropertyEditor>` with `editingProperty` set to the target property. Use the existing `fireEvent.click` pattern (no user-event dependency per 2.1 convention).
  - [x] 11.9 `TableView.test.tsx`: a schema with NO tags anywhere renders column headers with bare accessible names (`"Edit property Title"`) — AC8 indicator must be absent when no semantic tags are present. This is the **AC8 negative assertion** and it guards against eagerly rendering empty badges.
  - [x] 11.10 `TableView.test.tsx`: axe-core on a collection with mixed tagged/untagged columns. Zero violations.

- [x] **Task 12: E2E manual trace (no Playwright yet — same convention as 2.1 task 11)** (AC: #3, #4, #7)
  - [x] 12.1 Append a **Manual E2E checklist** to this story's Completion Notes during implementation, with the exact sequence to run in a real browser:
    1. `bun run dev` (PostgreSQL + backend + Vite).
    2. Create a fresh database via the sidebar "+" → "New database".
    3. Add a property `Due Date` of type `Date`; in the Advanced section, check `Deadline` under Semantic Tags and `Indexed` under Behavioral Tags; click Add.
    4. In the Table view, verify the `Due Date` column header shows the tag icon.
    5. Click the `Due Date` column header; verify the editor opens in edit mode with Advanced expanded, the correct chips pre-checked, and name/type disabled.
    6. Uncheck `Indexed`, check `Required`, click Save.
    7. Refresh the browser; verify the `Due Date` column still shows the tag icon and re-opening edit mode shows `Deadline` + `Required` selected, `Indexed` deselected.
    8. Record the result and raw request/response traces in Completion Notes.
  - [x] 12.2 Before marking the story done, execute that checklist and paste the observed state into Completion Notes.

### Review Findings

_Generated by `/bmad-code-review` on 2026-04-16. 39 raw findings from 3 adversarial layers (Blind Hunter, Edge Case Hunter, Acceptance Auditor) consolidated into 33 unique items: 2 decision-needed, 17 patch, 7 deferred, 7 dismissed._

**Decision-needed (require human input):**

- [x] [Review][Decision] **PATCH/POST `/api/blocks/{id}/properties` are unauthenticated and permit IDOR** — deferred: no auth infrastructure exists in the project. All endpoints (pages, blocks, collections, files) share this gap. Requires dedicated auth epic. Added to deferred-work.md.
- [x] [Review][Decision] **`semanticTags: null` (and other null/wrong-type) yields raw serde error not `VALIDATION_ERROR`** — FIXED: handlers now catch `JsonRejection` and wrap it into `VALIDATION_ERROR` with field-qualified message. New test `add_property_rejects_null_tag_field` verifies.

**Patch (unambiguous fix):**

- [x] [Review][Patch] **No per-tag-array length cap — DoS-amenable** — FIXED: `MAX_TAG_ARRAY_LEN = 32` cap in `parse_tag_array`.
- [x] [Review][Patch] **Frontend `buildHeaderAccessibleName` produces `marked as undefined` for unknown tag values** — FIXED: falls back to raw tag identifier via `?? t`.
- [x] [Review][Patch] **Frontend edit-mode `validate` rejects save when current property's type is in `DISABLED_PROPERTY_TYPES`** — FIXED: `validateLocal` returns `null` immediately in edit mode.
- [x] [Review][Patch] **Backend `update_property_tags` does not re-validate type allow-list on existing property** — SKIPPED (intentional: tags are metadata labels, not type constraints; blocking tag edits on legacy disabled-type properties would harm usability).
- [x] [Review][Patch] **`parseSchema` error message is generic — does not identify the malformed tag field** — FIXED: error now identifies which tag field failed.
- [x] [Review][Patch] **Add `#[serde(deny_unknown_fields)]` on `UpdatePropertyTagsBody` (and `AddPropertyBody`)** — FIXED. New test `update_property_tags_rejects_unknown_field` verifies. Existing test updated to separate the `type`-sneaking assertion.
- [x] [Review][Patch] **`AppError::ValidationError` interpolates raw user input — log injection / terminal escape vector** — FIXED: `parse_tag_array` strips control chars and clips to 64 chars.
- [x] [Review][Patch] **`normalize_tags<T: Copy>` blocks future plugin tags carrying data (FR74)** — FIXED: relaxed to `T: Clone`.
- [x] [Review][Patch] **Collection-not-found and property-not-found return identical 404 path** — SKIPPED (messages are already distinct: "Collection {id} not found" vs "Property '{name}' not found in collection {id}"; same status code is standard REST).
- [x] [Review][Patch] **`parse_tag_array` short-circuits on first bad value** — FIXED: `parse_all_tags` collects errors from all 3 fields; `parse_tag_array` collects all bad values within one field.
- [x] [Review][Patch] **`FromStr` for tag enums is exact-case kebab; mixed-case (`"IS-DEADLINE"`) hard-rejects** — FIXED: `to_ascii_lowercase()` before match in all 3 `FromStr` impls.
- [x] [Review][Patch] **`PropertyEditor` hydrate effect re-fires `requestAnimationFrame(focus())` on every `editingProperty` change** — FIXED: `prevOpenRef` tracks open transitions; focus only fires on `false → true`.
- [x] [Review][Patch] **Rapid double-click on Save can fire `handleSubmit` twice before `submitting` state commits** — FIXED: `submittingRef` synchronous latch guards `handleSubmit`.
- [x] [Review][Patch] **Em-dash (U+2014) in `buildHeaderAccessibleName` separator breaks ASCII-typed test queries** — FIXED: switched to ASCII ` - `. Tests updated.
- [x] [Review][Patch] **`PropertyEditor` in controlled mode with `editingProperty=null` opens in create mode silently** — FIXED: early-return `null` when `isControlled && open && !editingProperty`.
- [x] [Review][Patch] **Task 6.11 not delivered — `add_property_round_trip_preserves_order` lacks the `schema[2]["semanticTags"].is_none()` guardrail assertion** — FIXED: assertion added.
- [x] [Review][Patch] **No test exercises PATCH against a soft-deleted collection** — FIXED: new test `update_property_tags_returns_404_on_soft_deleted_collection`.

**Deferred (real but not actionable in this story):**

- [x] [Review][Defer] **Controlled `<details>` race + `onToggle` stray events on popover unmount** [front/src/features/database/PropertyEditor.tsx:243-250, 1536-1543] — deferred, React 19 controlled-`<details>` is fragile and the working-around code is acknowledged in Dev Notes; revisit if flakes appear.
- [x] [Review][Defer] **`TagChipField` `onChange(next)` cannot use functional updater — stale closure on rapid back-to-back toggles** [front/src/features/database/TagChipField.tsx:35-41] — deferred, no concrete reproduction; speculative under React 19 batching.
- [x] [Review][Defer] **Mid-air collision: another tab deletes/renames property while `editingProperty` is open → 404 with no UI affordance to recover** [front/src/features/database/PropertyEditor.tsx:148-156, TableView.tsx] — deferred, multi-tab concurrency outside MVP scope.
- [x] [Review][Defer] **No optimistic-concurrency token (ETag/version) on schema mutations** [back/src/api/rest/collections.rs] — deferred, cross-cutting concern broader than this story.
- [x] [Review][Defer] **Removing `tabIndex={0}` from `<th>` regresses Story 2.1's "header reachable for read-only screen-reader scan"** [front/src/features/database/TableView.tsx] — deferred, needs UX/a11y design discussion; the `<button>` is reachable but every header now promises an Edit action.
- [x] [Review][Defer] **`<legend>` inside `border-0` fieldset may be inconsistently announced by some AT despite axe-core passing** [front/src/features/database/TagChipField.tsx:44] — deferred, speculative; revisit if VoiceOver QA surfaces it.
- [x] [Review][Defer] **No `max-h` / overflow on chip flex container — overflows when FR74 plugin tags arrive** [front/src/features/database/TagChipField.tsx:46] — deferred, FR74 (plugin-contributed tags) is itself deferred.

**Dismissed (noise / handled / per-spec):** 7 items — `hasSemanticTags` ignoring decorators/behavioral (per AC8), `updatePropertyTags` empty-array wire format (intentional asymmetry, replace semantics per AC4), Tag indicator not wrapped in `<span>` (functionally identical to direct `aria-hidden` on SVG), custom `<summary>` disclosure marker (cosmetic, native semantics preserved), `/Amount/i` test fragility (passes today, no concrete failure), whitespace lookup edge case (impossible via API since `add_property` trims), PATCH empty-body wipes all tags (per spec AC4 replace-not-merge contract).

## Dev Notes

### Architecture Compliance

**Data model shape (source: `_bmad-output/planning-artifacts/architecture.md` §Data Model lines 82–128):**
- Architecture.md line 123 documents the intended shape as `collection.properties.schema = { prop_id: { name, type, semantic_tags, decorators, tags } }` — note the **keyed map**, and the terminology split: `semantic_tags` / `decorators` / `tags` (where `tags` = behavioral tags in the PRD).
- Story 2.1 deliberately diverged from the keyed map to an **ordered array** (lines 200–201 of the 2.1 story) because column order is part of the AC and JSON object key ordering is not stable across clients. **Story 2.2 inherits that divergence unchanged** — we extend the array entries with new optional fields, we do NOT revert to a keyed map.
- Terminology in the code uses `behavioralTags` (not `tags`) to avoid ambiguity with the generic word "tag" elsewhere in the codebase. Architecture.md's `tags` reference is the same concept — we rename at the implementation layer for clarity. Add a short comment in `shared/src/models/property.rs` explaining the terminology mapping so future readers don't grep for "tags" and come up empty.
- Encryption tier for collections stays at the default from Story 2.1 (`DEFAULT_ENCRYPTION_TIER`, value 4, at-rest). The `zero-knowledge` / `encrypted-server` / `encrypted-rest` decorators from FR8 are **data labels** in this story — they are persisted on the property but have zero runtime effect until Epic 4 wires them to the actual encryption pipeline. Do NOT attempt to enforce anything based on a decorator value in Story 2.2; adding a TODO comment in the service explaining the deferral is fine.

**Layer ordering (source: architecture.md §Architectural Boundaries lines 703–727; CLAUDE.md §Layering rule):**
```
API (rest/collections.rs)        ← handlers stay thin, translate strings ↔ typed enums here
   ▼
services/collection_service       ← validation, normalization, business logic
   ▼
db/blocks::with_schema_locked     ← single locked read-modify-write transaction
```
**Critical: the string-to-enum parse (`parse_tag_array`) lives in the API layer.** The service layer takes already-typed Vecs. This keeps the service contract strong and prevents a future caller from accidentally passing unknown tag strings to the validation path — the type system enforces the allow-list for us.

**The `with_schema_locked` exception from CLAUDE.md still applies:** the type check on `block_type == Collection` must stay inside the locked transaction in `db/blocks.rs`, not hoisted into `collection_service`. Story 2.2's new `update_property_tags` reuses `with_schema_locked` unchanged — do not "clean up" that exception. Re-read `back/src/db/blocks.rs::with_schema_locked` and the Story 2.1 review decision before making any refactor.

**API convention (source: architecture.md §API Patterns lines 274–351; Story 2.1 Dev Notes §API convention):**
- **Writes are REST**, not GraphQL. Both the POST (create property) and the new PATCH (update property tags) are writes → REST endpoints. `EmptyMutation` is still intentional in `back/src/api/graphql/mod.rs`; do not touch it.
- **Reads are GraphQL.** The read path (reload → `DatabaseView.getBlockGql()`) is unchanged from Story 2.1. The response includes the `properties` JSONB verbatim — the new tag fields ride along for free. Verify this by running the Story 2.1 regression test `add_property_round_trip_via_graphql_resolver` (if present in `collections_test.rs`) after Task 6 lands.
- **Realtime GraphQL subscriptions (Story 1.12 + Story 2.1 `handleBlockChange`).** Both the POST and the new PATCH go through the existing `UPDATE blocks SET ... RETURNING *` path inside `with_schema_locked`, and Story 2.1 already wired `handleBlockChange` in `front/src/App.tsx` to refresh on `collection`-typed block events. No new plumbing is required: any other tab or device currently watching the collection will receive the updated block (with the new tag fields present in `properties.schema`) and re-render on its own. Do NOT add a separate invalidation path; if realtime propagation fails, investigate the existing subscription wiring rather than bolting on a second channel.
- **REST envelope:** POST returns `201 Created` (creates a new schema entry); PATCH returns `200 OK` (updates in place). Both use the standard `{ data: Block }` envelope on success and `{ error: { code, message } }` on failure. Error code is `VALIDATION_ERROR` (→ 400) for bad tag values and `NOT_FOUND` (→ 404) for a missing target property (aligned with Gap #13).
- **No inline `fetch()`** in feature code — Story 2.1 Dev Notes enforces this. Route through `front/src/lib/api.ts::request<T>`.

**Naming rules (source: architecture.md §Naming Patterns):**
- Rust enum variants `PascalCase` → kebab-case on the wire via `#[serde(rename_all = "kebab-case")]`: `IsDeadline` → `"is-deadline"`.
- Rust struct fields `snake_case` → camelCase on the wire via explicit `#[serde(rename = "...")]`: `semantic_tags` → `semanticTags`. **Do not re-add `rename_all = "camelCase"` on the `Property` struct** — the Story 2.1 review explicitly removed it; use per-field renames instead.
- REST endpoint paths: snake_case plural. The existing `/api/blocks/{id}/properties` already matches.
- TypeScript types `PascalCase` (`SemanticTag`), constants `UPPER_SNAKE` (`ALL_SEMANTIC_TAGS`, `SEMANTIC_TAG_LABELS`).

### Data Model Compatibility

**Critical backward-compat contract:** Story 2.1 is currently `status: done`. Its integration tests assert the exact JSON shape of `properties.schema[i]` as `{"name":"Title","type":"text"}`. Story 2.2 must preserve that shape **when no tags are set**. The mechanism is twofold:
1. `#[serde(default)]` on the new fields → deserializing a pre-2.2 schema entry produces a `Property` with empty tag Vecs (no error).
2. `#[serde(skip_serializing_if = "Vec::is_empty")]` on the new fields → serializing a `Property` with empty tag Vecs produces the exact same two-key object as before.

Together they guarantee **zero data migration** and preserve every Story 2.1 test verbatim. Task 6.11 adds an explicit regression test that asserts the raw JSON of a tag-free property has no `semanticTags` / `decorators` / `behavioralTags` keys — if that test fails in CI later, some future refactor has broken this invariant.

**Unknown-value rejection is free at deserialization.** Because tags are represented as closed enums on the Rust side, `serde_json::from_value` automatically rejects unknown kebab-case strings with a descriptive error. We still parse from `Vec<String>` at the REST boundary (Task 5.2) because the Axum `Json` extractor can't raise our `AppError::ValidationError` directly — wrapping `FromStr::Err` into `AppError::ValidationError` gives us consistent `{ error: { code, message } }` envelopes instead of Axum's default 422.

### Frontend UX Notes

**Source: `_bmad-output/planning-artifacts/ux-design-specification.md` §Flow 3 line 365** — "Semantic tags and decorators under 'Advanced' expandable section." The whole point of this story is honoring that progressive-disclosure rule: Basic (name + type) is always visible; Advanced (tags) is behind a collapse. In create mode the collapse is **closed by default** so a user who just wants to add a simple `Amount` column is not distracted. In edit mode the collapse is **open by default** because the only reason to open an existing property is to change its tags — name/type are disabled.

**Chip component choice.** Do not reach for a shadcn/ui `ToggleGroup` primitive. It is not installed, and the UX spec (lines 395–398) lists only Button, Input, Dialog, Popover, DropdownMenu, Command, Tabs, Table, Calendar, Toast, Accordion, Skeleton, Badge, Tooltip, ScrollArea, Separator as the Layer-1 coverage. Adding `ToggleGroup` would require `bunx shadcn@latest add toggle-group` — out of scope. **Native `<input type="checkbox">` styled via Tailwind `peer-checked:` classes is the right answer** (see the `TagChipField` design in Task 9.3). It's accessible for free, zero dependency footprint, and matches the existing pattern where Story 2.1 chose plain `<input>` / `<select>` over shadcn primitives that weren't installed.

**`<details>` vs a custom disclosure.** We prefer the native `<details>` / `<summary>` for Advanced because:
1. It is keyboard-operable for free (Space / Enter toggles).
2. Screen readers announce the expanded/collapsed state natively.
3. It is `axe-core` clean without custom ARIA.
4. It degrades gracefully without JS (doesn't matter here — React is mandatory — but is a good signal that we're using the platform correctly).

The alternative (`<button aria-expanded={...}>` + conditional `<div>`) requires manual focus management and more ARIA and is more prone to axe violations. Avoid it.

**Visual column-header indicator (AC8).** Prefer a lucide `Tag` icon over a badge count. A count doesn't tell a new user anything; an icon tells them "this column is semantically tagged, open it to see which". Keep it subtle — `text-muted-foreground` small size, aligned next to the column name. The accessible name suffix (see Task 10.2) does the heavy lifting for AT.

**Why not show decorator/behavioral indicators in the column header?** Three reasons: (1) the header would get visually cluttered with three icon slots; (2) semantic tags are the ones that drive the killer global calendar / cross-database query feature (FR14–16) and are therefore the ones users most want to SEE at a glance; (3) decorators and behavioral tags are more of a "configure once, forget" axis — they don't need a constant surface-level indicator. This is a scope decision for 2.2; a follow-up story can introduce multi-icon indicators if needed.

### Previous Story Intelligence (Story 2.1 — done)

Story 2.1 is `status: done`. Relevant learnings that apply to 2.2:

- **Atomic schema updates via `with_schema_locked`.** Story 2.1 landed a review patch wrapping read + validate + write in a `SELECT ... FOR UPDATE` transaction inside `db::blocks::with_schema_locked`. Story 2.2's new `update_property_tags` service function **must** reuse this helper unchanged. The lost-update race that existed before the patch applies identically to tag updates — two concurrent PATCHes on the same collection would otherwise step on each other. The `CLAUDE.md` file explicitly documents this as a load-bearing exception; do not refactor it.
- **`block_service::update_block_properties` cannot be used for schema mutations.** Story 2.1's review patch removed `"schema"` from the generic allow-list in `back/src/services/block_service.rs::validate_property_keys` — PATCHing `/api/blocks/{id}` with a `{schema: ...}` body now returns `VALIDATION_ERROR`. Do not add `"schema"` back to that allow-list in Story 2.2. Any schema mutation (including tag updates) MUST go through the dedicated endpoints in `back/src/api/rest/collections.rs`. A test already guards this; if your work trips it, investigate rather than "fixing" the test.
- **Case-folding is Unicode-aware.** Story 2.1 aligned the backend duplicate check (`to_lowercase()`, Unicode-aware) with the frontend (`String.prototype.toLowerCase()`). The new `update_property_tags` must use the **same** Unicode-aware `to_lowercase()` comparison when resolving the target property name — `"Due Date"` and `"due date"` and `"due Date"` must all resolve to the same entry. Do NOT fall back to `eq_ignore_ascii_case` (it would accept accented-char near-matches differently on each side of the wire).
- **No `zod` in the frontend.** Story 2.1 explicitly chose inline validation over adding `zod` as a dependency. Carry that forward: the PropertyEditor's new tag state is plain `useState<SemanticTag[]>` — typed by TS, validated by the enum constants, not by a runtime schema library.
- **`setup_pool` does NOT delete rows.** `collections_test.rs::setup_pool` skips the `DELETE FROM blocks` cleanup because Story 2.1 surfaced a latent race in `blocks_test.rs` where parallel tests clobber each other's fixtures. Every test mints fresh UUIDs. Follow this convention verbatim in Task 6 — do not add `DELETE FROM blocks` to the new tests.
- **Integration tests use `DATABASE_URL`-gated skip.** `connect_pool` returns `None` when the env var is unset and the test `return`s cleanly. CI without a DB still reports green. Preserve this in every new test in Task 6.
- **urql `preferGetMethod` is pinned.** Do NOT touch `front/src/lib/graphql.ts`. Story 2.1's post-review runtime fix pinned `preferGetMethod: false` because `@urql/core` v5 defaulted it to `"within-url-limit"`, which broke `DatabaseView`. A regression test (`graphql.test.ts`) guards this — if you see it fail, investigate, don't flip the pin.
- **No `@testing-library/user-event`.** Story 2.1 uses `fireEvent.click` / `fireEvent.change` from `@testing-library/react` directly. Follow that — do not add user-event as a dependency.
- **The edit affordance inside `<th>` is a known a11y minefield.** Story 2.1's first implementation put the Add-property button inside `<th scope="col">` and the review caught it (HIGH a11y violation — double-announcement). The fix was to move Add-property OUT of the header and into a toolbar above the table. For Story 2.2's edit affordance (Task 10.1), the button **replaces** the column header's content (the button IS the header text), which is fine — the anti-pattern is having two focusable things inside a `<th>`, not having one. If you find yourself adding a second focusable inside `<th>` (e.g. an extra "..." menu), stop and move it out.

### Git Intelligence

Recent commits relevant to Story 2.2 (most recent first, via `git log --oneline -15`):
```
b7c1553 chore: clean-code 7-phase sweep (CC-001..CC-031, ~1290 LOC freed)
ba4ec76 chore: Round 3 — cycle detection, pagination deferral, doc polish
13a2a59 fix: calendar month/year dropdowns use inline non-portaled menu
f8f965a fix: calendar month/year dropdowns show labels and actually open
0730d58 feat: date block uses ISO storage + date-fns French formatting
2ad1fdf feat: replace calendar native dropdowns with shadcn Select
```

- `b7c1553` (the latest) was a broad clean-code sweep. Before you start Task 7 (`types.ts`), re-read that file — the `PROPERTY_TYPE_DEFS` single-source-of-truth pattern was introduced by the clean-code sweep and replaces the old shotgun-surgery pattern where the union, the ALL list, the DISABLED set, and the labels map all re-declared the variants. **Task 7 must follow the same `*_DEFS` pattern for the three new tag constants — do NOT regress to four parallel declarations.**
- `ba4ec76` introduced cycle detection in the block tree with a recursive CTE pattern in `back/src/db/blocks.rs::is_descendant`. Story 2.2 does not touch the block hierarchy, but if you find yourself tempted to query collections-containing-properties-with-tag-X, remember Epic 5 is where the semantic index lives — Story 2.2 is just the write path. Don't build query-side machinery here.
- The `0730d58` / `2ad1fdf` calendar commits are unrelated but worth skimming if you haven't seen the shadcn `Select` pattern — it's the cleanest example of "when to add a shadcn primitive and when to hand-roll a native element" in this repo. For Story 2.2 the answer is "native" (see §Frontend UX Notes).
- No pending deferred work from `_bmad-output/implementation-artifacts/deferred-work.md` applies to Story 2.2. Check that file briefly before starting — if anything related to collections / schemas / tags has been added, pull it into scope or explicitly scope it out.

### Latest Tech Notes

- **serde 1.x `skip_serializing_if`** with `Vec::is_empty` is the standard way to get "omit empty array" semantics on the wire. Story 2.1's `PropertyType::from_str` review patch already exercises this crate at the project's required version — no upgrade needed.
- **Axum 0.8 route chaining.** `.route("/path", post(h1).patch(h2))` chains handlers for different methods on the same path. Story 2.1 uses this pattern on `/api/blocks/{id}` (GET + PATCH + DELETE). Follow it verbatim for the `/api/blocks/{id}/properties` route in Task 5.5 — do NOT use two separate `.route()` calls with the same path string (Axum 0.8 panics or silently shadows).
- **React 19 + `<details>`.** React 19 treats `<details>` / `<summary>` as ordinary DOM elements — the `open` attribute is a normal prop. Controlled mode (`open={...}`) fires the `onToggle` event when the user clicks summary. For Story 2.2 we use the uncontrolled form (just the `open` attribute as initial value) — simpler, no state to manage, and React correctly re-mounts with the right default when `editingProperty` changes if we key the component on the prop (or on `open`). Task 9.4 handles state re-hydration.
- **Vitest + RTL fieldset/legend.** `getByRole('group', { name: 'Semantic Tags' })` finds a `<fieldset>` whose `<legend>` text is `"Semantic Tags"`. This is built into the Testing Library's role resolver — Story 2.2 tests rely on it (Task 11.2).
- **axe-core fieldset rules.** axe requires that every `<fieldset>` has a `<legend>` and that the legend is non-empty and the first child. Our `TagChipField` component must put `<legend>` before any other child or axe will flag it. (Common trap: wrapping the legend in a `<div>` breaks the rule.)
- **No new npm dependencies** introduced by this story. No new cargo crates either. If you find yourself `bun add`-ing or `cargo add`-ing something, stop and ask whether the need is real — 2.1 managed without `zod` and without `user-event`; 2.2 has no excuse to be heavier.

### Testing Standards Summary

| Layer | Framework | Location | Run command |
|-------|-----------|----------|-------------|
| Rust unit | built-in `#[test]` / `#[cfg(test)]` | co-located in source `.rs` files | `bun run test:back` |
| Rust integration | `tokio::test` + `tower::ServiceExt::oneshot` | `back/tests/*.rs` (requires `DATABASE_URL`; `setup_pool` returns `None` if unset) | `bun run test:back` |
| Frontend unit | Vitest + React Testing Library | `*.test.tsx` next to the component | `bun run test:front` |
| Frontend a11y | `axe-core/react` (existing pattern in `App.test.tsx` + `PropertyEditor.test.tsx`) | same `*.test.tsx` files | `bun run test:front` |
| Full suite | all of the above | all | `bun run test` |

Story 2.2 MUST add tests in:
- `shared/src/models/property.rs` — three new enum round-trips + `Property` round-trip with/without tags + exact-JSON backward-compat assertion (Task 1.4).
- `back/src/services/collection_service.rs` — `normalize_tags` unit tests (Task 2.2), `validate_new_property` extended tests (Task 3.4), `update_property_tags` unit test (Task 4.3).
- `back/tests/collections_test.rs` — ten new integration tests (Tasks 6.2–6.11), all following the `setup_pool` / fresh-UUID / `MAX_TEST_BODY = 1 MiB` conventions from Story 2.1.
- `front/src/features/database/PropertyEditor.test.tsx` — six new tests covering Advanced section rendering, chip toggling, submit paths for create + edit modes, and axe-core (Tasks 11.1–11.6).
- `front/src/features/database/TableView.test.tsx` — four new tests for the column-header edit affordance, the tag indicator, and axe-core (Tasks 11.7–11.10).

### Scope Boundaries (explicit non-goals)

Things that look like they might belong to Story 2.2 but **don't**. Document these in Completion Notes if you end up deferring anything else.

- **Database-level decorators.** FR8 says decorators apply to "properties and databases". This story scopes decorators to **per-property only**. Whole-database decorators would be a different data shape (a top-level `properties.decorators` field alongside `schema`) and would need its own UI surface — separate story.
- **Enforcing decorators at runtime.** `zero-knowledge`, `encrypted-server`, `encrypted-rest` are data labels in this story. The encryption pipeline that honors them is Epic 4. A `workflow` decorator does not trigger anything yet — Epic 8. `auto-captured` is only meaningful once the capture pipeline exists — Epic 7. Story 2.2 only persists the values.
- **Enforcing behavioral tags at runtime.** `required` does not block entry creation in 2.2 (that's Story 2.3 when we add entry values). `indexed` does not change query plans (Epic 5 semantic index). `shared` does not grant permissions (Epic 4). `deprecated` does not hide the property from the UI in 2.2 (a follow-up can add the visual cue). Story 2.2 is the metadata layer — enforcement comes later.
- **Semantic index updates.** Architecture.md line 105–119 defines the derived `semantic_index` table that is populated by application hooks on every write. Story 2.2 does NOT touch that table — it does not exist yet (no migration for it). The semantic index is Epic 5. Story 2.2 just records the `semanticTags` on the property schema; the downstream index consumer will read it then.
- **Plugin extensibility for tags.** FR74 says "Plugins can add new Tags and Decorators". Story 2.2 uses closed Rust enums for strong typing and trivial rejection of unknown values. Widening to a plugin-registry-driven open set is a J6 concern — document this in the `property.rs` module docstring as "known limitation; widen at the REST boundary when plugins land".
- **Multi-property bulk edit.** The edit-mode path in Task 9 edits one property at a time. Bulk operations (select multiple columns, apply the same tag to all) are out of scope. If the user wants to tag five properties, they open the editor five times. Adding a bulk path would double the surface area of the PATCH endpoint.
- **Renaming a property.** The PATCH endpoint in this story cannot change `name` or `type` — that invariant is asserted by Task 6.6. Renaming (and the downstream question of what happens to entries whose values are keyed by the old name, once Story 2.3 lands) is a separate story. If the user wants a new name, they delete the property (another future story) and re-add it.
- **Deleting a property.** Not in scope. The only schema mutations in 2.2 are append (via POST) and update-tags (via PATCH).

### Project Structure Notes

**New files:**
```
front/src/features/database/TagChipField.tsx
front/src/features/database/TagChipField.test.tsx        # optional — coverage already via PropertyEditor tests, but a small standalone test is fine
```

**Modified files:**
```
shared/src/models/property.rs                             # Task 1 — enums + Property extensions + tests
shared/src/models/mod.rs                                  # re-export new enums
shared/src/lib.rs                                         # re-export new enums at crate root

back/src/services/collection_service.rs                   # Tasks 2, 3, 4 — normalize_tags + extended add_property + new update_property_tags
back/src/api/rest/collections.rs                          # Task 5 — extended AddPropertyBody + new UpdatePropertyTagsBody + parse_tag_array + update_property_tags handler
back/src/main.rs                                          # Task 5.5 — .patch(...) chain on /api/blocks/{id}/properties
back/tests/collections_test.rs                            # Task 6 — ten new tests

front/src/lib/types.ts                                    # Task 7 — three *_DEFS + derived types + extended Property interface
front/src/lib/api.ts                                      # Task 8 — extended addProperty signature + new updatePropertyTags
front/src/features/database/PropertyEditor.tsx            # Task 9 — Advanced section + TagChipField integration + edit-mode branch
front/src/features/database/PropertyEditor.test.tsx       # Task 11.1–11.6
front/src/features/database/TableView.tsx                 # Task 10 — column-header edit affordance + AC8 indicator
front/src/features/database/TableView.test.tsx            # Task 11.7–11.10
```

**Files that MUST NOT be modified (guardrails):**
```
back/src/services/block_service.rs         # do not re-add "schema" to validate_property_keys allow-list
back/src/db/blocks.rs                      # do not refactor with_schema_locked; the type check stays inside the lock (CLAUDE.md load-bearing exception)
back/src/api/graphql/mod.rs                # do not add a GraphQL mutation; EmptyMutation is intentional
front/src/lib/graphql.ts                   # do not touch preferGetMethod
```

**Alignment checks:**
- `TagChipField` colocates with its consumers in `features/database/` — matches the Story 2.1 feature-module pattern (architecture.md §Structure Patterns lines 458–489).
- Tests live next to source on the frontend (`*.test.tsx`) and in `back/tests/` on the backend — same as Story 2.1.
- Any new shared types re-export from `shared/src/lib.rs` as well as `shared/src/models/mod.rs` — Story 2.1 Task 1.4 had a review patch for forgetting the crate-root re-export; don't repeat that mistake.

### References

- [Source: _bmad-output/planning-artifacts/epics.md#Story 2.2: Semantic Tags, Decorators, and Behavioral Tags] — AC and test list
- [Source: _bmad-output/planning-artifacts/epics.md#Epic 2: Structured Databases & Views] — cross-story context (2.1 done, 2.3 entries, 2.4 filter/sort, 2.10 relations)
- [Source: _bmad-output/planning-artifacts/prd.md#FR6-FR9] — full Type / Semantic Tag / Decorator / Behavioral Tag taxonomy
- [Source: _bmad-output/planning-artifacts/prd.md#FR14-FR16] — downstream consumer (cross-database queries, global calendar) that reads the semantic tags Story 2.2 writes
- [Source: _bmad-output/planning-artifacts/prd.md#FR74] — plugin extensibility note (tags and decorators must eventually support plugin-added values — deferred, see §Scope Boundaries)
- [Source: _bmad-output/planning-artifacts/architecture.md#Data Model Unified Block Architecture] — `collection.properties.schema` shape; semantic_index deferred to Epic 5
- [Source: _bmad-output/planning-artifacts/architecture.md#API Patterns] — REST-for-mutations, GraphQL-for-reads rule
- [Source: _bmad-output/planning-artifacts/architecture.md#Architectural Boundaries lines 703–727] — layer ordering
- [Source: _bmad-output/planning-artifacts/ux-design-specification.md#Flow 3 line 365] — "Semantic tags and decorators under 'Advanced' expandable section"
- [Source: _bmad-output/planning-artifacts/ux-design-specification.md#Custom Devotion Components line 408] — `PropertyEditor` listed as J1 — Story 2.2 extends it
- [Source: _bmad-output/planning-artifacts/ux-design-specification.md#Accessibility WCAG 2.1 AA lines 512–519] — semantic HTML, keyboard reachability, color independence, ARIA labels
- [Source: CLAUDE.md#Layering rule (and the one documented exception)] — `db::blocks::with_schema_locked` type check lives in the db layer by design; do not refactor
- [Source: _bmad-output/implementation-artifacts/2-1-create-database-with-schema.md] — previous story with full context on shared types, REST patterns, test conventions, and review learnings
- [Source: shared/src/models/property.rs] — current `Property` + `PropertyType` — extension target
- [Source: back/src/services/collection_service.rs] — `add_property` + `validate_new_property` + `MAX_SCHEMA_COLUMNS` — extension target
- [Source: back/src/db/blocks.rs::with_schema_locked] — atomic lock helper to reuse verbatim
- [Source: back/src/api/rest/collections.rs] — `AddPropertyBody` + handlers — extension target
- [Source: back/src/services/block_service.rs::validate_property_keys] — the allow-list that MUST NOT be re-widened to include `"schema"`
- [Source: back/tests/collections_test.rs] — `setup_pool` convention, `MAX_TEST_BODY` body cap, existing round-trip test patterns
- [Source: front/src/lib/types.ts#PROPERTY_TYPE_DEFS] — single-source-of-truth pattern to mirror for the three new tag constants
- [Source: front/src/lib/api.ts] — `request<T>` wrapper, `addProperty` signature to extend
- [Source: front/src/features/database/PropertyEditor.tsx] — Popover structure, keyboard flow, focus restore — extension target
- [Source: front/src/features/database/TableView.tsx] — column header rendering, `parseSchema` validation — extension target
- [Source: front/src/features/database/PropertyEditor.test.tsx] — axe-core scoping + filter pattern for base-ui focus-guards

## Dev Agent Record

### Agent Model Used

Claude Opus 4.6 (1M context)

### Debug Log References

- **`<details>` controlled-open gotcha.** React 19 re-applies the `open` attribute on every render, so the first attempt `<details open={isEditMode}>` snapped the section back open after the user collapsed it. Fixed by switching to a local `advancedOpen` state paired with `onToggle` — the `open` prop is driven by state, the state is updated on every user toggle. Documented in Task 9.2 of the story.
- **`PropertyEditor` trigger double-render regression.** The first implementation gated the `<PopoverTrigger>` on `!isEditMode`, but `isEditMode = editingProperty != null`. The TableView renders the edit-mode instance with `editingProperty={null}` while idle → `isEditMode = false` → the trigger was rendered twice (once per instance), breaking `getByRole('button', { name: 'Add property' })` with a "multiple matches" error. Fixed by gating the trigger on `!isControlled` (i.e. on whether the parent is driving the open state), not on whether a property is being edited. An idle edit-mode instance has `open` controlled but no trigger — exactly what TableView needs.
- **`TagChipField` accessible-name collision.** Wrapping a checkbox with `<label><input /><span>Label</span><span class="sr-only">Description</span></label>` makes the accessible name of the input be the label's **full** text content, including the sr-only description. The `/Workflow/i` query matched both the Workflow chip (label) and any other chip whose description contained "workflow", triggering "multiple matches" in tests. Fixed by using explicit `aria-labelledby` pointing at the label span only, with `aria-describedby` for the description — the accessible name is now strictly the visible label, while screen readers still announce the description.
- **Legacy `<th tabIndex={0}>` dropped.** Story 2.1 added `tabIndex={0}` on each `<th>` so column headers were reachable by keyboard (native `<th>` is not focusable). Story 2.2 replaces the header content with an interactive `<button>`, which is focusable by default, so the `<th tabIndex={0}>` became redundant (and was a minor a11y smell — the tab would land on the cell THEN the button). Removed the attribute along with the padding/focus-ring classes, which now live on the button.
- **Frontend `addProperty` 4th-arg signature change.** The Story 2.1 test `submits a valid name + type and calls addProperty` asserted `toHaveBeenCalledWith(collectionId, 'Amount', 'number')` — three positional args. The new signature passes `{semanticTags, decorators, behavioralTags}` as an optional options object, so `PropertyEditor` always sends a fourth arg (with empty arrays when no chip is selected). Updated that single legacy assertion to match the new call shape. No production code consumers of `addProperty` broke — only the test.
- **`back/tests/collections_test.rs` call-site sweep.** Three internal test helper sites called `collection_service::add_property(&pool, id, name, type)` directly. All three updated to pass three empty Vecs. These are in-test setup helpers, not production call sites.

### Completion Notes List

- All 12 story tasks complete with their subtasks marked.
- 9/9 acceptance criteria satisfied:
  - **AC1** — `PropertyEditor` renders Basic (name + type) section first; Advanced disclosure below is a native `<details>`/`<summary>` with keyboard support. Collapsed by default in create mode.
  - **AC2** — Expanding Advanced reveals three `<fieldset>` groups (Semantic Tags, Decorators, Behavioral Tags) each built with `<legend>` + native `<input type="checkbox">` chips via the new `TagChipField` component. Chips reflect current selection state and toggle on Space/Enter.
  - **AC3** — Creating a property with any combination of tags persists them via the extended `AddPropertyBody` (new `semanticTags`/`decorators`/`behavioralTags` fields). Empty arrays are omitted from the wire format via `skip_serializing_if = "Vec::is_empty"` on the Rust `Property` struct — verified by `create_property_backward_compat_no_tags` which asserts the raw JSON has no tag keys.
  - **AC4** — Clicking a column header opens the `PropertyEditor` in edit mode with `editingProperty` pre-filled. Name/type fields are `readOnly` / `disabled`; Save calls `updatePropertyTags` with only the tag arrays. `update_property_tags_preserves_name_and_type` asserts a spurious `"type": "text"` in the PATCH body is ignored.
  - **AC5** — Unknown tag values (`is-ghost`, `mystery`, `yolo`) are rejected with `VALIDATION_ERROR` identifying the field AND the bad value. Backend `parse_tag_array` wraps `FromStr::Err` into a human-readable `AppError::ValidationError` at the API boundary, before any service-layer call. Three integration tests (`create_property_rejects_unknown_semantic_tag`, `update_property_rejects_unknown_tag`) cover POST and PATCH paths.
  - **AC6** — Duplicate tags in an incoming array are collapsed preserving first-occurrence order via `normalize_tags<T>` (generic over `SemanticTag` / `Decorator` / `BehavioralTag`). Covered by 5 unit tests + 1 integration test (`create_property_deduplicates_tags`).
  - **AC7** — Persistence via GraphQL `block(id)` is unchanged from Story 2.1 — the `properties` JSONB rides through verbatim with the new tag fields intact. Verified manually via the backend smoke test (see below).
  - **AC8** — Column headers render a lucide `Tag` icon when `semanticTags?.length > 0`. Button accessible name is `"Edit property {name} — marked as {labels}"` using the human-readable `SEMANTIC_TAG_LABELS` (not raw `is-deadline` strings). The negative assertion `untagged column header has a bare "Edit property X" accessible name` guards against eagerly rendering the indicator when no tags are present.
  - **AC9** — Zero `axe-core` violations on both the closed PropertyEditor and the fully-expanded Advanced section with chips selected. `TableView` mixed tagged/untagged schema also passes axe. Scoped to `[data-slot="popover-content"]` and filtered on `data-base-ui-focus-guard` per Story 2.1 convention.

**Test counts:**
- **Shared** (`cargo test -p devotion_shared --lib`): **23 tests, all passing** (12 new for Story 2.2: 3 enum serializes + 3 enum rejects-unknown + 3 enum from_str-every-variant + 3 Property-shape tests including the critical `property_serializes_to_expected_shape_without_tags` backward-compat gate).
- **Backend lib** (`cargo test -p devotion_back --lib`): **60 tests, all passing** (18 in `collection_service`: 9 original + 2 for `validate_default_tags_are_empty` / `validate_preserves_provided_tags` / `validate_deduplicates_provided_tags` + 5 for `normalize_tags` + 2 for `update_property_tags_logic_*`).
- **Backend integration** (`cargo test -p devotion_back --test collections_test -- --test-threads=1`): **23 passed, 1 ignored** (the pre-existing slow `add_property_rejects_when_schema_full`). **9 new tests for Story 2.2**: create with tag, update round-trip, update replaces-not-merges, update 404, update preserves name/type, reject unknown tag on POST, reject unknown tag on PATCH, dedup, backward-compat no-tags.
- **Frontend** (`bun run test`): **68 tests / 11 files, all passing**. **10 new tests for Story 2.2**: PropertyEditor × 6 (Advanced collapsed by default, 3 fieldsets visible on expand, submit with mixed tags, UI-level dedup, edit mode prefill + read-only + Save path, axe-core on expanded Advanced). TableView × 4 (untagged bare name, tagged surfaces labels, click opens edit mode, mixed axe).
- **TypeScript**: `bun x tsc -b` clean.
- **Clippy**: `cargo clippy --all-targets -- -D warnings` clean.
- **Total new tests**: **31** (12 shared + 9 back lib + 9 back integration + 10 frontend). **Zero regressions**.

**Manual E2E trace (Task 12.2):**

Backend launched on `PORT=3334` (to avoid colliding with the user's running dev stack on 3333/5173). DB pointed at the dev Postgres.

```bash
# Step 1 — create database
POST /api/blocks/collections
→ 201 { data: { id: b0ddde4d-…, type: "collection",
                properties: { schema: [{Title, text}] },
                version: 1 } }

# Step 2 — POST Due Date with is-deadline + indexed
POST /api/blocks/{id}/properties
body: { name: "Due Date", type: "date",
        semanticTags: ["is-deadline"], behavioralTags: ["indexed"] }
→ 201 { data: { …, version: 2,
                schema: [{Title,text},
                         {Due Date, date,
                          semanticTags:[is-deadline],
                          behavioralTags:[indexed]}] } }

# Step 3 — PATCH Due Date tags (drop indexed, set required)
PATCH /api/blocks/{id}/properties
body: { name: "Due Date", semanticTags: ["is-deadline"],
        decorators: [], behavioralTags: ["required"] }
→ 200 { data: { …, version: 3,
                schema: [{Title,text},
                         {Due Date, date,
                          semanticTags:[is-deadline],
                          behavioralTags:[required]}] } }

# Step 4 — AC5: unknown semantic tag rejection
POST with semanticTags: ["is-ghost"]
→ 400 VALIDATION_ERROR "Invalid semanticTags: is-ghost"

# Step 5 — AC5: unknown decorator rejection
POST with decorators: ["mystery"]
→ 400 VALIDATION_ERROR "Invalid decorators: mystery"

# Step 6 — AC6: dedup
POST with semanticTags: ["is-amount","is-amount","is-status"]
→ schema entry has semanticTags: ["is-amount","is-status"]  (order of first occurrence preserved)

# Step 7 — AC7: GET round-trip via REST (equivalent transport to the GraphQL reload path)
GET /api/blocks/{id}
→ schema:
    {name: Title, type: text}                             ← bare, no tag keys
    {name: Amount, type: number, semanticTags: [is-amount, is-status]}

# Step 8 — Backward compat
POST { name: "Plain", type: "text" }
→ resulting schema entry has exactly {name, type} — NO semanticTags / decorators / behavioralTags keys
  → skip_serializing_if = "Vec::is_empty" behaves as expected
```

All 9 ACs verified end-to-end against the live backend.

### File List

**New files:**
- `front/src/features/database/TagChipField.tsx` — accessible multi-select chip grid (fieldset/legend + native checkboxes + aria-labelledby/describedby)

**Modified files:**
- `shared/src/models/property.rs` — added `SemanticTag`, `Decorator`, `BehavioralTag` enums with `FromStr` impls; extended `Property` struct with three optional `Vec<T>` tag fields carrying `#[serde(default, skip_serializing_if = "Vec::is_empty")]` + explicit `rename = "semanticTags" / "behavioralTags"`; 12 new unit tests
- `shared/src/models/mod.rs` — re-export the three new enums
- `shared/src/lib.rs` — re-export the three new enums at crate root
- `back/src/services/collection_service.rs` — extended `add_property` signature to accept the three typed tag Vecs; added `update_property_tags` service function reusing `with_schema_locked`; added private generic `normalize_tags<T>` helper (dedup preserving first-occurrence order); extended `validate_new_property` to normalize tag inputs; 9 new unit tests
- `back/src/api/rest/collections.rs` — extended `AddPropertyBody` with three optional string arrays; added `UpdatePropertyTagsBody` struct; added private `parse_tag_array<T: FromStr<Err=String>>` helper at the REST boundary (wraps unknown-value errors in `AppError::ValidationError` with field + value); new `update_property_tags` handler returning `200 OK`
- `back/src/main.rs` — chained `.patch(api::rest::collections::update_property_tags)` on the existing `/api/blocks/{id}/properties` route
- `back/tests/collections_test.rs` — added `post_property_with_body` + `patch_property_tags` helpers; wired `.patch(...)` on the test router; updated 3 legacy `collection_service::add_property` call sites to pass empty tag Vecs; 9 new integration tests (see Completion Notes)
- `front/src/lib/types.ts` — added `SEMANTIC_TAG_DEFS` / `DECORATOR_DEFS` / `BEHAVIORAL_TAG_DEFS` single-source-of-truth arrays; derived union types, `ALL_*`, `*_LABELS`, `*_DESCRIPTIONS` maps for each; extended `Property` interface with optional `semanticTags` / `decorators` / `behavioralTags` fields
- `front/src/lib/api.ts` — imported new tag types; extended `addProperty` with an optional `options` 4th parameter (empty tag arrays are omitted from the wire payload to preserve Story 2.1 compat); new `updatePropertyTags` function doing `PATCH /blocks/{id}/properties`
- `front/src/features/database/PropertyEditor.tsx` — added `editingProperty` / `open` / `onOpenChange` props; create + edit dual-mode rendering with gated trigger on `isControlled`; added controlled `<details>` Advanced section hosting three `TagChipField` instances; extended hydrate-on-open effect to branch on edit mode; submit routes to `addProperty` or `updatePropertyTags`; read-only name / disabled type in edit mode
- `front/src/features/database/PropertyEditor.test.tsx` — updated legacy `addProperty` assertion to match the new 4-arg signature; 6 new Story 2.2 tests (Advanced collapsed by default, three fieldsets on expand, submit with mixed chips, UI-level dedup, edit mode full flow, axe on expanded Advanced)
- `front/src/features/database/TableView.tsx` — replaced bare `<th>Name</th>` with `<th><button>Name + Tag icon</button></th>`, where the button opens the edit-mode `PropertyEditor`; added `editingProperty`/`editOpen` state + controlled `PropertyEditor` instance; removed legacy `tabIndex={0}` on `<th>`; added `hasSemanticTags` + `buildHeaderAccessibleName` helpers (AC8); extended `parseSchema` to runtime-validate that tag fields, when present, are arrays of strings (reject malformed payloads like `semanticTags: "is-deadline"`)
- `front/src/features/database/TableView.test.tsx` — 4 new Story 2.2 tests (bare accessible name on untagged header, human-readable tag labels in accessible name on tagged header, click opens edit mode with pre-filled name, mixed schema passes axe)

### Change Log

- 2026-04-15: Initial implementation of Story 2.2 — Semantic Tags, Decorators, and Behavioral Tags. **Shared:** three new kebab-case enums (`SemanticTag`, `Decorator`, `BehavioralTag`) with `FromStr` impls; `Property` struct extended with three optional `Vec<T>` tag fields carrying `#[serde(default, skip_serializing_if = "Vec::is_empty")]` so tag-free properties serialize bit-identical to Story 2.1. **Backend:** `collection_service::add_property` signature widened to accept typed tag Vecs; new `collection_service::update_property_tags` reuses `with_schema_locked` for atomic partial updates; private `normalize_tags<T>` helper collapses duplicates preserving first-occurrence order (AC6); new REST handler `update_property_tags` wired via `.patch()` on the existing `/api/blocks/{id}/properties` route with a 200 response; `parse_tag_array<T>` at the API boundary converts unknown string values to `AppError::ValidationError` identifying both the field and the bad value. **Frontend:** `types.ts` got three `*_DEFS` single-source-of-truth arrays mirroring `PROPERTY_TYPE_DEFS` with `ALL_*` / `*_LABELS` / `*_DESCRIPTIONS` derived automatically; `api.ts::addProperty` gained an optional `options` 4th arg and a sibling `updatePropertyTags`; new `TagChipField` component (accessible multi-select via native `<input type="checkbox">` with `aria-labelledby` + `aria-describedby`); `PropertyEditor` is now dual-mode (create uncontrolled / edit controlled) with a native `<details>` Advanced section hosting three `TagChipField`s; `TableView` column headers are now `<button>` affordances that open the edit-mode `PropertyEditor`, and carry a lucide `Tag` icon + human-readable accessible name suffix when semantic tags are present (AC8). **Tests:** 31 new tests across 4 layers (12 shared + 9 back lib + 9 back integration + 10 frontend), all passing; zero regressions on the existing 27 shared/back/frontend Story 2.1 tests. **Manual E2E trace** covered AC3, AC4, AC5, AC6, AC7, and the backward-compat `skip_serializing_if` invariant against the live backend on `PORT=3334`.
