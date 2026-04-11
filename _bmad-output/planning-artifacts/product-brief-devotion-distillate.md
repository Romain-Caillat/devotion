---
title: "Product Brief Distillate: Devotion"
type: llm-distillate
source: "product-brief-devotion.md"
created: "2026-04-11"
purpose: "Token-efficient context for downstream PRD creation"
---

# Product Brief Distillate: Devotion

## Rejected Ideas (do not re-propose)

- **Obsidian graph view** — evaluated and rejected as "gadget"; visually interesting but no real usage value for the project
- **Fusion block/database** — considered merging blocks and databases into a single primitive; rejected because the Notion duality (blocks = content, databases = structured collections) is battle-tested
- **Dashboard context-aware dès V1** — context-awareness (heure/lieu/événement) triples complexity; deferred to V2-V3, context delegated entirely to the automation system instead
- **Bidirectional sync with proprietary calendar APIs (Google, iCloud, Outlook) in early milestones** — 10x complexity for marginal value; lecture seule in Phase 2, bidirectional explicitly deferred to Phase 3 (may never be needed)
- **Full offline-first / peer-to-peer replication** — evaluated CouchDB-style complete replication; rejected for selective replication by tag (`always-offline`, `opportunistic-cache`, `online-only`) as more practical
- **Plugin direct calls (plugin-to-plugin)** — explicitly forbidden to avoid coupling; all interaction via event bus or shared databases
- **TipTap / BlockNote / Lexical as editor framework** — rejected opinionated frameworks; chose ProseMirror as low-level engine only, all blocks/UI/interactions are custom Devotion code
- **Separate context detection system for dashboards** — rejected; context handled by the existing automation system (trigger → action: switch active dashboard)
- **Migration/bootstrap strategy in MVP** — acknowledged as important but not included in the product brief scope; deferred to technical planning

## Requirements Hints

### Data Model
- **3 levels of data taxonomy**: Types (essence — data doesn't exist without it), Decorators (technical transformations — changes storage/lifecycle without changing nature), Tags (business rules — constraints that don't change the data itself)
- **Decision rule**: "Remove it — does the data still exist?" → Type. "Data exists but stored/treated differently?" → Decorator. "Data exists unchanged but without this rule?" → Tag
- **Types**: Text, Number, Date, Boolean, Select, Multi-select, Relation, File, API/Embed, Formula, Rollup
- **Decorators**: `zero-knowledge`, `encrypted-server`, `encrypted-rest`, `workflow`, `auto-captured`
- **Tags**: `required`, `indexed`, `shared`, `deprecated`
- **Semantic tags on properties**: `is-deadline`, `is-event`, `is-location`, `is-amount`, `is-person`, `is-file`, `is-status` — used by the query engine for cross-database discovery
- **Replication tags**: `always-offline`, `opportunistic-cache`, `online-only`

### Permissions (Zanzibar)
- Tuple-based: `(object) # (relation) @ (subject)` — e.g., `database:finances#viewer@group:foyer`
- Base relations: `owner`, `editor`, `viewer`, `commenter`
- Granularity down to: database, page, block, property, view, dashboard
- Natural inheritance: database → pages → blocks
- Groups definable: `group:foyer`, `group:famille-elargie`
- Plugins can declare custom relation types in their manifest (e.g., `medical-proxy`)
- Default: creator = owner, nobody else. Sharing via presets ("share with household") or fine-grained overrides
- LLM inherits permissions of the requesting user — never sees data the user can't see

### Encryption (3 tiers)
- **Level 1 — Zero-knowledge**: client-only decryption. Passwords, private journal, critical legal docs. Server and cloud LLM are blind. Per-user key.
- **Level 2 — Server-encrypted with audit**: server + local LLM can read. Health, finances, private data. Access logged.
- **Level 3 — Encrypted at rest**: standard protection against disk theft. IoT, media, household data.
- Each database chooses its level at creation
- Punctual unlock: user can explicitly open a zero-knowledge scope for a single cloud LLM query (3D-Secure analogy), with audit log

### Automation System
- Structure: Trigger → Condition → Action
- Format: declarative, human-readable AND LLM-readable
- Unlimited scope: modify data, send notifications, control IoT, create objects
- User-created workflows: validated by default
- LLM-created workflows: validation required on first use, reusable once validated
- 4 risk levels (auto-calculated from Zanzibar permissions + plugin manifest):
  - Low (read-only) → permanent validation
  - Medium (internal data modification) → permanent validation
  - High (reversible external action: notif, IoT) → validation expires after 3 months
  - Critical/Irreversible (payment, external email, vital system cutoff) → re-validation every execution
- Cascade protection: workflow A triggering unvalidated workflow B → blocked, grouped validation required
- Audit log is a first-class database (queryable, filterable, write-protected)
- Dry-run available for high/critical workflows before first execution
- Revocation from audit log at any time

