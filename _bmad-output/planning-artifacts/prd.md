---
stepsCompleted: ['step-01-init', 'step-02-discovery', 'step-02b-vision', 'step-02c-executive-summary', 'step-03-success', 'step-04-journeys', 'step-05-domain', 'step-06-innovation', 'step-07-project-type', 'step-08-scoping', 'step-09-functional', 'step-10-nonfunctional', 'step-11-polish', 'step-12-complete']
inputDocuments:
  - product-brief-devotion.md
  - product-brief-devotion-distillate.md
  - brainstorming-session-2026-04-07-001.md
  - brainstorming-session-2026-04-07-002.md
documentCounts:
  briefs: 2
  research: 0
  brainstorming: 2
  projectDocs: 0
workflowType: 'prd'
classification:
  projectType: 'Desktop + Web App (hybrid — Tauri shell + React SPA)'
  domain: 'Personal Life Management'
  complexity: 'high'
  projectContext: 'greenfield'
---

# Product Requirements Document - Devotion

**Author:** Rcaillat
**Date:** 2026-04-11

## Executive Summary

Devotion is a self-hosted, AI-native personal life platform that replaces the fragmented landscape of specialized apps with a single sovereign database. Built on a Notion-like core (block editor, typed databases, cross-database relations), it extends through domain-specific plugins to cover finances, administration, home automation, health, media, and personal projects — all under the user's complete control.

The core problem: organizing modern life requires surrendering personal data to dozens of disconnected SaaS products, each with its own silo. Invoices fall between email and physical folders, every connected device has its own app, and no single place provides visibility across all domains. The real cost is cognitive — the constant fear of forgetting something because nothing is centralized.

Devotion inverts the model. One self-hosted hub ingests, organizes, and cross-references everything through a passive capture pipeline (photo, voice, email sync, API connectors). A local LLM processes sensitive data without it ever leaving the home network, enabling conversational retrieval over the user's entire life database — "when did we last service the boiler?", "show me everything related to the kitchen renovation."

The platform targets tech-savvy homeowners and self-hosters who value data ownership but refuse to spend hours organizing. "You live your life, the tool follows" is the existential design constraint: if it's complicated, it dies.

### What Makes This Special

No existing product combines a structured block editor, a cross-database query engine with global transversal views, IoT orchestration, AI-native capture with event-root deduplication, and three-tier encryption (zero-knowledge → server-encrypted → at-rest) in a single self-hosted package. Each capability exists somewhere; the integration is the moat.

The killer feature is the global transversal view — a unified calendar that pulls every deadline, appointment, and event from every database in the system. Unlike Notion, which siloes views per database, Devotion's query engine enables cross-domain discovery by semantic tags (`is-deadline`, `is-event`, `is-amount`), making the entire life database queryable from a single pane.

The timing is right: self-hosting infrastructure is mature (Docker, Tailscale), local LLMs are viable on consumer hardware (7B-13B quantized models), and growing privacy awareness makes data sovereignty a tangible value proposition rather than a niche concern.

## Project Classification

- **Project Type:** Hybrid Desktop + Web + Mobile Application (Tauri 2.x shell with React 19 SPA, Rust/Axum backend, PostgreSQL)
- **Domain:** Personal Life Management — self-hosted productivity platform with cross-domain coverage (finances, health, IoT, administration, media)
- **Complexity:** High — four-tier encryption model (Vault/YubiKey, ZK, server-encrypted, at-rest), Zanzibar-style permissions (custom Rust, in-memory graph), local + embedded LLM architecture, CRDT-based offline sync, plugin system with WASM sandboxing, IoT orchestration
- **Project Context:** Greenfield — new product, no existing codebase constraints

## Success Criteria

### User Success

- **Daily utility achieved** — Devotion is the first screen checked in the morning (wall dashboard with weather, schedule, pending tasks) and the natural destination for any new document, note, or appointment
- **Zero lost documents** — Every invoice, contract, and administrative paper is captured, categorized, and retrievable in seconds regardless of input channel (photo, email, voice, API sync)
- **Conversational life memory** — The local LLM answers questions about the user's life data accurately: "when did we buy the washing machine?", "what's the warranty on the TV?", "who was the plumber we used in 2024?"
- **Household adoption** — Family members use shared dashboards, shopping lists, and home controls without needing the full admin interface
- **Reduced tool count** — Measurable decrease in the number of separate apps used daily for organization tasks

### Business Success

- **Personal sustainability** — The user actively uses Devotion daily for 6+ months without reverting to fragmented tools
- **Self-hosting viability** — Less than 30 minutes per month of system maintenance; if running Devotion becomes a chore, it fails its own "effort minimal" principle
- **Open-source traction** — Community contributors build and share domain plugins (garden irrigation, vehicle maintenance, pet health), validating the plugin architecture as an extension point

### Technical Success

