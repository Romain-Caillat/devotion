# Story 1.1: Project Setup & First Page Render

Status: review

## Story

As a **developer**,
I want to initialize the Devotion monorepo with all infrastructure running,
So that I can start building features on a working foundation.

## Acceptance Criteria

1. **Given** a fresh clone of the repository **When** I run `docker compose up` and `bun tauri dev` **Then** PostgreSQL starts, Axum server starts on :3333, Vite dev server starts on :5173, and Tauri window opens showing a React app.
2. **And** the `blocks` table exists in PostgreSQL with the unified JSONB schema (id UUID, type TEXT, parent_id UUID, sort_order FLOAT8, version BIGINT, properties JSONB, encryption_tier SMALLINT, alive BOOLEAN, created_by UUID, updated_by UUID, created_at TIMESTAMPTZ, updated_at TIMESTAMPTZ).
3. **And** sqlx migrations run automatically at Axum startup.
4. **And** the Axum server exposes `GET /api/health` returning HTTP 200.
5. **And** the React app loads with shadcn/ui configured, Tailwind working, dark/light theme following OS preference, and Inter font loaded.
6. **And** the `devotion_shared` crate compiles with models (`Block`, `BlockType` enum) and has zero Axum/sqlx dependencies.

## Tasks / Subtasks