### Capture Pipeline
- 7 capture modes: passive API sync, voice dictation, photo/scan, email/SMS/WhatsApp forward, mass import, background monitoring, inbound sharing from third parties
- **Event/Source model**: each capture = immutable `Source`; sources aggregated into `Event` (real-world entity)
- Deduplication pipeline: deterministic rules first (same emitter + date + amount within ±7 days), LLM local fallback for ambiguous cases, human validation for low confidence
- Source priority table per property type (e.g., for invoice amount: bank sync > official PDF > photo OCR > voice estimate)
- Semantic relations between distinct entities: `facture:X#paid-by@payment:Y` (not duplicates but linked)
- All sources retained forever (append-only, audit trail)

### Query Engine
- Global inverted index maintained by the core, indexed by: property type × semantic tag × Zanzibar owner/space × decorators
- Updated on every write, queries in milliseconds
- Structured query API (simplified GraphQL inspiration)
- Dual UI: visual builder for simple queries, natural language via LLM for complex ones
- Global views = saved queries, first-class objects (storable, versionable, shareable via Zanzibar)
- Materialization à la carte: real-time for infrequent queries, materialized for heavily-used views (e.g., global calendar)
- Plugins responsible for semantically tagging the properties they create

### Plugin Contract
- Capabilities: database templates, business logic/workflows, API connectors (via core SDK), custom blocks (via contractual interface), custom views, emitted events, consumed events
- Interaction modes: event bus (real-time), shared databases (persistent data), NO direct plugin-to-plugin calls
- Declarative manifest (Android-style): declares provides/consumes/permissions; user validates before activation
- Sandbox: each plugin runs in its own context, communicates via core API, crash isolation
- Conflict resolution: duplicate database creation → install error; multiple event listeners → all receive; broken dependency → alert + cascade deactivation
- Plugins can add new Tags freely, new Decorators via contractual API, new Types require core evolution (rare)

### Offline/Sync
- 3 network zones: LAN (direct server access), WAN (auto-provisioned Tailscale/Wireguard tunnel), Offline (local cache + modification queue)
- Automatic context detection — client adapts behavior without user intervention
- Selective replication by tag: `always-offline` (full replica), `opportunistic-cache` (on-demand), `online-only` (never replicated)
- Offline modifications allowed on replicated data, queued with timestamp, auto-synced on reconnection
- Conflict resolution: CRDT for concurrent modifications (text, lists, counters, sets); versioning fallback with manual resolution for non-CRDT cases (file uploads)
- Dual LLM: main LLM on server (full power, offline-inaccessible), micro-LLM embedded on each client device (OCR, categorization, voice structuring — synced to main on reconnection)
- Offline capture: photos/notes/voice stored locally, micro-LLM does first pass, main LLM refines on reconnection
- Offline security: local data encrypted at rest, biometric/PIN unlock required for sensitive data, `online-only` data never leaves server

### Calendar (CalDAV/CardDAV)
- Phase 1: Devotion as native CalDAV/CardDAV server (RFC 4791, RFC 6352)
- Phase 2: Read-only ingestion plugins for Google Calendar (OAuth2), iCloud Calendar (CalDAV), Outlook/M365 (Graph API)
- Phase 3: Bidirectional sync (deferred, evaluate after Phase 2 usage)
- Timezone handling: store UTC + original TZ, display in client TZ, IANA tzdata for DST
- Recurrence: strict iCalendar RFC 5545, EXDATE for exceptions, occurrence overrides
- Auth: OAuth2 where supported, app-specific passwords for basic-auth clients
- Ingested events become database entries with semantic tags `is-event` / `is-deadline`, appear in global transversal calendar view

### Dashboard
- V1: static composable layout, widget library, per-user configuration, persistence
- V2: multi-page dashboards + context switching via automations (trigger: arrival home → action: show "Home" dashboard on wall display)
- V3 (optional): widgets themselves adapt to context in real-time (deferred, evaluate after V2)
- Widget library V1: text/markdown, database item list (filterable), metrics (sum/avg/min/max), calendar (local or global), object state (sensor/device/property), simple charts (line/bar/pie), embed (iframe), image/media, saved global view
- Extensible via plugin contract (plugins add custom widgets)
- Multi-device: responsive layout adapts to screen size (phone vs tablet vs wall display)
- Each dashboard = first-class Zanzibar-protected object (personal, household, or shared)
- Wall dashboard: hardware-agnostic (any browser), kiosk mode, ambient display mode, household-safe touch targets

### Notification System
- Proactive alerting: push notifications, daily digest, alert escalation for urgent items
- Configurable per domain: morning briefing, real-time push for critical events, weekly financial summary
- Multi-channel: native push, email digest, Telegram/Signal bot, dashboard alerts
- Integrated with automation system: notifications are just another action type in workflows

## Technical Context

