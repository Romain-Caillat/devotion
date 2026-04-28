---
stepsCompleted: ['step-01-init', 'step-02-context', 'step-03-starter', 'step-04-decisions', 'step-05-patterns', 'step-06-structure', 'step-07-validation', 'step-08-complete']
status: 'complete'
completedAt: '2026-04-11'
inputDocuments:
  - prd.md
  - product-brief-devotion.md
  - product-brief-devotion-distillate.md
  - brainstorming-session-2026-04-07-001.md
  - brainstorming-session-2026-04-07-002.md
workflowType: 'architecture'
project_name: 'Devotion'
user_name: 'Rcaillat'
date: '2026-04-11'
---

# Architecture Decision Document

_This document builds collaboratively through step-by-step discovery. Sections are appended as we work through each architectural decision together._

## Project Context Analysis

### Requirements Overview

**Functional Requirements:**
82 FRs across 14 capability areas. The core architectural challenge is building a unified data engine (block editor + typed databases + query engine) that supports 5 cross-cutting systems (permissions, encryption, events, semantic tags, offline sync) while remaining extensible through a plugin architecture. The system must serve both a power user (full admin) and simplified household users (12+) through the same data model with different view layers.

**Non-Functional Requirements:**
35 NFRs that drive key architectural decisions:
- Sub-50ms editor latency requires client-side rendering with minimal server roundtrips
- Sub-500ms cross-database queries require a persistent inverted index, not query-time computation
- Three-tier encryption requires the data layer to support per-database encryption levels with key management at both client and server
- CRDT sync requires the data model to be CRDT-compatible from day one — retrofitting is prohibitively expensive
- Plugin sandboxing requires process or context isolation in the backend
- 10+ years of data growth (500K+ entries) requires index strategies that scale sub-linearly

**Scale & Complexity:**

- Primary domain: Full-stack multi-platform (desktop + mobile + web)
- Complexity level: Very High
- Estimated architectural components: ~15 major subsystems (editor, database engine, query engine, permission engine, encryption layer, capture pipeline, LLM integration, automation engine, notification system, sync engine, plugin runtime, dashboard engine, calendar server, audit system, API layer)

### Technical Constraints & Dependencies

- **Stack locked:** Go/Fiber backend, React 19/TS/Vite frontend, Tauri 2.x shell, ProseMirror editor, Bun package manager
- **Deployment model:** Docker Compose single-command, self-hosted on home server hardware
- **Solo developer initially:** Architecture must be implementable incrementally (J1-J7 milestones), not all-at-once
- **Hardware floor:** 16-32GB RAM, optional GPU for LLM (RTX 3060+)
- **License:** GPL v3 — plugin licensing implications unresolved

### Cross-Cutting Concerns Identified

| Concern | Components Affected | Architectural Impact |
|---------|-------------------|---------------------|
| Zanzibar permissions | All 14 capability areas | Every data access path must check permissions; query engine must filter by permission scope |
| Three-tier encryption | Storage, queries, sync, LLM, backup, export | Data layer must support transparent encryption/decryption per database tier |
| Event bus | Core, plugins, automations, notifications, capture | Central nervous system — must be reliable, ordered, and support both sync and async consumers |
| Semantic tags | Databases, query engine, calendar, dashboard, LLM | Global inverted index must index by semantic tag for cross-database discovery |
| Offline/CRDT sync | Data model, editor, capture, notifications, LLM | Data structures must be CRDT-compatible from the start; cannot retrofit |
| Plugin isolation | Backend, frontend, events, permissions | Plugin runtime must sandbox execution while allowing controlled access to core APIs |

## Starter Template & Technology Decisions

### Stack Decisions

| Decision | Choice | Rationale |
|----------|--------|-----------|
| Monorepo | Yes — `front/`, `back/`, `src-tauri/`, `shared/` | Single git repo, shared Rust crates between backend and Tauri shell |
| Backend | Rust + Axum | Tauri synergy (one language), yrs (CRDT), WASM plugin sandboxing, native crypto |
| Frontend | React 19 + TypeScript + Vite 7 | Decided in product brief |
| UI System | shadcn/ui + Tailwind CSS | Native dark/light theme, accessible components, customizable |
| Shell | Tauri 2.x | Desktop (macOS/Windows/Linux) + mobile (iOS/Android) |
| Editor | ProseMirror | Low-level engine, all blocks/UI custom |
| Database | PostgreSQL | JSONB + GIN indexes, tsvector FTS, pgvector embeddings (J4), LISTEN/NOTIFY event bus, concurrent writes |
| Data model | Unified block model + derived index | Everything is a block (single JSONB table), derived semantic index for cross-DB queries |
| DB access | sqlx (Rust) | Compile-time checked queries, async tokio, no ORM magic |
| Testing backend | cargo test + tokio::test | Native Rust testing |
| Testing frontend | Vitest | Vite-compatible, fast |
| Package manager | Bun | Decided in product brief |
| Deployment | Docker Compose (Rust app + PostgreSQL) | Self-hosted, single `docker compose up` |