- **Operational burden** — Automated backups, one-click updates, health monitoring; Docker Compose single `docker compose up` deployment
- **Query engine performance** — Global inverted index updated on every write, cross-database queries in milliseconds
- **Offline reliability** — Selective replication by tag works seamlessly; offline captures sync and reconcile on reconnection without data loss
- **API connector resilience** — When an upstream service changes its API, the plugin reports the issue clearly rather than silently failing
- **Encryption integrity** — Three-tier encryption operates transparently; zero-knowledge data never leaves the client, server-encrypted data never leaves the home network

### Measurable Outcomes

| Metric | Target |
|--------|--------|
| Document retrieval time | < 5 seconds from query to result |
| Capture-to-indexed pipeline | < 60 seconds for photo/scan, real-time for API sync |
| System maintenance | < 30 min/month |
| Offline sync reconciliation | Automatic, zero manual intervention for CRDT-compatible data |
| Wall dashboard uptime | Always-on, real-time data from all integrated APIs |

## User Journeys

### Journey 1: Rcaillat — The Power User's First Day

**Persona:** Rcaillat, 30s, software engineer and self-hoster. Runs a home server with Docker, Tailscale, Jellyfin, Home Assistant. Frustrated by life data scattered across 15+ apps. Values sovereignty, hates tedious organization.

**Opening Scene:** Rcaillat deploys Devotion via `docker compose up` on his home server. The system starts clean — no data, no databases, no templates. Just an empty workspace and a block editor. He opens the Tauri desktop app and sees a minimal welcome screen: "Your life database is empty. Start by creating your first database or capturing something."

**Rising Action:** He creates his first database: "Factures" with properties `Emitter` (text), `Amount` (number, tagged `is-amount`), `Date` (date, tagged `is-deadline`), `Status` (select: received/paid/overdue, tagged `is-status`), `File` (file attachment). He takes a photo of an EDF invoice on his phone — the micro-LLM runs OCR, extracts the amount (€125.50), date, and emitter, and pre-fills a new entry. He validates with one tap.

**Climax:** Three weeks in. He's captured 40+ invoices, set up a bank sync, and created databases for home appliances and medical appointments. He opens the global calendar view and sees — for the first time — every deadline, appointment, and overdue invoice across all databases on a single screen. He asks the LLM: "quelles factures sont en retard ?" and gets an instant, accurate answer. The wall dashboard shows it all at a glance when he walks through the door.

**Resolution:** Devotion becomes the default destination for any new document or note. The cognitive burden of "did I forget something?" fades. He stops opening 5 apps in the morning — the dashboard covers it. The system runs itself with near-zero maintenance.

### Journey 2: Household Member — The Shared Experience

**Persona:** Lina, 14, Rcaillat's daughter. Not technical, uses her phone for everything. Doesn't care about databases or properties — just wants things to work.

**Opening Scene:** Rcaillat shares the "Courses" (shopping list) database and the "Home" dashboard with the household group. Lina gets a link to the web app on her phone. No installation needed — it's a responsive web interface.

**Rising Action:** Lina adds "Nutella" to the shopping list by typing in a simple input field — she never sees the database structure underneath. She checks the wall dashboard in the kitchen to see today's family schedule. She taps the living room lights widget to dim them for movie night.

**Climax:** Lina asks for access to a shared "Films à voir" database to track movies the family wants to watch. Rcaillat grants `editor` permission to `group:foyer` in one click. She starts adding entries immediately, each linked to Jellyfin metadata.

**Resolution:** Lina uses Devotion daily without ever knowing it's a "database platform." For her, it's the family app — shopping list, schedule, movie list, light controls. The interface adapts to her: large touch targets, simple views, no admin complexity.

### Journey 3: External Guest — Time-Limited Access

**Persona:** Dr. Martin, family physician. Needs to see specific health records during an annual checkup.

**Opening Scene:** Rcaillat opens Devotion and navigates to the health database. He selects specific entries (vaccination records, recent lab results, medication history) and generates a time-limited sharing link — `viewer` permission, expires in 48 hours, scoped to those exact pages.

**Rising Action:** Dr. Martin opens the link on her tablet in the consultation room. She sees a clean, read-only view of the selected health records. No login required — the link carries the scoped permission token. She cannot navigate to finances, personal notes, or any other data.

**Climax:** Dr. Martin notes a medication interaction flag that Rcaillat had missed. She mentions it, and Rcaillat adds a note directly in Devotion during the appointment via voice capture on his phone.

**Resolution:** The link expires 48 hours later. Dr. Martin's access is revoked automatically. An audit log entry records exactly what was viewed and when. Zero ongoing permission management.

### Journey 4: Edge Case — LLM Misclassification Recovery

**Persona:** Rcaillat receives a photo-captured invoice that the LLM misclassifies.

**Opening Scene:** Rcaillat photographs a plumbing repair invoice (€380). The micro-LLM on his phone runs OCR and categorizes it as "Restaurant / Loisirs" because the plumber's company name includes "Chez" — a false positive on the categorization heuristic.

