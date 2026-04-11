---
stepsCompleted:
  - step-01-document-discovery
  - step-02-prd-analysis
  - step-03-epic-coverage-validation
  - step-04-ux-alignment
  - step-05-epic-quality-review
  - step-06-final-assessment
filesIncluded:
  prd: prd.md
  architecture: architecture.md
  epics: epics.md
  ux: ux-design-specification.md
---

# Implementation Readiness Assessment Report

**Date:** 2026-04-11
**Project:** Devotion

## 1. Document Inventory

### PRD
- `prd.md` (44 KB, modified 2026-04-11 13:25)

### Architecture
- `architecture.md` (36 KB, modified 2026-04-11 13:26)

### Epics & Stories
- `epics.md` (61 KB, modified 2026-04-11 14:55)

### UX Design
- `ux-design-specification.md` (30 KB, modified 2026-04-11 14:04)

### Supporting Documents
- `product-brief-devotion.md` (12 KB) — Original product brief
- `product-brief-devotion-distillate.md` (16 KB) — Distilled product brief

### Discovery Notes
- No duplicates found
- No missing required documents
- All 4 document types present (PRD, Architecture, Epics, UX)

## 2. PRD Analysis

### Functional Requirements (82 total)

**Content Authoring & Block Editor (5 FRs)**
- FR1: Users can create, edit, and delete pages containing nested blocks
- FR2: Users can use a comprehensive set of block types (text, headings H1-H3, bullet lists, numbered lists, toggle lists, images, videos, embeds, code, quotes, dividers, tables, callouts)
- FR3: Users can nest blocks inside other blocks (toggle content, page-within-page)
- FR4: Users can drag and reorder blocks within a page
- FR5: Plugins can register custom block types that appear alongside core blocks

**Database & Structured Data (8 FRs)**
- FR6: Users can create databases with custom typed properties (Text, Number, Date, Boolean, Select, Multi-select, Relation, File, API/Embed, Formula, Rollup)
- FR7: Users can assign semantic tags to properties (is-deadline, is-event, is-location, is-amount, is-person, is-status)
- FR8: Users can apply decorators to properties and databases (zero-knowledge, encrypted-server, encrypted-rest, workflow, auto-captured)
- FR9: Users can apply behavioral tags to properties (required, indexed, shared, deprecated)
- FR10: Users can create relations between database entries across different databases
- FR11: Users can view databases through local views: table, kanban, calendar, gallery, timeline
- FR12: Users can filter, sort, and group database entries by any property
- FR13: Each database entry is a page that can contain blocks

**Global Query Engine & Transversal Views (5 FRs)**
- FR14: Users can query across all databases by property type, semantic tag, or free-form query
- FR15: Users can create and save global transversal views as first-class objects
- FR16: Users can view a unified global calendar that aggregates all entries with date-type properties tagged is-deadline or is-event from all databases
- FR17: The system maintains a global inverted index updated on every write for millisecond query response
- FR18: Users can choose between real-time and materialized query execution per saved view

**Capture Pipeline (9 FRs)**
- FR19: Users can capture data via photo/scan with automatic OCR and categorization
- FR20: Users can capture data via voice dictation with automatic structuring
- FR21: The system can passively sync data from external APIs (email, bank, Doctolib, wearables, IoT devices)
- FR22: Users can forward emails, SMS, or WhatsApp messages for automatic ingestion
- FR23: Users can mass-import existing documents for initial bootstrap
- FR24: The system performs event-root deduplication across multiple capture sources for the same real-world event
- FR25: The system assigns confidence scores to automatic categorizations and requests user validation when below threshold
- FR26: User corrections to categorizations are fed back as training signals for future captures
- FR27: Each capture is stored as an immutable Source; Sources are aggregated into Events

**AI & Automation (8 FRs)**
- FR28: Users can query the system in natural language about their life data and receive accurate, source-attributed answers
- FR29: The local LLM can cross-reference data across databases to surface patterns and correlations
- FR30: Users can create automation workflows using declarative Trigger → Condition → Action rules
- FR31: The LLM can propose new automation workflows in natural language for user validation
- FR32: The system classifies workflow risk into 4 tiers (low, medium, high, critical) with appropriate validation requirements per tier
- FR33: Users can dry-run high/critical workflows before first execution
- FR34: Users can revoke any workflow validation from the audit log at any time
- FR35: The micro-LLM on client devices can perform OCR, categorization, and voice structuring offline