### Data Model: Unified Block Architecture

**Core principle:** Everything is a block — pages, text, headings, databases, database entries, views, dashboards.

**Single source of truth:**

```sql
blocks (
  id              UUID PRIMARY KEY,
  type            TEXT,          -- page, text, heading, collection, collection_view, image, ...
  parent_id       UUID REFERENCES blocks(id),
  sort_order      FLOAT8,       -- fractional indexing for ordering
  version         BIGINT,       -- incremented on each modification, CRDT base
  properties      JSONB,        -- ALL content lives here (schema, values, rich text, config)
  encryption_tier SMALLINT,     -- 1=zero-knowledge, 2=server-encrypted, 3=at-rest
  alive           BOOLEAN DEFAULT true,
  created_by      UUID,
  updated_by      UUID,
  created_at      TIMESTAMPTZ,
  updated_at      TIMESTAMPTZ
)
```

**Derived semantic index (not source of truth, rebuildable):**

```sql
semantic_index (
  block_id        UUID,
  collection_id   UUID,
  semantic_tag    TEXT,          -- 'is-deadline', 'is-amount', 'is-event', ...
  value_text      TEXT,
  value_number    FLOAT8,
  value_date      TIMESTAMPTZ,
  owner_id        UUID           -- denormalized for Zanzibar permission filtering
)
```

The semantic index is maintained by application hooks on every write to blocks. It can be dropped and rebuilt from blocks in < 5 minutes for 500K entries. It is NOT synced via CRDT — each device rebuilds locally.

**Block type → properties JSONB mapping:**

- `collection` (database): `{ schema: { prop_id: { name, type, semantic_tags, decorators, tags } } }`
- `page` (database entry): `{ title, values: { prop_id: value } }`
- `text`: `{ rich_text: [{ text, bold, italic, ... }] }`
- `collection_view`: `{ view_type, filters, sorts, visible_properties }`
- `heading`: `{ rich_text, level }`
- Other block types: type-specific content in properties JSONB

### Project Structure

```
devotion/
├── front/                  # React 19 + TS + Vite + shadcn/ui
│   ├── src/
│   │   ├── components/     # shadcn/ui components
│   │   ├── features/       # Feature modules
│   │   ├── lib/            # Utilities, API client
│   │   └── App.tsx
│   ├── package.json
│   └── vite.config.ts
├── back/                   # Rust + Axum backend
│   ├── src/
│   │   ├── main.rs
│   │   ├── api/            # HTTP handlers
│   │   ├── models/         # Block model, DB types
│   │   ├── db/             # sqlx queries, migrations
│   │   └── services/       # Business logic
│   ├── migrations/         # SQL migrations
│   └── Cargo.toml
├── src-tauri/              # Tauri 2.x shell (Rust)
│   ├── src/
│   └── Cargo.toml
├── shared/                 # Shared Rust crate (models, crypto, permissions)
│   └── Cargo.toml
├── docker-compose.yml      # PostgreSQL + app
├── Cargo.toml              # Workspace root
└── CLAUDE.md
```

`shared/` is a Rust crate shared between `back/` and `src-tauri/` — data models, permission logic, crypto. This is the key advantage of having backend and shell in the same language.

## Core Architectural Decisions

### Decision Priority Analysis

**Critical Decisions (Block Implementation):**

| Decision | Choice | Rationale |
|----------|--------|-----------|
| Request flow | All clients → HTTP → Axum (server only) | Backend stays on the self-hosted server. Tauri is a pure client. No backend logic on devices. |
| Permission model | Zanzibar tuples, custom Rust impl, in-memory graph | Tuple model (`object#relation@subject`) with parent→child inheritance. Graph rebuilt at startup, updated incrementally. Compatible with SpiceDB/OpenFGA migration if needed. |
| Permission hierarchy | owner > admin > editor > commenter > viewer | Each level can grant permissions at or below their own level. Revoking a user cascades to all permissions they granted (`granted_by` tracking). |
| Encryption model | 4 tiers: Vault (YubiKey) > ZK (biometrics) > Server-encrypted > At-rest | Meta/content separation at Tier 1 allows dashboards and queries on metadata while content stays encrypted client-side. See docs/security-model.md. |
| Device management | 3 levels: trusted, restricted, guest | Effective access = User permissions ∩ Device permissions ∩ Encryption tier accessibility. See docs/security-model.md. |
| API design | REST (mutations) + GraphQL (queries) + GraphQL Subscriptions (real-time) | REST for writes (simple, standard). GraphQL for reads (flexible trees, dashboard multi-source). Subscriptions for live updates (push data, no refetch). |
| Real-time transport | GraphQL Subscriptions over WebSocket | Powered by PostgreSQL LISTEN/NOTIFY → async-graphql subscriptions. Events filtered by CallerIdentity permissions before delivery. |
| Information disclosure | 404 for inaccessible objects, never 403 | Objects the caller cannot access behave as if they don't exist — no search results, no autocomplete, no error messages revealing existence. |
| File access | Signed URLs with expiration | Files never directly accessible. Backend generates HMAC-signed URLs (15 min TTL) after Zanzibar permission check. |