**Rising Action:** The capture pipeline has low confidence on the categorization (below threshold). Instead of silently filing it, Devotion sends a push notification: "New capture: €380 — classified as Restaurant/Loisirs. Correct?" with options to confirm, recategorize, or dismiss.

**Climax:** Rcaillat taps "Recategorize", selects "Maison / Plomberie", and confirms. The correction is fed back as training signal for future categorizations. The invoice is properly filed with the correct category, linked to the "Plomberie" property in his home maintenance database.

**Resolution:** The system learned from the correction. Next time a "Chez X" invoice arrives with a high amount and plumbing-related line items, the LLM adjusts its confidence accordingly. The principle holds: reliability over automation — ask rather than guess wrong.

### Journey 5: Edge Case — Offline Sync Conflict

**Persona:** Rcaillat and Lina both edit the shopping list while Lina is on the metro (offline).

**Opening Scene:** Lina adds "Lait" and "Beurre" to the shopping list on her phone while underground (no connection). Simultaneously, Rcaillat removes "Lait" from the list at home because he just bought some.

**Rising Action:** Lina's phone queues modifications with timestamps. When she surfaces and reconnects to the network, the sync engine detects a conflict: "Lait" was added offline but removed by another user during the same window.

**Climax:** The CRDT engine resolves the list conflict automatically: additions win over deletions for shopping list items (configurable per database). "Lait" reappears on the list. A subtle notification informs Rcaillat: "Lina added Lait while offline — you had removed it. Lait is back on the list."

**Resolution:** No data loss, no manual conflict resolution dialog. The system chose the safe default (keep the item — better to buy extra milk than to miss it). Both users see a consistent list within seconds of reconnection.

### Journey Requirements Summary

| Journey | Key Capabilities Revealed |
|---------|--------------------------|
| Power User First Day | Empty-state onboarding, database creation, property typing, photo capture pipeline, OCR, global views, LLM query, wall dashboard |
| Household Member | Permission sharing (Zanzibar groups), simplified views, responsive web UI, age-appropriate touch targets (12+), IoT widget controls |
| External Guest | Time-limited scoped sharing links, read-only views, no-login access, automatic expiry, audit logging |
| LLM Misclassification | Confidence-based validation pipeline, push notifications for low-confidence captures, user correction feedback loop, categorization learning |
| Offline Sync Conflict | CRDT-based conflict resolution, offline modification queue, configurable merge strategies per database, sync notification system |

## Domain-Specific Requirements

### Privacy & Data Sovereignty

- **GDPR compliance by design** — Even as a self-hosted tool, Devotion handles personal data of household members and external guests. Data minimization, right to deletion, and consent tracking apply to shared access scenarios.
- **No telemetry, no phone-home** — Zero data transmission to external servers unless explicitly configured by the user (e.g., optional cloud LLM for non-sensitive queries).
- **Data portability** — Full export capability in open formats (JSON, CSV, iCal, vCard) for any database, at any time. No vendor lock-in, even to Devotion itself.

### Encryption & Security Constraints

- **Three-tier encryption model** — Zero-knowledge (client-only), server-encrypted (with audit), encrypted at rest. Each database declares its tier at creation.
- **Key management** — Per-user encryption keys for zero-knowledge data. Key loss = data loss (no backdoor by design). Recovery strategy: encrypted key backup with user-controlled passphrase.
- **Audit logging** — All access to Level 2 (server-encrypted) data is logged. Audit log is a write-protected, queryable first-class database.
- **Punctual unlock protocol** — Zero-knowledge data can be temporarily exposed to the cloud LLM via explicit user action (3D-Secure analogy), logged and time-limited.

### Multi-User & Access Control

- **Zanzibar-style permissions** — Tuple-based access control down to database, page, block, property, view, and dashboard granularity.
- **Age-appropriate access (12+)** — Simplified UI for younger household members. No exposure to admin complexity. Touch-friendly, large targets.
- **Guest access** — Time-limited, scope-restricted sharing. No account creation required. Automatic expiry with audit trail.
- **LLM permission inheritance** — The LLM inherits the requesting user's permissions. It never sees data the user cannot see.

### Integration & Interoperability

- **Metadata layer principle** — Devotion stores its own indexed copy of external metadata. If an external tool disappears, Devotion retains the trace.
- **API connector resilience** — Upstream API changes must be detected and reported clearly, never silently ignored.
- **Standards compliance** — CalDAV (RFC 4791), CardDAV (RFC 6352), iCalendar (RFC 5545) for calendar and contacts interoperability.

### Risk Mitigations

| Risk | Mitigation |
|------|------------|
| Encryption key loss | Encrypted key backup with user passphrase + clear warning during setup |
| LLM hallucination on sensitive queries | Confidence scoring + source attribution on every AI response |
| Upstream API breakage | Connector health monitoring + degraded-mode operation (cached data) |
| Self-hosting complexity creep | Docker Compose single-command deploy + automated migrations + < 30 min/month maintenance target |
| Data corruption during offline sync | CRDT for compatible types + versioning fallback + conflict notification |

