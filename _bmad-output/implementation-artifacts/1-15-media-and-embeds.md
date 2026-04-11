# Story 1.15: Media & Embeds

Status: backlog

## Story

As a **user**,
I want to insert images, videos, files, bookmarks, and embeds into my pages,
so that I can create rich multimedia content.

## Acceptance Criteria

1. **Given** I type `/image` **Then** I can upload an image, paste a URL, or search Unsplash; the image renders with resize handles and optional caption.
2. **Given** I type `/video` **Then** I can upload a video or embed a YouTube/Vimeo URL with inline player.
3. **Given** I type `/file` **Then** I can upload any file type; it renders as a download link with filename and size.
4. **Given** I type `/bookmark` **Then** I can paste a URL and it renders as a rich preview card (title, description, favicon).
5. **Given** I paste a URL on its own line **Then** it auto-converts to a bookmark block.
6. **Given** I drag an image/file from desktop into the editor **Then** it uploads and inserts the appropriate block.
7. **Given** I click a page's cover area **Then** I can set a cover image (upload, URL, or gallery).

## Tasks / Subtasks

- [ ] **Task 1: File storage backend**
  - [ ] 1.1 Design file storage strategy (local disk or S3-compatible)
  - [ ] 1.2 Add `POST /api/files/upload` endpoint — returns file URL
  - [ ] 1.3 Add `GET /api/files/{id}` endpoint — serves file
  - [ ] 1.4 File metadata in database (size, type, original name)

- [ ] **Task 2: Image block**
  - [ ] 2.1 Install and configure `@platejs/media-kit`
  - [ ] 2.2 Image upload via file storage backend
  - [ ] 2.3 Image from URL
  - [ ] 2.4 Resize handles + caption
  - [ ] 2.5 Add to slash menu

- [ ] **Task 3: Video/Audio/File blocks**
  - [ ] 3.1 Video block with inline player (upload + embed URL)
  - [ ] 3.2 Audio block with player
  - [ ] 3.3 File block with download link
  - [ ] 3.4 Add all to slash menu

- [ ] **Task 4: Bookmark/Embed block**
  - [ ] 4.1 URL unfurling backend (fetch title, description, favicon from URL)
  - [ ] 4.2 Bookmark block renders rich preview card
  - [ ] 4.3 Auto-convert pasted URLs to bookmarks

- [ ] **Task 5: Drag & drop file upload**
  - [ ] 5.1 Configure Plate's file drop handler
  - [ ] 5.2 Auto-detect file type → insert correct block (image/video/file)

- [ ] **Task 6: Page cover image**
  - [ ] 6.1 Add `cover` property to page blocks
  - [ ] 6.2 Cover image UI in page header (upload, URL, reposition)
  - [ ] 6.3 Remove cover option

## Dev Notes

### Prerequisite
This story requires a file storage backend. For self-hosted deployment, local disk storage with configurable path is the simplest. S3-compatible storage (MinIO) for production.

### Plate Plugins
- `@platejs/media-kit` provides image, video, audio, file, and embed block types
- `PlaceholderPlugin` handles drag & drop file insertion
- Media upload needs a custom upload handler wired to our backend

## Dev Agent Record

### Agent Model Used

### Debug Log References

### Completion Notes List

### File List
