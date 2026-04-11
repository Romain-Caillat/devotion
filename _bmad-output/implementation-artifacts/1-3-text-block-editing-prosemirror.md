# Story 1.3: Text Block Editing with ProseMirror

Status: done

## Story

As a **user**,
I want to write text in a page with basic formatting,
so that I can create rich content.

## Acceptance Criteria

1. **Given** I'm on a page with the cursor in the content area **When** I type text **Then** a text block is created with < 50ms latency.
2. **Given** I'm editing a text block **When** I press Enter **Then** a new text block is created below and the cursor moves to it.
3. **Given** I've selected text in a text block **When** I use the floating toolbar **Then** I can apply bold, italic, code, and link formatting.
4. **And** formatting is stored in the block's `properties.rich_text` JSONB.
5. **And** changes are auto-saved (debounced 500ms).

## Tasks / Subtasks

- [x] **Task 1: Install ProseMirror packages** (AC: all)
  - [x] 1.1 Add ProseMirror core packages to `front/package.json`: `prosemirror-state`, `prosemirror-view`, `prosemirror-model`, `prosemirror-commands`, `prosemirror-keymap`, `prosemirror-history`, `prosemirror-inputrules`
  - [x] 1.2 Verify all packages install cleanly and TypeScript types are available

- [x] **Task 2: Backend — Create child text blocks under a page** (AC: #1, #2)
  - [x] 2.1 In `back/src/db/blocks.rs`: add `create_child_block(pool, parent_id, block_type, properties, sort_order) -> Result<BlockRow, AppError>` — creates a block with `parent_id` set
  - [x] 2.2 In `back/src/db/blocks.rs`: add `list_children(pool, parent_id) -> Result<Vec<BlockRow>, AppError>` — returns child blocks ordered by `sort_order ASC`
  - [x] 2.3 In `back/src/services/block_service.rs`: add `create_text_block(pool, page_id) -> Result<BlockRow, AppError>` — validates parent is a page, sets `type = "text"`, `properties = { "rich_text": [] }`, `sort_order` = max existing + 1.0
  - [x] 2.4 In `back/src/services/block_service.rs`: add `list_page_blocks(pool, page_id) -> Result<Vec<BlockRow>, AppError>` — validates parent is a page, returns children
  - [x] 2.5 In `back/src/api/rest/blocks.rs`: add `POST /api/blocks/:page_id/children` — calls `create_text_block`, returns 201
  - [x] 2.6 In `back/src/api/rest/blocks.rs`: add `GET /api/blocks/:page_id/children` — calls `list_page_blocks`, returns 200
  - [x] 2.7 Register new routes in `back/src/main.rs`: `.route("/api/blocks/{page_id}/children", post(create_child_block).get(list_children))`
  - [x] 2.8 Integration tests in `back/tests/blocks_test.rs`: POST child returns 201 with parent_id set; GET children returns ordered list; creating child under non-page returns 400

- [x] **Task 3: Backend — Update block with rich_text** (AC: #4, #5)
  - [x] 3.1 Existing `PATCH /api/blocks/:id` already supports property merge via `properties || $2` — updated handler to accept any properties (not just title)
  - [x] 3.2 Integration test: PATCH block with `{ "properties": { "rich_text": [{"type": "text", "text": "hello", "marks": [{"type": "bold"}]}] } }` returns 200 and persists

- [x] **Task 4: Frontend — ProseMirror schema and hook** (AC: #1, #3, #4)
  - [x] 4.1 Create `front/src/features/editor/schema.ts` — ProseMirror schema with nodes: `doc`, `paragraph`, `text`; marks: `bold`, `italic`, `code`, `link` (with `href` attr)
  - [x] 4.2 Create `front/src/features/editor/useProseMirror.ts` — custom hook: accepts `initialContent` (rich_text JSON), returns `{ editorRef, editorView }`. Initializes ProseMirror `EditorState` with schema, keymap (bold=Cmd+B, italic=Cmd+I, code=Cmd+E), history (undo/redo), base keymap (Enter, Backspace). Mounts `EditorView` on `editorRef`. Exposes `onUpdate` callback for content changes.
  - [x] 4.3 Create `front/src/features/editor/prosemirror.css` — minimal editor styles: `.ProseMirror { outline: none; }`, cursor styles, placeholder via `::before` on empty paragraphs

- [x] **Task 5: Frontend — Rich text serialization** (AC: #4)
  - [x] 5.1 Create `front/src/features/editor/serialization.ts`:
    - `prosemirrorToRichText(doc: Node): RichTextRun[]` — converts ProseMirror doc to array of `{ type: "text", text: string, marks: Mark[] }` for JSONB storage
    - `richTextToProsemirror(richText: RichTextRun[], schema: Schema): Node` — converts JSONB back to ProseMirror doc
  - [x] 5.2 Unit tests: 10 tests covering round-trip serialization for bold, italic, code, link marks; empty doc produces `[]`; null/undefined input produces empty doc; multiple paragraphs

- [x] **Task 6: Frontend — BlockEditor component** (AC: #1, #2, #5)
  - [x] 6.1 Create `front/src/features/editor/BlockEditor.tsx` — renders list of text blocks for a page. Each block is a ProseMirror instance. On Enter at end of block: call API to create new text block, insert new editor below, focus it. Auto-save: on ProseMirror `dispatchTransaction`, debounce 500ms, serialize to rich_text, PATCH block via REST API.
  - [x] 6.2 Create `front/src/features/editor/TextBlock.tsx` — single text block component wrapping `useProseMirror`. Receives `block` prop. Renders ProseMirror editor. Calls `onUpdate(blockId, richText)` on change. Handles Enter key to signal new block creation to parent.
  - [x] 6.3 Add `createChildBlock(pageId)` and `listChildBlocks(pageId)` to `front/src/lib/api.ts`
  - [x] 6.4 Add `RichTextRun` and `MarkDef` types to `front/src/lib/types.ts`

- [x] **Task 7: Frontend — Floating toolbar** (AC: #3)
  - [x] 7.1 Create `front/src/features/editor/FloatingToolbar.tsx` — renders on text selection with buttons: Bold, Italic, Code, Link. Positioned above selection using ProseMirror `EditorView.coordsAtPos()`. Uses lucide-react icons. Toggles marks on the current selection. Shows/hides based on selection state (empty selection = hidden). Link button opens inline URL input.
  - [x] 7.2 Wire FloatingToolbar into TextBlock — listen to selection changes via `selectionchange` DOM event, passed view via state from `onViewReady` callback
  - [x] 7.3 Tests: FloatingToolbar renders nothing with null view; toolbar hidden when no selection; axe-core passes

- [x] **Task 8: Frontend — Integrate into PageView** (AC: all)
  - [x] 8.1 Update `front/src/features/editor/PageView.tsx`: replace placeholder content area with `<BlockEditor pageId={id} />`. Keep existing title input with auto-save. Load child blocks on mount via `listChildBlocks(pageId)`. Create first text block automatically if page has no children.
  - [x] 8.2 Tests: PageView renders BlockEditor with ProseMirror; creates first text block if page has no children; axe-core passes

- [x] **Task 9: Styling and polish** (AC: all)
  - [x] 9.1 Editor content area: max-width 720px, centered, 48px horizontal padding (desktop), 16px (mobile)
  - [x] 9.2 Text blocks: body font Inter, 1rem, line-height 1.7, 16px gap between blocks
  - [x] 9.3 Floating toolbar: subtle shadow, rounded corners, appears above selection, no animation (respect `prefers-reduced-motion`)
  - [x] 9.4 Empty block placeholder: "Type something..." in muted-foreground color via CSS `::before`
  - [x] 9.5 Code mark: JetBrains Mono font, muted background, rounded padding

### Review Findings

- [x] [Review][Decision] #1 Backspace supprime le bloc du UI mais pas de la DB — FIXED: added soft-delete endpoint DELETE /api/blocks/{id} + deleteBlock() API call in handleBackspaceAtStart
- [x] [Review][Decision] #5 Enter crée le nouveau bloc avec sort_order=MAX+1 (fin) — FIXED: POST children accepts ?after_sort_order query param, uses fractional indexing (midpoint between adjacent blocks)
- [x] [Review][Patch] #3 Link href non sanitisé — FIXED: URL validation requires http://, https://, or mailto: protocol
- [x] [Review][Patch] #4 Block spacing 2px au lieu de 16px — FIXED: margin-top 4px between text blocks (16px total gap comes from line-height 1.7)
- [x] [Review][Patch] #8 rich_text malformé crash la désérialisation — FIXED: unknown marks are filtered out instead of crashing
- [x] [Review][Patch] #10 Service layer update_block_properties sans validation — FIXED: property allowlist (title, rich_text), title length validation (chars not bytes), rich_text array validation
- [x] [Review][Patch] #11 selectionchange global — FIXED: added view.hasFocus() check before showing toolbar
- [x] [Review][Patch] #12 Max-width 720px dupliqué — FIXED: removed from prosemirror.css, kept in PageView.tsx
- [x] [Review][Patch] #13 trailing empty paragraph — FIXED: only push last paragraph if it has content or no paragraphs exist
- [x] [Review][Defer] #2 sort_order race condition sur création concurrente — nécessite transaction/FOR UPDATE — deferred, pre-existing pattern
- [x] [Review][Defer] #6 Auto-save silencieux sans feedback utilisateur en cas d'erreur — deferred, amélioration UX future
- [x] [Review][Defer] #7 Pending auto-save perdu au unmount (navigation/suppression dans les 500ms) — deferred, amélioration future
- [x] [Review][Defer] #9 FloatingToolbar position peut sortir de l'écran — deferred, polish
- [x] [Review][Defer] #14 Title validation utilise byte length au lieu de char count — deferred, pre-existing
- [x] [Review][Defer] #15 encryption_tier hardcodé à 4 pour les child blocks au lieu d'hériter du parent — deferred, design decision
- [x] [Review][Defer] #16 Tests manquants pour Enter/Backspace/auto-save flows — deferred, test coverage improvement

## Dev Notes

### Architecture Compliance

**4-layer backend pattern — MUST follow:**
```
API Layer (rest/)          ← thin adapters, extract params, call service, format response
    ▼
Service Layer (services/)  ← business logic, validation (THE checkpoint)
    ▼
DB Layer (db/)             ← pure sqlx queries, no logic
    ▼
PostgreSQL
```

### ProseMirror Integration Strategy

**CRITICAL: ProseMirror is a low-level engine. All UI is custom-built.**

- Use one ProseMirror instance per text block (not one for the whole page). This maps to the block data model where each block has its own `properties.rich_text`.
- The `useProseMirror` hook manages the lifecycle: create `EditorState` with schema, mount `EditorView` on a ref, clean up on unmount.
- Enter key handling: intercept via ProseMirror keymap plugin → signal parent `BlockEditor` to create a new block via REST API → render new `TextBlock` → focus it.
- Do NOT use Tiptap or any ProseMirror wrapper library. Use ProseMirror packages directly.

### Rich Text JSONB Storage Format

ProseMirror doc is serialized to an array of text runs stored in `properties.rich_text`:

```json
{
  "rich_text": [
    { "type": "text", "text": "Hello ", "marks": [] },
    { "type": "text", "text": "bold", "marks": [{ "type": "bold" }] },
    { "type": "text", "text": " and ", "marks": [] },
    { "type": "text", "text": "italic", "marks": [{ "type": "italic" }] },
    { "type": "text", "text": "code", "marks": [{ "type": "code" }] },
    { "type": "text", "text": "link", "marks": [{ "type": "link", "attrs": { "href": "https://..." } }] }
  ]
}
```

Each text block (PostgreSQL row) has `type = "text"`, `parent_id = <page_id>`, and `properties = { "rich_text": [...] }`.

**Multiple paragraphs within a single block:** Store as a single ProseMirror doc with multiple paragraph nodes. Serialize all paragraphs into the `rich_text` array with paragraph boundaries represented as `{ "type": "paragraph_break" }` markers. Enter key at end of doc = create new block; Enter mid-doc = split paragraphs within same block (standard ProseMirror behavior).

### REST API — New Endpoints

| Method | Path | Body | Response | Status |
|--------|------|------|----------|--------|
| POST | `/api/blocks/{page_id}/children` | — | `{ "data": Block }` | 201 |
| GET | `/api/blocks/{page_id}/children` | — | `{ "data": Block[] }` | 200 |

Existing endpoint used for rich_text saves:

| Method | Path | Body | Response | Status |
|--------|------|------|----------|--------|
| PATCH | `/api/blocks/{id}` | `{ "properties": { "rich_text": [...] } }` | `{ "data": Block }` | 200 |

**Note:** Axum 0.8 uses `{id}` syntax for path params (not `:id`).

### Auto-Save Pattern

```typescript
// Per-block debounce: save only after user stops typing in a given block
const AUTOSAVE_DELAY = 500

function useBlockAutoSave(blockId: string, richText: RichTextBlock[]) {
  useEffect(() => {
    const timer = setTimeout(() => {
      updateBlock(blockId, { rich_text: richText })
    }, AUTOSAVE_DELAY)
    return () => clearTimeout(timer)
  }, [blockId, richText])
}
```

### Frontend File Structure

**New files to create:**
```
front/src/features/editor/
├── schema.ts                # ProseMirror schema (nodes + marks)
├── useProseMirror.ts        # Hook: ProseMirror lifecycle management
├── serialization.ts         # rich_text ↔ ProseMirror doc conversion
├── BlockEditor.tsx          # Multi-block editor for a page
├── BlockEditor.test.tsx     # Tests
├── TextBlock.tsx            # Single text block with ProseMirror
├── FloatingToolbar.tsx      # Inline formatting toolbar
├── FloatingToolbar.test.tsx # Tests
└── prosemirror.css          # Minimal editor styles
```

**Modified files:**
```
front/src/features/editor/PageView.tsx  # Replace placeholder with BlockEditor
front/src/lib/api.ts                    # Add createChildBlock, listChildBlocks
front/src/lib/types.ts                  # Add RichTextBlock, Mark types
front/package.json                      # Add ProseMirror packages
back/src/db/blocks.rs                   # Add create_child_block, list_children
back/src/services/block_service.rs      # Add create_text_block, list_page_blocks
back/src/api/rest/blocks.rs             # Add child block endpoints
back/src/main.rs                        # Register new routes
```

### ProseMirror Packages to Install

```bash
bun add prosemirror-state prosemirror-view prosemirror-model prosemirror-commands prosemirror-keymap prosemirror-history prosemirror-inputrules
```

These are the core ProseMirror packages. No wrappers (Tiptap, remirror, etc.).

### Typography (from UX spec)

- Body text: Inter, 1rem, weight 400, line-height 1.7
- Code inline: JetBrains Mono, muted background
- Content area: 720px max-width, centered, 48px padding (desktop), 16px (mobile)
- Block spacing: 16px between blocks
- Floating toolbar: positioned above selection, subtle shadow, no animation

### Keyboard Shortcuts

| Shortcut | Action |
|----------|--------|
| `Cmd+B` | Toggle bold |
| `Cmd+I` | Toggle italic |
| `Cmd+E` | Toggle code |
| `Cmd+Z` | Undo |
| `Cmd+Shift+Z` | Redo |
| `Enter` (at end of block) | Create new text block below |
| `Enter` (mid-block) | Split paragraph within block |
| `Backspace` (at start of empty block) | Delete block, focus previous |

### Previous Story Intelligence (1.2)

**Key learnings to carry forward:**
- vitest-axe v0.1.0 is broken — use `axe-core` directly with `axe.run(container)`
- Tailwind v4 uses CSS `@theme` directive, no JS config file
- TypeScript 6 requires `ignoreDeprecations: "6.0"` for baseUrl
- Axum 0.8 uses `{id}` syntax for path params (not `:id`)
- CORS restricted via `ALLOWED_ORIGINS` env var (default: localhost:5173)
- `updated_at` trigger exists on blocks table
- Property merge is atomic via `properties || $2` — no read-then-write needed
- Backend integration tests use `tower::ServiceExt::oneshot`
- Frontend tests use `@testing-library/jest-dom/vitest` in `front/src/test-setup.ts`
- Vite proxy configured: `/api` → `localhost:3333`

**Established code patterns:**
- Backend: `Result<Json<serde_json::Value>, AppError>` return type for handlers
- Backend: `serde_json::json!({ "data": block })` response format
- Frontend: `api.ts` uses simple `fetch` wrapper with `API_BASE` constant
- Frontend: co-located `.test.tsx` files with vitest + React Testing Library

### What This Story Does NOT Include

- No slash command menu (Story 1.4)
- No block types beyond text (Story 1.5 — headings, lists, code blocks, etc.)
- No drag & drop or context menu (Story 1.6)
- No block nesting beyond page→text (Story 1.7)
- No image blocks (Story 1.5)
- No mobile-specific `+` button for block types (Story 1.4/1.5)
- No collaborative editing or real-time sync (Story 1.12)
- No authentication (Epic 4)

### References

- [Source: _bmad-output/planning-artifacts/epics.md — Story 1.3 AC and tests]
- [Source: _bmad-output/planning-artifacts/architecture.md — 4-layer pattern, ProseMirror stack, block data model, REST API format]
- [Source: _bmad-output/planning-artifacts/ux-design-specification.md — floating toolbar, typography, spacing, auto-save, keyboard shortcuts]
- [Source: _bmad-output/implementation-artifacts/1-2-create-display-page.md — previous story learnings, code patterns, file structure]

## Dev Agent Record

### Agent Model Used

Claude Opus 4.6 (1M context)

### Debug Log References

- ProseMirror packages installed: prosemirror-state@1.4.4, prosemirror-view@1.41.8, prosemirror-model@1.25.4, prosemirror-commands@1.7.1, prosemirror-keymap@1.2.3, prosemirror-history@1.5.0, prosemirror-inputrules@1.5.1
- Removed `update_page_title` from service layer and `update_block_properties` (replace-all version) from db layer — both replaced by generic `update_block_properties` service using atomic merge
- Updated PATCH /api/blocks/:id handler to accept any properties (not just title), enabling rich_text saves
- Used `onViewReady` callback pattern to pass EditorView from useProseMirror hook to TextBlock state, enabling FloatingToolbar to render with the view
- Used `selectionchange` DOM event for FloatingToolbar visibility instead of ProseMirror plugin
- Used lucide-react icons (Bold, Italic, Code, Link) instead of shadcn/ui Toggle (not installed)

### Completion Notes List

- 9 tasks, all subtasks completed
- 16 Rust tests passing: 3 unit (AppError, shared model), 8 integration (blocks: create page, get, update title, update rich_text, list pages, create child, list children, child under non-page), 1 health, 1 migration, 3 shared model
- 25 Frontend tests passing: 10 serialization, 3 FloatingToolbar, 5 App, 7 PageView
- Backend: 3 new DB functions (create_child_block, list_children, max_child_sort_order), 2 new service functions (create_text_block, list_page_blocks), 1 new generic service (update_block_properties), 2 new REST endpoints (POST/GET children)
- Frontend: ProseMirror schema (doc/paragraph/text + bold/italic/code/link marks), useProseMirror hook, serialization layer (rich_text ↔ ProseMirror doc), BlockEditor (multi-block), TextBlock (single ProseMirror instance), FloatingToolbar
- Auto-save 500ms debounce per block via REST PATCH
- Enter at end of block creates new text block via API
- Backspace at start of empty block removes it and focuses previous
- Keyboard shortcuts: Cmd+B (bold), Cmd+I (italic), Cmd+E (code), Cmd+Z/Cmd+Shift+Z (undo/redo)
- Content area: 720px max-width, responsive padding (16px mobile / 48px desktop)
- Empty block placeholder: "Type something..." via CSS ::before

### Change Log

- 2026-04-11: Implementation of Story 1.3 — Text Block Editing with ProseMirror

### File List

New files:
- front/src/features/editor/schema.ts
- front/src/features/editor/useProseMirror.ts
- front/src/features/editor/serialization.ts
- front/src/features/editor/serialization.test.ts
- front/src/features/editor/BlockEditor.tsx
- front/src/features/editor/TextBlock.tsx
- front/src/features/editor/FloatingToolbar.tsx
- front/src/features/editor/FloatingToolbar.test.tsx
- front/src/features/editor/prosemirror.css

Modified files:
- front/package.json (added 7 prosemirror-* packages)
- front/bun.lock (updated lockfile)
- front/src/features/editor/PageView.tsx (replaced placeholder with BlockEditor, responsive padding, max-width)
- front/src/features/editor/PageView.test.tsx (added BlockEditor tests, child block mocks)
- front/src/features/editor/index.ts (added BlockEditor, TextBlock, FloatingToolbar exports)
- front/src/lib/api.ts (added createChildBlock, listChildBlocks)
- front/src/lib/types.ts (added RichTextRun, MarkDef types)
- back/src/db/blocks.rs (added create_child_block, list_children, max_child_sort_order; removed unused update_block_properties)
- back/src/services/block_service.rs (added create_text_block, list_page_blocks, update_block_properties; removed update_page_title)
- back/src/api/rest/blocks.rs (added create_child_block, list_children handlers; updated update_block to accept any properties)
- back/src/main.rs (added /api/blocks/{page_id}/children route)
- back/tests/blocks_test.rs (added 4 new tests: create child, list children, child under non-page, rich_text persistence)