## Innovation & Novel Patterns

### Detected Innovation Areas

**1. Integration as moat — The "life operating system" pattern**
No single product combines a Notion-like structured editor, cross-database query engine, IoT orchestration, AI-native capture, and zero-knowledge encryption. Each exists in isolation (Notion, Home Assistant, various capture apps, encrypted notes). Devotion's innovation is not any single feature — it's the unified data model that makes cross-domain queries possible ("show me all expenses related to the kitchen renovation" pulling from invoices, contractor contacts, and appliance databases simultaneously).

**2. Conversational life memory — Local LLM as personal retrieval engine**
Using a local LLM with full access to a structured personal database is a novel application. Unlike chatbots that work with conversation history, Devotion's LLM queries typed, semantically-tagged, cross-referenced data. The combination of structured data (databases with typed properties) and unstructured content (block editor documents) under a single query engine enables retrieval that neither pure document search nor pure database queries can achieve alone.

**3. Type/Decorator/Tag data taxonomy — SQL-inspired extensibility model**
The three-level data classification (Types = essence, Decorators = technical transformations, Tags = business rules) is a novel approach to extensible personal databases. It allows plugins to add behaviors (decorators, tags) without modifying core data types, enabling an ecosystem where third-party plugins can enrich data without risking core integrity.

**4. Confidence-gated AI automation — Trust earned per workflow**
The four-tier risk classification for AI-created workflows (low/medium/high/critical) with progressive trust (permanent validation for safe workflows, re-validation per execution for irreversible actions) is a pragmatic innovation in human-AI collaboration. Unlike binary "AI on/off" approaches, this graduated trust model matches real-world risk tolerance.

### Market Context & Competitive Landscape

| Competitor | Strength | Gap Devotion Fills |
|------------|----------|-------------------|
| Notion | Best-in-class block editor + databases | No global transversal views, no self-hosting, no encryption tiers, no IoT |
| Obsidian | Local-first, plugin ecosystem | No structured databases, no typed properties, no query engine, no capture pipeline |
| Home Assistant | IoT orchestration leader | No document management, no databases, no AI capture |
| Anytype | Self-hosted, object-based | No IoT, no capture pipeline, no LLM integration, no transversal views |
| Immich/Jellyfin | Media self-hosting | Single-domain, no cross-domain data model |

Devotion does not compete with these tools directly — it orchestrates them via their APIs while maintaining its own indexed metadata layer.

### Validation Approach

- **J1 (Core Editor) validates the data model** — If the block editor + typed databases + local views work well in daily use, the foundation is proven
- **J2 (Global Views) validates the killer feature** — If the cross-database query engine delivers the unified calendar and transversal views, the integration moat is real
- **J3 (Finance Plugin) validates the plugin architecture** — If the first domain plugin (finance + capture) works as a self-contained extension, the ecosystem model is viable
- **J4 (AI) validates the conversational memory** — If the local LLM accurately retrieves and cross-references life data, the core differentiator is proven

### Risk Mitigation

| Innovation Risk | Mitigation |
|----------------|------------|
| Integration complexity exceeds one developer's capacity | Modular milestone approach (J1-J7); each milestone is independently useful |
| Local LLM quality insufficient for accurate retrieval | Structured data + semantic tags reduce LLM burden; fallback to structured queries |
| Plugin ecosystem never materializes | Core product is valuable without third-party plugins; community is a bonus, not a dependency |
| Cross-database query performance at scale | Materialized views for heavy queries; inverted index updated on write, not on read |
| Self-hosting barrier too high for target users | Docker Compose single-command deploy; < 30 min/month maintenance target |

## Desktop + Web + Mobile Specific Requirements

### Project-Type Overview

Devotion is a universal application targeting all major platforms from a single codebase. Tauri 2.x serves as the unified shell for desktop (macOS, Windows, Linux) and mobile (iOS, Android), sharing the React 19 frontend across all native platforms. The web interface (React SPA served by Go/Fiber backend) provides browser-based access for wall dashboards, guest access, and installation-free usage.

### Platform Support

| Platform | Delivery | Primary Use Case |
|----------|----------|-----------------|
| macOS | Tauri 2.x app | Power user daily driver |
| Windows | Tauri 2.x app | Power user daily driver |
| Linux | Tauri 2.x app | Power user daily driver |
| iOS | Tauri 2.x app | Mobile capture, on-the-go access, notifications |
| Android | Tauri 2.x app | Mobile capture, on-the-go access, notifications |
| Web (browser) | React SPA via Go/Fiber | Wall dashboard, guest access, no-install access |

### System Integration

All native platforms (desktop + mobile) integrate with OS-level features via Tauri plugins:

