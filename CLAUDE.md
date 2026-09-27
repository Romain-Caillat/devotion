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
See `archive/bmad/planning-artifacts/architecture.md` for full details.

### Layering rule

Business rules live in `services/`. `db/` is a thin SQL adapter that
knows nothing about block kinds. There is exactly **one** sanctioned
exception (`db::blocks::with_schema_locked`) — it is documented, it is
load-bearing, and it must not be "cleaned up".

**Read `MEMORY.md` before touching the backend, the permission layer,
or the editor.** It holds the durable decisions, the load-bearing
invariants (single write source, strip-then-merge, 404-on-deny,
token hashing), and the traps that already cost a day. Per-story
implementation narration was retired: it now lives in
`archive/tickets/<epic>.md`, with the full historical artifacts in
`archive/bmad/`.

## Security Model

3 protection levels chosen per field and per file (Ordinary → Secret/biometrics → YubiKey), decided, not implemented.
Zanzibar-style permissions (custom Rust, in-memory graph). Device management (trusted/restricted/guest).
See `docs/security-model.md`, `docs/permission-gaps.md`, `docs/request-flow.md`.

## Project Structure

```
front/          # React frontend (Vite dev server on :3334)
back/           # Rust/Axum backend (server on :3333)
src-tauri/      # Tauri 2.x shell (desktop/mobile app)
shared/         # Shared Rust crate (models, crypto, events)
docs/           # Architecture reference docs (security, permissions, request flow)
archive/        # Retired BMad artifacts + completed tickets per epic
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
bun run test:back        # Rust tests only (cargo test against devotion_test)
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
- Tests never touch the dev database. They read `TEST_DATABASE_URL` only (default in
  `test:back`: `devotion_test` on the same server), create it on first use and apply
  migrations. A bare `cargo test` without `TEST_DATABASE_URL` skips the DB-backed tests.

## Tickets and memory

- `TICKETS.md` — active backlog. Named epics, named tickets
  (`epic/verb-object`), never numbered.
- `MEMORY.md` — durable decisions, invariants, traps. Read it first.
- `archive/tickets/<epic>.md` — what shipped, one line per ticket.
- `archive/bmad/` — the retired BMad export (PRD, epics, architecture,
  per-story artifacts). Historical reference only.

## Communication

- All conversations and documents with the user should be in **French**
- Document output (code comments, commit messages, technical docs) in **English**
