# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project Vision

**Devotion** is a self-hosted, AI-native personal life platform — a sovereign personal database with a Notion-like core (databases + documents with multi-property support) extended through domain-specific plugins. It replaces fragmented tools with one unified hub covering finances, admin/legal, home automation, health, media, and personal projects.

### Core Values (non-negotiable)

1. **Mental serenity** — offload cognitive burden, never forget anything
2. **Data sovereignty** — self-hosted, user owns everything, no opaque SaaS
3. **Minimal effort** — "you live your life, the tool follows"; passive capture, voice, photo/scan
4. **Reliability over automation** — AI organizes when confident, asks via simple pipeline when in doubt
5. **Full visibility** — single dashboard across all life domains
6. **Ease of use** — if it's complicated, it dies; simplicity is existential

### Architecture Strategy

- **Core** = relational database engine with documents, properties, views, filters (Notion-like)
- **AI layer** = plugged into the core (not plugins), understands everything natively
- **Security layer** = tiered encryption (zero-knowledge for critical data, granular access control)
- **Capture layer** = omnivore pipeline feeding the core (photo, voice, API sync, email forward, background watch)
- **Domain plugins** = Finances, Admin, IoT/Home, Health, Social, Media, Projects — each = views + business logic + API connectors

## Tech Stack

- **Desktop/Mobile shell**: Tauri 2.x (Rust) — macOS, Windows, Linux, iOS, Android
- **Frontend**: React 19 + TypeScript + Vite 8 + urql (GraphQL client)
- **Backend**: Rust + Axum 0.8 (async, tokio-based)
- **Database**: PostgreSQL 17 (JSONB, LISTEN/NOTIFY, pgvector)
- **UI System**: shadcn/ui (cli v4) + Tailwind CSS v4 (dark/light theme)
- **Editor**: ProseMirror (low-level, custom blocks)
- **GraphQL**: async-graphql (server) + urql (client) + GraphQL Subscriptions (real-time)
- **DB access**: sqlx 0.8 (compile-time checked queries)
- **Package manager**: Bun (frontend + scripts), Cargo (Rust workspace)
- **Deployment**: Docker Compose (Axum server + PostgreSQL)
- **License**: GPL v3

## Data Model

Unified block architecture — everything is a block (pages, text, databases, entries, views).
Single `blocks` table with JSONB `properties`. Derived semantic index for cross-database queries.
See `_bmad-output/planning-artifacts/architecture.md` for full details.

### Layering rule (and the one documented exception)

The backend is organized by layer: `api/` → `services/` → `db/`. Business
rules (type checks, validation, permission checks, cross-record
constraints) live in `services/`. The `db/` layer is supposed to be a
thin SQL adapter that knows nothing about block kinds.

**Documented exception — `db::blocks::with_schema_locked`.** This
helper performs a `block_type == BlockType::Collection` check inside
the `db/` layer, after a `SELECT ... FOR UPDATE` row lock. The check
*has* to live there because:

  1. Collection schema mutations need a transactional read-modify-write
     under `FOR UPDATE` to close the lost-update race.
  2. Pulling the type check up to `services/` would require a separate
     read before the transaction, re-introducing a TOCTOU window where
     a concurrent block-type change (or a soft-delete + re-insert as a
     different type — hypothetical, but exactly the sort of thing the
     lock is supposed to prevent) could let a non-collection slip past.
  3. The Story 2.1 review (3 reviewers, unanimous) confirmed: keep the
     check inside the locked transaction; do not refactor.

If you're tempted to "clean up" this exception by hoisting the type
check into `collection_service`, **don't**. Read the rationale in
`back/src/db/blocks.rs::with_schema_locked` first. Any new locked
read-modify-write helpers should follow the same pattern (locked check
co-located with the lock) and document the rationale inline.

**Story 2.4 addendum — explicit-transaction primitives
(`lock_block_in_tx`, `create_block_in_tx`,
`find_first_collection_view_in_tx`).** The `get_or_create_default_view`
race is covered by three small primitives in `db/blocks.rs` that each
take `&mut Transaction<'_, Postgres>` — the caller
(`view_service::get_or_create_default_view`) owns the transaction and
commits once the compose-and-check is done. Same safety guarantees as
`with_schema_locked` (type check is inside the locked tx, TOCTOU window
closed), but no closure wrapper. The closure form
`with_block_locked(pool, id, expected_type, mutate)` was attempted
first and abandoned because binding the mutate closure to
`sqlx::Transaction<'_, Postgres>` required `unsafe { mem::transmute }`
on the tx lifetime. Prefer the explicit-tx primitives for any new
locked read-modify-write that is not a schema mutation.