- **Native notifications** — Push notifications for proactive alerting (overdue invoices, missed appointments, IoT alerts, low-confidence capture validation). Delivered via OS notification system even when app is in background or closed.
- **Tray icon / Menu bar** — Persistent system tray presence on desktop. Quick access to capture (voice, photo), new note, sync status. Always available without opening the full app.
- **Auto-start** — App launches silently at system boot on desktop. Ensures continuous sync, background capture processing, and notification delivery without user action.
- **System keychain** — Zero-knowledge encryption keys stored in OS-native secure storage (Keychain on macOS/iOS, Credential Manager on Windows, Secret Service on Linux, Keystore on Android). Unlockable via biometrics (Touch ID, Face ID, Windows Hello, fingerprint).
- **Deep links** — `devotion://` URL scheme for direct navigation from notifications, emails, or external apps to specific pages, databases, or entries within Devotion.

### Update Strategy

| Platform | Update Mechanism |
|----------|-----------------|
| Desktop (Tauri) | Built-in Tauri updater — user clicks to update when notified |
| Mobile (iOS/Android) | App store updates (standard OS mechanism) |
| Web | Automatic on page refresh (SPA bundle served by backend) |
| Server (Go backend) | Docker image pull + `docker compose up` — user-initiated |
| Database migrations | Automatic on server version upgrade — zero manual SQL |

### Offline Capabilities

Already defined in detail (see Product Scope J5 and Domain-Specific Requirements). Summary:

- 3-zone networking: LAN (direct), WAN (Tailscale/Wireguard), Offline (local cache + queue)
- Selective replication by tag: `always-offline`, `opportunistic-cache`, `online-only`
- Micro-LLM on client devices for offline capture (OCR, categorization, voice structuring)
- CRDT-based conflict resolution on reconnection
- Offline data encrypted at rest, biometric/PIN unlock for sensitive data

### Responsive Design Strategy

Single React frontend adapts to all screen sizes:

- **Desktop** (1200px+) — Full workspace: sidebar navigation, split panes, keyboard shortcuts
- **Tablet / Wall dashboard** (768-1200px) — Touch-optimized widgets, simplified navigation, ambient display mode
- **Mobile** (< 768px) — Card-based layout, bottom navigation, capture-first UX, large touch targets (12+ age accessibility)

### Implementation Considerations

- **Shared codebase** — One React frontend, one Tauri project targeting 5 native platforms + web. Platform-specific behavior via Tauri plugin APIs with graceful degradation on web (no keychain, no tray, no auto-start).
- **Web fallback** — Features unavailable in browser (notifications, keychain, deep links) degrade gracefully. Web push notifications as partial substitute for native push.
- **Testing matrix** — Each release validated on macOS, Windows, Linux, iOS, Android, and major browsers (Chrome, Firefox, Safari). Automated CI for all targets.

## Project Scoping & Phased Development

### MVP Strategy & Philosophy

**MVP Approach:** Platform MVP — establish the foundational data engine first, then layer domain value incrementally. Each milestone is independently useful and deployable.

**Resource Model:** Solo developer initially, with architecture designed for future contributors. Open-source GPL v3 with plugin architecture enables community participation from J3 onward.

**Dashboard Philosophy:** The wall dashboard is introduced as a basic static page in J1 and progressively enriched at each milestone — new widgets become available as the features they display are built. It is not a late-stage feature but a continuously evolving surface.

### MVP Feature Set (Phase 1 — J1: Core Editor)

**Core User Journeys Supported:**
- Journey 1 (Power User) — partial: database creation, property typing, local views, block editor. No capture pipeline or LLM yet.

**Must-Have Capabilities:**
- Block editor (ProseMirror) with full content type set (text, headings, lists, images, embeds, code, tables, toggles)
- Structured databases with typed properties (Text, Number, Date, Boolean, Select, Multi-select, Relation, File)
- Type/Decorator/Tag data taxonomy system
- Semantic tags on properties (`is-deadline`, `is-event`, `is-location`, `is-amount`, `is-person`, `is-status`)
- Local views: table, kanban, calendar, gallery, timeline
- Zanzibar-style permissions (core model — owner/editor/viewer, household groups)
- Basic static dashboard (single page, manual widget layout — displays data from existing databases)
- Tauri 2.x shell (desktop + mobile) + React 19/TS frontend (urql, shadcn/ui) + Rust/Axum backend + PostgreSQL
- Three-tier encryption model (zero-knowledge, server-encrypted, at-rest)
- System integrations: native notifications, tray icon, auto-start, keychain, deep links

**Explicitly deferred from J1:**
- No capture pipeline (photo, voice, email sync)
- No LLM integration (local or micro)
- No global transversal views (cross-database queries)
- No CalDAV/CardDAV
- No offline/sync (single device, LAN only)
- No domain plugins

### Post-MVP Features

**Phase 2 — Foundation Enhancement (J2 + J3):**

- **J2 — Killer feature:** Global transversal views + unified calendar + CalDAV/CardDAV server. Dashboard gains: calendar widget, cross-database list widgets.
- **J3 — Pain point #1:** Finance plugin + capture pipeline (photo, email forward) + event-root deduplication. Dashboard gains: pending invoices widget, financial summary widget. First validation of plugin architecture.

**Phase 3 — Intelligence Layer (J4 + J5):**