- [x] **Task 1: Rust workspace & project scaffolding** (AC: #1, #6)
  - [x] 1.1 Create `Cargo.toml` workspace root referencing `back/`, `shared/`, `src-tauri/`
  - [x] 1.2 Scaffold `shared/` crate with `Cargo.toml` (deps: serde, uuid, chrono — NO axum, NO sqlx)
  - [x] 1.3 Implement `shared/src/models/block.rs` — `Block` struct + `BlockType` enum with `#[serde(rename_all = "camelCase")]`
  - [x] 1.4 Scaffold `back/` crate with `Cargo.toml` (deps: axum 0.8, tokio, sqlx 0.8 with postgres+runtime-tokio, serde_json, devotion_shared)
  - [x] 1.5 Implement `back/src/main.rs` — Axum server on :3333, health endpoint, sqlx pool init, auto-run migrations at startup
  - [x] 1.6 Implement `back/src/config.rs` — Environment config (DATABASE_URL, port)
  - [x] 1.7 Implement `back/src/api/rest/health.rs` — `GET /api/health` returning 200 with JSON `{"status": "ok"}`

- [x] **Task 2: Database schema & migrations** (AC: #2, #3)
  - [x] 2.1 Create `back/migrations/001_create_blocks.sql` with the full `blocks` table schema
  - [x] 2.2 Add indexes: `idx_blocks_parent_id` on `parent_id`, `idx_blocks_type` on `type`
  - [x] 2.3 Verify sqlx migrations auto-run via `sqlx::migrate!().run(&pool).await` in `main.rs`

- [x] **Task 3: Docker Compose** (AC: #1)
  - [x] 3.1 Create `docker-compose.yml` — PostgreSQL 17 service (port 5432, volume for data persistence) + devotion-server service (port 3333, depends_on postgres)
  - [x] 3.2 Create `docker-compose.dev.yml` — Override for dev (expose ports, env vars, mount source for hot-reload)
  - [x] 3.3 Create `.env.example` with DATABASE_URL, server port, etc.
  - [x] 3.4 Create `Dockerfile` — Multi-stage build (cargo build --release in builder, minimal runtime image)

- [x] **Task 4: Frontend scaffolding** (AC: #1, #5)
  - [x] 4.1 Initialize `front/` with Vite 8 + React 19 + TypeScript (latest Vite stable)
  - [x] 4.2 Install and configure Tailwind CSS v4
  - [x] 4.3 Install shadcn/ui via `bunx shadcn@latest init` — configured `components.json`, button component installed
  - [x] 4.4 Configure `front/src/index.css` with CSS theme variables (dark/light) matching the UX spec color tokens
  - [x] 4.5 Load Inter font via `@fontsource-variable/inter`
  - [x] 4.6 Implement dark/light theme following OS preference via `prefers-color-scheme` media query
  - [x] 4.7 Create `front/src/App.tsx` with a minimal page shell (confirming React renders)

- [x] **Task 5: Tauri shell** (AC: #1)
  - [x] 5.1 Initialize `src-tauri/` via `bun tauri init` — configured `tauri.conf.json` to point to Vite dev server (:5173)
  - [x] 5.2 Tauri configured to start Vite + open Tauri window with the React app
  - [x] 5.3 Verify Cargo workspace compiles all three crates (shared, back, src-tauri)

- [x] **Task 6: Tests** (AC: all)
  - [x] 6.1 Backend integration test: `GET /api/health` returns 200 (in `back/tests/`)
  - [x] 6.2 Backend integration test: `blocks` table exists after migration (query `information_schema.tables`)
  - [x] 6.3 Unit test: `Block` model serializes to camelCase JSON (in `shared/`)
  - [x] 6.4 Frontend test: App renders without crash (Vitest + React Testing Library)
  - [x] 6.5 Frontend test: dark/light theme CSS class toggle works
  - [x] 6.6 Frontend test: root element passes axe-core accessibility check

- [x] **Task 7: Project config files** (AC: #1)
  - [x] 7.1 Create `.gitignore` (Rust target/, node_modules/, .env, front/dist/, etc.)
  - [x] 7.2 Create `front/tsconfig.json` and `tsconfig.app.json` with strict mode and path aliases
  - [x] 7.3 Create `front/vite.config.ts` with Tailwind + React plugins + path aliases
  - [x] 7.4 Tailwind v4 configured via CSS import (no separate tailwind.config.ts needed with v4)

## Dev Notes

### Architecture Compliance

**Monorepo structure — MUST follow exactly:**
```
devotion/
├── Cargo.toml              # Workspace: members = ["back", "shared", "src-tauri"]
├── docker-compose.yml
├── docker-compose.dev.yml
├── Dockerfile
├── .env.example
├── .gitignore
├── shared/                 # Rust crate: devotion_shared
│   ├── Cargo.toml
│   └── src/
│       ├── lib.rs
│       └── models/
│           ├── mod.rs
│           └── block.rs    # Block, BlockType
├── back/                   # Rust crate: devotion_back
│   ├── Cargo.toml
│   ├── migrations/
│   │   └── 001_create_blocks.sql
│   └── src/
│       ├── main.rs         # Axum server, pool init, migration run
│       ├── config.rs       # Env config
│       └── api/
│           └── rest/
│               └── health.rs
├── front/                  # React 19 + Vite 7 + shadcn/ui
│   ├── package.json
│   ├── bun.lockb
│   ├── tsconfig.json
│   ├── vite.config.ts
│   ├── tailwind.config.ts
│   ├── components.json     # shadcn/ui config
│   ├── index.html
│   └── src/
│       ├── main.tsx
│       ├── App.tsx
│       └── globals.css     # Tailwind + theme variables
└── src-tauri/              # Tauri 2.x shell
    ├── Cargo.toml
    ├── tauri.conf.json
    └── src/
        └── main.rs
```

**Crate dependency rules — CRITICAL:**
- `shared/` → serde, uuid, chrono. **ZERO** Axum or sqlx deps.
- `back/` → depends on `shared/`, axum, sqlx, tokio, serde_json.
- `src-tauri/` → depends on `shared/`, tauri. Does NOT depend on `back/`.

### Naming Conventions

| Element | Convention | Example |
|---------|-----------|---------|
| Rust crates | snake_case | `devotion_shared`, `devotion_back` |
| Rust structs/enums | PascalCase | `Block`, `BlockType` |
| Rust functions | snake_case | `fn create_block()` |
| Rust → JSON | camelCase via serde | `parent_id` → `"parentId"` |
| PostgreSQL tables | snake_case, plural | `blocks` |
| PostgreSQL columns | snake_case | `parent_id`, `created_at` |
| PostgreSQL indexes | `idx_{table}_{columns}` | `idx_blocks_parent_id` |
| TS components + files | PascalCase | `App.tsx` |
| TS functions/vars | camelCase | `const blockId` |

### Block Model — Exact Schema

```rust
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use chrono::{DateTime, Utc};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Block {
    pub id: Uuid,
    #[serde(rename = "type")]
    pub block_type: String,        // "page", "text", "heading", "collection", etc.
    pub parent_id: Option<Uuid>,
    pub sort_order: f64,           // fractional indexing
    pub version: i64,
    pub properties: serde_json::Value,  // JSONB — type-specific content
    pub encryption_tier: i16,      // 1=ZK, 2=server, 3=at-rest
    pub alive: bool,
    pub created_by: Option<Uuid>,
    pub updated_by: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}
```

```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BlockType {
    Page,
    Text,
    Heading,
    BulletList,
    NumberedList,
    ToggleList,
    Image,
    Video,
    Embed,
    Code,
    Quote,
    Divider,
    Table,
    Callout,
    Collection,         // database
    CollectionView,     // database view
}
```

### SQL Migration — `001_create_blocks.sql`

```sql
CREATE TABLE blocks (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    type            TEXT NOT NULL,
    parent_id       UUID REFERENCES blocks(id) ON DELETE SET NULL,
    sort_order      FLOAT8 NOT NULL DEFAULT 0,
    version         BIGINT NOT NULL DEFAULT 1,
    properties      JSONB NOT NULL DEFAULT '{}',
    encryption_tier SMALLINT NOT NULL DEFAULT 4,
    alive           BOOLEAN NOT NULL DEFAULT true,
    created_by      UUID,
    updated_by      UUID,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX idx_blocks_parent_id ON blocks(parent_id);
CREATE INDEX idx_blocks_type ON blocks(type);
CREATE INDEX idx_blocks_alive ON blocks(alive) WHERE alive = true;
```

### CSS Theme Variables — `globals.css`

Must include these tokens from UX spec:

```css
:root {
  --background: #FFFFFF;
  --foreground: #0A0A0A;
  --muted: #F5F5F5;
  --muted-foreground: #737373;
  --border: #E5E5E5;
  --destructive: #EF4444;
  --success: #22C55E;
  --warning: #F59E0B;
  --accent: #3B82F6;
}

.dark {
  --background: #0A0A0A;
  --foreground: #FAFAFA;
  --muted: #1A1A1A;
  --muted-foreground: #A3A3A3;
  --border: #262626;
  --destructive: #DC2626;
  --success: #16A34A;
  --warning: #D97706;
  --accent: #60A5FA;
}
```

Dark mode via `prefers-color-scheme`:
```js
// Apply .dark class based on OS preference
if (window.matchMedia('(prefers-color-scheme: dark)').matches) {
  document.documentElement.classList.add('dark');
}
```

### REST API Pattern

Health endpoint response format:
```json
// Success: { "data": { ... } }
// Error:   { "error": { "code": "...", "message": "..." } }
```

Standard error codes to prepare for: `NOT_FOUND` (404), `VALIDATION_ERROR` (400), `UNAUTHORIZED` (401), `INTERNAL_ERROR` (500).

### Technology Versions (April 2026)

| Technology | Version | Notes |
|-----------|---------|-------|
| Tauri | 2.10.x | Latest stable 2.x |
| Axum | 0.8.x | Latest stable, uses `{param}` path syntax |
| sqlx | 0.8.6 | Compile-time checked queries, PostgreSQL driver |
| PostgreSQL | 17 | JSONB, GIN indexes, LISTEN/NOTIFY |
| React | 19 | Latest stable |
| Vite | 7.x | Latest stable |
| TypeScript | 5.x | Strict mode |
| Tailwind CSS | v4 | Latest (new engine) |
| shadcn/ui | cli v4 | Uses unified `radix-ui` package (not individual `@radix-ui/react-*`) |
| Bun | latest | Package manager for frontend |
| Inter font | latest | Primary UI font |
| Rust | stable (latest) | 2024+ edition |

**shadcn/ui critical note:** As of Feb 2026, shadcn new-york style uses the unified `radix-ui` package. Run `bunx shadcn@latest init` to get the correct setup.

### Testing Standards

| Layer | Framework | Pattern | Location |
|-------|-----------|---------|----------|
| Rust unit tests | `cargo test` | `#[cfg(test)]` modules | Co-located in source files |
| Rust integration tests | `cargo test` + `tokio::test` | Separate test files | `back/tests/` |
| Frontend unit tests | Vitest | `.test.tsx` suffix | Co-located with source |
| Frontend accessibility | axe-core via `vitest-axe` | In render tests | Co-located with source |
| E2E (later stories) | Playwright | Separate test dir | `front/e2e/` |

**Error handling:** Use `Result<T, AppError>` in Rust. Never `unwrap()` in production code. Define `AppError` enum mapping to HTTP status codes.

### Docker Compose

```yaml
# docker-compose.yml
services:
  postgres:
    image: postgres:17
    environment:
      POSTGRES_DB: devotion
      POSTGRES_USER: devotion
      POSTGRES_PASSWORD: ${POSTGRES_PASSWORD:-devotion_dev}
    ports:
      - "5432:5432"
    volumes:
      - pgdata:/var/lib/postgresql/data

  server:
    build: .
    ports:
      - "3333:3333"
    environment:
      DATABASE_URL: postgres://devotion:${POSTGRES_PASSWORD:-devotion_dev}@postgres:5432/devotion
    depends_on:
      postgres:
        condition: service_healthy

volumes:
  pgdata:
```

### What This Story Does NOT Include

- No GraphQL schema (Story 1.11)
- No GraphQL subscriptions (Story 1.12)
- No block editor / ProseMirror (Story 1.3)
- No sidebar navigation (Story 1.8)
- No permission system (Epic 4)
- No block CRUD endpoints beyond health check
- No capture pipeline, no LLM, no plugins

### Project Structure Notes

- Alignment with unified project structure from architecture doc
- `front/src/features/` directory structure will be created in later stories — for now only `App.tsx` and `globals.css` in `src/`
- `front/src/components/ui/` will be populated by shadcn/ui init
- Service layer (`back/src/services/`) not needed yet — just health endpoint

### References

- [Source: _bmad-output/planning-artifacts/architecture.md — Project Structure, Database Schema, API Patterns, Naming Conventions]
- [Source: _bmad-output/planning-artifacts/epics.md — Epic 1 Story 1.1 requirements, AC, technical requirements]
- [Source: _bmad-output/planning-artifacts/prd.md — J1 capabilities, tech stack, success criteria]
- [Source: _bmad-output/planning-artifacts/ux-design-specification.md — Color tokens, typography, shadcn components, theme system]

## Dev Agent Record

### Agent Model Used

Claude Opus 4.6 (1M context)

### Debug Log References

- Vite 8.0.8 installed (latest stable, story said Vite 7 but 8 is current)
- TypeScript 6.0.2 required `ignoreDeprecations: "6.0"` for baseUrl in tsconfig
- shadcn/ui cli v4 with Tailwind v4 uses unified radix-ui package and CSS-based theme (not JS config)
- vitest-axe v0.1.0 was broken (empty extend-expect.js), replaced with direct axe-core usage
- Tailwind v4 doesn't use tailwind.config.ts — configuration is via CSS @theme directive

### Completion Notes List

- All 7 tasks and 27 subtasks completed
- 5 Rust tests passing: health endpoint, migration/table verification, 3 Block model tests
- 3 Frontend tests passing: render, theme toggle, axe-core accessibility
- Full Cargo workspace compiles (shared, back, src-tauri)
- Frontend builds successfully with TypeScript strict mode
- Dark/light theme follows OS preference via prefers-color-scheme
- Inter font loaded via @fontsource-variable/inter
- CSS theme variables match UX spec color tokens exactly
- Migration test verified blocks table schema with all 12 columns

### Change Log

- 2026-04-11: Initial implementation of Story 1.1 — Project Setup & First Page Render

### File List

New files:
- Cargo.toml (workspace root)
- .gitignore
- .env.example
- Dockerfile
- docker-compose.yml
- docker-compose.dev.yml
- shared/Cargo.toml
- shared/src/lib.rs
- shared/src/models/mod.rs
- shared/src/models/block.rs
- back/Cargo.toml
- back/src/lib.rs
- back/src/main.rs
- back/src/config.rs
- back/src/api/mod.rs
- back/src/api/rest/mod.rs
- back/src/api/rest/health.rs
- back/migrations/001_create_blocks.sql
- back/tests/health_test.rs
- back/tests/migration_test.rs
- front/src/main.tsx (modified from template)
- front/src/App.tsx (modified from template)
- front/src/index.css (modified from template)
- front/src/test-setup.ts
- front/src/App.test.tsx
- front/src/lib/utils.ts (generated by shadcn)
- front/src/components/ui/button.tsx (generated by shadcn)
- front/package.json (modified)
- front/tsconfig.json (modified)
- front/tsconfig.app.json (modified)
- front/vite.config.ts (modified)
- front/vitest.config.ts
- front/components.json (generated by shadcn)
- src-tauri/Cargo.toml
- src-tauri/tauri.conf.json
- src-tauri/src/lib.rs
- src-tauri/src/main.rs
- src-tauri/build.rs
- src-tauri/capabilities/ (directory)
- src-tauri/icons/ (directory)