**Story 2.9 addendum — per-viewType lazy-create primitives
(`find_collection_view_by_view_type_in_tx`,
`get_or_create_collection_view_by_view_type`,
`set_collection_active_view_type`).** Story 2.9 splits the single
`collection-view` per collection into one per (collection × viewType).
The lazy-create flow reuses Story 2.4's locked-tx pattern: the parent
collection's row is `lock_block_in_tx`-locked, then the matching
view block is searched and lazily inserted under the same lock. The
db-layer helpers take a `view_type: &str` (canonical wire string —
`"table"` / `"kanban"` / etc.) so the layer stays kind-agnostic; the
`ViewType` enum to wire-string mapping lives in
`view_service::view_type_wire_str`. **No new `db/` ↔ `services/`
exception introduced** — the only kind-aware check is still in
`lock_block_in_tx`, which already documents the rationale. The
companion REST endpoint `PATCH /api/blocks/{collectionId}/active-view`
strip-then-merges `activeViewType` on the parent collection (mirror
of Story 2.4's `set_view_config` strip rule); preserve every other
key on `properties` or you risk silent data loss on schema/title.

## Security Model

4-tier encryption (Vault/YubiKey → Zero-knowledge/biometrics → Server-encrypted → At-rest).
Zanzibar-style permissions (custom Rust, in-memory graph). Device management (trusted/restricted/guest).
See `docs/security-model.md`, `docs/permission-gaps.md`, `docs/request-flow.md`.

## Project Structure

```
front/          # React frontend (Vite dev server on :3334)
back/           # Rust/Axum backend (server on :3333)
src-tauri/      # Tauri 2.x shell (desktop/mobile app)
shared/         # Shared Rust crate (models, crypto, events)
docs/           # Architecture reference docs (security, permissions, request flow)
_bmad/          # BMad agent configuration & skills
_bmad-output/   # Generated artifacts (PRD, architecture, brainstorming)
```

## Development Commands

All commands run from the project root via `bun run`.

### Dev (launches services)

```bash
bun run dev              # PostgreSQL + backend + frontend (browser on :3334)
bun run dev:tauri        # PostgreSQL + backend + Tauri desktop window
bun run dev:ios          # PostgreSQL + backend + Tauri iOS simulator
bun run dev:android      # PostgreSQL + backend + Tauri Android emulator
bun run dev:back         # Backend only (needs DB running)
bun run dev:front        # Frontend only (needs backend running)
```

### Build (production)

```bash
bun run build            # Build backend (release) + frontend
bun run build:back       # Rust release build only
bun run build:front      # TypeScript check + Vite build only
bun run build:tauri      # Build Tauri desktop app (all platforms)
```

### Test

```bash
bun run test             # All tests (Rust + Frontend)
bun run test:back        # Rust tests only (cargo test)
bun run test:front       # Vitest frontend tests only
```

### Database

```bash
bun run db:start         # Start PostgreSQL (idempotent — safe if already running)
bun run db:stop          # Stop PostgreSQL
bun run db:reset         # Drop volumes + restart (WARNING: deletes all data)
```

### Notes

- `db:start` is idempotent: re-running it when PostgreSQL is already up is a no-op.
- Backend dev uses **bacon** (hot-reload): auto-recompiles and restarts on file changes in `back/src/` and `shared/src/`.
- Run `bacon` interactively for TUI mode (switch between run/test/clippy with keyboard shortcuts).
- Tauri commands (`dev:tauri`, `dev:ios`, `dev:android`) automatically launch Vite via `beforeDevCommand`.
- First Tauri/iOS/Android build is slow (~5-10 min), subsequent builds are incremental.
- Mobile dev requires the backend reachable: simulator uses localhost, physical devices need your LAN IP.
- Backend needs `DATABASE_URL` env var — copy `.env.example` to `.env` on first setup.

## Communication

- All conversations and documents with the user should be in **French**
- Document output (code comments, commit messages, technical docs) in **English**
