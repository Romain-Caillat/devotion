# Devotion

Self-hosted, AI-native personal life platform: your pages, databases and records in one place, on your own server.

Devotion replaces scattered apps with one hub for every part of your life: finances, admin papers, home, health, media and projects. Everything is a block, stored in PostgreSQL, so pages, databases and entries can link to each other and be queried together.

## Features

### Pages
- Rich-text editor with slash menu, drag and drop, nested blocks, tables, columns, toggles, media and files
- Live editing across tabs and devices, with no lost keystrokes when offline
- Page history with preview and restore, favorites, recents and trash

### Databases
- Typed columns, relations between databases, formulas and rollups
- Table, kanban, calendar, gallery and timeline views, each with its own filters, sorts and groups
- Databases embedded inside pages

### Across everything
- One query over all databases, saved as a view in the sidebar
- Global calendar with every date from every database, plus external ICS calendars
- Dashboards with list, metric, calendar and text widgets, and a wall display mode

### AI and agents
- Ask questions about your data, with your own model provider and a spending cap
- MCP server: external AI agents (Claude and others) read and write with your rights, only on what you share with them
- Every agent action is visible and reviewable before it changes existing data

### Access and security
- Passkeys, household members, sharing with people or time-limited guest links
- Permission graph: what you cannot see does not exist anywhere (search, links, widgets)
- Trusted and restricted devices (e.g. a wall screen limited to chosen dashboards)
- Signed file URLs, rate-limited sign-in, tamper-proof audit log

### Your data
- Encrypted automatic backups with verified restore
- Export to open formats (Markdown, CSV, original files), import from Markdown and CSV
- Interface in English and French
- Desktop and mobile apps (Tauri)

### In progress
CalDAV/CardDAV server, mail sync, document capture by photo, per-field encryption.

## Stack

Rust (Axum, async-graphql, sqlx) · PostgreSQL 17 · React 19 + TypeScript (Vite, urql, Tailwind, shadcn/ui) · Tauri 2

## Getting started

Requirements: Rust, Bun, Docker.

```bash
cp .env.example .env
bun install && (cd front && bun install)
bun run dev        # PostgreSQL + backend (:3333) + frontend (:3334)
```

## Commands

| Command | Description |
|---------|-------------|
| `bun run dev` | Run the full stack in the browser |
| `bun run dev:tauri` | Run the desktop app |
| `bun run build` | Production build (backend + frontend) |
| `bun run test` | Run all tests |
| `bun run db:reset` | Reset the dev database (deletes data) |

## Deployment

`docker compose up -d` runs the server, the web frontend and PostgreSQL.

## License

[GPL v3](LICENSE)
