# Story 1.14: Page System Polish

Status: ready-for-dev

## Story

As a **user**,
I want a complete page management system with search, icons, favorites, trash, import/export, and context menus,
so that I can organize, find, and manage my pages efficiently.

## Acceptance Criteria

1. **Given** I click a page icon in the sidebar or page header **Then** an emoji picker opens to set the page icon; the icon shows in sidebar, breadcrumbs, and page header.
2. **Given** I press Cmd+K **Then** a search palette opens with full-text search across all page titles and content.
3. **Given** I right-click a page in the sidebar **Then** a context menu appears with: Rename, Delete, Duplicate, Add to Favorites, Copy link.
4. **Given** I delete a page **Then** it moves to Trash; I can view trash and restore or permanently delete pages.
5. **Given** I click "Add to Favorites" **Then** the page appears in a Favorites section at the top of the sidebar.
6. **Given** I open the sidebar **Then** a "Recent" section shows the last 5-10 pages I visited.
7. **Given** I select "Duplicate" on a page **Then** a copy is created with "(Copy)" suffix, including all content.
8. **Given** I click Import **Then** I can import Markdown, HTML, or DOCX files as new pages.
9. **Given** I click Export on a page **Then** I can export as PDF, Markdown, or HTML.

## Tasks / Subtasks

- [ ] **Task 1: Page icon (emoji picker)** (AC: #1)
  - [ ] 1.1 Install emoji picker component (can reuse `@platejs/emoji-kit` or standalone `emoji-mart`)
  - [ ] 1.2 Add `icon` property to page blocks (backend: add to property allowlist)
  - [ ] 1.3 Create `PageIcon` component: shows emoji, click to open picker, default to 📄
  - [ ] 1.4 Show icon in: sidebar tree, breadcrumbs, page header
  - [ ] 1.5 Save icon via `updateBlock(pageId, { icon: '🏠' })`

- [ ] **Task 2: Search Cmd+K** (AC: #2)
  - [ ] 2.1 Backend: add `GET /api/blocks/pages/search?q=query` endpoint — searches title and content JSONB
  - [ ] 2.2 Frontend: create `SearchPalette` component using `cmdk` (already installed)
  - [ ] 2.3 Global Cmd+K listener to open search
  - [ ] 2.4 Search results show page icon + title + breadcrumb path
  - [ ] 2.5 Enter navigates to selected page, Escape closes

- [ ] **Task 3: Sidebar context menu** (AC: #3)
  - [ ] 3.1 Add right-click handler to `PageTree` items
  - [ ] 3.2 Create context menu with shadcn `ContextMenu` component
  - [ ] 3.3 Actions: Rename (inline edit), Delete (move to trash), Duplicate, Add/Remove Favorites, Copy link
  - [ ] 3.4 Rename: turns title into inline editable input

- [ ] **Task 4: Trash UI** (AC: #4)
  - [ ] 4.1 Backend: add `GET /api/blocks/trash` — lists soft-deleted pages
  - [ ] 4.2 Backend: add `POST /api/blocks/{id}/restore` — sets `alive = true`
  - [ ] 4.3 Backend: add `DELETE /api/blocks/{id}/permanent` — hard delete
  - [ ] 4.4 Frontend: "Trash" section at bottom of sidebar, opens trash view
  - [ ] 4.5 Trash view: list of deleted pages with Restore and Delete Permanently buttons

- [ ] **Task 5: Favorites** (AC: #5)
  - [ ] 5.1 Store favorites in localStorage (per-user, no backend needed for single-user)
  - [ ] 5.2 "Favorites" section at top of sidebar, above page tree
  - [ ] 5.3 Add/remove via context menu or star icon
  - [ ] 5.4 Favorites are drag-reorderable

- [ ] **Task 6: Recent pages** (AC: #6)
  - [ ] 6.1 Track recent page visits in localStorage (last 10, deduplicated)
  - [ ] 6.2 "Recent" section in sidebar or in search palette results
  - [ ] 6.3 Update on each page navigation

- [ ] **Task 7: Duplicate page** (AC: #7)
  - [ ] 7.1 Backend: add `POST /api/blocks/{id}/duplicate` — deep copies page + content
  - [ ] 7.2 Frontend: wire to context menu "Duplicate" action
  - [ ] 7.3 Duplicated page appears as sibling with "(Copy)" title suffix

- [ ] **Task 8: Import** (AC: #8)
  - [ ] 8.1 Create `ImportDialog` component with file picker (accepts .md, .html, .docx)
  - [ ] 8.2 Use Plate's `MarkdownKit` to parse Markdown → Slate nodes
  - [ ] 8.3 Use Plate's `DocxKit` to parse DOCX → Slate nodes
  - [ ] 8.4 Create new page with imported content
  - [ ] 8.5 Add import button to sidebar header or "..." menu

- [ ] **Task 9: Export** (AC: #9)
  - [ ] 9.1 Use Plate's Markdown serialization for MD export
  - [ ] 9.2 Use Plate's HTML serialization for HTML export
  - [ ] 9.3 Use browser print / Plate's PDF export for PDF
  - [ ] 9.4 Add export menu to page "..." menu (top-right)

## Dev Notes

### Dependencies
- `cmdk` already installed for search palette
- `emoji-mart` likely installed by Plate (check node_modules)
- Plate MarkdownKit and DocxKit already in DevotionEditorKit
- shadcn ContextMenu component may need installation

### References
- [Source: Notion feature gap analysis]

## Dev Agent Record

### Agent Model Used

### Debug Log References

### Completion Notes List

### File List
