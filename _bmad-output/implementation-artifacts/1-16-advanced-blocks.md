# Story 1.16: Advanced Blocks

Status: backlog

## Story

As a **user**,
I want advanced block types like simple tables, column layouts, synced blocks, and template buttons,
so that I can create complex structured content.

## Acceptance Criteria

1. **Given** I type `/table` **Then** a simple table is inserted with 3x3 default; I can add/remove rows and columns, resize column widths, and toggle header row/column.
2. **Given** I type `/columns` or `/2 columns` **Then** a multi-column layout is inserted; I can drag blocks between columns and resize column widths.
3. **Given** I select blocks and choose "Turn into synced block" **Then** the blocks become a synced block that can be referenced from other pages; editing in one place updates all instances.
4. **Given** I type `/button` **Then** a template button is inserted; I can configure its label and template content; clicking inserts the template.

## Tasks / Subtasks

- [ ] **Task 1: Simple Table**
  - [ ] 1.1 Install `@platejs/table-kit` (already referenced in editor-kit, may need explicit install)
  - [ ] 1.2 Configure table plugin with add row/column, delete, resize, header toggle
  - [ ] 1.3 Add to slash menu
  - [ ] 1.4 Tab navigation between cells

- [ ] **Task 2: Column Layout**
  - [ ] 2.1 Install `@platejs/column-kit`
  - [ ] 2.2 Configure 2/3/4/5 column options
  - [ ] 2.3 Add to slash menu
  - [ ] 2.4 Drag blocks between columns

- [ ] **Task 3: Synced Blocks**
  - [ ] 3.1 Design synced block data model (reference block pointing to source)
  - [ ] 3.2 Backend: synced block CRUD, reference resolution
  - [ ] 3.3 Frontend: synced block UI with colored border, sync indicator
  - [ ] 3.4 Unsync to create independent copy

- [ ] **Task 4: Template Button**
  - [ ] 4.1 Create template button block type
  - [ ] 4.2 Template editor (configure label + template content)
  - [ ] 4.3 Click handler inserts template content below button

## Dev Notes

### Plate Plugins
- Table: `@platejs/table` with full features (merge, resize, DnD rows)
- Column: `@platejs/layout` for multi-column
- Synced blocks and template buttons are custom implementations

## Dev Agent Record

### Agent Model Used

### Debug Log References

### Completion Notes List

### File List