### Stack (already decided)
- Desktop shell: Tauri 2.x (Rust)
- Frontend: React 19 + TypeScript + Vite 7 + urql (GraphQL client) + shadcn/ui + Tailwind CSS
- Backend: Rust + Axum (async, tokio-based)
- Database: PostgreSQL 17 (JSONB, LISTEN/NOTIFY, pgvector)
- GraphQL: async-graphql (server) + urql (client) + GraphQL Subscriptions
- DB access: sqlx (compile-time checked)
- Package manager: Bun
- Editor engine: ProseMirror (low-level only, all blocks/UI custom)
- License: GPL v3
- Deployment target: Docker Compose (single `docker compose up`)

### Hardware Requirements
- Minimum: 16-32GB RAM, capable of running 7B-13B parameter quantized LLM model
- Recommended: dedicated GPU (RTX 3060+ or equivalent) for 30B+ models
- Storage: start 100GB, plan 1TB+ long-term
- Micro-LLM on client devices: ~1-3B parameter model, runs on any modern phone/laptop

### Operational Burden Target
- Less than 30 minutes per month of system maintenance
- Automated backups, one-click updates, health monitoring dashboard
- Automated certificate management (Let's Encrypt via Caddy/Traefik)
- Database migrations automatic on version upgrades
- API connector breakage detection with clear error reporting

### Integration Strategy (per domain)
- **Replace** (core Devotion): notes/docs/databases, health notes, material inventory, admin documents, personal projects
- **Connect bidirectional** (open API): calendar (CalDAV), contacts (CardDAV), home automation (Home Assistant), media (Jellyfin)
- **Connect read-only** (limited API): finances/bank (aggregator), photos (Immich/Photoprism), email (IMAP)
- **Connect or Replace** (decision pending): passwords (Vaultwarden)
- **Metadata layer principle**: Devotion stores its own indexed copy of external metadata; if external tool disappears, Devotion retains the trace
- **Connectability classification**: Open (full API) → deep connection; Limited (partial API) → read-only + metadata; Scraping (no API, web only) → avoid unless critical; Closed (no interface) → embed/replace/abandon

## Detailed User Scenarios

### Scenario: Multi-channel invoice capture
1. EDF sends email with PDF invoice → email sync ingests it as Source A
2. Paper invoice arrives in mailbox → user takes photo → photo/scan ingests as Source B
3. Bank detects €125.50 EDF debit → bank sync ingests as Source C (payment)
4. Deduplication rules: Source A and B match (same emitter + same amount + within 7 days) → merged into Event "Facture EDF Avril"
5. Source C is NOT a duplicate but a RELATED entity → relation created: `facture:edf-avril#paid-by@payment:edf-125.50`
6. Event status auto-updates to "Paid" via workflow

### Scenario: Morning routine with context-aware dashboard
1. 07:00 weekday → automation triggers → wall display switches to "Morning" dashboard
2. Dashboard shows: weather forecast, today's calendar (global transversal view), pending invoices count, IoT summary (temperature, security status)
3. User dictates: "rdv dentiste mardi 15 à 14h" → voice capture → LLM structures → creates calendar event with semantic tag `is-event`
4. Event appears immediately in global calendar view and on the dashboard

### Scenario: Offline capture during commute
1. User in metro (no connection) → takes photo of restaurant receipt
2. Micro-LLM on phone: OCR extracts amount (€34.50), date, restaurant name → creates local Source with preliminary categorization
3. Source queued in modification file with timestamp
4. User arrives home → phone connects to LAN → auto-sync
5. Main LLM refines: categorizes as "Restaurant / Loisirs", checks deduplication against recent Sources, creates Event
6. If uncertain about category → notification to user for validation

### Scenario: Shared household access
1. User creates database "Courses" → Zanzibar: `database:courses#editor@group:foyer`
2. Partner adds items via their phone
3. User's private journal → `page:journal#owner@user:rcaillat` only, invisible to partner
4. Guest visits → user shares "IoT controls" dashboard with time-limited `viewer` permission
5. Guest can control lights and temperature but cannot see finances, health, or private data

## Open Questions (not resolved in brainstorming)

- **Database technology choice**: SQL (PostgreSQL?) vs embedded (SQLite?) vs document store — impacts CRDT implementation, query engine design, and deployment simplicity
- **CRDT implementation**: which library/approach for the block editor and databases? Yjs? Automerge? Custom?
- **Zanzibar implementation**: build from scratch in Go, or use an existing solution (OpenFGA, SpiceDB, Keto)?
- **LLM model selection**: which local models for the main server LLM vs the micro-LLM? Ollama as runtime?
- **Plugin SDK specification**: exact API surface, lifecycle hooks, testing framework for plugin developers
- **UI/UX design**: no wireframes or interaction design exists yet; the block editor UX, dashboard composer, and capture validation flows need design work
- **Testing strategy**: unit, integration, e2e — especially critical for the query engine, CRDT sync, and Zanzibar permissions
- **Deployment model**: Docker Compose confirmed, but single container vs multi-container? Sidecar for LLM? Reverse proxy configuration?
- **GPL v3 implications for plugins**: does GPL v3 force all plugins to be GPL? If community plugins are desired, this licensing question must be resolved
- **Onboarding flow**: first-time user experience — what does Devotion look like with zero data? How does the user bootstrap?
