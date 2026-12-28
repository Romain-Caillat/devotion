# Sprint Change Proposal — Migration to Plate Editor Framework

**Date:** 2026-04-11
**Triggered by:** Story 1.5 (Multiple Block Types)
**Scope:** Moderate — Backlog reorganization + new implementation story
**Status:** Pending approval

---

## 1. Issue Summary

During implementation and manual testing of Stories 1.3-1.5 (ProseMirror block editor), critical usability issues were discovered:

- Headings render as styled divs but don't behave like real headings (Enter doesn't work correctly)
- Bullet/numbered list auto-continuation on Enter is broken
- Backspace between blocks returns cursor to the start of the previous block instead of the end
- Cross-block navigation and focus management are fragile

**Root cause:** The "one ProseMirror instance per block" architecture requires extensive manual coordination (Enter, Backspace, focus, selection) that is inherently fragile. This is a fundamental limitation, not a fixable bug.

**Decision:** Replace the custom ProseMirror block editor with **Plate** (platejs.org), a Notion-like editor framework built on Slate.js with native shadcn/ui integration. Plate handles all block-level operations natively.

---

## 2. Impact Analysis

### Epic Impact

**Epic 1 (Pages & Block Editor):**
- Stories 1.1, 1.2: **No change** — infrastructure and page CRUD remain valid
- Stories 1.3, 1.4, 1.5: **Superseded** by Story 1.5.1 — their code will be replaced entirely
- Story 1.6 (Drag & Drop): **Simplified** — Plate provides built-in DnD; only context menu remains custom
- Story 1.7 (Block Nesting): **Simplified** — Plate handles Tab/Shift+Tab nesting natively
- Story 1.8 (Sidebar): **No change**
- Story 1.9 (Keyboard Shortcuts): **Simplified** — Plate provides Undo/Redo natively
- Stories 1.10-1.12: **No change**

**Epic 2 (Databases):**
- Story 2.3 (Database Entries): **Benefits** — Plate custom blocks enable database-view blocks cleanly

### Artifact Changes Needed

**Architecture document:**
- Data model section: document that page editorial content is stored as a single JSONB array in `properties.content` (Slate node format), not as separate rows
- API section: remove `/api/blocks/{page_id}/children` for editorial content (keep for structural blocks)
- Frontend section: replace ProseMirror component strategy with Plate plugin architecture
- Tech stack: replace "ProseMirror (low-level, custom blocks)" with "Plate (platejs.org) — Slate-based block editor with shadcn/ui integration"

**PRD:** No changes needed. Functional requirements remain identical.

**UX Design Specification:**
- Update Layer 2 custom components table: `BlockRenderer`, `SlashCommandMenu`, `FloatingToolbar` are now Plate built-ins
- `BlockHandle` → Plate's built-in side menu drag handle
- Add note: Plate provides `@platejs/callout`, `@platejs/toggle`, `@platejs/code-block` natively

### Technical Impact

**Backend (Rust/Axum):**
- Remove: `create_text_block`, `create_typed_child_block`, `list_children`, `max_child_sort_order`, `next_sort_order_after` functions
- Simplify: `update_block_properties` — page content saved as single JSONB update
- Keep: Page CRUD, database/collection operations, permission checks
- Migration: SQL migration to merge existing child blocks into parent page `properties.content`
- Estimated reduction: ~40% of block-related backend code

**Frontend (React):**
- Delete: ~25 files in `features/editor/` (~1500 lines)
- Replace with: Plate configuration + custom Plate plugins (~200-300 lines)
- Keep: `PageView.tsx` (adapted), sidebar, API client (simplified)
- New deps: `platejs`, `@platejs/basic-nodes`, `@platejs/list`, `@platejs/code-block`, `@platejs/callout`, `@platejs/toggle`, `@platejs/slash-command`, `@platejs/dnd`, `@platejs/selection`

---

## 3. Recommended Approach

**Direct Adjustment** — Create Story 1.5.1 to execute the migration within the current Epic 1 plan.

**Rationale:**
- We are early in the editor implementation (5 stories, ~1500 lines) — migration cost is low now, exponentially higher later
- Plate eliminates the fundamental architectural limitation (manual block coordination) that caused all reported bugs
- Net code reduction: ~1200 lines deleted, ~300 added
- Future stories (1.6 DnD, 1.7 nesting, 1.9 shortcuts) become significantly simpler
- The existing backend block infrastructure remains valid for structural blocks (pages, databases, views)

**Effort:** Medium (single story)
**Risk:** Low — Plate is well-documented, has native shadcn/ui support, and the migration scope is bounded
**Timeline impact:** None — Story 1.5.1 replaces Stories 1.3-1.5 work, not extends it

---

## 4. Detailed Change Proposals

### New Story: 1.5.1 — Migrate to Plate Editor Framework

**Epic:** 1 (Pages & Block Editor)
**Position:** After Story 1.5 (which is marked done)
**Prerequisites:** Stories 1.1, 1.2 (infrastructure + page CRUD)

**Scope:**
- Install Plate and required plugins
- Create Plate editor configuration with all block types (text, heading H1-H3, bullet list, numbered list, toggle, code, quote, divider, callout)
- Integrate Plate's built-in slash menu and floating toolbar
- Adapt `PageView.tsx` to use Plate editor
- Simplify backend: single JSONB save for page content
- Write SQL migration to convert existing child blocks to Plate document format
- Delete old ProseMirror-based editor code
- Update tests

**Acceptance criteria:**
All 9 ACs from Story 1.5 remain valid, plus:
- AC10: Backspace at start of a block merges content with the previous block
- AC11: Arrow key navigation between blocks works seamlessly
- AC12: Cross-block text selection works

### Story Modifications

**Story 1.6 (Drag & Drop):**
```
OLD:
- WHEN I hover over a block THEN a drag handle appears
- WHEN I drag the handle THEN the block follows

NEW:
- Plate's built-in side menu provides drag handle and drop indicators
- Focus: implement context menu (Delete, Duplicate, Turn into, Color)
- Drag & drop block reordering is provided by @platejs/dnd
```

**Story 1.7 (Block Nesting):**
```
OLD:
- WHEN I press Enter inside the toggle THEN child blocks are created nested via parent_id
- Nesting via parent_id in blocks table

NEW:
- Plate handles nesting natively via Tab/Shift+Tab
- Toggle block children are part of the Plate document tree (properties.content)
- No parent_id needed for editorial content nesting
```

**Story 1.9 (Keyboard Shortcuts):**
```
OLD:
- Implement Cmd+Z/Cmd+Shift+Z undo/redo
- Implement keyboard shortcuts system

NEW:
- Undo/Redo provided by Plate (slate-history)
- Focus: Cmd+K search palette, Cmd+N new page, Escape close palettes
```

---

## 5. Implementation Handoff

**Scope classification:** Moderate

**Handoff plan:**
1. **Dev team** (immediate): Implement Story 1.5.1 via `dev-story`
2. **Architecture update** (post-implementation): Update architecture.md sections on data model, API, and frontend component strategy
3. **Epics update** (now): Update stories 1.6, 1.7, 1.9 descriptions in epics.md to reflect simplified scope

**Success criteria:**
- All 12 ACs of Story 1.5.1 pass
- All existing page CRUD functionality preserved
- Net code reduction achieved
- Stories 1.6-1.9 can proceed without custom ProseMirror knowledge