- **J4 — AI native:** Local LLM + query engine + automation workflows with risk-based validation (4 tiers). Dashboard gains: natural language query widget, automation status.
- **J5 — Offline & multi-device:** 3-zone networking (LAN/WAN/offline) + CRDT sync + Tailscale tunnel + micro-LLM on client devices. Mobile app becomes fully functional for offline capture.

**Phase 4 — Expansion (J6 + J7):**

- **J6 — Extension:** Domain plugins (IoT/Home Assistant, health, media/Jellyfin, photos/Immich) + enriched dashboard widgets per domain.
- **J7 — Context:** Multi-page dashboards + context-aware switching via automations + external calendar ingestion. Wall dashboard reaches full vision (context-aware, multi-page).

### Dashboard Progressive Evolution

| Milestone | Dashboard Capabilities |
|-----------|----------------------|
| J1 | Static single-page layout, manual widget config, database item lists, basic metrics |
| J2 | Calendar widget (global transversal), cross-database filtered lists |
| J3 | Financial widgets (invoice status, summaries), capture status |
| J4 | Natural language query widget, automation status, AI-suggested layouts |
| J5 | Multi-device sync (wall display always up-to-date) |
| J6 | IoT widgets (temperature, device status), health/media widgets |
| J7 | Multi-page dashboards, context-aware switching (time/location/event) |

### Risk Mitigation Strategy

**Technical Risks:**

| Risk | Mitigation |
|------|------------|
| ProseMirror complexity for solo dev | Start with essential block types, extend progressively. ProseMirror is well-documented with active community. |
| Zanzibar implementation scope | Evaluate existing solutions (OpenFGA, SpiceDB) before building from scratch. MVP can start with simplified permission model. |
| Cross-platform Tauri 2.x maturity | Desktop first (most mature), mobile second. Web always available as fallback. |

**Market Risks:**

| Risk | Mitigation |
|------|------------|
| Solo dev velocity too slow for motivation | Each milestone delivers tangible daily-use value. J1 alone replaces basic note/database needs. |
| No users beyond self | Design for personal use first. Open-source traction is a bonus, not a requirement. |

**Resource Risks:**

| Risk | Mitigation |
|------|------------|
| Solo dev burnout | Modular milestones — each is a natural pause point. No milestone depends on all previous milestones being perfect. |
| Future contributors need onboarding | Plugin architecture (J3+) enables isolated contributions. Clear API boundaries reduce coordination overhead. |
| Scope creep within milestones | Each milestone has explicit "deferred" list. Features not in the milestone spec wait for their designated phase. |

## Functional Requirements

### Content Authoring & Block Editor

- **FR1:** Users can create, edit, and delete pages containing nested blocks
- **FR2:** Users can use a comprehensive set of block types (text, headings H1-H3, bullet lists, numbered lists, toggle lists, images, videos, embeds, code, quotes, dividers, tables, callouts)
- **FR3:** Users can nest blocks inside other blocks (toggle content, page-within-page)
- **FR4:** Users can drag and reorder blocks within a page
- **FR5:** Plugins can register custom block types that appear alongside core blocks

### Database & Structured Data

- **FR6:** Users can create databases with custom typed properties (Text, Number, Date, Boolean, Select, Multi-select, Relation, File, API/Embed, Formula, Rollup)
- **FR7:** Users can assign semantic tags to properties (`is-deadline`, `is-event`, `is-location`, `is-amount`, `is-person`, `is-status`)
- **FR8:** Users can apply decorators to properties and databases (`zero-knowledge`, `encrypted-server`, `encrypted-rest`, `workflow`, `auto-captured`)
- **FR9:** Users can apply behavioral tags to properties (`required`, `indexed`, `shared`, `deprecated`)
- **FR10:** Users can create relations between database entries across different databases
- **FR11:** Users can view databases through local views: table, kanban, calendar, gallery, timeline
- **FR12:** Users can filter, sort, and group database entries by any property
- **FR13:** Each database entry is a page that can contain blocks

### Global Query Engine & Transversal Views

- **FR14:** Users can query across all databases by property type, semantic tag, or free-form query
- **FR15:** Users can create and save global transversal views as first-class objects
- **FR16:** Users can view a unified global calendar that aggregates all entries with date-type properties tagged `is-deadline` or `is-event` from all databases
- **FR17:** The system maintains a global inverted index updated on every write for millisecond query response
- **FR18:** Users can choose between real-time and materialized query execution per saved view

### Capture Pipeline

- **FR19:** Users can capture data via photo/scan with automatic OCR and categorization
- **FR20:** Users can capture data via voice dictation with automatic structuring
- **FR21:** The system can passively sync data from external APIs (email, bank, Doctolib, wearables, IoT devices)
- **FR22:** Users can forward emails, SMS, or WhatsApp messages for automatic ingestion
- **FR23:** Users can mass-import existing documents for initial bootstrap
- **FR24:** The system performs event-root deduplication across multiple capture sources for the same real-world event
- **FR25:** The system assigns confidence scores to automatic categorizations and requests user validation when below threshold
- **FR26:** User corrections to categorizations are fed back as training signals for future captures
- **FR27:** Each capture is stored as an immutable Source; Sources are aggregated into Events

