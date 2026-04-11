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
- **Frontend**: React 19 + TypeScript + Vite 7 + urql (GraphQL client)
- **Backend**: Rust + Axum (async, tokio-based)
- **Database**: PostgreSQL 17 (JSONB, LISTEN/NOTIFY, pgvector)
- **UI System**: shadcn/ui + Tailwind CSS (dark/light theme)
- **Editor**: ProseMirror (low-level, custom blocks)
- **GraphQL**: async-graphql (server) + urql (client) + GraphQL Subscriptions (real-time)
- **DB access**: sqlx (compile-time checked queries)
- **Package manager**: Bun (frontend), Cargo (Rust workspace)
- **Deployment**: Docker Compose (Axum server + PostgreSQL)
- **License**: GPL v3

## Data Model

Unified block architecture — everything is a block (pages, text, databases, entries, views).
Single `blocks` table with JSONB `properties`. Derived semantic index for cross-database queries.
See `_bmad-output/planning-artifacts/architecture.md` for full details.

## Security Model

4-tier encryption (Vault/YubiKey → Zero-knowledge/biometrics → Server-encrypted → At-rest).
Zanzibar-style permissions (custom Rust, in-memory graph). Device management (trusted/restricted/guest).
See `docs/security-model.md`, `docs/permission-gaps.md`, `docs/request-flow.md`.

## Project Structure

```
front/          # React frontend (Vite dev server on :5173)
back/           # Rust/Axum backend (server on :3333)
src-tauri/      # Tauri 2.x shell (desktop/mobile app)
shared/         # Shared Rust crate (models, crypto, events)
docs/           # Architecture reference docs (security, permissions, request flow)
_bmad/          # BMad agent configuration & skills
_bmad-output/   # Generated artifacts (PRD, architecture, brainstorming)
```

## Development Commands

```bash
# Run full app (Tauri starts frontend + opens desktop window)
bun tauri dev

# Frontend only
cd front && bun run dev        # Dev server on :5173
cd front && bun run build      # TypeScript check + Vite build
cd front && bun run lint        # ESLint

# Backend only
cd back && cargo run            # Starts Axum on :3333

# Run tests
cd back && cargo test           # Rust backend tests
cd front && bun run test        # Vitest frontend tests

# Docker (production)
docker compose up               # PostgreSQL + Axum server

# Tauri build (production)
bun tauri build
```

## Communication

- All conversations and documents with the user should be in **French**
- Document output (code comments, commit messages, technical docs) in **English**
