# Story 1.13: Editor Polish

Status: ready-for-dev

## Story

As a **user**,
I want a polished editor with all common formatting options and block types exposed,
so that I have feature parity with modern block editors like Notion.

## Acceptance Criteria

1. **Given** I type `/toc` **Then** a Table of Contents block is inserted, auto-generated from headings.
2. **Given** I type `/emoji` or `:smile:` **Then** an emoji picker opens or the emoji shorthand converts.
3. **Given** I type `/date` **Then** an inline date element is inserted with a date picker.
4. **Given** I type `/equation` **Then** a block equation (KaTeX) is inserted; inline equation available via toolbar.
5. **Given** I select text **Then** the floating toolbar shows text color and background color options (10 colors each).
6. **Given** I create a callout **Then** I can click the icon to open an emoji picker and change the callout background color.
7. **Given** I create a code block **Then** a language selector dropdown appears at the top, and a copy button allows one-click copy.
8. **Given** I create a Heading 1/2/3 **Then** I can toggle it into a collapsible toggle heading.
9. **Given** I select a block **Then** Cmd+D duplicates it below.
10. **Given** I type `@` followed by a page name **Then** an inline page mention is inserted (not a block-level page_link).

## Tasks / Subtasks

- [ ] **Task 1: Expose Table of Contents plugin** (AC: #1)
  - [ ] 1.1 Add `@platejs/toc-kit` to `DevotionEditorKit` (install if needed: `bunx shadcn@latest add @platejs/toc-kit`)
  - [ ] 1.2 Add ToC to slash menu in `slash-node.tsx`

- [ ] **Task 2: Expose Emoji plugin** (AC: #2)
  - [ ] 2.1 Add `@platejs/emoji-kit` to `DevotionEditorKit` (install if needed)
  - [ ] 2.2 Verify `:emoji_name:` shorthand works

- [ ] **Task 3: Expose Date plugin** (AC: #3)
  - [ ] 3.1 Add `@platejs/date-kit` to `DevotionEditorKit` (install if needed)
  - [ ] 3.2 Add Date to slash menu

- [ ] **Task 4: Expose Equation plugin** (AC: #4)
  - [ ] 4.1 Add `@platejs/math-kit` to `DevotionEditorKit` (install if needed)
  - [ ] 4.2 Add block equation + inline equation to slash menu and floating toolbar

- [ ] **Task 5: Text color and background color** (AC: #5)
  - [ ] 5.1 Verify `FontKit` is in `DevotionEditorKit` (already included)
  - [ ] 5.2 Add color picker buttons to floating toolbar (text color + background highlight)
  - [ ] 5.3 Ensure 10 color options matching Notion palette (default, gray, brown, orange, yellow, green, blue, purple, pink, red)

- [ ] **Task 6: Callout icon picker + background color** (AC: #6)
  - [ ] 6.1 Add emoji picker to callout icon (click icon → emoji picker)
  - [ ] 6.2 Add callout background color option (right-click or menu)

- [ ] **Task 7: Code block language selector + copy** (AC: #7)
  - [ ] 7.1 Verify code block node component has language selector dropdown
  - [ ] 7.2 Add copy button to code block (copies content to clipboard)
  - [ ] 7.3 Verify syntax highlighting works for selected language

- [ ] **Task 8: Toggle headings** (AC: #8)
  - [ ] 8.1 Configure heading plugins to support toggle mode (collapsible headings)
  - [ ] 8.2 Add toggle heading option to block context menu / slash menu

- [ ] **Task 9: Duplicate block** (AC: #9)
  - [ ] 9.1 Wire Cmd+D shortcut to duplicate selected block(s)
  - [ ] 9.2 Add "Duplicate" to block context menu

- [ ] **Task 10: Inline page mention** (AC: #10)
  - [ ] 10.1 Configure `MentionKit` for `@` trigger with page search
  - [ ] 10.2 Mention renders as inline clickable link with page icon
  - [ ] 10.3 Mention navigates to page on click

## Dev Notes

### Plate Plugins Already Installed (just need exposing)
- `toc-kit` → ToC component exists
- `emoji-kit` → emoji picker exists
- `date-kit` → date node exists
- `math-kit` → needs installation
- `font-kit` → already in DevotionEditorKit
- `mention-kit` → needs configuration for pages

### References
- [Source: Notion feature gap analysis — 37 gaps identified]
- [Source: front/src/features/editor/plate-editor-kit.ts — current plugin list]

## Dev Agent Record

### Agent Model Used

### Debug Log References

### Completion Notes List

### File List