### AI & Automation

- **FR28:** Users can query the system in natural language about their life data and receive accurate, source-attributed answers
- **FR29:** The local LLM can cross-reference data across databases to surface patterns and correlations
- **FR30:** Users can create automation workflows using declarative Trigger → Condition → Action rules
- **FR31:** The LLM can propose new automation workflows in natural language for user validation
- **FR32:** The system classifies workflow risk into 4 tiers (low, medium, high, critical) with appropriate validation requirements per tier
- **FR33:** Users can dry-run high/critical workflows before first execution
- **FR34:** Users can revoke any workflow validation from the audit log at any time
- **FR35:** The micro-LLM on client devices can perform OCR, categorization, and voice structuring offline

### Permissions & Security

- **FR36:** The system enforces Zanzibar-style tuple-based permissions (`object#relation@subject`) at database, page, block, property, view, and dashboard granularity
- **FR37:** Users can define permission groups (e.g., `group:foyer`, `group:famille-elargie`)
- **FR38:** Users can share specific entries or databases with time-limited, scope-restricted links that require no account creation
- **FR39:** Shared links expire automatically and access revocation is logged in the audit trail
- **FR40:** The system enforces three-tier encryption: zero-knowledge (client-only), server-encrypted (with audit), encrypted at rest
- **FR41:** Users can temporarily unlock zero-knowledge data for a single cloud LLM query (punctual unlock with audit log)
- **FR42:** Encryption keys are stored in OS-native secure storage (keychain) and unlockable via biometrics
- **FR43:** The LLM inherits the requesting user's permissions and never accesses data the user cannot see

### Dashboard & Visualization

- **FR44:** Users can compose dashboards from a widget library (text/markdown, database item list, metrics, calendar, object state, charts, embed, image/media, saved global view)
- **FR45:** Users can configure per-user dashboard layouts that persist across sessions
- **FR46:** Dashboards adapt responsively to screen size (desktop, tablet, mobile, wall display)
- **FR47:** Wall dashboards support ambient display mode and kiosk mode with household-safe touch targets
- **FR48:** Plugins can register custom widget types
- **FR49:** The system can switch active dashboard based on automation triggers (time, location, event)
- **FR50:** Users can create multiple dashboard pages with independent configurations

### Calendar & Contacts Interoperability

- **FR51:** The system acts as a native CalDAV server (RFC 4791) and CardDAV server (RFC 6352)
- **FR52:** Users can ingest external calendars read-only (Google Calendar, iCloud, Outlook/M365)
- **FR53:** Ingested calendar events become database entries with semantic tags and appear in the global transversal calendar
- **FR54:** The system handles timezone storage (UTC + original TZ), DST transitions, and iCalendar recurrence rules (RFC 5545)

### Notification & Proactive Alerting

- **FR55:** The system sends native push notifications for proactive alerts (overdue items, missed appointments, IoT alerts, low-confidence captures)
- **FR56:** Users can configure notification preferences per domain (daily digest, real-time push, weekly summary)
- **FR57:** The system supports multi-channel delivery: native push, email digest, Telegram/Signal bot, dashboard alerts
- **FR58:** Notifications are integrated as action types within the automation workflow system

### Offline & Sync

- **FR59:** The system detects network context automatically (LAN, WAN, offline) and adapts behavior
- **FR60:** Users can tag databases with replication policy (`always-offline`, `opportunistic-cache`, `online-only`)
- **FR61:** Offline modifications are queued and auto-synced on reconnection
- **FR62:** The system resolves concurrent modifications via CRDT for compatible types, with versioning fallback and manual resolution for non-CRDT cases
- **FR63:** The system notifies users of sync conflict resolutions

### Platform & System Integration

- **FR64:** The application runs on macOS, Windows, Linux, iOS, and Android via Tauri 2.x, and in any browser via web
- **FR65:** The application provides persistent system tray/menu bar presence on desktop with quick-access actions
- **FR66:** The application auto-starts at system boot on desktop
- **FR67:** The application supports deep links (`devotion://`) for direct navigation from external sources
- **FR68:** Users can export any database in open formats (JSON, CSV, iCal, vCard)
- **FR69:** The system auto-updates via user-initiated click on desktop/mobile; server updates via Docker image pull

### Plugin Ecosystem

- **FR70:** Plugins declare capabilities via a declarative manifest (provides, consumes, permissions)
- **FR71:** Users validate plugin permissions before activation
- **FR72:** Plugins run in sandboxed execution contexts with crash isolation
- **FR73:** Plugins interact via event bus (real-time) and shared databases (persistent data) — no direct plugin-to-plugin calls
- **FR74:** Plugins can add new Tags and Decorators; new Types require core evolution
- **FR75:** The system detects and reports plugin dependency conflicts (duplicate databases, broken dependencies)

