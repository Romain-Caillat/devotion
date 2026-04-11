# Story 1.2: Create and Display a Page

Status: review

## Story

As a **user**,
I want to create a new page and see it in the sidebar,
So that I can start organizing my content.

## Acceptance Criteria

1. **Given** the app is running **When** I click "New Page" in the sidebar **Then** a new block of type `page` is created in PostgreSQL with empty properties.
2. **And** the sidebar updates to show the new page with title "Untitled".
3. **And** the content area shows the page with a title field and an empty cursor below.
4. **And** I can type a title and it saves automatically (debounced 500ms).
5. **And** the page URL updates to reflect the page ID (deep linking).

## Tasks / Subtasks

- [x] **Task 1: Backend — AppError type and error handling foundation** (AC: all)
  - [x] 1.1 Create `back/src/error.rs` — `AppError` enum with variants: `NotFound`, `ValidationError`, `InternalError`; implement `IntoResponse` for Axum mapping to JSON `{ "error": { "code": "...", "message": "..." } }` with correct HTTP status codes
  - [x] 1.2 Export `AppError` from `back/src/lib.rs`
  - [x] 1.3 Unit test: each `AppError` variant produces correct status code and JSON shape

- [x] **Task 2: Backend — DB layer for blocks** (AC: #1)
  - [x] 2.1 Create `back/src/db/mod.rs` and `back/src/db/blocks.rs`
  - [x] 2.2 Implement `create_block(pool, type, parent_id, properties) -> Result<BlockRow, AppError>`
  - [x] 2.3 Implement `get_block(pool, id) -> Result<BlockRow, AppError>`
  - [x] 2.4 Implement `update_block_properties(pool, id, properties) -> Result<BlockRow, AppError>`
  - [x] 2.5 Implement `list_pages(pool) -> Result<Vec<BlockRow>, AppError>`
  - [x] 2.6 Integration tests cover all DB operations via REST endpoints

- [x] **Task 3: Backend — Service layer for blocks** (AC: #1, #4)
  - [x] 3.1 Create `back/src/services/mod.rs` and `back/src/services/block_service.rs`
  - [x] 3.2 Implement `create_page(pool)` — creates page with title "Untitled", encryption_tier=4
  - [x] 3.3 Implement `get_page(pool, id)` — validates block is of type "page"
  - [x] 3.4 Implement `update_page_title(pool, id, title)` — updates properties.title
  - [x] 3.5 Implement `list_pages(pool)` — delegates to db layer

- [x] **Task 4: Backend — REST API endpoints** (AC: #1, #4, #5)
  - [x] 4.1 Create `back/src/api/rest/blocks.rs` with all 4 routes
  - [x] 4.2 Register routes in `main.rs` router with `PgPool` state
  - [x] 4.3 Integration test: POST /api/blocks/pages returns 201
  - [x] 4.4 Integration test: GET /api/blocks/:id returns created block
  - [x] 4.5 Integration test: PATCH /api/blocks/:id updates title and bumps version
  - [x] 4.6 Integration test: GET /api/blocks/pages returns list

- [x] **Task 5: Frontend — REST API client** (AC: all)
  - [x] 5.1 Create `front/src/lib/api.ts` with createPage, getPage, updateBlock, listPages
  - [x] 5.2 Define TypeScript `Block` type in `front/src/lib/types.ts`

- [x] **Task 6: Frontend — React Router setup** (AC: #5)
  - [x] 6.1 Install `react-router` v7
  - [x] 6.2 Configure routes: `/` shows empty state, `/page/:id` shows PageView
  - [x] 6.3 URL updates on navigation, browser back/forward works

- [x] **Task 7: Frontend — Sidebar with page list** (AC: #2)
  - [x] 7.1 Create `Sidebar.tsx` — 240px fixed left panel
  - [x] 7.2 Create `PageList.tsx` — renders page list with titles
  - [x] 7.3 "New Page" button creates page and navigates to it
  - [x] 7.4 Pages show title or "Untitled", active page highlighted
  - [x] 7.5 Clicking a page navigates to `/page/:id`
  - [x] 7.6 Tests: sidebar renders, new page button, accessibility

- [x] **Task 8: Frontend — Page view with auto-save title** (AC: #3, #4)
  - [x] 8.1 Create `PageView.tsx` with title input and content area
  - [x] 8.2 Title input with placeholder "Untitled", auto-focus on new pages
  - [x] 8.3 Auto-save debounced 500ms on title change
  - [x] 8.4 Skeleton loading while page fetching
  - [x] 8.5 Tests: title renders, auto-save works, axe-core passes

- [x] **Task 9: Frontend — Layout and integration** (AC: all)
  - [x] 9.1 App.tsx with sidebar + content layout
  - [x] 9.2 Sidebar refreshes after page creation
  - [x] 9.3 Empty state with "Create your first page" CTA
  - [x] 9.4 Tests: empty state, sidebar, new page button, accessibility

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

**New backend files to create:**
```
back/src/
├── error.rs                    # AppError enum + IntoResponse
├── db/
│   ├── mod.rs
│   └── blocks.rs               # sqlx queries for blocks
├── services/
│   ├── mod.rs
│   └── block_service.rs        # Block CRUD business logic
└── api/rest/
    └── blocks.rs               # REST endpoints for blocks
```

**New frontend files to create:**
```
front/src/
├── lib/
│   ├── api.ts                  # REST client
│   └── types.ts                # TypeScript Block type
├── features/
│   ├── sidebar/
│   │   ├── Sidebar.tsx
│   │   ├── PageList.tsx
│   │   └── index.ts
│   └── editor/
│       ├── PageView.tsx
│       └── index.ts
└── App.tsx                     # Updated with router + layout
```

### AppError Pattern

```rust
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;

pub enum AppError {
    NotFound(String),
    ValidationError(String),
    InternalError(String),
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, code, message) = match self {
            AppError::NotFound(msg) => (StatusCode::NOT_FOUND, "NOT_FOUND", msg),
            AppError::ValidationError(msg) => (StatusCode::BAD_REQUEST, "VALIDATION_ERROR", msg),
            AppError::InternalError(msg) => (StatusCode::INTERNAL_SERVER_ERROR, "INTERNAL_ERROR", msg),
        };
        (status, Json(json!({ "error": { "code": code, "message": message } }))).into_response()
    }
}
```

### REST Endpoints

| Method | Path | Body | Response | Status |
|--------|------|------|----------|--------|
| POST | `/api/blocks/pages` | — | `{ "data": Block }` | 201 |
| GET | `/api/blocks/pages` | — | `{ "data": Block[] }` | 200 |
| GET | `/api/blocks/:id` | — | `{ "data": Block }` | 200 |
| PATCH | `/api/blocks/:id` | `{ "properties": {...} }` | `{ "data": Block }` | 200 |

**Axum state:** Pass `PgPool` via `axum::extract::State`. Add `pool` to router:
```rust
let app = Router::new()
    .route("/api/health", get(health))
    .route("/api/blocks/pages", post(create_page).get(list_pages))
    .route("/api/blocks/{id}", get(get_block).patch(update_block))
    .with_state(pool)
    .layer(cors);
```
Note: Axum 0.8 uses `{id}` syntax for path params (not `:id`).

### TypeScript Block Type

```typescript
export interface Block {
  id: string
  type: string
  parentId: string | null
  sortOrder: number
  version: number
  properties: Record<string, unknown>
  encryptionTier: number
  alive: boolean
  createdBy: string | null
  updatedBy: string | null
  createdAt: string
  updatedAt: string
}
```

### Auto-Save Pattern

```typescript
// Debounce 500ms — save only after user stops typing
const AUTOSAVE_DELAY = 500

function useAutoSave(pageId: string, title: string) {
  useEffect(() => {
    const timer = setTimeout(() => {
      updateBlock(pageId, { title })
    }, AUTOSAVE_DELAY)
    return () => clearTimeout(timer)
  }, [pageId, title])
}
```

### Frontend Routing

```typescript
// react-router v7 (latest)
<BrowserRouter>
  <Routes>
    <Route path="/" element={<Layout />}>
      <Route index element={<EmptyState />} />
      <Route path="page/:id" element={<PageView />} />
    </Route>
  </Routes>
</BrowserRouter>
```

URL format: `/page/{uuid}` — deep linking works, back button works.

### Sidebar Spec (from UX)

- 240px fixed width, collapsible via `Cmd+/`
- Page tree with page titles
- "New Page" button at top (+ icon)
- Clicking a page navigates to it
- Active page highlighted
- For this story: flat list only (no nesting — that's Story 1.7)

### Previous Story Intelligence (1.1)

**Key learnings:**
- vitest-axe v0.1.0 is broken — use `axe-core` directly with `axe.run(container)`
- Tailwind v4 uses CSS `@theme` directive, no JS config file
- TypeScript 6 requires `ignoreDeprecations: "6.0"` for baseUrl
- shadcn/ui cli v4 installs unified `radix-ui` package
- CORS now restricted via `ALLOWED_ORIGINS` env var (default: localhost:5173)
- `updated_at` trigger exists on blocks table (added in code review)

**Code patterns established:**
- Test setup: `front/src/test-setup.ts` imports `@testing-library/jest-dom/vitest`
- Vitest config: `front/vitest.config.ts` with jsdom, globals, setupFiles
- Backend tests: co-located `#[cfg(test)]` for unit, `back/tests/` for integration
- Backend integration tests use `tower::ServiceExt::oneshot` for handler testing without DB

### What This Story Does NOT Include

- No ProseMirror editor (Story 1.3)
- No slash commands (Story 1.4)
- No block types beyond page (Story 1.5)
- No drag & drop (Story 1.6)
- No block nesting (Story 1.7)
- No collapsible sidebar with tree (Story 1.8 — we do flat list here)
- No keyboard shortcuts beyond basic (Story 1.9)
- No GraphQL (Story 1.11)
- No real-time updates (Story 1.12)
- No authentication — all endpoints are open for now (Epic 4)

### References

- [Source: _bmad-output/planning-artifacts/epics.md — Story 1.2 AC, tests, requirements]
- [Source: _bmad-output/planning-artifacts/architecture.md — 4-layer pattern, REST API format, service layer, frontend structure]
- [Source: _bmad-output/planning-artifacts/ux-design-specification.md — Sidebar spec, auto-save pattern, navigation]
- [Source: _bmad-output/implementation-artifacts/1-1-project-setup-first-page-render.md — Previous story learnings]

## Dev Agent Record

### Agent Model Used

Claude Opus 4.6 (1M context)

### Debug Log References

- Added uuid + chrono as direct deps to back/Cargo.toml (needed for DB layer)
- Used BlockRow struct in db layer (sqlx::FromRow) separate from shared Block model
- react-router v7.14.0 installed (latest stable)
- Vite proxy configured for /api → localhost:3333
- Removed unused `patch` import from axum::routing (method `.patch()` is on MethodRouter)
- Fixed duplicate "No pages yet" text between sidebar and empty state

### Completion Notes List

- 9 tasks, ~35 subtasks all completed
- 15 Rust tests passing: 3 AppError, 4 blocks integration, 1 health, 1 migration, 3 shared model, 3 duplicated via main.rs
- 9 Frontend tests passing: 5 App tests (empty state, sidebar, a11y), 4 PageView tests (render, skeleton, auto-save, a11y)
- 4-layer architecture established: API → Service → DB → PostgreSQL
- AppError with IntoResponse + From<sqlx::Error> conversion
- REST endpoints: POST/GET pages, GET/PATCH block by id
- Auto-save debounced 500ms on title change
- Sidebar with page list, active page highlight, "New Page" button
- Vite proxy for API requests in dev

### Change Log

- 2026-04-11: Implementation of Story 1.2 — Create and Display a Page

### File List

New files:
- back/src/error.rs
- back/src/db/mod.rs
- back/src/db/blocks.rs
- back/src/services/mod.rs
- back/src/services/block_service.rs
- back/src/api/rest/blocks.rs
- back/tests/blocks_test.rs
- front/src/lib/types.ts
- front/src/lib/api.ts
- front/src/features/sidebar/Sidebar.tsx
- front/src/features/sidebar/PageList.tsx
- front/src/features/sidebar/index.ts
- front/src/features/editor/PageView.tsx
- front/src/features/editor/PageView.test.tsx
- front/src/features/editor/index.ts

Modified files:
- back/Cargo.toml (added uuid, chrono deps)
- back/src/lib.rs (added db, error, services modules)
- back/src/main.rs (added block routes, PgPool state, PATCH method)
- back/src/api/rest/mod.rs (added blocks module)
- front/src/App.tsx (router, layout, sidebar integration)
- front/src/App.test.tsx (updated for new App structure)
- front/src/vite.config.ts (added API proxy)
- front/package.json (added react-router dep)
