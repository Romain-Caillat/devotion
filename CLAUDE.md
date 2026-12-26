# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project Vision

**Devotion** is a self-hosted, AI-native personal life platform: databases and documents with a
Notion-like core, an assistant and plugins around it. Values and strategy: `docs/vision.md`. If it
is complicated, it dies.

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

### Layering rule

Business rules live in `services/`. `db/` is a thin SQL adapter that knows nothing about block
kinds. Exactly **one** exception is sanctioned (`db::blocks::with_schema_locked`): it must not be
"cleaned up". See `docs/platform/server/layering.md`.

**Before touching an area, read its sheets in `docs/platform/`.** Most of these rules fail in
silence when broken.

## Security Model

3 protection levels chosen per field and per file (Ordinary → Secret/biometrics → YubiKey), opened on the device only.
Zanzibar-style permissions (custom Rust, in-memory graph). Device management (trusted/restricted/guest).
See `docs/security-model.md`, `docs/permission-gaps.md`, `docs/request-flow.md`.

## Project Structure

```
front/          # React frontend (Vite dev server on :3334)
back/           # Rust/Axum backend (server on :3333)
src-tauri/      # Tauri 2.x shell (desktop/mobile app)
shared/         # Shared Rust crate (models, crypto, events)
docs/           # Rules, platform sheets, tickets, guides and archive (map: docs/index.md)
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

## Conventions

- **Additive props over forks.** New behaviour on a shared component ships as an optional prop with
  a default that keeps every existing caller byte-identical (`density`, `wallMode`, `readOnly`).
  Forking the component is the wrong answer.
- **Tests earn their place.** A test must fail on a plausible bug in observable behaviour. Never
  assert wiring, field copies, defaults, forwarding, or source text. An existing test that pins
  wording or implementation gets deleted, not re-pinned.
- **Clean cutover.** Migrate every caller; no shims, aliases, or deprecated paths left behind.
- **Item menus and interface text** have their own sheets: `docs/platform/web-app/item-menus.md`,
  `docs/platform/web-app/interface-text.md`. Error codes: `docs/platform/server/error-codes.md`.

## Documentation

Start at `docs/index.md` for the map and the templates.

- `docs/rules/`: what Devotion guarantees. `docs/platform/`: how each piece does it.
- `docs/tickets/`: open work, one page per ticket, named `epic/verb-object`, never numbered.
- `docs/archive/`: finished tickets and the first plans.
- `MEMORY.md`: decision history. Read it only to know why something was decided.

Read the rule and the sheet of the area you touch before coding. A decision made in conversation
becomes a page in the same commit. A ticket holds what is left to do, never what was done.

Before committing a change to the documentation:

```bash
python3 scripts/doc_kit.py index --write
python3 scripts/doc_kit.py check
python3 scripts/doc_kit.py citations --check
```

## Communication

- Conversations with the user are in **French**
- Everything written in the project (docs, tickets, code comments, commit messages) is in **English**