**Important Decisions (Shape Architecture):**

| Decision | Choice | Rationale |
|----------|--------|-----------|
| Auth: trusted devices | Refresh token (long-lived, keychain) + access token (15 min) + biometrics for ZK + YubiKey for Vault | User never re-enters password. Biometrics for daily sensitive access. YubiKey only for critical data. |
| Auth: display devices | Permanent device token, paired via QR code by admin | No login prompt, auto-reconnect on reboot, scoped to allowed_databases/dashboards. |
| Auth: guest access | Cryptographically signed URL with scope + expiry | No account needed, read-only, auto-expires, audit logged. |
| Frontend GraphQL client | urql | Lightweight (~14KB), native subscriptions, normalized cache. Replaces TanStack React Query for server data. |
| Frontend local state | Zustand or Jotai (decide in J1 implementation) | For UI-only state (sidebar open, active tab, editor transient state). Not for server data. |

**Deferred Decisions (Post-MVP):**

| Decision | Milestone | Why deferred |
|----------|-----------|-------------|
| CRDT library (yrs/Automerge) | J5 | Not needed until offline sync |
| WASM plugin sandboxing | J6 | Not needed until plugin system |
| LLM runtime (Ollama?) | J4 | Not needed until AI features |
| pgvector embeddings strategy | J4 | Not needed until semantic search |
| CalDAV/CardDAV auth model | J2 | Not needed until calendar server |

### Authentication & Device Security

**Device registration model:**

```sql
devices (
  id                  UUID PRIMARY KEY,
  name                TEXT,
  device_level        TEXT,        -- 'trusted', 'restricted', 'guest'
  owner_id            UUID,        -- linked user, NULL for display devices
  allowed_databases   UUID[],      -- explicit allowlist for restricted
  allowed_dashboards  UUID[],      -- dashboards this device can show
  allowed_actions     TEXT[],      -- 'read', 'create_entry', 'update_entry', 'control_iot'
  can_admin           BOOLEAN,     -- always false for restricted/guest
  has_zk_key          BOOLEAN,     -- false for restricted/guest
  has_vault_access    BOOLEAN,     -- true only for trusted with YubiKey
  token_hash          TEXT,
  last_seen           TIMESTAMPTZ,
  active              BOOLEAN,
  created_at          TIMESTAMPTZ,
  revoked_at          TIMESTAMPTZ
)
```

**CallerIdentity (unified for all access paths):**

```rust
struct CallerIdentity {
    subject_id: Uuid,
    subject_type: SubjectType,      // User, Device, Guest
    device_id: Option<Uuid>,
    device_level: DeviceLevel,      // Trusted, Restricted, Guest
    allowed_databases: Option<Vec<Uuid>>,
    allowed_dashboards: Option<Vec<Uuid>>,
    allowed_actions: Option<Vec<Action>>,
    scoped_blocks: Option<Vec<Uuid>>,  // for guest links
    expires_at: Option<DateTime>,
}
```

### Permission System (Zanzibar)

**Storage (source of truth in PostgreSQL):**

```sql
permissions (
  object_type     TEXT,
  object_id       UUID,
  relation        TEXT,     -- 'owner', 'admin', 'editor', 'commenter', 'viewer'
  subject_type    TEXT,     -- 'user', 'group', 'device'
  subject_id      UUID,
  granted_by      UUID,     -- who created this tuple (for cascade revocation)
  created_at      TIMESTAMPTZ
)
```

**Runtime (in-memory graph for fast resolution):**

```rust
struct PermissionGraph {
    parents: HashMap<Uuid, Option<Uuid>>,       // block → parent
    children: HashMap<Uuid, Vec<Uuid>>,         // block → children
    tuples: HashMap<Uuid, Vec<PermissionTuple>>, // block → permission tuples
    groups: HashMap<Uuid, Vec<Uuid>>,           // group → members
}
```

**Resolution:** Walk up the parent chain until a matching tuple is found or root is reached. Relation hierarchy is inclusive: owner includes admin, admin includes editor, etc.

**Cascade revocation:** When user X is revoked, all tuples where `granted_by = X` are also removed, recursively.

**Permission gaps registry:** See docs/permission-gaps.md for 24 identified gaps tracked by milestone.