**Permissions & Security (8 FRs)**
- FR36: The system enforces Zanzibar-style tuple-based permissions (object#relation@subject) at database, page, block, property, view, and dashboard granularity
- FR37: Users can define permission groups (e.g., group:foyer, group:famille-elargie)
- FR38: Users can share specific entries or databases with time-limited, scope-restricted links that require no account creation
- FR39: Shared links expire automatically and access revocation is logged in the audit trail
- FR40: The system enforces three-tier encryption: zero-knowledge (client-only), server-encrypted (with audit), encrypted at rest
- FR41: Users can temporarily unlock zero-knowledge data for a single cloud LLM query (punctual unlock with audit log)
- FR42: Encryption keys are stored in OS-native secure storage (keychain) and unlockable via biometrics
- FR43: The LLM inherits the requesting user's permissions and never accesses data the user cannot see

**Dashboard & Visualization (7 FRs)**
- FR44: Users can compose dashboards from a widget library (text/markdown, database item list, metrics, calendar, object state, charts, embed, image/media, saved global view)
- FR45: Users can configure per-user dashboard layouts that persist across sessions
- FR46: Dashboards adapt responsively to screen size (desktop, tablet, mobile, wall display)
- FR47: Wall dashboards support ambient display mode and kiosk mode with household-safe touch targets
- FR48: Plugins can register custom widget types
- FR49: The system can switch active dashboard based on automation triggers (time, location, event)
- FR50: Users can create multiple dashboard pages with independent configurations

**Calendar & Contacts Interoperability (4 FRs)**
- FR51: The system acts as a native CalDAV server (RFC 4791) and CardDAV server (RFC 6352)
- FR52: Users can ingest external calendars read-only (Google Calendar, iCloud, Outlook/M365)
- FR53: Ingested calendar events become database entries with semantic tags and appear in the global transversal calendar
- FR54: The system handles timezone storage (UTC + original TZ), DST transitions, and iCalendar recurrence rules (RFC 5545)

**Notification & Proactive Alerting (4 FRs)**
- FR55: The system sends native push notifications for proactive alerts (overdue items, missed appointments, IoT alerts, low-confidence captures)
- FR56: Users can configure notification preferences per domain (daily digest, real-time push, weekly summary)
- FR57: The system supports multi-channel delivery: native push, email digest, Telegram/Signal bot, dashboard alerts
- FR58: Notifications are integrated as action types within the automation workflow system

**Offline & Sync (5 FRs)**
- FR59: The system detects network context automatically (LAN, WAN, offline) and adapts behavior
- FR60: Users can tag databases with replication policy (always-offline, opportunistic-cache, online-only)
- FR61: Offline modifications are queued and auto-synced on reconnection
- FR62: The system resolves concurrent modifications via CRDT for compatible types, with versioning fallback and manual resolution for non-CRDT cases
- FR63: The system notifies users of sync conflict resolutions

**Platform & System Integration (6 FRs)**
- FR64: The application runs on macOS, Windows, Linux, iOS, and Android via Tauri 2.x, and in any browser via web
- FR65: The application provides persistent system tray/menu bar presence on desktop with quick-access actions
- FR66: The application auto-starts at system boot on desktop
- FR67: The application supports deep links (devotion://) for direct navigation from external sources
- FR68: Users can export any database in open formats (JSON, CSV, iCal, vCard)
- FR69: The system auto-updates via user-initiated click on desktop/mobile; server updates via Docker image pull

**Plugin Ecosystem (6 FRs)**
- FR70: Plugins declare capabilities via a declarative manifest (provides, consumes, permissions)
- FR71: Users validate plugin permissions before activation
- FR72: Plugins run in sandboxed execution contexts with crash isolation
- FR73: Plugins interact via event bus (real-time) and shared databases (persistent data) — no direct plugin-to-plugin calls
- FR74: Plugins can add new Tags and Decorators; new Types require core evolution
- FR75: The system detects and reports plugin dependency conflicts (duplicate databases, broken dependencies)

**Audit & Compliance (3 FRs)**
- FR76: The audit log is a first-class, write-protected, queryable database recording all access to server-encrypted data, permission changes, workflow executions, and guest access
- FR77: Users can export their complete data at any time in open formats (data portability)
- FR78: The system transmits zero telemetry or data to external servers unless explicitly configured by the user

**Personal Life & Social (4 FRs)**
- FR79: Users can maintain a personal CRM database tracking relationships, interaction history, and contact context
- FR80: Users can keep a private journal with AI-powered retrospective (one year ago you wrote this, pattern detection over time)
- FR81: The system generates automated daily briefings (weather, schedule, pending tasks, overdue items) delivered via notification or dashboard
- FR82: Users can create material inventory databases with linked purchase invoices, warranty dates, and maintenance history

### Non-Functional Requirements (35 total)

**Performance (7 NFRs)**
- NFR1: Block editor interactions (typing, drag, reorder) complete with < 50ms perceived latency
- NFR2: Cross-database queries via the global inverted index return results in < 500ms for datasets up to 100,000 entries
- NFR3: Local views (table, kanban, calendar) render in < 1 second with up to 10,000 entries
- NFR4: Capture pipeline processes a photo/scan from OCR to indexed entry in < 60 seconds
- NFR5: Dashboard widgets refresh with < 2 seconds latency from data change to display update
- NFR6: LLM natural language queries return responses in < 10 seconds on recommended hardware (RTX 3060+, 30B model)
- NFR7: Application cold start (Tauri desktop) in < 5 seconds; web SPA initial load in < 3 seconds

**Security (7 NFRs)**
- NFR8: All data encrypted at rest (Level 3 minimum); all network traffic encrypted in transit (TLS 1.3)
- NFR9: Zero-knowledge data (Level 1) is never decrypted outside the client device
- NFR10: Server-encrypted data (Level 2) access is logged with timestamp, user, and action in the write-protected audit log
- NFR11: Shared access links use cryptographically secure tokens with enforced expiry; no enumeration possible
- NFR12: Biometric authentication required for sensitive data access on client devices
- NFR13: Zero external telemetry; no network requests to any server not explicitly configured by the user
- NFR14: Punctual unlock for cloud LLM access to zero-knowledge data requires explicit per-query user action and is logged

**Reliability & Data Integrity (7 NFRs)**
- NFR15: Zero data loss — all captures are append-only (immutable Sources); database writes are journaled
- NFR16: Automated daily backups with configurable retention policy; backup integrity verified on creation
- NFR17: Offline modifications queued with conflict-free resolution (CRDT) for compatible types
- NFR18: API connector failures degrade gracefully — cached data remains accessible, clear error reporting
- NFR19: Plugin crashes are isolated — a failing plugin cannot corrupt core data or crash the application
- NFR20: Database migrations are automatic, atomic, and rollback-capable on version upgrades
- NFR21: System operational overhead < 30 minutes per month of manual maintenance

**Accessibility & Usability (5 NFRs)**
- NFR22: Interface usable by household members aged 12+ without training — simplified views with large touch targets (minimum 44x44px)
- NFR23: Wall dashboard readable at 2-meter distance — minimum font size 16px, high-contrast default theme
- NFR24: Responsive layout adapts to all screen sizes: desktop (1200px+), tablet (768-1200px), mobile (< 768px)
- NFR25: Core interactions achievable in ≤ 3 taps/clicks from any entry point
- NFR26: Support for system-level dark/light mode preference across all platforms

**Integration & Interoperability (5 NFRs)**
- NFR27: CalDAV/CardDAV server passes RFC 4791 / RFC 6352 compliance tests
- NFR28: iCalendar recurrence handling passes RFC 5545 compliance
- NFR29: External API connectors implement health monitoring with configurable alerting on failure
- NFR30: Data export in open formats produces valid, standards-compliant files
- NFR31: Plugin API maintains backward compatibility within major versions

**Data Growth & Long-Term Viability (4 NFRs)**
- NFR32: System performs within stated targets with 10+ years of accumulated data (500,000+ entries, 1TB+ storage)
- NFR33: Global inverted index rebuild completes in < 5 minutes for 500,000 entries
- NFR34: Materialized views update incrementally, not via full recomputation
- NFR35: Storage footprint for metadata and indexes grows sub-linearly relative to raw data volume

### Additional Requirements & Constraints

- Solo developer initially — architecture must support future contributors
- GPL v3 license — implications for plugin ecosystem TBD
- Docker Compose as primary deployment model
- ProseMirror as editor engine (decided)
- Tauri 2.x as universal shell (decided)
- Rust + Axum as backend (decided)
- React 19 + TypeScript + Vite 7 as frontend (decided)
- 7-phase roadmap (J1-J7) with explicit MVP boundaries per phase

### PRD Completeness Assessment

**Strengths:**
- Comprehensive: 82 FRs across 14 capability areas, 35 NFRs across 6 categories
- Measurable NFRs with specific latency, size, and time targets
- Rich user journeys (5) covering power user, household, guest, error recovery, and offline sync
- Clear phased roadmap (J1-J7) with explicit MVP boundaries and deferred features per phase
- Strong traceability: vision → success criteria → journeys → FRs
- Innovation analysis with competitive landscape and validation approach
- Domain requirements addressing GDPR, encryption tiers, and access control

**Observations:**
- All tech stack decisions resolved (Rust/Axum, React 19, PostgreSQL, Tauri 2.x, ProseMirror)
- PRD references "Go/Fiber backend" in one place (Platform Support table) — likely a pre-architecture artifact; architecture doc uses Rust/Axum
- GPL v3 plugin licensing question noted but unresolved

## 3. Epic Coverage Validation

### Coverage Matrix

| FR | PRD Requirement | Epic Coverage | Status |
|----|----------------|---------------|--------|
| FR1 | Create, edit, delete pages with nested blocks | Epic 1 - Story 1.2 | ✓ Covered |
| FR2 | Comprehensive block types | Epic 1 - Story 1.5 | ✓ Covered |
| FR3 | Nest blocks inside blocks | Epic 1 - Story 1.7 | ✓ Covered |
| FR4 | Drag and reorder blocks | Epic 1 - Story 1.6 | ✓ Covered |
| FR5 | Plugin custom block types | Epic 11 | ✓ Covered (deferred J6) |
| FR6 | Databases with typed properties | Epic 2 - Story 2.1 | ✓ Covered |
| FR7 | Semantic tags on properties | Epic 2 - Story 2.2 | ✓ Covered |
| FR8 | Decorators on properties/databases | Epic 2 - Story 2.2 | ✓ Covered |
| FR9 | Behavioral tags on properties | Epic 2 - Story 2.2 | ✓ Covered |
| FR10 | Cross-database relations | Epic 2 - Story 2.10 | ✓ Covered |
| FR11 | Local views: table, kanban, calendar, gallery, timeline | Epic 2 - Stories 2.4-2.8 | ✓ Covered |
| FR12 | Filter, sort, group database entries | Epic 2 - Story 2.4 | ✓ Covered |
| FR13 | Database entries are pages with blocks | Epic 1 - Story 1.2 / Epic 2 - Story 2.3 | ✓ Covered |
| FR14 | Cross-database queries | Epic 5 - Story 5.3 | ✓ Covered |
| FR15 | Saved global transversal views | Epic 5 - Story 5.5 | ✓ Covered |
| FR16 | Unified global calendar | Epic 5 - Story 5.4 | ✓ Covered |
| FR17 | Global inverted index | Epic 5 - Story 5.1 | ✓ Covered |
| FR18 | Real-time vs materialized execution | Epic 5 - Story 5.5 | ✓ Covered |
| FR19 | Photo/scan capture with OCR | Epic 7 - Story 7.1 | ✓ Covered |
| FR20 | Voice dictation capture | Epic 7 - Story 7.2 | ✓ Covered |
| FR21 | Passive API sync | Epic 7 | ✓ Covered |
| FR22 | Email/SMS/WhatsApp forwarding | Epic 7 - Story 7.5 | ✓ Covered |
| FR23 | Mass import | Epic 7 - Story 7.5 | ✓ Covered |
| FR24 | Event-root deduplication | Epic 7 - Story 7.4 | ✓ Covered |
| FR25 | Confidence scoring + validation | Epic 7 - Story 7.3 | ✓ Covered |
| FR26 | Correction feedback loop | Epic 7 - Story 7.3 | ✓ Covered |
| FR27 | Immutable Sources + Events | Epic 7 - Story 7.1/7.4 | ✓ Covered |
| FR28 | Natural language queries | Epic 8 - Story 8.1 | ✓ Covered |
| FR29 | Cross-database correlation | Epic 8 - Story 8.2 | ✓ Covered |
| FR30 | Automation workflows | Epic 8 - Story 8.3 | ✓ Covered |
| FR31 | LLM-proposed workflows | Epic 8 - Story 8.5 | ✓ Covered |
| FR32 | 4-tier workflow risk | Epic 8 - Story 8.4 | ✓ Covered |
| FR33 | Dry-run high/critical workflows | Epic 8 - Story 8.4 | ✓ Covered |
| FR34 | Revoke workflow validation | Epic 8 - Story 8.4 | ✓ Covered |
| FR35 | Micro-LLM offline | Epic 8 | ✓ Covered |
| FR36 | Zanzibar-style permissions | Epic 4 - Story 4.2 | ✓ Covered |
| FR37 | Permission groups | Epic 4 - Story 4.3 | ✓ Covered |
| FR38 | Time-limited sharing links | Epic 4 - Story 4.4 | ✓ Covered |
| FR39 | Auto-expiry + revocation logging | Epic 4 - Story 4.4 | ✓ Covered |
| FR40 | Three-tier encryption | Epic 4 - Story 4.7 | ✓ Covered |
| FR41 | Punctual unlock for cloud LLM | Epic 8 - Story 8.5 | ✓ Covered |
| FR42 | Keychain + biometrics | Epic 4 - Story 4.7 | ✓ Covered |
| FR43 | LLM permission inheritance | Epic 4 + Epic 8 | ✓ Covered (dual mapping) |
| FR44 | Dashboard widget library | Epic 3 - Story 3.2/3.3 | ✓ Covered |
| FR45 | Per-user dashboard layouts | Epic 3 - Story 3.4 | ✓ Covered |
| FR46 | Responsive dashboards | Epic 3 - Story 3.1 | ✓ Covered |
| FR47 | Wall display ambient/kiosk mode | Epic 3 - Story 3.6 | ✓ Covered |
| FR48 | Plugin custom widgets | Epic 11 | ✓ Covered (deferred J6) |
| **FR49** | **Dashboard switching via automation triggers** | **NOT FOUND** | **❌ MISSING** |
| FR50 | Multiple dashboard pages | Epic 3 - Story 3.5 | ✓ Covered |
| FR51 | CalDAV server | Epic 6 - Story 6.1 | ✓ Covered |
| FR52 | External calendar ingestion | Epic 6 - Story 6.3 | ✓ Covered |
| FR53 | Ingested events as database entries | Epic 6 - Story 6.3 | ✓ Covered |
| FR54 | Timezone + DST + recurrence | Epic 6 - Story 6.1 | ✓ Covered |
| FR55 | Native push notifications | Epic 9 - Story 9.1 | ✓ Covered |
| FR56 | Notification preferences per domain | Epic 9 - Story 9.2 | ✓ Covered |
| FR57 | Multi-channel delivery | Epic 9 - Story 9.3 | ✓ Covered |
| FR58 | Notifications as automation actions | Epic 9 - Story 9.3 | ✓ Covered |
| FR59 | Network context detection | Epic 10 - Story 10.1 | ✓ Covered |
| FR60 | Replication policy tagging | Epic 10 - Story 10.3 | ✓ Covered |
| FR61 | Offline queue + auto-sync | Epic 10 - Story 10.1 | ✓ Covered |
| FR62 | CRDT conflict resolution | Epic 10 - Story 10.2 | ✓ Covered |
| FR63 | Sync conflict notifications | Epic 10 - Story 10.2 | ✓ Covered |
| FR64 | 6 platforms via Tauri + web | Epic 10 - Story 10.4/10.5 | ✓ Covered |
| FR65 | System tray/menu bar | Epic 10 - Story 10.4 | ✓ Covered |
| FR66 | Auto-start at boot | Epic 10 - Story 10.4 | ✓ Covered |
| FR67 | Deep links | Epic 10 - Story 10.4 | ✓ Covered |
| FR68 | Export in open formats | Epic 10 - Story 10.6 | ✓ Covered |
| FR69 | Auto-updates | Epic 10 | ✓ Covered |
| FR70 | Plugin declarative manifest | Epic 11 | ✓ Covered (deferred J6) |
| FR71 | Plugin permission validation | Epic 11 | ✓ Covered (deferred J6) |
| FR72 | Plugin sandboxed execution | Epic 11 | ✓ Covered (deferred J6) |
| FR73 | Plugin event bus interaction | Epic 11 | ✓ Covered (deferred J6) |
| FR74 | Plugin Tags/Decorators extension | Epic 11 | ✓ Covered (deferred J6) |
| FR75 | Plugin conflict detection | Epic 11 | ✓ Covered (deferred J6) |
| FR76 | Write-protected audit log | Epic 4 - Story 4.8 | ✓ Covered |
| FR77 | Full data export/portability | Epic 4 / Epic 10 - Story 10.6 | ✓ Covered |
| FR78 | Zero telemetry | Epic 4 | ✓ Covered |
| FR79 | Personal CRM database | Epic 9 - Story 9.5 | ✓ Covered |
| FR80 | Private journal with AI retrospective | Epic 9 - Story 9.5 | ✓ Covered |
| FR81 | Automated daily briefings | Epic 9 - Story 9.4 | ✓ Covered |
| FR82 | Material inventory databases | Epic 9 - Story 9.5 | ✓ Covered |

### Missing Requirements

#### Critical Missing FR

**FR49:** The system can switch active dashboard based on automation triggers (time, location, event)
- **Impact:** This is part of the J7 vision for context-aware dashboards. Without it, multi-page dashboards exist (FR50 covered in Story 3.5) but cannot switch automatically.
- **Recommendation:** Add a story to Epic 3 (Dashboard) or Epic 8 (Automation) covering automation-triggered dashboard switching. Logically fits as a Story 3.8 or as an extension of the automation workflow system in Epic 8.

#### Observations

- **FR43 (LLM permission inheritance)** is mapped to both Epic 4 and Epic 8. This is acceptable — the permission check lives in Epic 4's permission graph, and the LLM enforcement lives in Epic 8's LLM integration.
- **FR21 (passive API sync)** is listed under Epic 7 but no dedicated story covers the full API connector framework (bank sync, Doctolib, wearables, IoT). Story 7.5 covers email only. A dedicated story for API connectors may be needed.
- **FR69 (auto-updates)** is mapped to Epic 10 but no dedicated story covers the update mechanism (Tauri updater, Docker image pull).

### Coverage Statistics

- Total PRD FRs: 82
- FRs covered in epics: 81
- FRs missing from epics: 1 (FR49)
- Coverage percentage: **98.8%**

## 4. UX Alignment Assessment

### UX Document Status

**Found** — `ux-design-specification.md` (30 KB, 527 lines). Complete document covering: executive summary, core UX experience, emotional design, inspiration analysis, design system foundation (shadcn/ui + Tailwind), visual design (colors, typography, spacing), user journey flows, component strategy (3 layers), UX consistency patterns, responsive design, and accessibility (WCAG 2.1 AA).

### UX ↔ PRD Alignment

| PRD Requirement | UX Coverage | Status |
|----------------|-------------|--------|
| Block editor (FR1-4) | BlockRenderer, BlockHandle, SlashCommandMenu, FloatingToolbar — detailed specs | ✓ Aligned |
| Database views (FR11) | ViewSwitcher, 5 view types (table, kanban, calendar, gallery, timeline) | ✓ Aligned |
| Dashboard (FR44-50) | DashboardGrid (12-col), WidgetFrame, QuickAddInput, wall kiosk mode | ✓ Aligned |
| Permissions sharing (FR36-39) | ShareDialog with 3 modes, no Zanzibar jargon | ✓ Aligned |
| Encryption visibility (FR40) | EncryptionIndicator component | ✓ Aligned |
| Mobile capture (FR19-20) | FAB capture button, CaptureCamera/Voice components (J3) | ✓ Aligned |
| Offline status (FR59-63) | SyncStatus indicator, offline banner | ✓ Aligned |
| Wall display (FR47) | Kiosk mode: no sidebar, clock header, 1.5x text, 66px targets | ✓ Aligned |
| Notifications (FR55-58) | Toast system for feedback; notification widget deferred to J7 | ✓ Aligned |
| Accessibility (NFR22-26) | WCAG 2.1 AA, axe-core CI, 44px mobile/66px wall targets, dark/light | ✓ Aligned |
| Performance (NFR1, NFR7) | Auto-save 500ms debounce, skeleton loading, < 5s cold start | ✓ Aligned |

### UX ↔ Architecture Alignment

| UX Component | Architecture Support | Status |
|-------------|---------------------|--------|
| Real-time updates (auto-refresh wall) | GraphQL Subscriptions via PostgreSQL LISTEN/NOTIFY | ✓ Aligned |
| Inline creation (InlineNewRow) | REST POST for mutations | ✓ Aligned |
| Command palette (Cmd+K) | GraphQL fullTextSearch query | ✓ Aligned |
| Dashboard widget data | GraphQL queries per widget data source | ✓ Aligned |
| ShareDialog | Zanzibar permission graph + signed URL generation | ✓ Aligned |
| Device pairing (QR) | devices table + device token + CallerIdentity | ✓ Aligned |
| SyncStatus | /api/sync endpoints + CRDT merge (J5) | ✓ Aligned |
| Auto-save (debounced 500ms) | REST PATCH + GraphQL subscription push | ✓ Aligned |
| 3-layer component architecture | Frontend organized by feature (architecture pattern) | ✓ Aligned |

### UX Design Requirements (UX-DRs) Coverage in Epics

The epics document defines 27 UX-DRs (UX-DR1 through UX-DR27), all mapped to specific epics:
- Epic 1: UX-DR1-5 (editor), UX-DR16-21 (empty states, sidebar, breadcrumbs, toast, skeleton, auto-save), UX-DR26-27 (keyboard, accessibility)
- Epic 2: UX-DR6-8 (property editor, view switcher, inline row)
- Epic 3: UX-DR9-11 (dashboard grid, widget frame, quick-add), UX-DR25 (wall kiosk)
- Epic 4: UX-DR12-15 (share dialog, status badge, encryption indicator, sync status)
- Epic 10: UX-DR22-24 (mobile bottom nav, card views, mobile editor)

### Alignment Issues

1. **PRD Go/Fiber reference** — The PRD Platform Support table mentions "Go/Fiber" backend for web. The architecture document and UX spec both correctly reference Rust/Axum. This is a residual inconsistency in the PRD that should be corrected.

2. **FR49 (automation-triggered dashboard switching)** — Not covered in UX spec either. No UX flow describes how the dashboard auto-switches based on automation triggers (time, location, event). This needs both an epic/story AND a UX pattern.

3. **Notification center/inbox UX** — The PRD defines multi-channel notifications (FR55-58) and the UX spec defines toasts for feedback, but there's no dedicated notification inbox/center UX design. Users need a place to review past notifications, especially missed ones. The daily briefing (Story 9.4) partially addresses this via a widget.

### Warnings

- **No wireframes or mockups** — The UX spec is text-only (component specs, layout rules, patterns). No visual mockups, wireframes, or Figma references. This is acceptable for a solo developer who will build-to-spec, but may slow iteration if visual ambiguities arise.
- **Simplified view UX underspecified** — The UX spec mentions "simplified view auto-selected by user profile" for household members but doesn't detail how this differs from the power user view beyond "large touch targets" and "no database jargon." The exact transformation rules (what gets hidden, what gets renamed) are not specified.

## 5. Epic Quality Review

### Epic Structure Validation

#### User Value Focus

All 11 epics deliver user value. No purely technical epics detected. Each epic title describes what users can do, not what the system does internally.

#### Epic Independence

| Epic | Dependencies | Independent? | Notes |
|------|-------------|-------------|-------|
| Epic 1 | None | ✓ | Standalone: pages, blocks, sidebar, editor |
| Epic 2 | Epic 1 (blocks table, page model) | ✓ | Databases build on block model — valid dependency on prior epic |
| Epic 3 | Epic 1 (blocks), Epic 2 (databases for widget data) | ✓ | Dashboards display database data — valid |
| Epic 4 | Epic 1 (blocks to protect) | ✓ | Permissions need objects to protect — valid |
| Epic 5 | Epic 2 (databases with semantic tags) | ✓ | Cross-DB queries need databases — valid |
| Epic 6 | Epic 2 (databases with is-event/is-person) | ✓ | CalDAV serves database entries — valid |
| Epic 7 | Epic 2 (databases to capture into) | ✓ | Capture creates database entries — valid |
| Epic 8 | Epic 5 (semantic index), Epic 7 (capture for sources) | ✓ | AI queries semantic index — valid |
| Epic 9 | Epic 8 (automation for triggers) | ⚠️ | FR58 integrates notifications as automation actions — needs Epic 8 |
| Epic 10 | Epic 1-4 (data to sync/export) | ✓ | Offline sync applies to existing data — valid |
| Epic 11 | Epic 1-2 (core to extend) | ✓ | Plugins extend core — valid |

**No backward dependencies detected.** No epic requires a later epic. Epic 9 depends on Epic 8 for notification-as-automation-action (FR58), but this is a forward dependency (8 → 9), which is valid.

### Story Quality Assessment

#### Story Sizing

| Story | Issue | Severity |
|-------|-------|----------|
| Story 1.0: Test Infrastructure Setup | Developer-facing, not user-facing. Acceptable for greenfield project setup. | 🟡 Minor |
| Story 1.1: Project Setup & First Page Render | Developer-facing but delivers visible result (app renders). Acceptable for greenfield. | 🟡 Minor |
| Story 1.5: Multiple Block Types | Large story — covers 8+ block types in one story. Could be split (basic types + advanced types). | 🟠 Major |
| Story 1.11: GraphQL API for Block Operations | Developer-facing ("As a frontend developer"). Defines API contract. Acceptable as API stories are needed. | 🟡 Minor |

#### Acceptance Criteria Quality

**Strengths:**
- All stories use Given/When/Then BDD format
- Each story includes "Tests Required" section with backend, frontend, and E2E breakdown
- Acceptance criteria are specific and testable (exact latency targets, specific UI behaviors)
- Error cases covered (404, 401, expired tokens)

**Issues found:**

| Story | AC Issue | Severity |
|-------|---------|----------|
| Stories 6.1-6.2 | Compressed format — AC merged into description, not full Given/When/Then | 🟠 Major |
| Stories 7.1-7.5 | Compressed format — single paragraph AC instead of structured BDD | 🟠 Major |
| Stories 8.1-8.5 | Compressed format — very terse AC, missing edge cases | 🟠 Major |
| Stories 9.1-9.5 | Compressed format — minimal AC, missing error handling | 🟠 Major |
| Stories 10.1-10.6 | Compressed format — abbreviated AC | 🟠 Major |

**Pattern:** Epics 1-4 have detailed, well-structured stories with full BDD criteria. Epics 5-11 progressively degrade in quality — stories become terse, AC are compressed into single sentences, and edge cases are missing. This suggests the epic creation process ran out of steam or context.

#### Database Creation Timing

- Story 1.1 creates the `blocks` table — correct, needed immediately
- Story 4.1/4.2 use `permissions` table — created via migration in Epic 1 setup (AR2 lists it)
- Story 4.5 uses `devices` table — created via migration in Epic 1 setup (AR2)

⚠️ **Issue:** AR2 specifies all tables (blocks, permissions, devices, semantic_index, audit_log) created in initial migrations. This means tables are created upfront, not when first needed. However, this is a pragmatic choice for a solo developer using sqlx migrations — creating empty tables has negligible cost and simplifies the migration strategy.

#### Dependency Analysis Within Epics

**Epic 1 stories are well-ordered:**
- 1.0 (test infra) → 1.1 (project setup) → 1.2 (create page) → 1.3 (text editing) → 1.4 (slash menu) → 1.5 (block types) → 1.6 (drag & drop) → 1.7 (nesting) → 1.8 (sidebar) → 1.9 (shortcuts) → 1.10 (empty states) → 1.11 (GraphQL) → 1.12 (real-time)

No forward dependencies detected. Each story builds on previous stories' output.

**Epic 2-4:** Similar pattern — stories are ordered logically with no forward dependencies.

**Epics 5-11:** Fewer stories per epic (3-6), simpler dependency chains.

### Quality Findings Summary

#### 🔴 Critical Violations
None. All epics deliver user value, maintain independence, and have no backward dependencies.

#### 🟠 Major Issues

1. **Story quality degradation (Epics 6-11)** — Stories in Epics 6-11 have compressed acceptance criteria compared to Epics 1-5. Missing full BDD Given/When/Then format, missing error cases, missing edge cases. These stories need expansion before implementation.
   - **Remediation:** Expand each story in Epics 6-11 with full BDD acceptance criteria, error conditions, and edge cases before starting implementation of those milestones.

2. **Story 1.5 (Multiple Block Types) is oversized** — Covers 8+ block types in one story. Each block type has distinct rendering, interaction, and persistence patterns.
   - **Remediation:** Consider splitting into Story 1.5a (basic: headings, lists, quotes, dividers) and Story 1.5b (advanced: toggle, code, callouts, tables).

3. **FR21 (passive API sync) lacks a dedicated story** — No story in Epic 7 covers the API connector framework (bank, Doctolib, wearables, IoT). Story 7.5 covers email only.
   - **Remediation:** Add a Story 7.6 for API connector framework + initial connectors.

4. **FR69 (auto-updates) lacks a dedicated story** — Mapped to Epic 10 but no story covers the Tauri updater or Docker image update mechanism.
   - **Remediation:** Add a Story 10.7 for update mechanism across platforms.

#### 🟡 Minor Concerns

5. **Stories 1.0 and 1.1 are developer-facing** — Acceptable for greenfield project initialization but flagged for transparency.

6. **FR43 dual-mapped** — LLM permission inheritance appears in both Epic 4 and Epic 8 headers. Not a problem (cross-cutting concern) but should be clarified that Epic 4 implements the permission check and Epic 8 enforces it in the LLM integration.

7. **All tables created upfront** — AR2 creates all 5 tables in initial migrations. Pragmatic for solo dev with sqlx, but deviates from "create tables when first needed" best practice.

## 6. Summary and Recommendations

### Overall Readiness Status

**READY WITH CONDITIONS** — The project has all 4 required artifacts (PRD, Architecture, Epics, UX). FR coverage is 98.8% (81/82). All epics deliver user value and maintain proper dependency ordering. The project is ready to begin implementation of **Epics 1-5 (Milestones J1-J2)** immediately. Epics 6-11 require story expansion before their respective milestones begin.

### Scorecard

| Area | Score | Details |
|------|-------|---------|
| PRD Completeness | **Excellent** | 82 FRs, 35 NFRs, 5 user journeys, phased roadmap, measurable criteria |
| Architecture Completeness | **Excellent** | All tech decisions resolved, unified block model, detailed API patterns, implementation sequence defined |
| UX Design Completeness | **Strong** | Comprehensive component strategy, 27 UX-DRs, responsive specs, accessibility plan. No wireframes. |
| Epic FR Coverage | **Strong** | 98.8% — 1 FR missing (FR49) |
| Epic Quality (Epics 1-5) | **Excellent** | Full BDD criteria, proper sizing, clear dependencies, tests defined |
| Epic Quality (Epics 6-11) | **Needs Work** | Compressed AC, missing edge cases, terse stories |
| Artifact Alignment | **Strong** | PRD ↔ Architecture ↔ UX ↔ Epics are consistent with minor discrepancies |

### Critical Issues Requiring Immediate Action

1. **FR49 missing from epics** — Dashboard switching via automation triggers (time, location, event) has no story. Add to Epic 3 or Epic 8.

2. **Story quality degradation in Epics 6-11** — Acceptance criteria are compressed, missing full BDD format, error cases, and edge cases. These stories need expansion before their respective milestones begin.

### Issues to Address Before Implementation

3. **FR21 (passive API sync) needs a dedicated story** — No story covers the API connector framework. Add Story 7.6.

4. **FR69 (auto-updates) needs a dedicated story** — No story covers the update mechanism. Add Story 10.7.

5. **PRD Go/Fiber reference** — The PRD Platform Support table still mentions "Go/Fiber backend." Correct to "Rust/Axum" for consistency with architecture.

6. **Story 1.5 oversized** — 8+ block types in one story. Consider splitting for manageable implementation.

### Minor Observations (No Action Required)

7. Simplified view UX for household members is underspecified in UX doc — acceptable to refine during J1 implementation.
8. No visual wireframes/mockups — acceptable for solo developer working from text specs.
9. FR43 dual-mapped to Epic 4 + Epic 8 — cross-cutting concern, not a defect.
10. Tables created upfront via migrations — pragmatic for sqlx, acceptable deviation.

### Recommended Next Steps

1. **Add FR49 story** to Epic 3 (Story 3.8: Automation-Triggered Dashboard Switching) or defer to J7 with an explicit note
2. **Add Story 7.6** (API Connector Framework) to Epic 7
3. **Add Story 10.7** (Platform Update Mechanism) to Epic 10
4. **Fix PRD** — Replace "Go/Fiber" reference with "Rust/Axum" in Platform Support table
5. **Begin Epic 1 implementation** — All J1 stories (Epics 1-4) have full BDD criteria and are implementation-ready
6. **Expand Epics 6-11 stories** before starting J2+ milestones — add full Given/When/Then, error cases, edge cases

### Final Note

This assessment identified **10 findings** across **4 categories** (1 missing FR, 4 major epic quality issues, 1 PRD inconsistency, 4 minor observations). The foundational artifacts are production-quality. The 4 documents (PRD, Architecture, UX, Epics) are well-aligned and demonstrate strong traceability from vision through requirements to implementable stories.

**Epics 1-4 (Milestone J1) are implementation-ready today.** The compressed stories in later epics are not blocking — they correspond to milestones months away and can be expanded incrementally as each milestone approaches.

---

*Assessment completed: 2026-04-11*
*Assessor: Implementation Readiness Workflow*
*Documents assessed: prd.md, architecture.md, epics.md, ux-design-specification.md*
