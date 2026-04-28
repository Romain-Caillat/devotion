---
stepsCompleted: ['step-01-validate-prerequisites', 'step-02-design-epics', 'step-03-create-stories', 'step-04-final-validation']
status: 'complete'
completedAt: '2026-04-11'
inputDocuments:
  - prd.md
  - architecture.md
  - ux-design-specification.md
---

# Devotion - Epic Breakdown

## Overview

This document provides the complete epic and story breakdown for Devotion, decomposing the requirements from the PRD, UX Design, and Architecture into implementable stories.

## Requirements Inventory

### Functional Requirements

- FR1: Users can create, edit, and delete pages containing nested blocks
- FR2: Users can use a comprehensive set of block types (text, headings H1-H3, bullet lists, numbered lists, toggle lists, images, videos, embeds, code, quotes, dividers, tables, callouts)
- FR3: Users can nest blocks inside other blocks (toggle content, page-within-page)
- FR4: Users can drag and reorder blocks within a page
- FR5: Plugins can register custom block types that appear alongside core blocks
- FR6: Users can create databases with custom typed properties (Text, Number, Date, Boolean, Select, Multi-select, Relation, File, API/Embed, Formula, Rollup)
- FR7: Users can assign semantic tags to properties (is-deadline, is-event, is-location, is-amount, is-person, is-status)
- FR8: Users can apply decorators to properties and databases (zero-knowledge, encrypted-server, encrypted-rest, workflow, auto-captured)
- FR9: Users can apply behavioral tags to properties (required, indexed, shared, deprecated)
- FR10: Users can create relations between database entries across different databases
- FR11: Users can view databases through local views: table, kanban, calendar, gallery, timeline
- FR12: Users can filter, sort, and group database entries by any property
- FR13: Each database entry is a page that can contain blocks
- FR14: Users can query across all databases by property type, semantic tag, or free-form query
- FR15: Users can create and save global transversal views as first-class objects
- FR16: Users can view a unified global calendar that aggregates all entries with date-type properties tagged is-deadline or is-event from all databases
- FR17: The system maintains a global inverted index updated on every write for millisecond query response
- FR18: Users can choose between real-time and materialized query execution per saved view
- FR19: Users can capture data via photo/scan with automatic OCR and categorization
- FR20: Users can capture data via voice dictation with automatic structuring
- FR21: The system can passively sync data from external APIs (email, bank, Doctolib, wearables, IoT devices)
- FR22: Users can forward emails, SMS, or WhatsApp messages for automatic ingestion
- FR23: Users can mass-import existing documents for initial bootstrap
- FR24: The system performs event-root deduplication across multiple capture sources for the same real-world event
- FR25: The system assigns confidence scores to automatic categorizations and requests user validation when below threshold
- FR26: User corrections to categorizations are fed back as training signals for future captures
- FR27: Each capture is stored as an immutable Source; Sources are aggregated into Events
- FR28: Users can query the system in natural language about their life data and receive accurate, source-attributed answers
- FR29: The local LLM can cross-reference data across databases to surface patterns and correlations
- FR30: Users can create automation workflows using declarative Trigger-Condition-Action rules
- FR31: The LLM can propose new automation workflows in natural language for user validation
- FR32: The system classifies workflow risk into 4 tiers (low, medium, high, critical) with appropriate validation requirements per tier
- FR33: Users can dry-run high/critical workflows before first execution
- FR34: Users can revoke any workflow validation from the audit log at any time
- FR35: The micro-LLM on client devices can perform OCR, categorization, and voice structuring offline
- FR36: The system enforces Zanzibar-style tuple-based permissions (object#relation@subject) at database, page, block, property, view, and dashboard granularity
- FR37: Users can define permission groups (e.g., group:foyer, group:famille-elargie)
- FR38: Users can share specific entries or databases with time-limited, scope-restricted links that require no account creation
- FR39: Shared links expire automatically and access revocation is logged in the audit trail
- FR40: The system enforces three-tier encryption: zero-knowledge (client-only), server-encrypted (with audit), encrypted at rest
- FR41: Users can temporarily unlock zero-knowledge data for a single cloud LLM query (punctual unlock with audit log)
- FR42: Encryption keys are stored in OS-native secure storage (keychain) and unlockable via biometrics
- FR43: The LLM inherits the requesting user's permissions and never accesses data the user cannot see
- FR44: Users can compose dashboards from a widget library (text/markdown, database item list, metrics, calendar, object state, charts, embed, image/media, saved global view)
- FR45: Users can configure per-user dashboard layouts that persist across sessions
- FR46: Dashboards adapt responsively to screen size (desktop, tablet, mobile, wall display)
- FR47: Wall dashboards support ambient display mode and kiosk mode with household-safe touch targets
- FR48: Plugins can register custom widget types
- FR49: The system can switch active dashboard based on automation triggers (time, location, event)
- FR50: Users can create multiple dashboard pages with independent configurations
- FR51: The system acts as a native CalDAV server (RFC 4791) and CardDAV server (RFC 6352)
- FR52: Users can ingest external calendars read-only (Google Calendar, iCloud, Outlook/M365)
- FR53: Ingested calendar events become database entries with semantic tags and appear in the global transversal calendar
- FR54: The system handles timezone storage (UTC + original TZ), DST transitions, and iCalendar recurrence rules (RFC 5545)
- FR55: The system sends native push notifications for proactive alerts (overdue items, missed appointments, IoT alerts, low-confidence captures)
- FR56: Users can configure notification preferences per domain (daily digest, real-time push, weekly summary)
- FR57: The system supports multi-channel delivery: native push, email digest, Telegram/Signal bot, dashboard alerts
- FR58: Notifications are integrated as action types within the automation workflow system
- FR59: The system detects network context automatically (LAN, WAN, offline) and adapts behavior
- FR60: Users can tag databases with replication policy (always-offline, opportunistic-cache, online-only)
- FR61: Offline modifications are queued and auto-synced on reconnection
- FR62: The system resolves concurrent modifications via CRDT for compatible types, with versioning fallback and manual resolution for non-CRDT cases
- FR63: The system notifies users of sync conflict resolutions
- FR64: The application runs on macOS, Windows, Linux, iOS, and Android via Tauri 2.x, and in any browser via web
- FR65: The application provides persistent system tray/menu bar presence on desktop with quick-access actions
- FR66: The application auto-starts at system boot on desktop
- FR67: The application supports deep links (devotion://) for direct navigation from external sources
- FR68: Users can export any database in open formats (JSON, CSV, iCal, vCard)
- FR69: The system auto-updates via user-initiated click on desktop/mobile; server updates via Docker image pull
- FR70: Plugins declare capabilities via a declarative manifest (provides, consumes, permissions)
- FR71: Users validate plugin permissions before activation
- FR72: Plugins run in sandboxed execution contexts with crash isolation
- FR73: Plugins interact via event bus (real-time) and shared databases (persistent data) — no direct plugin-to-plugin calls
- FR74: Plugins can add new Tags and Decorators; new Types require core evolution
- FR75: The system detects and reports plugin dependency conflicts (duplicate databases, broken dependencies)
- FR76: The audit log is a first-class, write-protected, queryable database recording all access to server-encrypted data, permission changes, workflow executions, and guest access
- FR77: Users can export their complete data at any time in open formats (data portability)
- FR78: The system transmits zero telemetry or data to external servers unless explicitly configured by the user
- FR79: Users can maintain a personal CRM database tracking relationships, interaction history, and contact context
- FR80: Users can keep a private journal with AI-powered retrospective
- FR81: The system generates automated daily briefings (weather, schedule, pending tasks, overdue items) delivered via notification or dashboard
- FR82: Users can create material inventory databases with linked purchase invoices, warranty dates, and maintenance history

Total FRs: 82

### Non-Functional Requirements

- NFR1: Block editor interactions (typing, drag, reorder) complete with < 50ms perceived latency
- NFR2: Cross-database queries via the global inverted index return results in < 500ms for datasets up to 100,000 entries
- NFR3: Local views (table, kanban, calendar) render in < 1 second with up to 10,000 entries
- NFR4: Capture pipeline processes a photo/scan from OCR to indexed entry in < 60 seconds
- NFR5: Dashboard widgets refresh with < 2 seconds latency from data change to display update
- NFR6: LLM natural language queries return responses in < 10 seconds on recommended hardware
- NFR7: Application cold start (Tauri desktop) in < 5 seconds; web SPA initial load in < 3 seconds
- NFR8: All data encrypted at rest (Level 3 minimum); all network traffic encrypted in transit (TLS 1.3)
- NFR9: Zero-knowledge data (Level 1) is never decrypted outside the client device
- NFR10: Server-encrypted data (Level 2) access is logged with timestamp, user, and action in the write-protected audit log
- NFR11: Shared access links use cryptographically secure tokens with enforced expiry; no enumeration possible
- NFR12: Biometric authentication required for sensitive data access on client devices
- NFR13: Zero external telemetry; no network requests to any server not explicitly configured by the user
- NFR14: Punctual unlock for cloud LLM access to zero-knowledge data requires explicit per-query user action and is logged
- NFR15: Zero data loss — all captures are append-only (immutable Sources); database writes are journaled
- NFR16: Automated daily backups with configurable retention policy; backup integrity verified on creation
- NFR17: Offline modifications are queued with conflict-free resolution (CRDT) for compatible types
- NFR18: API connector failures degrade gracefully — cached data remains accessible, clear error reporting
- NFR19: Plugin crashes are isolated — a failing plugin cannot corrupt core data or crash the application
- NFR20: Database migrations are automatic, atomic, and rollback-capable on version upgrades
- NFR21: System operational overhead < 30 minutes per month of manual maintenance
- NFR22: Interface usable by household members aged 12+ without training — simplified views with large touch targets (minimum 44x44px)
- NFR23: Wall dashboard readable at 2-meter distance — minimum font size 16px, high-contrast default theme
- NFR24: Responsive layout adapts to all screen sizes: desktop (1200px+), tablet (768-1200px), mobile (< 768px)
- NFR25: Core interactions achievable in ≤ 3 taps/clicks from any entry point
- NFR26: Support for system-level dark/light mode preference across all platforms
- NFR27: CalDAV/CardDAV server passes RFC 4791 / RFC 6352 compliance tests
- NFR28: iCalendar recurrence handling passes RFC 5545 compliance
- NFR29: External API connectors implement health monitoring with configurable alerting on failure
- NFR30: Data export produces valid, standards-compliant files importable by third-party tools
- NFR31: Plugin API maintains backward compatibility within major versions
- NFR32: System performs within stated targets with 10+ years of accumulated personal data (500,000+ entries, 1TB+)
- NFR33: Global inverted index rebuild completes in < 5 minutes for full re-indexing of 500,000 entries
- NFR34: Materialized views update incrementally, not via full recomputation
- NFR35: Storage footprint for metadata and indexes grows sub-linearly relative to raw data volume

Total NFRs: 35

### Additional Requirements (Architecture)

- AR1: Project initialization — Rust workspace monorepo (back/, front/, shared/, src-tauri/) with Cargo workspace, Bun for frontend
- AR2: PostgreSQL schema — blocks table (unified JSONB), permissions table (with granted_by), devices table, semantic_index table, audit_log table
- AR3: Axum server setup with REST endpoints + GraphQL (async-graphql) + GraphQL Subscriptions (WebSocket)
- AR4: Permission graph — in-memory HashMap rebuilt at startup, incremental updates on permission changes
- AR5: CallerIdentity middleware — token extraction from HTTP headers → unified identity struct
- AR6: Service layer architecture — all business logic and permission checks in services/, never in handlers/resolvers
- AR7: serde rename_all camelCase on all Rust→JSON structs
- AR8: Docker Compose configuration — devotion Axum server + PostgreSQL 17
- AR9: sqlx migrations for schema versioning, run automatically at startup
- AR10: PostgreSQL LISTEN/NOTIFY → async-graphql subscriptions for real-time event pipeline
- AR11: Signed URLs for file access — HMAC signature, 15 min TTL, permission check before generation
- AR12: Permission cascade — granted_by tracking, revoking user cascades to all permissions they granted
- AR13: Shared Rust crate (devotion_shared) — models, crypto, events. No Axum/sqlx dependencies.

Total ARs: 13

### UX Design Requirements

- UX-DR1: shadcn/ui installation + Tailwind config + CSS theme variables (dark/light, neutral palette) + Inter font
- UX-DR2: BlockRenderer component — switch on block.type, separate component per block type, states (default, hover, selected, dragging, editing)
- UX-DR3: BlockHandle component — drag handle on hover (left of block), context menu on click (delete, duplicate, turn into, color)
- UX-DR4: SlashCommandMenu — "/" opens command palette (shadcn Command), filter as you type, block types + system commands
- UX-DR5: FloatingToolbar — inline formatting on text selection (bold, italic, link, code, color)
- UX-DR6: PropertyEditor — popover with type picker, name edit, Advanced expandable for semantic tags/decorators/behavioral tags
- UX-DR7: ViewSwitcher — tabs above database (table/kanban/calendar/gallery/timeline), one click, no reload
- UX-DR8: InlineNewRow — inline row at bottom of table, type directly, Tab between columns, Enter to save
- UX-DR9: DashboardGrid — 12-column CSS Grid, widgets span NxM cells, edit mode (drag handles + resize + grid lines)
- UX-DR10: WidgetFrame — container with header (title, config icon), data source binding
- UX-DR11: QuickAddInput — inline input at bottom of list widgets, Enter to add
- UX-DR12: ShareDialog — 3 modes: "Share with household" (one-click), user+role picker, link generator with expiry
- UX-DR13: StatusBadge — colored badge with icon (paid/overdue/pending/syncing), semantic colors
- UX-DR14: EncryptionIndicator — small icon in header showing encryption tier
- UX-DR15: SyncStatus — online/syncing/offline indicator
- UX-DR16: EmptyState — contextual per screen, single CTA, neutral tone
- UX-DR17: Sidebar — 240px collapsible, page tree with chevrons, Dashboards section above pages, favorites
- UX-DR18: Breadcrumbs — above content, each segment clickable, shows path to current page
- UX-DR19: Toast system — shadcn Toast, success (3s), error (persistent), warning (5s)
- UX-DR20: Skeleton loading — in-place, matching expected content shape
- UX-DR21: Auto-save — debounced 500ms on every change, no save button
- UX-DR22: Mobile bottom nav + FAB capture button (bottom-right)
- UX-DR23: Mobile database card view — table → cards on < 768px (title + 2-3 key properties)
- UX-DR24: Mobile block editor — bottom toolbar above keyboard, + button for block types, long-press for drag/menu
- UX-DR25: Wall display kiosk — no sidebar, clock header, 1.5x text, 66px targets, auto-refresh via subscriptions
- UX-DR26: Keyboard shortcuts — Cmd+K search, Cmd+N capture, Cmd+/ sidebar, / slash, Escape, Cmd+Z/Shift+Z
- UX-DR27: Accessibility — axe-core CI, 2px focus indicators, semantic HTML, ARIA labels, color independence

Total UX-DRs: 27

### FR Coverage Map

| FR | Epic | Description |
|----|------|-------------|
| FR1-4, FR13 | Epic 1 | Pages & Block Editor |
| FR6-12 | Epic 2 | Databases & Views |
| FR44-47, FR50 | Epic 3 | Dashboard & Widgets |
| FR36-40, FR42-43, FR76-78 | Epic 4 | Permissions, Sharing & Audit |
| FR14-18 | Epic 5 | Global Query Engine |
| FR51-54 | Epic 6 | Calendar & Contacts |
| FR19-27 | Epic 7 | Capture Pipeline |
| FR28-35, FR41 | Epic 8 | AI & Automation |
| FR55-58, FR79-82 | Epic 9 | Notifications & Personal Life |
| FR59-69 | Epic 10 | Offline & Platform |
| FR5, FR48, FR70-75 | Epic 11 | Plugins (deferred J6) |

## Epic List

### Epic 1: Pages & Block Editor
Users can create, edit, and organize pages with rich content blocks.
**FRs:** FR1, FR2, FR3, FR4, FR13
**ARs:** AR1-AR9, AR13
**UX-DRs:** UX-DR1-5, UX-DR16-21, UX-DR26-27
**Milestone:** J1

### Epic 2: Structured Databases & Views
Users can create databases with typed properties and view data through table, kanban, calendar, gallery, and timeline views.
**FRs:** FR6, FR7, FR8, FR9, FR10, FR11, FR12
**UX-DRs:** UX-DR6, UX-DR7, UX-DR8
**Milestone:** J1

### Epic 3: Dashboard & Widgets
Users can compose personalized dashboards with widgets showing data from their databases.
**FRs:** FR44, FR45, FR46, FR47, FR50
**UX-DRs:** UX-DR9, UX-DR10, UX-DR11, UX-DR25
**Milestone:** J1 (basic), J7 (multi-page, context-aware)

### Epic 4: Permissions, Sharing & Device Management
Users can control who sees what, share with household or guests, and manage connected devices.
**FRs:** FR36, FR37, FR38, FR39, FR40, FR42, FR43, FR76, FR77, FR78
**ARs:** AR4, AR5, AR11, AR12
**UX-DRs:** UX-DR12, UX-DR13, UX-DR14, UX-DR15
**Milestone:** J1

### Epic 5: Global Query Engine & Transversal Views
Users can search across all databases and create unified views (global calendar, cross-database lists).
**FRs:** FR14, FR15, FR16, FR17, FR18
**ARs:** AR10
**Milestone:** J2

### Epic 6: Calendar & Contacts Server
Users can use Devotion as a CalDAV/CardDAV server and ingest external calendars.
**FRs:** FR51, FR52, FR53, FR54
**Milestone:** J2

### Epic 7: Capture Pipeline
Users can capture data from photos, voice, email, and APIs with automatic categorization and deduplication.
**FRs:** FR19, FR20, FR21, FR22, FR23, FR24, FR25, FR26, FR27
**Milestone:** J3

### Epic 8: AI & Automation
Users can query their data in natural language and create automation workflows with risk-based validation.
**FRs:** FR28, FR29, FR30, FR31, FR32, FR33, FR34, FR35, FR41, FR43
**Milestone:** J4

### Epic 9: Notifications & Proactive Alerting
Users receive proactive notifications and can track personal life data (CRM, journal, inventory, daily briefing).
**FRs:** FR55, FR56, FR57, FR58, FR79, FR80, FR81, FR82
**Milestone:** J7

### Epic 10: Offline, Multi-Device & Platform
Users can work offline, sync across devices, and access from any platform with system integrations.
**FRs:** FR59, FR60, FR61, FR62, FR63, FR64, FR65, FR66, FR67, FR68, FR69
**UX-DRs:** UX-DR22, UX-DR23, UX-DR24
**Milestone:** J5

### Epic 11: Plugin Ecosystem (Deferred J6)
Users can extend Devotion with domain plugins that declare capabilities, run sandboxed, and interact via event bus.
**FRs:** FR5, FR48, FR70, FR71, FR72, FR73, FR74, FR75
**Milestone:** J6


## Epic 1: Pages & Block Editor

Users can create, edit, and organize pages with rich content blocks.

### Story 1.0: Test Infrastructure Setup

As a **developer**,
I want a complete test infrastructure (unit, integration, E2E),
So that every subsequent story is delivered with automated tests.

**Acceptance Criteria:**

**Given** the monorepo is initialized
**When** I run `cd back && cargo test`
**Then** Rust unit and integration tests execute against a test PostgreSQL instance
**And** test database is created/destroyed per test run

**When** I run `cd front && bun run test`
**Then** Vitest runs with React Testing Library, jsdom, and axe-core

**When** I run `bun run test:e2e`
**Then** Playwright launches against a running Devotion instance
**And** tests run at 3 breakpoints: desktop (1280px), tablet (768px), mobile (375px)
**And** screenshots are captured on failure

**When** I push to the repository
**Then** GitHub Actions CI runs all 3 test suites (cargo test, vitest, playwright)
**And** the pipeline fails if any test fails

**Tests Required:**
- Backend: test PostgreSQL setup via testcontainers or sqlx test fixtures
- Frontend: Vitest + React Testing Library + axe-core configured
- E2E: Playwright config with 3 breakpoints
- CI: GitHub Actions workflow running all 3 suites

### Story 1.1: Project Setup & First Page Render

As a **developer**,
I want to initialize the Devotion monorepo with all infrastructure running,
So that I can start building features on a working foundation.

**Acceptance Criteria:**

**Given** a fresh clone of the repository
**When** I run `docker compose up` and `bun tauri dev`
**Then** PostgreSQL starts, Axum server starts on :3333, Vite dev server starts on :5173, and Tauri window opens showing a React app
**And** the blocks table exists in PostgreSQL with the unified JSONB schema
**And** sqlx migrations run automatically at startup
**And** the Axum server exposes `/api/health` returning 200
**And** the React app loads with shadcn/ui configured, Tailwind working, dark/light theme following OS preference, Inter font loaded
**And** the shared crate compiles with models (Block, BlockType) and no Axum/sqlx dependencies

**Tests Required:**
- Backend: Integration `/api/health` returns 200; blocks table exists after migration; Block model serializes to camelCase
- Frontend: App renders without crash; dark/light theme works; root passes axe-core
- E2E: App loads at localhost:5173 without console errors

### Story 1.2: Create and Display a Page

As a **user**,
I want to create a new page and see it in the sidebar,
So that I can start organizing my content.

**Acceptance Criteria:**

**Given** the app is running and the user is authenticated
**When** I click "New Page" in the sidebar
**Then** a new block of type `page` is created in PostgreSQL with empty properties
**And** the sidebar updates to show the new page with title "Untitled"
**And** the content area shows the page with a title field and an empty cursor below
**And** I can type a title and it saves automatically (debounced 500ms)
**And** the page URL updates to reflect the page ID (deep linking)

**Tests Required:**
- Backend: Unit create_page; Integration POST /api/blocks returns 201
- Frontend: Sidebar renders new page; title auto-saves; passes axe-core
- E2E: Click New Page → title "Untitled" → type title → refresh → persists → URL contains ID

### Story 1.3: Text Block Editing with ProseMirror

As a **user**,
I want to write text in a page with basic formatting,
So that I can create rich content.

**Acceptance Criteria:**

**Given** I'm on a page with the cursor in the content area
**When** I type text
**Then** a text block is created with < 50ms latency
**When** I press Enter
**Then** a new text block is created below
**When** I select text and use the floating toolbar
**Then** I can apply bold, italic, code, and link formatting
**And** formatting is stored in the block's properties.rich_text JSONB
**And** changes are auto-saved (debounced 500ms)

**Tests Required:**
- Backend: Unit update_block saves rich_text; Integration PATCH returns updated block
- Frontend: ProseMirror initializes; FloatingToolbar appears on selection; formatting toggles work; passes axe-core
- E2E: Type text → select → Bold → refresh → bold persists

### Story 1.4: Slash Command Menu

As a **user**,
I want to type "/" to access a command menu for creating different block types,
So that I can insert any type of content.

**Acceptance Criteria:**

**Given** I'm editing a page
**When** I type "/"
**Then** a command palette opens showing available block types
**When** I type further (e.g., "/hea")
**Then** the list filters in real-time
**When** I select a block type and press Enter
**Then** the block transforms into the selected type and "/" is removed
**When** I press Escape
**Then** the palette closes without changes

**Tests Required:**
- Frontend: SlashCommandMenu opens on "/"; filter works; selection transforms block; Escape closes; keyboard-navigable
- E2E: Type "/" → "hea" → Enter → H1 block → type title → refresh → persists

### Story 1.5: Multiple Block Types

As a **user**,
I want to use different block types (headings, lists, images, code, quotes, dividers, toggles, callouts),
So that I can create varied content.

**Acceptance Criteria:**

**Given** the slash command menu is working
**Then** each block type renders correctly: Heading (H1-H3), bullet/numbered lists (auto-continue on Enter), toggle (collapsible), code (monospace), quote (left border), divider (horizontal line), callout (colored box with icon)
**And** each block type stores content in appropriate properties JSONB structure

**Tests Required:**
- Backend: BlockType enum covers all types; each type has valid JSONB schema; Integration round-trip preserves properties
- Frontend: BlockRenderer renders correct component per type; lists continue on Enter; toggle expands/collapses; headings use semantic h1/h2/h3
- E2E: Create one of each type via slash command → visual rendering correct → refresh → all persist

### Story 1.6: Block Drag & Drop and Context Menu

As a **user**,
I want to drag blocks to reorder them and access a context menu,
So that I can organize my page content.

**Acceptance Criteria:**

**Given** a page with multiple blocks
**When** I hover over a block
**Then** a drag handle appears to the left
**When** I drag the handle
**Then** the block follows with 0.5 opacity and drop indicator shows
**When** I drop
**Then** sort_order updates in PostgreSQL (fractional indexing)
**When** I click the handle
**Then** context menu opens: Delete, Duplicate, Turn into, Color

**Tests Required:**
- Backend: Unit reorder_block updates sort_order; duplicate_block creates copy; delete_block soft-deletes
- Frontend: BlockHandle appears on hover; context menu opens on click; keyboard-accessible
- E2E: Create 3 blocks → drag B above A → order B,A,C → refresh → persists → Delete → undo → restored

### Story 1.7: Block Nesting

As a **user**,
I want to nest blocks inside other blocks,
So that I can create hierarchical content.

**Acceptance Criteria:**

**Given** a toggle block
**When** I press Enter inside the toggle
**Then** child blocks are created nested via parent_id
**When** I collapse/expand the toggle
**Then** children hide/show
**And** nesting depth is indicated by indentation
**And** page-within-page nesting works via parent_id

**Tests Required:**
- Backend: Unit creating block with parent_id succeeds; blockTree query returns nested structure
- Frontend: ToggleBlock renders children when expanded; hides when collapsed; aria-expanded attribute
- E2E: Create toggle → child content → collapse → hidden → expand → visible → refresh → persists

### Story 1.8: Sidebar Navigation

As a **user**,
I want a sidebar showing my page tree,
So that I can navigate between pages quickly.

**Acceptance Criteria:**

**Given** multiple pages exist
**Then** sidebar shows collapsible page tree with titles and emoji icons
**And** clicking a page loads its content; chevron toggles children; drag reorders/nests pages
**And** sidebar is 240px, collapsible via Cmd+/
**And** breadcrumbs appear above content, each segment clickable

**Tests Required:**
- Backend: Unit root pages query; page tree hierarchy
- Frontend: Sidebar renders tree; click loads page; Cmd+/ toggles; breadcrumbs clickable; nav role + treeitem roles
- E2E: Create parent + child → sidebar shows hierarchy → click child → content loads → breadcrumbs correct → Cmd+/ collapses

### Story 1.9: Keyboard Shortcuts & Undo/Redo

As a **user**,
I want keyboard shortcuts and undo/redo,
So that I can work efficiently.

**Acceptance Criteria:**

**Given** I'm in the editor
**Then** Cmd+Z undoes, Cmd+Shift+Z redoes, Cmd+K opens search, Cmd+N creates page, Escape closes palettes
**And** shortcuts use Cmd (macOS) / Ctrl (Windows/Linux)
**And** shortcuts discoverable in command palette

**Tests Required:**
- Frontend: Each shortcut triggers correct action; command palette shows shortcut hints
- E2E: Type text → Cmd+Z → gone → Cmd+Shift+Z → back → Cmd+K opens palette → Escape closes

### Story 1.10: Empty States & Loading

As a **user**,
I want clear empty states and smooth loading,
So that I always know what's happening.

**Acceptance Criteria:**

**Given** various empty/loading states
**Then** first launch: "Create your first page" CTA; loading: skeleton matching content shape; empty page: title + cursor only; toasts: success 3s, error persistent, warning 5s

**Tests Required:**
- Frontend: EmptyState renders with single CTA; Skeleton matches shape; Toast auto-dismiss/persist; toasts have aria-live
- E2E: Fresh app → empty state → click CTA → page created → empty state gone

### Story 1.11: GraphQL API for Block Operations

As a **frontend developer**,
I want a GraphQL API for queries and REST API for mutations,
So that the frontend can efficiently read and write data.

**Acceptance Criteria:**

**Given** Axum server running
**Then** GraphQL block(id) returns block; blockTree(id, depth) returns nested hierarchy; REST POST/PATCH/DELETE work correctly; camelCase fields; errors as {error: {code, message}}; 404 for missing AND inaccessible blocks

**Tests Required:**
- Backend: Integration tests for all GraphQL queries and REST mutations; 404 for non-existent; camelCase serialization; AppError mapping
- Frontend: urql client configured; queries match schema
- E2E: Covered by other stories

### Story 1.12: Real-Time Updates via GraphQL Subscriptions

As a **user**,
I want changes to appear in real-time across devices,
So that everything stays up to date.

**Acceptance Criteria:**

**Given** Devotion open in two tabs
**When** I modify a block in tab 1
**Then** PostgreSQL NOTIFY emits → Axum receives → GraphQL subscription pushes to tab 2 → UI updates without refetch
**And** only clients with permission receive updates

**Tests Required:**
- Backend: Integration block mutation triggers NOTIFY; subscription receives event; events filtered by permissions
- Frontend: urql subscription connects via WebSocket; cache updates on event
- E2E: Two tabs → edit in tab 1 → tab 2 updates within 2s

## Epic 2: Structured Databases & Views

Users can create databases with typed properties and view data through table, kanban, calendar, gallery, and timeline views.

### Story 2.1: Create a Database with Schema

As a **user**,
I want to create a database and define its properties,
So that I can organize structured data.

**Acceptance Criteria:**

**Given** I create a new database
**Then** a collection block is created with default "Title" property in schema; table view opens with single column and "+ New" row
**When** I add a property via PropertyEditor
**Then** type picker shows all types; property added to schema JSONB; new column appears

**Tests Required:**
- Backend: Unit create_database with default schema; add_property updates schema; Integration round-trip
- Frontend: PropertyEditor renders type picker; adds column; keyboard-navigable
- E2E: Create database → add Amount (Number) + Due Date (Date) → 3 columns → refresh → persists

### Story 2.2: Semantic Tags, Decorators, and Behavioral Tags

As a **user**,
I want to assign semantic tags, decorators, and behavioral tags to properties,
So that the system understands my data for cross-database queries.

**Acceptance Criteria:**

**Given** I'm editing a property
**When** I expand "Advanced"
**Then** I see Semantic Tags, Decorators, Behavioral Tags sections with multi-select chips
**And** tags stored in schema JSONB arrays per property

**Tests Required:**
- Backend: Unit schema validates tag arrays; tags persist correctly
- Frontend: Advanced section collapsed by default; tag selection works; fieldset/legend structure
- E2E: Add is-deadline tag → save → refresh → tag persists

### Story 2.3: Create and Edit Database Entries

As a **user**,
I want to create entries and fill in property values,
So that I can store structured data.

**Acceptance Criteria:**

**Given** a database with properties
**When** I click "+ New"
**Then** inline row appears; appropriate inputs per type; Enter saves
**When** I click entry title
**Then** full page opens with blocks + properties header

**Tests Required:**
- Backend: Unit create_entry validates against schema types; Integration round-trip
- Frontend: InlineNewRow renders correct inputs; full page view works; accessible
- E2E: Create entry inline → fill properties → click title → full page → add block → refresh → persists

### Story 2.4: Table View with Filter, Sort, and Group

As a **user**,
I want to filter, sort, and group entries,
So that I can find and organize data quickly.

**Acceptance Criteria:**

**Given** a database with entries
**Then** Filter popover with type-adapted operators; Sort popover; Group by Select property; all apply in real-time; persist per view

**Tests Required:**
- Backend: Unit filter query builder per operator type; sort; group-by; Integration filtered query < 1s for 10K entries
- Frontend: Filter/Sort/Group popovers work; real-time update; keyboard-navigable
- E2E: Filter Amount > 100 → correct results → sort by Date → correct order → refresh → persists

### Story 2.5: Kanban View

As a **user**,
I want a kanban board grouped by a Select property,
So that I can manage workflows visually.

**Acceptance Criteria:**

**Given** a database with Select property
**When** I switch to Kanban
**Then** cards in columns; drag between columns updates property; "+ New" pre-fills column value

**Tests Required:**
- Backend: Unit PATCH Select value; Integration update persists
- Frontend: KanbanColumn/KanbanCard render; drag-and-drop works; keyboard draggable
- E2E: Kanban → drag card → column changes → refresh → persists

### Story 2.6: Calendar View

As a **user**,
I want a calendar view based on Date properties,
So that I can visualize deadlines and events.

**Acceptance Criteria:**

**Given** a database with Date property
**Then** entries on calendar at date position; click date creates entry (date pre-filled); click entry opens full page; month view default

**Tests Required:**
- Backend: Unit date range query
- Frontend: CalendarGrid renders; events at correct dates; keyboard-navigable
- E2E: Calendar → entries at dates → click empty date → create → appears → click → full page

### Story 2.7: Gallery View

As a **user**,
I want a gallery of cards with images,
So that I can browse visual content.

**Acceptance Criteria:**

**Given** a database
**Then** gallery shows cards (cover image, title, 2-3 properties); responsive grid; click opens full page

**Tests Required:**
- Frontend: GalleryCard renders; responsive grid adapts; alt text on images
- E2E: Gallery → cards visible → resize → grid adapts → click → full page

### Story 2.8: Timeline View

As a **user**,
I want a horizontal timeline,
So that I can see progression over time.

**Acceptance Criteria:**

**Given** a database with dates
**Then** entries as bars on timeline; scale adapts; drag edge updates date; click opens page

**Tests Required:**
- Frontend: TimelineRow renders at correct position; scale adjusts
- E2E: Timeline → bars at dates → click → full page

### Story 2.9: View Switcher and Persistence

As a **user**,
I want instant view switching with persistent settings,
So that each view keeps its own configuration.

**Acceptance Criteria:**

**Given** a database
**Then** ViewSwitcher tabs switch instantly (no reload); each view has independent filter/sort/group; last active view restored on reload

**Tests Required:**
- Backend: Unit view config stored in collection_view properties
- Frontend: ViewSwitcher tabs with ARIA roles; independent state per view
- E2E: Filter on Table → switch to Kanban → back → filter still there → refresh → last view restored

**Performance Notes (added 2026-04-27 — perf review):**
This story restructures the per-view data flow and is the natural place to land three deferred perf items from the 2.4-2.8 reviews:
- (a) **Subscription fan-out N×M.** `BlockChangeEvent` has no `parent_id`/`collection_id`, every page/entry change refetches every open view. Add `parent_id: Option<Uuid>` and `collection_id: Option<Uuid>` to the GraphQL event so each view filters at the source. [back/src/api/graphql/mod.rs::BlockChangeEvent, front/src/lib/api.ts::subscribeBlockChanged]
- (b) **Dual fetch of `getDefaultCollectionView`.** DatabaseView preloads then each view child re-fetches on mount. Centralise the fetch in the dispatch parent (which 2.9 already restructures) and pass the resolved view block down as a prop.
- (c) **`refetchEntries` re-fires un-debounced on every viewConfig keystroke.** Debounce GET fetches (200ms) inside the new dispatch parent so Bug-D's ordering guard isn't followed by a request flood.
Rationale: doing these in 2.9 piggy-backs on the data-flow rewrite already in scope; addressing them later means re-touching the same files. Estimated load reduction on a 3-tab + 1k-entry page: ~70% fewer requests per keystroke.

### Story 2.10: Cross-Database Relations

As a **user**,
I want relation properties linking entries between databases,
So that I can connect related data.

**Acceptance Criteria:**

**Given** two databases
**When** I add a Relation property pointing to another database
**Then** I can search and select entries from the target; relation stored as UUID; displayed as clickable link

**Tests Required:**
- Backend: Unit Relation type stores target collection_id; validates target exists; Integration resolves correctly
- Frontend: Relation search popover; clickable chip; navigates on click; keyboard-accessible
- E2E: Create 2 databases → add relation → select target entry → link works → click → navigates

**Performance Notes (added 2026-04-27 — perf review):**
Cross-DB relations are the first realistic path to NFR3 (< 1s render with 10k entries) — a relation popover searching a 10k-entry collection blows up the current TableView (renders the full DOM). When this story lands:
- **Virtualise TableView rows** with `@tanstack/virtual` (or `react-window` — ~12kB gzip). Window of ~50 visible rows + intersection observer prefetch. Keep keyboard nav (PageUp/PageDown, Home/End) working over virtualised content.
- **Paginate relation popover search** server-side (limit 50, fuzzy match on title or chosen primary property) — never load the whole target collection into the picker.
- Do **not** virtualise Kanban/Gallery/Calendar in this pass; their realistic upper bound (~500 cards visible) doesn't justify the complexity yet. Revisit per-view if QA flags it.

## Epic 3: Dashboard & Widgets

Users can compose personalized dashboards with widgets showing data from their databases.

### Story 3.1: Dashboard Page & Widget Grid

As a **user**,
I want a dashboard with a composable widget grid,
So that I can see all important information at a glance.

**Acceptance Criteria:**

**Given** I navigate to the dashboard
**Then** 12-column responsive grid; home screen by default; mobile: single column; wall: 1.5x gaps; empty state with "Add your first widget" CTA

**Tests Required:**
- Backend: Unit dashboard block stores widget layout
- Frontend: DashboardGrid renders 12-col; responsive adapts; EmptyState with CTA
- E2E: Open app → dashboard home → empty state → resize viewports → layout adapts

**Performance Notes (added 2026-04-27 — perf review):**
The Dashboard is the new entry point (Story 3.7 makes it the home screen) and is the right moment to introduce **route-level code-splitting** — NFR7 (< 3s SPA load) currently relies on dev caching. Concrete plan:
- `React.lazy` + `Suspense` per route in `front/src/main.tsx`: `/` → DashboardPage, `/page/:id` → PlateEditor (the heaviest chunk by far), `/db/:id` → DatabaseView.
- `front/src/features/editor/plate-editor-kit.ts` currently imports all ~30 `@platejs/*` plugins eagerly. Lazy-load the heavy/rare ones — math, table, toc, mention, synced-block, template-button — on first slash-menu open. Keep basic-marks, basic-blocks, list, dnd, autoformat, markdown in the initial bundle.
- Add `contain: layout paint` to the `.widget-frame` and `.editor-container` wrappers (free, supported everywhere; prevents browser-side recalc cascades on dashboards with 10+ widgets).
Measure with `vite-bundle-visualizer` before/after; goal: initial chunk < 250kB gzip.

### Story 3.2: Add and Configure Widgets

As a **user**,
I want to add widgets and configure their data source,
So that I can display what matters.

**Acceptance Criteria:**

**Given** dashboard
**When** "+ Widget" clicked
**Then** picker shows types (List, Metrics, Calendar, Text); configure data source; widget appears 2x2 default; config icon for changes; persists in JSONB

**Tests Required:**
- Backend: Unit widget config in dashboard JSONB
- Frontend: Widget picker; data source selector; WidgetFrame with config; keyboard-navigable
- E2E: Add List widget → select database → widget shows data → config → change source → refresh → persists

### Story 3.3: Widget Types — List, Metrics, Calendar

As a **user**,
I want different widget types,
So that data displays in the right format.

**Acceptance Criteria:**

**Then** List widget: scrollable entries + QuickAddInput; Metrics widget: large centered number (count/sum/avg/min/max); Calendar widget: compact month; Text widget: markdown; all refresh < 2s

**Tests Required:**
- Backend: Unit list/metrics/calendar data queries
- Frontend: Each widget type renders correctly; QuickAddInput works; metrics centered
- E2E: Add each widget type → verify rendering → QuickAddInput adds item

**Performance Notes (added 2026-04-27 — perf review):**
NFR5 caps widget refresh at 2s — easy to miss on a dashboard with 10+ widgets each issuing its own GraphQL query.
- **Batch widget queries** server-side: a single `dashboardData(id)` resolver that fans out to per-widget data fetchers and merges results, instead of N independent round-trips. urql's normalised cache then reuses entries across widgets that share a source collection.
- Memoise widget components with `React.memo` keyed on `(widgetConfig, dataVersion)` — drag/resize in 3.4 will re-render the parent grid often, no reason to re-render every widget body.
- Metrics widget computes count/sum/avg/min/max — push the aggregation **into the SQL query** (not client-side over the entry list). Same data shape, ~100× less wire traffic on a 10k-entry source.

### Story 3.4: Widget Drag, Resize, and Layout Editing

As a **user**,
I want to drag and resize widgets,
So that I can arrange my dashboard exactly how I want.

**Acceptance Criteria:**

**Then** Edit mode: drag handles + resize corners + grid lines; drag repositions; resize snaps to grid (1x1 to 4x4); "Done" saves layout

**Tests Required:**
- Backend: Unit layout JSONB stores position/size per widget
- Frontend: Edit mode toggle; drag/resize work; keyboard alternatives (arrow keys)
- E2E: Edit mode → drag → resize → done → refresh → layout persists

### Story 3.5: Multiple Dashboard Pages

As a **user**,
I want multiple dashboards,
So that I have separate views for different contexts.

**Acceptance Criteria:**

**Then** "+ Dashboard" creates new; sidebar Dashboards section lists all; each has independent layout; titles editable

**Tests Required:**
- Backend: Unit independent dashboard blocks
- Frontend: Sidebar dashboards section; switch loads correct layout; title editable
- E2E: Create 2 dashboards with different widgets → switch → each has own layout → rename → persists

### Story 3.6: Wall Display Mode

As a **household member**,
I want the wall display in ambient mode,
So that everyone can glance at information.

**Acceptance Criteria:**

**Then** Kiosk mode: no sidebar/chrome; clock header; 1.5x text; 66px targets; auto-refresh via subscriptions; device token auto-auth; basic tap interactions (toggle, open detail)

**Tests Required:**
- Backend: Unit restricted device limits to allowed dashboards
- Frontend: Kiosk mode renders; large text; large targets; clock header
- E2E: Tablet viewport + device token → no sidebar → clock → large text → data updates in real-time

### Story 3.7: Dashboard as Home Screen

As a **user**,
I want the dashboard as the first screen always reachable in one click,
So that I start with my overview.

**Acceptance Criteria:**

**Then** App opens to dashboard; sidebar home icon at top; mobile bottom nav Dashboard first tab; always ≤ 1 tap away

**Tests Required:**
- Frontend: App opens to dashboard route; sidebar home icon; mobile Dashboard first tab
- E2E: Open app → dashboard → navigate away → click home → dashboard

## Epic 4: Permissions, Sharing & Device Management

Users can control who sees what, share with household or guests, and manage connected devices.

### Story 4.1: User Authentication & Token Management

As a **user**,
I want to log in and stay authenticated,
So that my data is protected without daily re-authentication.

**Acceptance Criteria:**

**Then** Login returns refresh_token (keychain/cookie) + access_token (15 min); silent refresh; revoked token → login page; CallerIdentity middleware extracts identity

**Tests Required:**
- Backend: Unit login/refresh/revoke; CallerIdentity extraction; Integration token lifecycle
- Frontend: LoginForm; transparent refresh; accessible error messages
- E2E: Login → dashboard → wait for expiry → action works (refreshed) → logout → login page

### Story 4.2: Permission Graph & Inheritance

As a **system**,
I want an in-memory Zanzibar permission graph,
So that permission checks are instant.

**Acceptance Criteria:**

**Then** Graph built at startup from permissions + blocks tables; can_access walks parent chain; relation hierarchy owner>admin>editor>commenter>viewer; group resolution; incremental updates

**Tests Required:**
- Backend: Unit direct match; inherited match; no match → false; hierarchy; group resolution; incremental update
- E2E: Tested indirectly via permission-dependent stories

### Story 4.3: Permission Sharing — Grant & Cascade Revocation

As a **user**,
I want to share and revoke access cleanly,
So that I control who sees what.

**Acceptance Criteria:**

**Then** ShareDialog 3 modes; can only grant ≤ own role; granted_by tracked; revoke cascades (recursive)

**Tests Required:**
- Backend: Unit grant/revoke/cascade; rejects higher-than-own role; Integration cascade
- Frontend: ShareDialog renders 3 modes; role picker limited; current access list with revoke
- E2E: Share with household → other user sees → revoke → gone (cascade)

### Story 4.4: Guest Access via Shared Links

As a **user**,
I want time-limited sharing links,
So that external guests can view data without an account.

**Acceptance Criteria:**

**Then** Signed URL with scope + expiry; guest views read-only scoped content; navigation outside scope → 404; expired → 401; audit logged

**Tests Required:**
- Backend: Unit generate/validate share token; expired rejected; scope enforced; audit entry
- Frontend: Link generator with expiry picker; guest view read-only; copy button
- E2E: Generate link → open incognito → page visible → navigate parent → 404 → wait expiry → 401

### Story 4.5: Device Registration & Management

As an **admin**,
I want to register and manage devices,
So that each device only sees what it's allowed to.

**Acceptance Criteria:**

**Then** Add Trusted (QR pairing) or Restricted (config form with allowed_databases/dashboards/actions); device list with name/type/last_seen; revoke invalidates instantly

**Tests Required:**
- Backend: Unit register trusted/restricted; revoke invalidates; CallerIdentity from device token
- Frontend: DevicePairingFlow; device list; revoke with confirmation
- E2E: Register restricted device → authenticate → allowed DB visible → non-allowed → 404 → revoke → 401

### Story 4.6: Restricted Device Permission Enforcement

As a **system**,
I want restricted devices limited to their allowlist,
So that compromised displays can't access private data.

**Acceptance Criteria:**

**Then** Allowed DB → data returned; non-allowed → 404; forbidden action → 403 READONLY_DEVICE; admin endpoints → 404; effective access = User ∩ Device ∩ Encryption

**Tests Required:**
- Backend: Unit check_device_access; check_device_action; admin endpoint blocked
- E2E: Covered in Story 4.5

### Story 4.7: Encryption Tier Enforcement

As a **user**,
I want each database to have an encryption tier,
So that sensitive data is protected at the right level.

**Acceptance Criteria:**

**Then** Tier set at creation; children inherit; Tier 3 normal; Tier 2 audited with lock icon; Tier 1 meta clear/content encrypted client-side, biometric to view; restricted devices no ZK content

**Tests Required:**
- Backend: Unit encryption_tier stored; Tier 2 creates audit entry; Tier 1 content stored as blob; restricted device → null content
- Frontend: EncryptionIndicator per tier; Tier 1 client-side decrypt after biometric; tier picker during creation
- E2E: Create Tier 2 → access → audit entry exists → Create Tier 1 → API returns encrypted blob → client decrypts

### Story 4.8: Audit Log

As an **admin**,
I want a write-protected audit log,
So that I can verify who accessed what.

**Acceptance Criteria:**

**Then** First-class queryable database; records Tier 2 access, permission changes, device events, guest access; immutable (no update/delete); filterable; admin-only visible

**Tests Required:**
- Backend: Unit log creates immutable entry; update/delete rejected; non-admin → 404; Integration audited action → entry present
- Frontend: AuditLog filterable table; admin section only
- E2E: Audited action → audit log shows entry → filter works → try delete via API → error

### Story 4.9: Signed URLs for File Access

As a **user**,
I want files accessible only through signed URLs,
So that files can't be accessed by guessing.

**Acceptance Criteria:**

**Then** Backend generates HMAC-signed URL (15 min TTL) after permission check; expired → 401; tampered → 401; per-request

**Tests Required:**
- Backend: Unit generate/validate signed URL; expired rejected; tampered rejected; permission check before generation
- Frontend: Images use signed URLs; file downloads use signed URLs
- E2E: Image displays → copy URL → wait expiry → paste → 401

### Story 4.10: Information Disclosure Protection

As a **system**,
I want to never reveal existence of inaccessible objects,
So that attackers can't enumerate data.

**Acceptance Criteria:**

**Then** Inaccessible = 404 (not 403); search excludes; autocomplete excludes; relations omitted; widgets show "No items"; counts only include accessible

**Tests Required:**
- Backend: Unit NotFound for inaccessible; filtered lists; filtered counts; omitted relations
- Frontend: Search results filtered; widgets handle empty gracefully
- E2E: User A creates private DB → User B searches → no results → URL direct → 404

## Epic 5: Global Query Engine & Transversal Views

Users can search across all databases and create unified views.

### Story 5.1: Derived Semantic Index

As a **system**,
I want a semantic index maintained on every write,
So that cross-database queries are fast.

**Acceptance Criteria:**

**Then** semantic_index updated in same transaction as block write; correct rows per semantic tag; deleted on block delete; < 500ms for 100K entries

**Tests Required:**
- Backend: Unit index creates/removes rows; matches schema tags; includes owner_id; Integration 100K query performance
- E2E: Tested via global view stories

### Story 5.2: Index Rebuild

As an **admin**,
I want to rebuild the index from scratch,
So that it recovers from corruption.

**Acceptance Criteria:**

**Then** Admin triggers rebuild → table dropped + recreated from all blocks; < 5 min for 500K; graceful degradation during rebuild

**Tests Required:**
- Backend: Unit rebuild produces identical index; Integration rebuild 10K entries
- Frontend: Admin rebuild button with progress
- E2E: Rebuild → queries return correct results

### Story 5.3: Cross-Database Queries via GraphQL

As a **user**,
I want to query across all databases by semantic tag,
So that I find data regardless of which database it's in.

**Acceptance Criteria:**

**Then** semanticQuery(tag, filter) returns entries from all accessible databases; filtered by permissions; < 500ms; operators: before/after/gt/lt/eq/contains

**Tests Required:**
- Backend: Unit query builder; permission filtering; operators; Integration cross-3-DB query
- E2E: 3 databases with is-deadline → query → results from all 3 → restricted user → only permitted

### Story 5.4: Global Calendar View

As a **user**,
I want a unified calendar from all databases — the killer feature.

**Acceptance Criteria:**

**Then** Aggregates all is-deadline + is-event across all accessible databases; color per source; click entry → source page; click empty date → choose database; real-time updates; permission filtered

**Tests Required:**
- Backend: Unit global calendar query; grouped by date; subscription on date-tagged changes
- Frontend: GlobalCalendarView renders multi-source; colored by database; keyboard-navigable
- E2E: 2 databases with dates → global calendar shows both → add entry → updates real-time

### Story 5.5: Saved Global Views

As a **user**,
I want to save cross-database queries as reusable views.

**Acceptance Criteria:**

**Then** "Save as View" creates saved_view block; stores query definition; appears in sidebar Views section; real-time vs materialized toggle; materialized updates incrementally

**Tests Required:**
- Backend: Unit saved_view stores query; materialized cache updates incrementally; Integration save → open → results match
- Frontend: Save button; sidebar Views section; execution mode toggle
- E2E: Execute query → save → sidebar → reopen → results match → add entry → view updates

## Epic 6: Calendar & Contacts Server

### Story 6.1: CalDAV Server

As a **user**, I want Devotion as a CalDAV server. App-specific credentials; databases with is-event/is-deadline served as VEVENT; timezone UTC + original TZ; RFC 4791 compliant.

**Tests Required:**
- Backend: Unit VEVENT generation; timezone conversion; Integration RFC 4791 compliance suite

### Story 6.2: CardDAV Server

As a **user**, I want Devotion as a CardDAV server. Databases with is-person served as vCard; RFC 6352 compliant.

**Tests Required:**
- Backend: Unit vCard generation; Integration RFC 6352 compliance suite

### Story 6.3: External Calendar Ingestion

As a **user**, I want to ingest external calendars read-only. Periodic fetch; entries become database entries with is-event; RFC 5545 recurrence; read-only badge.

**Tests Required:**
- Backend: Unit iCal parsing; recurrence handling; Integration mock feed → entries created
- Frontend: Calendar source config form; external badge
- E2E: Add mock calendar → ingestion → events in global calendar → read-only

## Epic 7: Capture Pipeline

### Story 7.1: Photo Capture with OCR

As a **user**, I want to photo a document for auto-processing. Camera/file picker → upload → OCR → categorize → pre-fill → validation screen → confirm in < 60s. Immutable Source record.

**Tests Required:**
- Backend: Unit OCR extraction; categorization; Source creation; Integration full pipeline
- Frontend: CaptureCamera; CaptureValidation with edit; one-tap confirm
- E2E: Upload invoice image → validation screen → correct values → confirm → entry created

### Story 7.2: Voice Capture

As a **user**, I want to dictate for auto-structuring. Transcription → structured data → pre-filled → confirm.

**Tests Required:**
- Backend: Unit transcription; structuring; Integration audio → entry
- Frontend: CaptureVoice recording indicator; real-time transcription

### Story 7.3: Confidence Scoring & User Validation

As a **user**, I want the system to ask when unsure. High confidence → auto-create; low → notification with confirm/recategorize/dismiss; corrections as training signals; immutable Sources.

**Tests Required:**
- Backend: Unit confidence evaluation; auto vs notification; training signal storage; Source immutability
- Frontend: Confidence indicator; recategorize flow
- E2E: Ambiguous document → notification → recategorize → correct → similar doc → higher confidence

### Story 7.4: Event-Root Deduplication

As a **system**, I want to deduplicate captures for the same event. Deterministic rules (emitter + amount + date range); high confidence auto-merge; low → user confirm; source priority per property; related entities as relations not duplicates.

**Tests Required:**
- Backend: Unit match detection; auto-merge; priority resolution; relations vs duplicates
- Frontend: Merge confirmation dialog
- E2E: Capture same invoice twice → single event with 2 sources

### Story 7.5: Email Forward & Mass Import

As a **user**, I want email forwarding and mass import. Email → extract subject/body/attachments → pipeline; mass import with progress; failures don't block.

**Tests Required:**
- Backend: Unit email processing; mass import per-file status; failures isolated
- Frontend: Mass import drag-and-drop; progress bar; error reporting
- E2E: Upload 3 files → 3 entries → 1 corrupted + 2 valid → 2 succeed, 1 error

## Epic 8: AI & Automation

### Story 8.1: Local LLM Integration

As a **user**, I want a local LLM for questions about my data. Source-attributed answers < 10s; inherits user permissions; Tier 1 meta only.

**Tests Required:**
- Backend: Unit context filtered by permissions; Tier 1 meta only; source attribution
- Frontend: LLMQueryBar; response with citations
- E2E: Ask about overdue invoices → response with links → click → navigates

**Performance Notes (added 2026-04-27 — perf review):**
NFR6 caps LLM responses at 10s. Local LLM on consumer hardware will brush this ceiling.
- **Stream the answer over SSE (or GraphQL subscription).** First token under 1s is perceived as instant even when the full response takes 8s. The current async-graphql stack already supports subscriptions, reuse the WS channel.
- **Pre-build the context window** from the semantic index (Story 5.1) rather than scanning the block graph at query time. Cache the last N retrieved chunks per session — follow-up "and what about X?" queries reuse them.
- LLMQueryBar should show partial citations as they're received, not wait for the full answer to render the source list.

### Story 8.2: Cross-Database Correlation

As a **user**, I want LLM to cross-reference data for insights. Uses semantic index; multi-database answers; permission filtered.

**Tests Required:**
- Backend: Unit semantic_index for context retrieval; multi-DB results
- E2E: Related entries across 3 DBs → ask correlation → response references all 3

### Story 8.3: Automation Workflows

As a **user**, I want Trigger→Condition→Action workflows. Declarative format; user-created = trusted; execution logged.

**Tests Required:**
- Backend: Unit create/evaluate/execute workflow; audit log entry
- Frontend: WorkflowEditor builder
- E2E: Create "overdue → notification" workflow → trigger → notification appears

### Story 8.4: Risk-Based Workflow Validation

As a **user**, I want risk classification with appropriate validation. Low/Medium permanent; High expires 3 months; Critical per-execution; dry-run; revoke.

**Tests Required:**
- Backend: Unit risk classification; expiry per tier; dry-run; revoke
- Frontend: Risk badge; dry-run button; revoke in audit log
- E2E: Low-risk validates once → Critical re-validates each time → revoke stops workflow

### Story 8.5: LLM-Proposed Workflows & Punctual Unlock

As a **user**, I want LLM workflow suggestions and temporary cloud LLM access to ZK data. Proposed workflows need validation; punctual unlock with explicit confirmation + audit.

**Tests Required:**
- Backend: Unit proposed workflow pending status; punctual unlock audit entry
- Frontend: Proposal preview; punctual unlock warning dialog
- E2E: Ask LLM to create workflow → proposal → accept → active → punctual unlock → warning → confirm → audit logged

## Epic 9: Notifications & Proactive Alerting

### Story 9.1: Push Notifications

Native push to trusted devices; deep link; filtered by device permissions.

**Tests Required:**
- Backend: Unit notification generation with deep link; device permission filter
- E2E: Trigger overdue → notification with correct link

### Story 9.2: Notification Preferences

Per-database preference (push/digest/weekly/none); quiet hours; per user.

**Tests Required:**
- Backend: Unit preferences; quiet hours filter; batching
- Frontend: Preferences form; quiet hours picker
- E2E: Set digest → trigger → no immediate push → digest includes item

### Story 9.3: Multi-Channel Delivery

Push + email + Telegram + dashboard widget; configured per user.

**Tests Required:**
- Backend: Unit dispatch to all channels; email format; Telegram API
- Frontend: Channel config; dashboard notification widget
- E2E: Configure email → trigger → email sent → dashboard widget shows notification

### Story 9.4: Daily Briefing

Automated morning briefing (calendar + pending + overdue); multi-channel delivery; dashboard widget.

**Tests Required:**
- Backend: Unit briefing generation from semantic index
- Frontend: Briefing widget; settings
- E2E: Enable briefing → trigger → widget shows today's summary

### Story 9.5: Personal Life Database Templates

CRM (is-person), Journal (Tier 1 default), Inventory (is-deadline, is-amount, relation to invoices). Standard databases with pre-configured schemas.

**Tests Required:**
- Backend: Unit templates create correct schemas with tags; journal defaults Tier 1
- Frontend: Template picker during creation
- E2E: Create from each template → properties match → entries work normally

## Epic 10: Offline, Multi-Device & Platform

### Story 10.1: Offline Detection & Queue

Offline banner; cached data viewable; changes queued locally; sync on reconnection; pending count badge.

**Tests Required:**
- Backend: Unit /api/sync/push applies batch changes
- Frontend: Offline banner; local queue; pending badge; auto-sync
- E2E: Go offline → 3 changes → badge → go online → synced → persists

**Performance Notes (added 2026-04-27 — perf review):**
- **Persist the Yjs Doc to IndexedDB** (`y-indexeddb` provider, paired with the existing `y-websocket`). Reload-while-offline → instant local hydrate, no WebSocket wait. The CollabKit already isolates the provider config (`buildProviderConfig` in `front/src/features/editor/CollabKit.tsx`), so adding a second provider is one line.
- **Sync queue as a Y.Map** rather than a parallel JSON queue: re-uses the same CRDT merge semantics, eliminates a second source of truth.
- Pending-count badge reads from the queue length — keep it derived (selector), don't store it.

### Story 10.2: CRDT Conflict Resolution

CRDT merge (text: character-level via yrs; lists: add wins; properties: last-write-wins); non-CRDT: versioning fallback; conflict notification; zero data loss.

**Tests Required:**
- Backend: Unit CRDT merge per type; non-CRDT versioning; notification creation
- Frontend: Conflict resolution dialog for non-CRDT types
- E2E: Concurrent edits → sync → merged correctly → notification shown

### Story 10.3: Selective Replication

always-offline (full replica), opportunistic-cache (visited only), online-only (never cached); local cache encrypted.

**Tests Required:**
- Backend: Unit sync pull per replication tag
- Frontend: Replication policy picker; "Last synced" indicator
- E2E: Set always-offline → offline → available; set online-only → offline → unavailable

### Story 10.4: Platform System Integrations

Auto-start; tray icon (Open, Capture, Sync, Quit); deep links (devotion://); cross-platform.

**Tests Required:**
- Frontend: Deep link parser; tray menu items
- E2E: System integrations tested manually

### Story 10.5: Mobile Responsive Layout

Bottom nav; FAB capture; card views on mobile; bottom editor toolbar; long-press for drag; bottom drawers; 44px targets.

**Tests Required:**
- Frontend: Bottom nav at < 768px; FAB; card view; bottom toolbar; drawers; 44px targets
- E2E (375px): Bottom nav → no sidebar → FAB → card view → bottom toolbar → long-press menu

### Story 10.6: Data Export

Export as JSON/CSV/iCal/vCard; owner-only; audit logged; Tier 1 warning (content decrypted for export); standards-compliant files.

**Tests Required:**
- Backend: Unit export per format; permission check (owner only); audit entry; valid output
- Frontend: Export dialog; format picker; Tier 1 warning
- E2E: Export CSV as owner → valid file → try as editor → not available