### API & Communication Patterns

**API architecture:**

```
/api/blocks/*        ← REST (create, update, delete)
/api/auth/*          ← REST (tokens, device registration)
/api/sync/*          ← REST (offline push/pull)
/api/files/*         ← REST (signed URL download/upload)
/api/devices/*       ← REST (device management)

/api/graphql         ← GraphQL (queries: trees, databases, dashboard, cross-DB)
/api/graphql/ws      ← GraphQL Subscriptions (real-time updates via WebSocket)
```

**Real-time event flow:**

```
PostgreSQL (block written)
    → NOTIFY on "block_changes" channel
        → Axum listener receives event
            → For each active GraphQL subscription:
                → Check CallerIdentity permissions
                → If authorized: push block data to client
                → If not: silently skip
```

**Rust libraries:**
- `axum` — HTTP server and routing
- `async-graphql` — GraphQL queries and subscriptions
- `sqlx` — PostgreSQL access (compile-time checked)
- `tokio` — async runtime
- `yrs` + `yrs-axum` — Yjs CRDT for collaborative editing (Epic 10 persistence, wired in Epic 1 for transport)

**Frontend libraries:**
- `urql` — GraphQL client with subscriptions and normalized cache
- `graphql-ws` — WebSocket transport for subscriptions
- `@platejs/yjs` + `y-websocket` — Plate integration with the yrs backend

**Hybrid REST/GraphQL rationale (intentional, not dead code):**

Devotion deliberately uses **both** REST and GraphQL side-by-side. This is a
conscious architectural choice, not tech debt:

1. **REST for mutations and simple CRUD.** Each REST endpoint maps 1:1 to a
   service function, is trivial to reason about with `curl`, and integrates
   cleanly with the `{data, error}` envelope. Write paths (create, update,
   delete, move, duplicate, restore, upload, unfurl) all live under
   `/api/blocks/*`, `/api/files/*`, `/api/comments/*`, `/api/unfurl`.

2. **GraphQL for structural queries and subscriptions.** Reading a tree
   (`blockTree`), a paginated list of cross-database rows, or a realtime
   stream (`blockChanged`) benefits from GraphQL's selection sets, batching,
   and subscription protocol. The `blockTree` query uses PostgreSQL
   `WITH RECURSIVE` under the hood — a REST equivalent would need either
   N+1 round trips or a bespoke JSON shape per endpoint.

3. **Yjs WebSocket as a third channel.** Collaborative editing has its own
   binary y-sync protocol over `/api/collab/:page_id`, independent of REST
   and GraphQL. Mixing it into GraphQL would force us to either serialize
   CRDT updates as JSON (losing compactness) or build a custom GraphQL
   transport layer.

**Guidelines for future stories:**
- **New write endpoints** → REST, matching the existing `/api/*` convention.
- **New read endpoints** with a tree, join, or aggregation → GraphQL query.
- **New realtime feeds** → GraphQL subscription, unless it's CRDT-shaped
  (then a dedicated WebSocket route like `/api/collab/*`).
- **The frontend accesses both via `front/src/lib/api.ts::request<T>()`**
  for REST and `front/src/lib/graphql.ts` for GraphQL. Never mix inline
  `fetch()` calls in feature code.

Duplication between REST (`GET /api/blocks/pages/tree`) and GraphQL
(`pages` query) is acceptable during Epic 1 because the frontend still
uses both paths in different places. Future migrations toward GraphQL
queries can deprecate the REST equivalents one endpoint at a time without
blocking features.

### Infrastructure & Deployment

**Docker Compose (production):**

```yaml
services:
  devotion:
    build: ./back
    ports: ["3333:3333"]
    depends_on: [postgres]
    environment:
      DATABASE_URL: postgres://devotion:***@postgres/devotion

  postgres:
    image: postgres:17
    volumes: ["pgdata:/var/lib/postgresql/data"]
    environment:
      POSTGRES_DB: devotion
      POSTGRES_USER: devotion

volumes:
  pgdata:
```

Two containers only. No Redis, no Elasticsearch, no message broker.

**Tauri app connects to the server via HTTP** (LAN direct, or Tailscale/Wireguard for remote access). The Tauri app contains:
- React frontend (webview)
- Local cache (SQLite or file-based, for offline read)
- Offline write queue (changes stored locally, synced via POST /api/sync/push)
- Crypto (ZK decryption, Vault decryption with YubiKey) via shared Rust crate
- No backend logic, no direct PostgreSQL access

### Decision Impact Analysis

