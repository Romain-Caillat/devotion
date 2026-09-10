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

### Cross-database relations (Story 2.10)

Relation properties carry a `targetCollectionId: Uuid` on their schema
entry, pointing at another collection block (self-relations are
allowed and useful for hierarchies). Cell values are UUID strings
(no schema change to entry values). Cross-database resolution is
**read-time** and **batched**: the `blocksByIds(ids: [ID!]!)` GraphQL
resolver returns alive blocks for a given id list (server cap = 200);
TableView aggregates every visible Relation cell's UUID into one
`Set<string>` and issues a single round-trip per visible-set change,
caching results per-mount in a `Map<id, Block | null>`. Cache
invalidation listens on `BlockChangeEvent.collectionId` matching any
target collection in the schema (Story 2.9's per-collection scoping).
The popover picker uses a separate `searchCollectionEntries(collectionId, query, limit, excludeEntryId)`
resolver that mirrors `search_pages`'s LIKE-escape rules verbatim
(`\`, `%`, `_` escaped via `ESCAPE '\'`); empty query returns the
top 50 by `updated_at DESC`. Re-targeting a Relation after creation
is destroy-and-recreate (Story 2.10 AC7) — the `PATCH /properties`
body keeps `deny_unknown_fields` so accidental retarget attempts
return 400 instead of silently corrupting cells.

TableView ships row virtualisation via `@tanstack/react-virtual` for
the flat-list path when `entries.length >= 100`; smaller tables and
the grouped path stay legacy. Closes NFR3 for the realistic large-
collection case (CRM list, transaction log) without paying the
virtualizer's startup cost on every small database.

### Dashboard surface (Story 3.1)

Dashboards are a `BlockType::Dashboard` variant in the unified `blocks`
table — not a separate table. `properties.layout: []` is reserved for
the future `WidgetLayoutEntry[]` shape (Stories 3.2 / 3.4). The
`db::blocks::list_page_tree` SQL filter widens to
`type IN ('page', 'collection', 'dashboard')` so the existing sidebar
GraphQL `pages` resolver and REST `/api/blocks/pages/tree` endpoint
return dashboards alongside pages and collections — single resolver,
three navigable kinds, zero schema change. The new
`block_service::create_dashboard` mirrors `create_page`; the REST route
`POST /api/blocks/dashboards` lives next to `create_page` and
`create_database` with the same shape (no body, returns 201). PATCH
validation extends `validate_property_keys` / `validate_type_constraints`
/ `validate_field_values` to handle the `layout` key (allowed key,
restricted to `BlockType::Dashboard`, must be a JSON array). Frontend
routes to `/dashboard/:id` via `blockRoutePath` (which now returns
`'dashboard' | 'database' | 'page'`); `DashboardView` renders a header
with debounced 500 ms title autosave and a 12-column responsive
`<DashboardGrid>` (mobile single-column, tablet/wall 12-col with 32 px
gap, desktop 12-col with 16 px gap). The grid wrapper carries inline
`style={{ contain: 'layout paint' }}` so layout/paint recalc on widget
mutation (Stories 3.2+) stays scoped to the dashboard surface. The
empty-state CTA "Add your first widget" is intentionally disabled in
3.1 (widget picker arrives in Story 3.2). Story 3.1 also lands the
**route-level code-splitting foundation** (`React.lazy` + `<Suspense>`
on `/page/:id`, `/database/:id`, `/dashboard/:id`, `/trash`) and applies
`contain: layout paint` to the Plate `EditorContainer` — the perf
foundation NFR7 (< 3 s SPA load) relies on for the rest of Epic 3.

### Widget composition (Story 3.2)

Story 3.2 fills the `properties.layout` array Story 3.1 reserved.
The canonical entry struct `WidgetLayoutEntry { id, type (kebab-case
"list"/"metrics"/"calendar"/"text"), dataSourceId: Uuid?, x/y/w/h }`
lives in `shared/src/models/widget.rs` and round-trips bit-identical
between Rust and TypeScript (camelCase wire; `widget_type` Rust field
renamed to `"type"` on the wire to match block-payload convention).
The frontend mirror is in `lib/types.ts` next to `PROPERTY_TYPE_DEFS`
following the same SOURCE-OF-TRUTH pattern.

Three sibling REST endpoints under `/api/blocks/{id}/widgets[/{widget_id}]`
mutate the layout one entry at a time:
- `POST` appends a fresh entry (server-mints `id` via `Uuid::new_v4()`,
  defaults geometry to 2x2). Body is `{ type, dataSourceId? }` with
  `deny_unknown_fields`.
- `PATCH` reconfigures the `dataSourceId`. Body is `{ dataSourceId }`
  (`deny_unknown_fields` rejects re-typing — destroy-and-recreate
  by design).
- `DELETE` removes one entry. Returns 204; the second DELETE on the
  same id surfaces `VALIDATION_ERROR_WIDGET_NOT_FOUND` (HTTP 400 +
  structured code, matching `VALIDATION_ERROR_RELATION_TARGET_NOT_FOUND`).

Each mutation runs inside a transaction that locks the dashboard's row
via Story 2.4's `lock_block_in_tx(_, _, BlockType::Dashboard)` and
re-merges the resulting layout via a new kind-agnostic
`db::blocks::merge_block_properties_in_tx` (verbatim mirror of
`merge_block_properties` minus the pool argument). The strip-then-merge
posture (`properties - 'layout' → properties || $2`) protects
concurrent title PATCHes from being silently overwritten by a layout
mutation, mirroring `db::blocks::set_view_config`. Concurrent appends
serialise; an integration test (`add_widget_concurrent_appends_serialize`)
gates the property via `tokio::join!` of three parallel adds and asserts
three distinct ids land in the final layout.

Per-(widget_type, data_source_id) validation lives in
`widget_service::validate_new_widget` and reuses Story 2.10's
`verify_relation_target` lock-free posture (`db::blocks::get_block`
read; never lock the data-source target — we don't mutate it and a
deadlock would surface if a future caller locks both dashboard and
target collection in the wrong order). Each error message uses a
unique needle so `error::classify_validation` dispatches to a
specific code (`VALIDATION_ERROR_WIDGET_DATA_SOURCE_FORBIDDEN`/
`_INVALID`/`_TYPE`/`WIDGET_NOT_FOUND`); the frontend renders a
distinct toast per code (AC6.4). `block_service::validate_field_values`
also tightens its `layout` check from "must be an array" to a typed
per-entry shape + geometry bounds + duplicate-id detection — defence-
in-depth on the generic `PATCH /api/blocks/{id}` so a hand-crafted
client cannot smuggle a malformed layout through the side door.

Frontend ships four new components in `features/dashboard/`:
- `WidgetFrame.tsx` — per-widget container with kebab menu
  ("Change source" / "Remove"), kind-label header, source-title
  resolution via Story 2.10's `blocksByIds` batched resolver, inline
  `style={{ contain: 'layout paint' }}` on the section wrapper.
- `WidgetPicker.tsx` — two-step popover (Step 1 type list, Step 2
  collection picker via shared `<CollectionListPicker>`); `text`
  short-circuits Step 2.
- `WidgetConfigDialog.tsx` — modal `<Dialog>` for "Change source";
  reuses `<CollectionListPicker>`.
- `CollectionListPicker.tsx` — extracted listing primitive that the
  picker (Step 2) and the config dialog share. Future story can DRY
  with `RelationTargetPicker` (parallel logic; out of scope here).

`DashboardView` parses `block.properties.layout` via
`parseDashboardLayout` (filters malformed entries — graceful
degradation, mirror of `parseViewConfig`'s clamp posture), resolves
data-source titles via `getBlocksByIds` (one round-trip per
visible-set change, memoised on a sorted-id JSON string), and
subscribes to `BlockChangeEvent.UPDATE` filtered to its own id for
cross-tab widget sync. Widget body refresh on data-source mutation is
explicitly **out of scope** here — Story 3.3 owns per-widget-source
subscriptions when typed widget bodies render real data.

Widget geometry stays uniform in 3.2 (every entry renders at
`gridColumn: span 6, gridRow: span 2` regardless of stored `x/y/w/h`)
— Story 3.4 will switch to explicit positioning derived from the
stored values.

### Widget bodies (Story 3.3)

Story 3.3 fills `<WidgetFrame>`'s body slot Story 3.2 left as the
literal string `"Configured"`. The shared `WidgetLayoutEntry` gains a
`config: serde_json::Value` field (defaulted to `{}` via
`#[serde(default)]` so legacy 3.2 rows round-trip cleanly) plus
per-type seeds — Text `{markdown:""}`, List `{}`, Metrics
`{aggregate:"count", property:null}`, Calendar `{dateProperty:null}`.
Per-type **default geometry** lives next to the seeds in
`shared::widget::default_geometry(...)` and is consumed by both the
backend `WidgetLayoutEntry::default_for(...)` constructor AND the
frontend `<WidgetFrame>`'s span mapping (1 unit of `w` = 3 grid
columns; Metrics 1×2 → span 3, Calendar 4×4 → span 12, List 2×3,
Text 2×2). User-driven drag/resize (Story 3.4) mutates `w/h` directly;
the per-type seeds only matter at append time.

`widget_service::validate_new_widget` takes a `config:
&serde_json::Value` fourth arg and enforces the per-type schema
(Text shape + 10 000-char cap; List empty-object; Metrics aggregate
∈ {count,sum,avg,min,max} + the count/non-count `property` rule +
Number-column existence; Calendar Date-column existence). Column-
existence checks reuse the lock-free `db::blocks::get_block` +
`collection_service::parse_schema` posture (mirror of Story 2.10
`verify_relation_target`). Wrong-PROPERTY-TYPE (Metrics on a Text
column, Calendar on a Select column) reuses the existing
`VALIDATION_ERROR_WIDGET_DATA_SOURCE_TYPE` code; four new arms cover
`WIDGET_CONFIG_TEXT` / `_LIST` / `_METRICS` / `_CALENDAR`.
`block_service::validate_layout_value` mirrors the per-type config
shape (no DB lookup — defence-in-depth on the generic PATCH side
door). `add_widget` falls back to `default_config_for(widget_type)`
when the body omits `config`; `patch_widget` re-validates the
EFFECTIVE `(widget_type, new_or_existing_data_source,
new_or_existing_config)` tuple as ONE call (mirror of Story 2.4
`set_view_config`'s posture). No new `db/` ↔ `services/` exception
introduced — the column-existence read is kind-agnostic at the
db layer; the kind-aware logic stays in `widget_service`.

Frontend ships four widget body components in `features/dashboard/`:
- `ListWidgetBody.tsx` — top-20 entries from the source via
  `listFilteredCollectionEntries(sourceId, EMPTY_VIEW_CONFIG)`,
  scrollable `<ul>` of clickable rows, integrated `<QuickAddInput>`
  at the bottom (Enter creates a new entry via `createEntry(...)`,
  realtime subscription fans the new row in within ~1 s).
- `MetricsWidgetBody.tsx` — fetches the same endpoint, computes the
  configured aggregate **client-side** over the returned array
  (count/sum/avg/min/max), renders one large centred number with a
  caption and an `fr-FR` locale-formatted value. A soft cap of
  1 000 entries surfaces a "first 1000" warning; the `dashboardData(id)`
  batched resolver + SQL aggregate pushdown is the perf-pass deferred
  to Story 3.4 per `epics.md:790-794` perf-review notes.
- `CalendarWidgetBody.tsx` — reuses Story 2.6's `<CalendarGrid>` via
  a NEW additive `density?: 'standard' | 'compact'` prop (compact
  caps chips at 1/cell + shrinks padding; standard is unchanged so
  existing `<CalendarView>` callers stay behaviour-identical). The
  date-axis selection mirrors Story 2.6's heuristic — `config.dateProperty`
  if set, else first Date column when there's exactly one, else an
  inline picker that calls `patchWidget(...)` with the chosen name.
  Drag-to-reschedule from Story 2.6 is intentionally NOT wired here
  (gesture conflict with Story 3.4's drag/resize affordances).
- `TextWidgetBody.tsx` — read-only markdown rendering via a minimal
  in-tree parser (paragraphs, h1-h3, bold/italic, inline code, code
  blocks, lists, links with a `javascript:` allowlist filter). The
  spec called for `@platejs/markdown.deserialize` + `<PlateStatic>`
  but constructing a Plate static editor per widget drags in the
  editor kit; the in-tree renderer keeps the bundle delta near-zero
  and is trivial to unit-test. Tracked in `deferred-work.md` for the
  day a Text widget needs tables/footnotes.

`<WidgetFrame>` body slot dispatches on `entry.type` to the matching
body. Each body owns its own data fetch, error/loading/empty states,
and per-source realtime subscription via `useBlockChangeSubscription`
filtered on `event.collectionId === entry.dataSourceId` (Story 2.9
`BlockChangeEvent.collectionId` carryover; closes the N×M fan-out
across widgets pointing at distinct collections). `<DashboardView>`'s
per-dashboard subscription (Story 3.2) stays untouched — it covers
layout sync only, NOT body data sync. Each body is wrapped in
`React.memo` keyed on `(entry, dataSource?.id)` so Story 3.4's
drag-resize ticks don't re-render unrelated widget bodies.

`<WidgetConfigDialog>` extends with per-type panels: text textarea +
10 000-char counter (Text); aggregate + property selects (Metrics —
property select disabled when aggregate=count); dateProperty select
(Calendar); source picker only (List). The kebab menu item renames
from "Change source" → "Configure" (single umbrella entry per
widget). Save sends only the keys that changed (`dataSourceId` and/or
`config`); omitting `config` preserves the existing one server-side
(cascade rule). The dialog's source-aware property/dateProperty
selects fetch the picked source's schema via `getBlockGql(picked)` —
no new backend resolver.

### Widget layout editing (Story 3.4)

Story 3.4 makes the persisted `entry.x` / `entry.y` / `entry.w` /
`entry.h` fields actually drive rendering AND user-editable via a
dedicated edit-mode surface. Backend ships ONE new endpoint:
`PATCH /api/blocks/{id}/layout` (geometry-only — `dataSourceId` and
`config` keep flowing through the per-widget endpoint per Story 3.3
contract). Body shape `{ widgets: [{ id, x, y, w, h }, ...] }` with
`deny_unknown_fields` per-entry; service `widget_service::patch_layout`
acquires `lock_block_in_tx(_, _, BlockType::Dashboard)` exactly once
(NOT the double-lock that `add_widget` carries as harmless cruft —
the new endpoint starts clean), validates the body via the new
shared helper `block_service::validate_geometry_fields` (extracted
from `validate_layout_value` so the bulk endpoint AND the generic
PATCH side door enforce the same per-axis caps), applies geometry
in-place via `read_layout` → mutate → defence-in-depth
`validate_layout_value` on the full result → `write_layout_in_tx`
strip-then-merge → commit.

The `validate_geometry_fields` helper tightens the rules in two ways:
**(a)** per-axis cap `w ≤ 4 && h ≤ 4` (epic AC "1×1 to 4×4"); **(b)**
boundary fix from `x + w ≤ 12` to `x + w*3 ≤ 12`. The boundary fix
is in scope here because the Story 3.3 rendering rule
("1 unit of `w` = 3 columns") was never reflected in the validator;
under the legacy rule a `(x=5, w=4)` widget passed validation yet
rendered at columns 6..18 — off-grid by 6. Story 3.4 is the first
story where user-driven `x` becomes a real input, so the latent bug
becomes a real bug. Reuses the existing
`VALIDATION_ERROR_LAYOUT_ENTRY_GEOMETRY` /
`VALIDATION_ERROR_LAYOUT_DUPLICATE_ID` /
`VALIDATION_ERROR_WIDGET_NOT_FOUND` codes — no new error arms.
**No new `db/` ↔ `services/` exception introduced** —
`patch_layout` calls existing kind-agnostic primitives
(`lock_block_in_tx`, `read_layout`,
`merge_block_properties_in_tx`); the kind-aware lock target sits in
the `BlockType::Dashboard` argument that `add_widget` already used.

Frontend lands the edit-mode surface in `features/dashboard/`:
- `<WidgetFrame>` switches to **explicit `gridColumnStart` /
  `gridRowStart`** (with a defensive `colSpan` clamp on stale rows
  that survived the legacy boundary rule). The same component gains
  `editMode` + `onGeometryChange` props — in edit-mode it shows a
  drag handle (`GripVertical`, top-left of header), a resize corner
  (`absolute bottom-1 right-1 cursor-se-resize`), HIDES the kebab
  menu, and wraps the body slot in `pointer-events: none +
  aria-hidden="true"` so chip clicks / QuickAddInput / nested DnDs
  are inert during layout edit. Arrow / Shift+Arrow keys (handled at
  the `<section>`'s `onKeyDown`) provide the AC9 keyboard
  alternatives — clamped via the same per-axis rules the backend
  enforces.
- `useGridGeometry` (NEW pure hook + companion pure-fn
  `snapDragDelta`) reads the grid container's `getBoundingClientRect`
  (re-measures on `window.resize`), exposes the canonical
  `ROW_HEIGHT_PX = 120` constant shared with `<DashboardGrid>`'s
  `gridAutoRows`, and converts dnd-kit pointer deltas into snapped
  geometry (1 column = 1 cell for moves; 1 `w`-unit = 3 columns for
  resizes; 1×1..=4×4 clamps).
- `<DashboardGrid>` mounts a `<DndContext>` with a 5px PointerSensor
  + a KeyboardSensor (the latter only present for dnd-kit's a11y
  warning silence — actual keyboard a11y goes through `<WidgetFrame>`'s
  `onKeyDown`). `onDragEnd` reads the drag's `data.kind` /
  `data.widgetId` (set by the two `useDraggable` calls in
  `<WidgetFrame>` — one for the body, one for the resize handle),
  calls `snapDragDelta` once, and invokes `onGeometryChange`.
- `<EditLayoutToolbar>` is a pure presentational shell (`Done`
  primary + `Cancel` ghost + `role="toolbar"` keyboard hint).
- `<DashboardView>` owns `editMode` / `editingDraft` state, snapshots
  `entries` on edit-mode enter, calls `patchLayout(...)` on Done with
  `applyServerBlock` on success, and **pauses the per-dashboard
  realtime subscription** during edit-mode via `editModeRef` so a
  cross-tab UPDATE does not clobber the in-progress edit. Per-body
  subscriptions (Story 3.3) stay live — bodies are
  `pointer-events:none` so a refresh during edit-mode is invisible
  to the user. `VALIDATION_ERROR_WIDGET_NOT_FOUND` (cross-tab
  removal race) flips edit-mode off + refetches;
  `VALIDATION_ERROR_LAYOUT_ENTRY_GEOMETRY` keeps edit-mode on with
  the draft intact for retry.

The "Edit layout" trigger is gated `hidden md:inline-flex` — mobile
keeps the single-column read-only flow Story 3.1 AC5 ships. Mobile
drag/resize is intentionally deferred (UX requires a touch-first
gesture set; revisit when felt user need surfaces).

Performance: `<DndContext>` + `useDraggable` add ~0 KB to the bundle
(`@dnd-kit/core` is already eager via Kanban — Story 2.5). Each
widget body stays `React.memo`-keyed on `(entry, dataSource?.id)`
(Story 3.3) so drag-tick re-renders of the parent grid never cascade
into body-level data fetches. `gridAutoRows: 120px` keeps row height
predictable for the snap math; `contain: layout paint` (Story 3.1)
keeps the editor surface scoped.

The server-side `dashboardData(id)` batched resolver + SQL aggregate
pushdown perf-pass that Story 3.3 deferred to "Story 3.4 or later"
is **out of scope here** (drag/resize/edit-mode + bulk endpoint +
keyboard a11y is already large). Re-deferred in `deferred-work.md`
as a candidate for a dedicated 3.4.5 / 3.5 follow-up when Metrics
widgets actually appear at >1k-entry sources in the wild.

### Multiple dashboards (Story 3.5)

Story 3.5 turns the sidebar `Dashboards` section into the canonical
multi-dashboard discovery surface. The data model is unchanged from
Story 3.1 (each dashboard is its own row in the unified `blocks` table
with its own `properties.layout` JSONB blob, served by the existing
`db::blocks::list_page_tree` SQL filter that already includes
`'dashboard'`). Three frontend deltas land on top of the foundation:
**(a)** `<SidebarSection>` widens its contract with optional `onCreate`
(renders a section-level `+` button next to the title), per-row
`onRenamePage` / `onToggleFavorite` / `onDeletePage` callbacks, and a
new `<ContextMenu>` wrapping each row mirroring `PageTree.tsx`'s
per-row menu (`Rename` / favorite-toggle / `Copy link` / `Delete` —
**no `Duplicate`** because the backend `duplicate_page` rejects
non-page kinds today). When `onCreate` is provided, the section
header stays mounted even when the section is empty so the create CTA
remains reachable in one click; sections without `onCreate` (Favorites
/ Recent) keep their Story 1.x hide-when-empty posture.
**(b)** `Sidebar.tsx` drops the Story 3.1 `dashboardIds.length > 0`
gate around the Dashboards section instance and forwards the new
callbacks. **(c)** `App.tsx::handleRenamePage` dispatches via
`blockRoutePath(block)` (mirror of `handleSelectPage`) instead of the
hard-coded `/page/{id}` it shipped at Story 1.x — incidentally fixing
a latent bug for collections (`<DatabaseView>` was reachable via
rename but the route was wrong) along with the dashboard route. The
fallback to `/page/{id}` covers the in-memory-list-miss edge case.
**No new backend code paths** — every primitive Story 3.5 needs
already exists from Story 3.1 (`create_dashboard`, `list_page_tree`
returning dashboards, `update_block_properties` for the title PATCH,
`delete_block` soft-deleting any kind). The only backend change is a
single contract integration test (`two_dashboards_have_independent_layouts`)
that gates per-dashboard layout isolation against any future shared-
cache regression. Drag-reorder of dashboards in the sidebar is still
deferred (cross-cutting with collection reorder — `App.tsx::handleMovePage`
continues to bail with the typed-noun toast `Dashboards cannot be
moved yet`); that lands together with collection reorder in a future
top-level reorder story. `<DatabaseView>` doesn't yet read
`location.state.focusTitle` — Story 3.5's dispatch fix surfaces the
gap; the consumer-side wiring is tracked in `deferred-work.md`.

### Wall display mode (Story 3.6)

Story 3.6 ships the household-facing kiosk surface. Routing decision:
`/wall/:id` is registered as a SIBLING of the catch-all `/*` route in
`<App>` (NOT nested under `<Layout>`), so the entire chrome
(`<Sidebar>`, `<SearchPalette>`, Cmd+/+K key handlers) never mounts.
The wall surface is a structural property, not a per-component
conditional. `<WallView>` mounts a `<WallClock>` (live HH:mm + french
date, per-minute aligned ticks via a single boundary `setTimeout`
then `setInterval(60_000)`) above `<DashboardView wallMode />` and
toggles `<html class="wall">` on mount/unmount. The wall class is the
ONE viable lever for global Tailwind v4 rem scaling: `index.css` adds
`html.wall { font-size: 24px }` (1.5x default 16 px) so every
rem-based utility (text, padding, gap, min-h) inflates 1.5x — hitting
NFR23 readability + UX spec line 320's 66 px touch targets without
per-element overrides. The `useEffect` cleanup removes the class so
the editing UI never inherits the scale when the user navigates away.
**Additive `wallMode?: boolean` prop chain** mirrors Story 3.3's
`<CalendarGrid density>` precedent (default `false`, no breakage):
`<DashboardView>` → `<DashboardGrid>` → `<WidgetFrame>` →
`<CalendarWidgetBody>` / `<ListWidgetBody>` / `<QuickAddInput>` and
also `<DashboardEmptyState>` for the read-only message variant. When
`wallMode === true`: title `<input>` becomes a static `<h1>`,
`+ Widget` / `Edit layout` chrome is suppressed, the `focusTitle`
effect and the title autosave debounce both early-return, the kebab
menu on each `<WidgetFrame>` is suppressed, the `<CalendarWidgetBody>`
chip click and the `<ListWidgetBody>` row click both no-op (without
device-token gating, navigating to `/page/{id}` would dump the
household member out of the kiosk), and `<QuickAddInput>`'s `<input>`
gains a wall-only `min-h-[66px]` class. The sidebar's
`<SidebarSection>` per-row context menu (Story 3.5) gains an
`Open in wall mode` item gated on `page.type === 'dashboard'`.
Auto-refresh on data change is fully inherited from Stories 3.2 / 3.3
— wall mode does not touch the subscription pipe. **Explicit Epic 4
follow-up:** the epic AC mentioned device-token auto-auth +
`allowed_dashboards` enforcement on the wall route, but the `devices`
table + `CallerIdentity::DeviceLevel::Restricted` +
`subscribeBlockChanged` permission filtering all live in Epic 4
(`back/src/api/graphql/mod.rs:513` SECURITY TODO already names Epic 4
as the home). Until then, anyone with the URL `/wall/{dashboardId}`
renders the dashboard read-only — same posture as the rest of the
unauthenticated API surface (Story 2.2 review). **No new backend code
paths**, **no new `db/` ↔ `services/` exception** — Story 3.6 is
frontend-only at the implementation layer.

### User authentication (Story 4.1)

Story 4.1 ships the auth FOUNDATION for Epic 4. **Schema** (migration
007): `users(id, email, password_hash, created_at, updated_at)` +
`sessions(id, user_id, refresh_token_hash, access_token_hash,
refresh_expires_at, access_expires_at, revoked_at, last_used_at,
created_at)` with partial indexes on the active set. **Hashing**:
argon2id (RFC 9106) for passwords; HMAC-SHA256 (key from
`DEVOTION_TOKEN_HMAC_KEY`) for tokens — a DB dump cannot yield raw
tokens because the hash key is a separate secret. **Three REST
endpoints** under `/api/auth/{login,refresh,logout}`. Login returns
both an access_token (15 min, in-memory on the client) and a
refresh_token (90 days, sent BOTH as a JSON body field for native
clients AND as `Set-Cookie: refresh_token=…; Path=/api/auth; HttpOnly;
Secure; SameSite=Lax` for browsers). Refresh is **single-use rotation
under transaction**: revoke the old session row + insert a new one in
one tx, so two parallel refreshes can't both succeed and a stolen
token's reuse fails as soon as the legit user refreshes once.
**`CallerIdentity` middleware**: extracts the architecture-spec'd
`{ subject_id, subject_type, device_id, device_level, allowed_*,
scoped_blocks, expires_at }` shape from a Bearer token if present and
injects it into `axum::Extension`. The middleware is **LOOSE BY
DEFAULT**: missing header → request proceeds without the extension
(keeps Stories 1.x-3.x's 470+ tests passing unchanged); bad / expired
/ revoked token → hard 401 with a structured `INVALID_ACCESS_TOKEN`
code. Stories 4.2-4.6 add the strict gate on specific handlers via
`Extension(caller): Extension<CallerIdentity>` once the permission
graph + device + guest arms exist to give it teeth. The
**`bootstrap_from_env`** function on first boot creates a single user
when `users` is empty AND
`DEVOTION_BOOTSTRAP_USER_EMAIL` + `DEVOTION_BOOTSTRAP_USER_PASSWORD`
are set; idempotent on re-boot. Frontend posture: `<AuthProvider>`
mounts between `<UrqlProvider>` and `<App />`, holds `accessToken` in
a ref (memory only — never localStorage / sessionStorage / IndexedDB,
XSS-mitigation textbook posture), runs a silent refresh on mount to
restore the session if the HttpOnly cookie is still valid, and
registers an `AuthBridge` (`getAccessToken`, `refresh`,
`onUnauthenticated`) with `lib/api.ts`. The `request<T>` wrapper
attaches `Authorization: Bearer …` automatically and runs a one-shot
401-refresh-retry loop. `/login` is a **SIBLING of `/*`** in `<App>`
(mirror of Story 3.6's `/wall/:id`); `<RequireAuth>` wraps every
editing route inside `<Layout>` and redirects unauthenticated users
to `/login` with `state.from` for post-login redirect-back. The wall
route stays public (device-token auth lands in Story 4.5).

### Permission Graph (Story 4.2)

Story 4.2 ships the permission FOUNDATION for Epic 4. **Schema**
(migration 008): `permissions(id, object_type, object_id, relation,
subject_type, subject_id, granted_by, created_at)` with `UNIQUE
(object_id, relation, subject_type, subject_id)` so re-grants are
idempotent + indexes on `object_id` (hot path), `(subject_type,
subject_id)` (Story 4.3 reverse lookup), and `granted_by WHERE
granted_by IS NOT NULL` (Story 4.3 cascade revoke). `groups` and
`group_members` tables ship empty-but-present so the resolver's
group-resolution arm is exercisable in 4.2's own integration tests;
the household-group auto-creation (`group:foyer`) lands in
Story 4.3 / 4.5. `permissions.object_id` is intentionally NOT a
foreign key on `blocks(id)` — the architecture allows future
`object_type='view'` permissions and the `permanent_delete_block`
hook issues an explicit `DELETE FROM permissions WHERE object_id =
$1` to drop orphaned tuples. **In-memory resolver**:
`back/src/services/permission_service.rs::PermissionGraph` wraps a
`tokio::sync::RwLock<PermissionGraphInner>` with three maps —
`parents` (block → parent_id), `tuples` (object → tuples), `groups`
(group → user set). `Relation` is `Owner > Admin > Editor >
Commenter > Viewer` via numeric `Ord` so `tuple.relation >= required`
is the inclusive-hierarchy check. `PermissionSubjectType` carries
only `User | Group` — `Device` and `Guest` from
`services::auth::SubjectType` are constrained outside the tuple model
(devices via `CallerIdentity::allowed_databases`, guests via the
share-token's scope). The hot path
`can_access(user_id, block_id, required) -> bool` walks the parent
chain bounded by `MAX_DEPTH = 64` (warn-and-false on cap-hit, the
safety belt against a future bug introducing a parent cycle).
**Build-from-DB**: at boot, three SQL reads (alive blocks, all
tuples, group_members) feed the in-memory state; tuples whose wire
strings don't decode are skipped-with-warn (defence-in-depth). The
graph is rebuilt only at boot in v1; service-layer hooks keep it in
sync incrementally between rebuilds. **Auto-owner-on-create hook**:
`block_service::create_page` / `create_dashboard` and
`collection_service::create_database` gain
`(created_by: Option<Uuid>, permission_graph: Option<&PermissionGraph>)`
parameters, defaulted to `None` everywhere — when both are `Some`
(Story 4.3+ strict-auth path), the freshly-created block gets a
`(block, owner, user, creator)` tuple inserted via
`db::permissions::insert_tuple` (`ON CONFLICT … DO UPDATE SET
granted_by … RETURNING id` for idempotent re-grants) and mirrored
into the in-memory graph. When either is `None` (test routers, or
the loose production path), the block is created with no tuple —
zero test refactor required. `move_page` and `permanent_delete_block`
take `permission_graph: Option<&PermissionGraph>` for
`set_block_parent` / `remove_block` mirroring; the latter ALSO
issues `DELETE FROM permissions WHERE object_id = $1`. Handlers
extract `Option<Extension<CallerIdentity>>` AND
`Option<Extension<PermissionGraphExt>>` and forward both — the
loose-Option pattern is the precedent from Story 4.1. **Layering**:
`db/permissions.rs` is a pure SQL adapter (takes plain `&str` for
`relation` / `subject_type`); the kind-aware enums + walk logic
live in `services/permission_service.rs`. **No new `db/` ↔
`services/` exception introduced** — `db::blocks::with_schema_locked`
stays the only documented one. **Single-write-source invariant**:
SQL writes happen FIRST (durability), in-memory mutations SECOND
(perf cache); on SQL failure the graph is untouched, on in-memory
failure the SQL row stays and operational drift is caught at the
next `build_from_db`. Story 4.2 leaves the per-endpoint strict-auth
gate to Story 4.3 — without Grant first every endpoint would 404
because no tuples exist for any user. The
`back/src/api/graphql/mod.rs:513` SECURITY TODO stays open until 4.3
wires the gate AND the subscription filter. Frontend untouched in
4.2 (resolver is purely backend infrastructure).

### Permission Sharing & Cascade Revocation (Story 4.3)

Story 4.3 ships the CONSUME half of the permission system Story 4.2
established. **Migration 009** adds `UNIQUE (groups.name)` so the
household lazy-create primitive converges under concurrent callers.
**`AppError::Forbidden(code: String)`** is the new 403 variant
(symmetric to `Unauthorized`; same structured-code wire shape;
GraphQL `app_error_to_gql` extends with the same arm). The codes
that flow through it: `INSUFFICIENT_ROLE_TO_GRANT`,
`GRANT_RELATION_EXCEEDS_OWN`, `INSUFFICIENT_ROLE_TO_REVOKE`,
`LAST_OWNER_PROTECTED`, `READONLY_DEVICE` (reserved for Story 4.6).

**Grant** (`POST /api/permissions`,
`permission_service::grant(pool, graph, caller_id, object_id,
relation, subject_type, subject_id) -> Result<Uuid, AppError>`):
caller must have `>= Admin` on the target (the architecture's
"each level can grant permissions at or below their own level" —
conservative v1 interpretation), with the requested `relation`
capped at `<= caller_role`. Subject existence is validated against
`users(id)` / `groups(id)` (defence-in-depth — `granted_by` has no
FK on `users(id)` per the 4.2 deferred-work). Idempotent via the
existing `insert_tuple`'s `ON CONFLICT DO UPDATE SET granted_by =
EXCLUDED.granted_by RETURNING id`.

**Revoke + subtree-bounded cascade** (`DELETE /api/permissions/{id}`,
`permission_service::revoke`): caller must have `>= Admin` on the
tuple's `object_id`. **Last-owner protection (direct level, v1
conservative)**: refuse to remove the only User-Owner tuple
DIRECTLY attached to the object (parent-chain-aware variant is
deferred). The cascade walks `granted_by` recursively, bounded by
`subtree(object_id)` (= `graph.descendants(root)`, BFS down,
`MAX_DEPTH = 64`) AND by a per-request safety belt
`MAX_CASCADE_VISITS = 256`. Visited `(subject_id, object_id)` pairs
tracked in a `HashSet` to defend against a defensive cycle. All
SQL deletes happen inside one transaction; the in-memory graph is
mirrored via `remove_tuple_by_id` AFTER `tx.commit()` —
single-write-source invariant. The architecture's spec
"all tuples where granted_by = X are also removed, recursively" is
implemented as SUBTREE-bounded (not GLOBAL): revoking Alice from
Calendar does NOT yank her grants on unrelated objects like
Family Photos. The subtree-bounded semantics match the practical
UX of "I'm taking back what I delegated through this object".

**List access** (`GET /api/permissions/by-object/{id}` +
GraphQL `permissionsByObject(objectId: ID!)`): caller must have
`>= Viewer` on `object_id`. Returns DIRECT tuples only (no
inherited; the share dialog shows what's grantable AT this level).
`subject_label` resolved server-side (user email OR group name;
falls back to UUID string on missing). Sorted by
`(relation DESC, subject_label ASC)`.

**404-on-deny (Gap #13)**: every read-side handler / resolver
returns `404 Not Found` on permission denial. The single exception
is `403` when the caller has `>= Viewer` (existence is non-secret)
but lacks the role for the requested action.

**`group:foyer` household** (`POST /api/groups/household`): lazy
find-or-create via `permission_service::get_or_create_household_group`.
`addHouseholdMember` / `removeHouseholdMember` / `listHouseholdMembers`
endpoints mirror SQL writes into the in-memory `groups` map via
`graph.add_group_member` / `graph.remove_group_member`. Canonical
household name is `"foyer"`; future stories can introduce more
named groups without a schema migration.

**Retroactive owner backfill** (boot-time): the new
`backfill_orphan_owners(pool, graph)` runs after
`PermissionGraph::build_from_db`. Three guard arms: zero users →
noop; multi-user → `tracing::warn!` + skip (multi-user setup must
run the equivalent SQL manually); single-user → SQL
`INSERT INTO permissions ... SELECT 'block', b.id, 'owner', 'user',
$1, $1 FROM blocks WHERE alive = true AND parent_id IS NULL ON
CONFLICT DO NOTHING RETURNING id, object_id`. Each returned row is
mirrored into the graph. Sub-blocks inherit through the parent
chain — backfill targets ROOTS ONLY for efficiency. Idempotent
across reboots.

**GraphQL caller bridge**:
`build_schema(pool, event_sender, permission_graph: Arc<PermissionGraph>)`
stuffs the graph into the schema's process-global `.data(...)`.
`graphql_handler` in `main.rs` reads the per-request
`Option<Extension<CallerIdentity>>` and attaches it to the GraphQL
request via `req.data::<Option<CallerIdentity>>(...)`. New
resolvers `permissionsByObject` + `effectiveRoleOnBlock` use it;
per-existing-resolver gating (`block`, `pages`, etc.) is deferred
to 4.3b' alongside the REST gate flip.

**Subscription filter** — closes `back/src/api/graphql/mod.rs:513`'s
SECURITY TODO (open since Story 1.12). The `block_changed`
subscription wraps `BroadcastStream` in a `filter_map` that calls
`graph.can_access(caller.subject_id, event.id, Viewer)` per event.
Unauthenticated subscribers receive an empty stream. **V1 gap**:
DELETE events for a block the caller could formerly see are NOT
delivered (the block is gone from the graph; `can_access` returns
false). Frontend recovers via reload; future story can carry
`parent_id` in the event.

**Frontend `<ShareDialog>`** (4.3c) — three sections (Household
preset, Specific user, Link placeholder for Story 4.4) + the
current access list with per-row Revoke + shadcn `<AlertDialog>`
confirm copy mentioning the subtree cascade. `useShareDialogPermissions`
hook polls the GraphQL query on a 5s interval while the dialog is
open (v1 cross-tab sync). `useEffectiveRole(blockId)` gates the
Share trigger button (visible when `>= Admin`). Mounted on
`<PageView>`, `<DatabaseView>`, `<DashboardView>` (suppressed in
`wallMode`).

**Layering preserved**: all grant/revoke/list/cascade logic in
`services::permission_service`; `db::permissions` stays a pure SQL
adapter. The single documented `db/` ↔ `services/` exception
(`db::blocks::with_schema_locked`) is unchanged.

**Deferred from Story 4.3** (each in `deferred-work.md`):
**4.3b'** flips the strict-auth gate on every `/api/blocks/*`
handler + every read-side GraphQL resolver (paired with the
mechanical refactor of ~110 existing tests via `mount_router_with_auth`);
last-owner-protection parent-chain-aware variant; cascade
pathological-case tests; `block_changed` DELETE-event v1 gap;
`permissionChanged` subscription channel (5s poll until then);
`pages` resolver SQL-pushdown; `move_page` cross-permission
validation; `<GuestView>` + share tokens (4.4); device-token auth
for the wall (4.5); restricted-device intersection (4.6);
encryption-tier intersection (4.7); audit log (4.8);
`/api/admin/permissions/rebuild` admin endpoint.

### Guest Access via Shared Links (Story 4.4)

Story 4.4 ships the guest-link half of the security model — the FIRST
non-user auth path. **Migration 010** adds `share_tokens(id, object_id,
scoped_blocks UUID[], relation, created_by, token_hash, expires_at,
revoked_at, last_used_at, created_at)`; the raw token is HMAC-SHA256
hashed (same `DEVOTION_TOKEN_HMAC_KEY` as Story 4.1 sessions — a DB dump
never yields a live link, NFR11), and only the hash is stored. The token
IS the grant: a guest has no `users(id)` row and no permission tuple.

**Scope resolution** — `PermissionGraph::can_guest_access(scoped_blocks,
target)` walks the same `parents` map as `can_access` but resolves
against the token's scope list (true iff `target` is a scoped block or a
descendant of one). `mint` validates the caller has `>= Admin` on the
anchor and that every scoped block is the anchor or a descendant of it;
TTL ∈ [5 min, 90 days]; the raw token is returned exactly once.
`validate` enforces expiry/revocation (both indistinguishable from
"not found" — no leak) and best-effort touches `last_used_at`.

**`CallerIdentity::Guest`** is synthesised by
`auth::caller_identity_for_share_token` (`subject_id` = the share token
id). The Story 4.1 middleware gains a fallback branch: a `?st=` query
param (pasted URL) or `X-Share-Token` header (SPA fetch/WS) resolves the
guest; a valid Bearer-User token wins if both are present. The
`ensure_can_read`/`ensure_can_write` gate branches on `subject_type`
(User → tuple walk; Guest → scope walk + expiry, read-only; Device →
fail-closed for 4.5). 404-on-deny throughout (Gap #13).

**GraphQL** adds a `shareTokenContext` query (anchor + scope for the
current guest) and a guest-scope filter on the `<GuestView>`-consumed
read resolvers + the `block_changed` subscription (no-op for User
callers — the full User-path gate is still Story 4.3b'). **REST**:
`POST/GET/DELETE /api/share-tokens*` (User-only, `>= Admin`; the create
URL uses `DEVOTION_FRONTEND_ORIGIN`). **Frontend** `<GuestView>` mounts
at `/share/:token` as a PUBLIC sibling-of-`/*` route (mirror of
`/wall/:id`, `/login`) and dispatches to read-only views (page →
`<PageView readOnly />`, collection → `<DatabaseView readOnly />`,
dashboard → `<DashboardView wallMode />`); the `<ShareDialog>` "Link"
section becomes a live generator (expiry preset, one-time URL + copy,
active-links list with revoke). **Audit is partial** (`last_used_at` +
`tracing::info!`); the first-class audit log is Story 4.8. **No new
`db/` ↔ `services/` exception.** Deferrals: granular scope picker,
custom expiry, write-capable links, guest file access (4.9),
rate-limiting, the `/api/blocks/*` REST gate flip (4.3b'),
encryption-tier intersection (4.7).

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