### Audit & Compliance

- **FR76:** The audit log is a first-class, write-protected, queryable database recording all access to server-encrypted data, permission changes, workflow executions, and guest access
- **FR77:** Users can export their complete data at any time in open formats (data portability)
- **FR78:** The system transmits zero telemetry or data to external servers unless explicitly configured by the user

### Personal Life & Social

- **FR79:** Users can maintain a personal CRM database tracking relationships, interaction history, and contact context
- **FR80:** Users can keep a private journal with AI-powered retrospective ("one year ago you wrote this", pattern detection over time)
- **FR81:** The system generates automated daily briefings (weather, schedule, pending tasks, overdue items) delivered via notification or dashboard
- **FR82:** Users can create material inventory databases with linked purchase invoices, warranty dates, and maintenance history

## Non-Functional Requirements

### Performance

- **NFR1:** Block editor interactions (typing, drag, reorder) complete with < 50ms perceived latency
- **NFR2:** Cross-database queries via the global inverted index return results in < 500ms for datasets up to 100,000 entries
- **NFR3:** Local views (table, kanban, calendar) render in < 1 second with up to 10,000 entries
- **NFR4:** Capture pipeline processes a photo/scan from OCR to indexed entry in < 60 seconds
- **NFR5:** Dashboard widgets refresh with < 2 seconds latency from data change to display update
- **NFR6:** LLM natural language queries return responses in < 10 seconds on recommended hardware (RTX 3060+, 30B model)
- **NFR7:** Application cold start (Tauri desktop) in < 5 seconds; web SPA initial load in < 3 seconds

### Security

- **NFR8:** All data encrypted at rest (Level 3 minimum); all network traffic encrypted in transit (TLS 1.3)
- **NFR9:** Zero-knowledge data (Level 1) is never decrypted outside the client device — server, LLM, and backups see only ciphertext
- **NFR10:** Server-encrypted data (Level 2) access is logged with timestamp, user, and action in the write-protected audit log
- **NFR11:** Shared access links use cryptographically secure tokens with enforced expiry; no enumeration possible
- **NFR12:** Biometric authentication (Touch ID, Face ID, Windows Hello, fingerprint) required for sensitive data access on client devices
- **NFR13:** Zero external telemetry; no network requests to any server not explicitly configured by the user
- **NFR14:** Punctual unlock for cloud LLM access to zero-knowledge data requires explicit per-query user action and is logged with full audit trail

### Reliability & Data Integrity

- **NFR15:** Zero data loss — all captures are append-only (immutable Sources); database writes are journaled
- **NFR16:** Automated daily backups with configurable retention policy; backup integrity verified on creation
- **NFR17:** Offline modifications are queued with conflict-free resolution (CRDT) for compatible types; no silent data loss on sync
- **NFR18:** API connector failures degrade gracefully — cached data remains accessible, clear error reporting, no silent failures
- **NFR19:** Plugin crashes are isolated — a failing plugin cannot corrupt core data or crash the application
- **NFR20:** Database migrations are automatic, atomic, and rollback-capable on version upgrades
- **NFR21:** System operational overhead < 30 minutes per month of manual maintenance

### Accessibility & Usability

- **NFR22:** Interface usable by household members aged 12+ without training — simplified views with large touch targets (minimum 44x44px)
- **NFR23:** Wall dashboard readable at 2-meter distance — minimum font size 16px, high-contrast default theme
- **NFR24:** Responsive layout adapts to all screen sizes: desktop (1200px+), tablet (768-1200px), mobile (< 768px)
- **NFR25:** Core interactions (add to list, check schedule, control IoT) achievable in ≤ 3 taps/clicks from any entry point
- **NFR26:** Support for system-level dark/light mode preference across all platforms

### Integration & Interoperability

- **NFR27:** CalDAV/CardDAV server passes RFC 4791 / RFC 6352 compliance tests (CalDAVTester or equivalent)
- **NFR28:** iCalendar recurrence handling passes RFC 5545 compliance with EXDATE, occurrence overrides, and timezone-aware DST transitions
- **NFR29:** External API connectors implement health monitoring with configurable alerting on failure; degraded mode with cached data within 5 seconds of upstream timeout
- **NFR30:** Data export in open formats (JSON, CSV, iCal, vCard) produces valid, standards-compliant files importable by third-party tools
- **NFR31:** Plugin API maintains backward compatibility within major versions — plugins built for v1.x work without modification across all v1.x releases

### Data Growth & Long-Term Viability

- **NFR32:** System performs within stated targets with 10+ years of accumulated personal data (estimated 500,000+ entries, 1TB+ storage)
- **NFR33:** Global inverted index rebuild completes in < 5 minutes for full re-indexing of 500,000 entries
- **NFR34:** Materialized views for frequently-used global queries (e.g., global calendar) update incrementally, not via full recomputation
- **NFR35:** Storage footprint for metadata and indexes grows sub-linearly relative to raw data volume