**Implementation Sequence:**
1. PostgreSQL schema (blocks table, permissions table, devices table)
2. Axum server with REST endpoints (block CRUD)
3. Permission graph (in-memory, loaded at startup)
4. CallerIdentity middleware (token extraction, permission check)
5. GraphQL schema (queries for trees, databases)
6. GraphQL Subscriptions (LISTEN/NOTIFY → WebSocket push)
7. React frontend with urql (queries, mutations, subscriptions)
8. Tauri shell (webview pointing to server)
9. Device registration flow (QR pairing, token generation)
10. Encryption tiers (Tier 3 first, then 2, then 1, then 0)

**Cross-Component Dependencies:**

| Component | Depends On |
|-----------|-----------|
| GraphQL queries | Service layer, permission graph |
| GraphQL subscriptions | PostgreSQL LISTEN/NOTIFY, permission graph |
| REST mutations | Service layer, permission graph |
| Permission graph | PostgreSQL permissions table, blocks parent_id |
| Derived semantic index | PostgreSQL blocks table, collection schemas |
| Offline sync | REST /api/sync endpoints, CRDT merge logic (J5) |
| File access | Signed URL generation, permission check |
| Device management | Permissions table, CallerIdentity |

## Implementation Patterns & Consistency Rules

### Naming Patterns

**Rust (backend + shared):**

| Element | Convention | Example |
|---------|-----------|---------|
| Crate names | snake_case | `devotion_shared`, `devotion_back` |
| Modules | snake_case | `mod permission_graph;` |
| Structs, Enums | PascalCase | `CallerIdentity`, `DeviceLevel` |
| Functions, methods | snake_case | `fn can_access()` |
| Constants | SCREAMING_SNAKE_CASE | `const MAX_TREE_DEPTH: u32 = 50;` |

**TypeScript (frontend):**

| Element | Convention | Example |
|---------|-----------|---------|
| Components + component files | PascalCase | `BlockEditor.tsx` |
| Utility files | camelCase | `apiClient.ts`, `formatDate.ts` |
| Functions, variables | camelCase | `const blockId`, `function getBlockTree()` |
| Types/Interfaces | PascalCase | `interface Block`, `type DeviceLevel` |

**PostgreSQL:**

| Element | Convention | Example |
|---------|-----------|---------|
| Tables | snake_case, plural | `blocks`, `permissions`, `devices` |
| Columns | snake_case | `parent_id`, `created_at`, `encryption_tier` |
| Indexes | `idx_{table}_{columns}` | `idx_blocks_parent_id` |

**API (REST + GraphQL):**

| Element | Convention | Example |
|---------|-----------|---------|
| REST endpoints | snake_case, plural | `/api/blocks`, `/api/devices` |
| GraphQL types | PascalCase | `type Block`, `type Collection` |
| GraphQL fields | camelCase | `parentId`, `createdAt` |
| GraphQL subscriptions | camelCase event | `blockChanged` |

**Cross-boundary serialization:** Rust snake_case → JSON camelCase via `#[serde(rename_all = "camelCase")]` on all serializable structs.

### Structure Patterns

**Tests:** Co-located with source code. `_test.rs` suffix (Rust), `.test.tsx` suffix (TS). Integration tests in `back/tests/` and `front/src/__tests__/`.

**Frontend: organized by feature.**

```
front/src/
├── features/           # feature modules (editor, database, dashboard, auth)
│   └── editor/
│       ├── BlockEditor.tsx
│       ├── BlockEditor.test.tsx
│       ├── useBlockTree.ts
│       └── index.ts
├── components/         # shared components
│   ├── ui/             # shadcn primitives
│   └── common/         # app-level shared
├── lib/
│   ├── graphql/        # urql client, queries, subscriptions
│   ├── api.ts          # REST client for mutations
│   └── utils.ts
└── App.tsx
```

**Backend: organized by layer.**

```
back/src/
├── api/
│   ├── rest/           # REST handlers (blocks, auth, devices, files, sync)
│   └── graphql/        # schema, query, subscription resolvers
├── services/           # business logic + permission checks (THE check point)
├── models/             # data structures
├── db/                 # sqlx queries + migrations/
└── middleware/          # auth (token → CallerIdentity), logging
```

### Format Patterns

**REST response format:**

```json
// Success
{ "data": { "id": "uuid", "type": "page", "properties": {} } }

// Error
{ "error": { "code": "NOT_FOUND", "message": "The requested resource was not found" } }
```

