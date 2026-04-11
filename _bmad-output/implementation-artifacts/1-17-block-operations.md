# Story 1.17: Block Operations

Status: backlog

## Story

As a **user**,
I want to color blocks, move them between pages, deep-link to specific blocks, and comment on content,
so that I can organize and collaborate on my content effectively.

## Acceptance Criteria

1. **Given** I right-click a block **Then** I can set text color or background color from 10 color options.
2. **Given** I right-click a block and select "Move to" **Then** a page picker opens and the block is moved to the selected page.
3. **Given** I right-click a block and select "Copy link" **Then** a URL to that specific block is copied to clipboard; pasting it navigates directly to the block.
4. **Given** I select text or a block and click "Comment" **Then** I can add a threaded comment; comments are visible in the margin and can be resolved.

## Tasks / Subtasks

- [ ] **Task 1: Block color/background**
  - [ ] 1.1 Add color options to block context menu (10 text colors + 10 background colors)
  - [ ] 1.2 Store color as block property in Slate nodes
  - [ ] 1.3 Render colors via Plate's font/highlight plugins

- [ ] **Task 2: Move block to another page**
  - [ ] 2.1 Add "Move to" in block context menu
  - [ ] 2.2 Open page picker (reuse `PagePicker` component)
  - [ ] 2.3 Remove block from current page, insert in target page's content
  - [ ] 2.4 Backend: atomic move (update both pages' content in one transaction)

- [ ] **Task 3: Copy link to block**
  - [ ] 3.1 Generate block anchor URLs: `/page/{pageId}#block-{blockId}`
  - [ ] 3.2 Add "Copy link" to block context menu
  - [ ] 3.3 On page load with anchor hash, scroll to and highlight the target block

- [ ] **Task 4: Comment system**
  - [ ] 4.1 Wire existing Plate `CommentKit` and `DiscussionKit` plugins
  - [ ] 4.2 Add "Comment" button to floating toolbar
  - [ ] 4.3 Comment sidebar/popover showing threads
  - [ ] 4.4 Resolve/reopen comments
  - [ ] 4.5 Backend: comment storage (separate table or JSONB)

## Dev Notes

### Plate Plugins
- Font color: `FontKit` already active
- Comments: `comment-kit.tsx` and `discussion-kit.tsx` already installed but not wired
- Block context menu: `block-menu-kit.tsx` already handles some operations

## Dev Agent Record

### Agent Model Used

### Debug Log References

### Completion Notes List

### File List
