# Story 1.6: Block Drag & Drop and Context Menu

Status: done

## Story

As a **user**,
I want to drag blocks to reorder them and access a context menu,
so that I can organize my page content.

## Resolution

Covered by Story 1.5.1 (Plate migration). Plate provides natively:
- **Drag & drop**: `@platejs/dnd` plugin with `BlockDraggable` component — drag handle appears on hover, drop indicators, sort order updates
- **Context menu**: `@platejs/block-menu-kit` with `BlockContextMenu` component — Delete, Duplicate, Turn Into block type
- **Block selection**: `@platejs/block-selection` — multi-block select with Cmd+A, bulk operations

No additional code was needed beyond the Plate plugin configuration in `plate-editor-kit.ts`.

## Dev Agent Record

### Agent Model Used
Claude Opus 4.6 (1M context)

### Completion Notes List
- Resolved via Plate migration (Story 1.5.1) — DndKit, BlockMenuKit, BlockSelectionKit installed and configured
- No custom implementation required