**Standard error codes:** `NOT_FOUND` (404, also for permission denied — Gap #13), `VALIDATION_ERROR` (400), `UNAUTHORIZED` (401), `TOKEN_EXPIRED` (401), `DEVICE_REVOKED` (401), `ENCRYPTION_REQUIRED` (403), `READONLY_DEVICE` (403), `INTERNAL_ERROR` (500).

**Dates:** ISO 8601 everywhere: `2026-04-11T14:30:00Z`.

**Nulls:** Explicit `null` in JSON, never missing fields.

### Communication Patterns

**Event naming:** `{entity}.{action}` snake_case: `block.created`, `permission.revoked`, `device.registered`.

**Event payload:** Always include `event`, `timestamp`, `actor`, `data`.

### Process Patterns

**Rust errors:** `Result<T, AppError>` everywhere. Never `unwrap()` in production. `AppError` enum maps to HTTP status codes.

**React loading:** urql's `fetching`/`data`/`error` on every query. No custom loading state management.

**Validation:** Frontend validates for UX (zod). Backend validates for security (service layer). Both validate independently. Backend is authority.

### Enforcement Rules

All AI agents MUST:
1. Follow naming conventions per language (Rust snake_case, TS camelCase, SQL snake_case)
2. Use `serde(rename_all = "camelCase")` on all Rust→JSON structs
3. Put permission checks in service layer, never in handlers/resolvers
4. Return `NOT_FOUND` for both missing objects and permission denials
5. Use `Result<T, AppError>` in Rust, never unwrap in production
6. Co-locate tests with source code
7. Organize frontend by feature, backend by layer
8. Include `actor` + `timestamp` in all events
9. Use ISO 8601 dates everywhere
10. Validate in service layer (backend), not in handlers

## Project Structure & Boundaries

### Complete Project Directory Structure

```
devotion/
├── .github/workflows/
│   ├── ci.yml                          # Build + test all targets
│   └── release.yml                     # Docker image + Tauri binaries
├── .env.example
├── .gitignore
├── Cargo.toml                          # Workspace root (back, shared, src-tauri)
├── docker-compose.yml                  # PostgreSQL + devotion-server
├── docker-compose.dev.yml              # Dev overrides
├── Dockerfile                          # Multi-stage build for back/
│
├── shared/                             # Shared Rust crate (models, crypto, events)
│   ├── Cargo.toml
│   └── src/
│       ├── lib.rs
│       ├── models/
│       │   ├── block.rs                # Block, BlockType enum
│       │   ├── permission.rs           # PermissionTuple, Relation, SubjectType
│       │   ├── device.rs               # Device, DeviceLevel
│       │   └── caller.rs               # CallerIdentity
│       ├── crypto/
│       │   ├── tiers.rs                # Encryption tier logic
│       │   ├── zk.rs                   # Zero-knowledge encrypt/decrypt
│       │   └── vault.rs                # YubiKey/FIDO2 key derivation
│       └── events.rs                   # Event types and payload structs
│
├── back/                               # Axum backend server
│   ├── Cargo.toml
│   └── src/
│       ├── main.rs                     # Server startup, LISTEN/NOTIFY setup
│       ├── config.rs                   # Environment config
│       ├── api/
│       │   ├── rest/
│       │   │   ├── blocks.rs           # POST/PATCH/DELETE /api/blocks
│       │   │   ├── auth.rs             # /api/auth/token, /api/auth/refresh
│       │   │   ├── devices.rs          # /api/devices
│       │   │   ├── files.rs            # /api/files/{id} (signed URLs)
│       │   │   └── sync.rs             # /api/sync/push, /api/sync/pull
│       │   └── graphql/
│       │       ├── schema.rs           # async-graphql schema root
│       │       ├── query/
│       │       │   ├── blocks.rs       # block(), blockTree()
│       │       │   ├── collections.rs  # collection(), collectionEntries()
│       │       │   └── search.rs       # semanticQuery(), fullTextSearch()
│       │       └── subscription/
│       │           └── blocks.rs       # blockChanged, collectionEntryCreated
│       ├── services/
│       │   ├── block_service.rs        # Block CRUD + permission checks
│       │   ├── collection_service.rs   # Database operations + schema
│       │   ├── permission_service.rs   # Zanzibar graph + resolution
│       │   ├── device_service.rs       # Device CRUD + token management
│       │   ├── auth_service.rs         # Token generation/validation
│       │   ├── file_service.rs         # Signed URL generation
│       │   ├── index_service.rs        # Derived semantic index
│       │   └── event_service.rs        # Event bus + subscription dispatch
│       ├── db/
│       │   ├── blocks.rs               # sqlx queries for blocks
│       │   ├── permissions.rs          # sqlx queries for permissions
│       │   ├── devices.rs              # sqlx queries for devices
│       │   ├── semantic_index.rs       # sqlx queries for semantic_index
│       │   └── migrations/
│       │       ├── 001_create_blocks.sql
│       │       ├── 002_create_permissions.sql
│       │       ├── 003_create_devices.sql
│       │       ├── 004_create_semantic_index.sql
│       │       └── 005_create_audit_log.sql
│       ├── middleware/
│       │   ├── auth.rs                 # Token → CallerIdentity
│       │   └── logging.rs
│       └── permission_graph.rs         # In-memory HashMap graph
│
├── front/                              # React 19 + TS + Vite + shadcn/ui
│   ├── package.json
│   ├── bun.lockb
│   ├── tsconfig.json
│   ├── vite.config.ts
│   ├── tailwind.config.ts
│   ├── components.json                 # shadcn/ui config
│   ├── index.html
│   └── src/
│       ├── main.tsx
│       ├── App.tsx
│       ├── globals.css                 # Tailwind + shadcn theme (dark/light)
│       ├── features/
│       │   ├── editor/                 # Block editor (ProseMirror)
│       │   │   ├── BlockEditor.tsx
│       │   │   ├── BlockRenderer.tsx
│       │   │   ├── blocks/             # One component per block type
│       │   │   ├── useBlockTree.ts
│       │   │   ├── useProseMirror.ts
│       │   │   └── index.ts
│       │   ├── database/               # Database views
│       │   │   ├── TableView.tsx
│       │   │   ├── KanbanView.tsx
│       │   │   ├── CalendarView.tsx
│       │   │   ├── GalleryView.tsx
│       │   │   ├── TimelineView.tsx
│       │   │   ├── DatabaseToolbar.tsx
│       │   │   ├── PropertyEditor.tsx
│       │   │   └── index.ts
│       │   ├── dashboard/              # Dashboard + widgets
│       │   │   ├── Dashboard.tsx
│       │   │   ├── WidgetRenderer.tsx
│       │   │   ├── widgets/
│       │   │   └── index.ts
│       │   ├── auth/                   # Login, device pairing
│       │   ├── permissions/            # Share dialog, permission manager
│       │   └── sidebar/                # Navigation sidebar
│       ├── components/
│       │   ├── ui/                     # shadcn/ui primitives
│       │   └── common/                 # Skeleton, ErrorMessage, ThemeToggle
│       ├── lib/
│       │   ├── graphql/
│       │   │   ├── client.ts           # urql client + WebSocket link
│       │   │   ├── queries/            # GraphQL query documents
│       │   │   └── subscriptions/      # GraphQL subscription documents
│       │   ├── api.ts                  # REST client (mutations, auth, files)
│       │   ├── crypto.ts              # Client-side ZK/Vault decrypt
│       │   └── utils.ts
│       ├── stores/
│       │   └── uiStore.ts             # Zustand: sidebar, theme, active view
│       └── hooks/
│           ├── useOfflineQueue.ts      # Tauri offline queue
│           └── useDevice.ts            # Device detection
│
├── src-tauri/                          # Tauri 2.x shell
│   ├── Cargo.toml
│   ├── tauri.conf.json
│   ├── capabilities/
│   └── src/
│       ├── main.rs
│       ├── commands/
│       │   ├── offline.rs              # Offline queue read/write
│       │   └── keychain.rs             # OS keychain access
│       └── setup.rs                    # Auto-start, tray icon, deep links
│
└── docs/
    ├── security-model.md
    ├── permission-gaps.md
    └── request-flow.md
```

### Database view storage model (Story 2.9)

Each `collection` block can hold up to **five** `collection-view`
children, at most one per `viewType` (Table / Kanban / Calendar /
Gallery / Timeline). Lazy-created on first activation of each tab
(via `view_service::get_or_create_collection_view_by_view_type`).
The user's last-active tab is persisted as `properties.activeViewType`
on the parent collection; `DatabaseView` reads it on mount and
dispatches synchronously. Realtime updates filter at the source via
`BlockChangeEvent.collectionId` (Story 2.9 closes the N×M fan-out).

### FR Category → Directory Mapping

| FR Category | Backend | Frontend | Shared |
|-------------|---------|----------|--------|
| Content Authoring (FR1-5) | `services/block_service.rs` | `features/editor/` | `models/block.rs` |
| Database & Data (FR6-13) | `services/collection_service.rs` | `features/database/` | `models/block.rs` |
| Global Query Engine (FR14-18) | `services/index_service.rs`, `graphql/query/search.rs` | `features/database/` | — |
| Capture Pipeline (FR19-27) | `services/capture_service.rs` (J3) | `features/capture/` (J3) | — |
| AI & Automation (FR28-35) | `services/llm_service.rs` (J4) | `features/ai/` (J4) | — |
| Permissions (FR36-43) | `services/permission_service.rs`, `permission_graph.rs` | `features/permissions/` | `models/permission.rs` |
| Dashboard (FR44-50) | `graphql/query/blocks.rs` | `features/dashboard/` | — |
| Calendar (FR51-54) | `services/caldav_service.rs` (J2) | `features/database/CalendarView.tsx` | — |
| Notifications (FR55-58) | `services/event_service.rs` | `components/common/` | `events.rs` |
| Offline & Sync (FR59-63) | `api/rest/sync.rs` (J5) | `hooks/useOfflineQueue.ts` | — |
| Platform (FR64-69) | — | — | `src-tauri/` |
| Plugins (FR70-75) | `services/plugin_service.rs` (J6) | `features/plugins/` (J6) | — |
| Audit (FR76-78) | `db/audit_log.rs` | `features/admin/` | — |
| Personal Life (FR79-82) | Via collection_service | Via database views | — |

### Architectural Boundaries

**Data flow (4 layers, no skipping):**

```
API Layer (rest/ + graphql/)     ← thin adapters, no business logic
    ▼
Service Layer (services/)         ← THE permission check + business logic
    ▼
DB Layer (db/)                    ← pure sqlx queries, no logic
    ▼
PostgreSQL
```

**Crate boundaries:**
- `shared/` → models, crypto, events. NO Axum/sqlx dependencies.
- `back/` → depends on `shared/`. Server-only code.
- `src-tauri/` → depends on `shared/`. Thin shell, NO business logic.
- `back/` and `src-tauri/` NEVER depend on each other.

**Frontend ↔ Backend:**
- Frontend speaks GraphQL (reads) + REST (writes). Never knows SQL or table names.
- Serialization: Rust snake_case → JSON camelCase via serde.

## Architecture Validation Results

### Coherence Validation ✅

- **Decision compatibility:** Rust (Axum + Tauri + shared crate) = one language, native code sharing. PostgreSQL JSONB + LISTEN/NOTIFY + async-graphql subscriptions = coherent real-time pipeline. REST mutations + GraphQL queries = clean separation, no overlap.
- **Pattern consistency:** Naming conventions follow each ecosystem's idioms (Rust snake_case, TS camelCase, SQL snake_case) with serde bridging the boundary. Service layer as single permission check point is enforced in both REST and GraphQL paths.
- **Structure alignment:** Feature-based frontend + layer-based backend aligned with stack conventions. Crate boundaries prevent accidental coupling.

### Requirements Coverage ✅

All 82 FRs are architecturally supported (directly for J1, planned locations for J2-J7). All 35 NFRs have architectural answers (in-memory permission graph for performance, 4-tier encryption for security, PostgreSQL indexes for data growth, shadcn/ui for accessibility).

### Implementation Readiness ✅

- Technology stack fully specified with library choices
- Data model defined (unified block + derived semantic index)
- Security model documented in depth (docs/security-model.md)
- 24 permission gaps tracked by milestone (docs/permission-gaps.md)
- Request flow documented for all 5 access scenarios (docs/request-flow.md)
- Implementation patterns and enforcement rules established
- Complete project structure with FR-to-directory mapping

### Gap Analysis

**Critical gaps: 0**

**Important gaps (action required before J1):**

1. ~~**PRD and CLAUDE.md stack alignment**~~ — DONE. PRD, CLAUDE.md, and product brief distillate updated: Go/Fiber → Rust/Axum, TanStack React Query → urql, added shadcn/ui, PostgreSQL, async-graphql.
2. **ProseMirror integration spike** — Architecture specifies ProseMirror as editor engine but does not define: rich text storage format in JSONB, save strategy (per-block vs per-page, debounce timing), or ProseMirror ↔ React integration pattern. Requires a technical spike before J1 stories are written.
3. **Permission gaps J1 resolution** — 4 gaps must be resolved in docs/permission-gaps.md before implementation: #1 (permission modification rights), #13 (existence leak), #18 (file URL security), #20 (single access path — resolved by architecture decision).

**Minor gaps (non-blocking):**
- Zustand vs Jotai for frontend UI state — decide during J1 implementation
- CI/CD pipeline details — define before J2

### Architecture Completeness Checklist

- [x] Project context analyzed, scale assessed
- [x] Technology stack specified (Rust/Axum, React 19/TS, PostgreSQL, Tauri 2.x, ProseMirror, shadcn/ui, urql)
- [x] Data model defined (unified block JSONB + derived semantic index)
- [x] Security model documented (4 tiers, device management, Zanzibar permissions)
- [x] Permission gaps tracked (24 gaps by milestone)
- [x] Request flow documented (5 access scenarios)
- [x] API architecture defined (REST + GraphQL + GraphQL Subscriptions)
- [x] Implementation patterns established (naming, structure, format, communication, errors)
- [x] Project structure complete with FR mapping
- [x] Architectural boundaries defined (4 layers, 3 crate boundaries)
- [x] Validation passed (coherence, coverage, readiness)

### Architecture Readiness: READY FOR J1 IMPLEMENTATION

**Actions before starting J1:**
1. ~~Update PRD: Go/Fiber → Rust/Axum, TanStack React Query → urql~~ ✅ DONE
2. Update CLAUDE.md: reflect actual tech stack
3. ProseMirror spike: rich text format, save strategy, React integration
4. Resolve permission gaps #1, #13, #18 in docs/permission-gaps.md (gap #20 resolved by architecture)
