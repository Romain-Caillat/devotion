---
title: "Product Brief: Devotion"
status: "complete"
created: "2026-04-11"
updated: "2026-04-11"
inputs:
  - brainstorming-session-2026-04-07-001.md
  - brainstorming-session-2026-04-07-002.md
  - adversarial-review-2026-04-08-001.md
---

# Product Brief: Devotion

## Executive Summary

Devotion is a self-hosted, AI-native personal life platform that replaces the fragmented landscape of specialized apps with a single sovereign database. Built on a Notion-like core (blocks, databases, typed properties, views), it extends through domain-specific plugins to cover finances, home automation, health tracking, document management, calendars, and more — all under the user's complete control.

The insight is simple: organizing your life today means surrendering your data to dozens of opaque SaaS products, each with its own silo. Devotion inverts that model — one self-hosted hub that ingests, organizes, and cross-references everything, powered by a local AI that understands your entire life without ever sending sensitive data to the cloud.

The timing is right: self-hosting infrastructure is mature (Docker, Tailscale), local LLMs are viable, and growing privacy awareness makes data sovereignty a tangible value proposition rather than a niche concern.

## The Problem

Modern digital life is scattered across dozens of disconnected tools. Invoices live in email inboxes, paper receipts in poorly organized folders, medical appointments in one app, home devices in another, passwords in a third. No single place provides visibility across all of it.

**The real cost:**
- **Lost documents** — invoices, contracts, and administrative papers fall through the cracks between physical folders and email archives. Tracking payment status (received, paid, overdue) is manual guesswork.
- **Cognitive overhead** — the constant fear of forgetting something, because nothing is centralized. Each new tool adds another context to maintain.
- **Fragmented smart home** — every connected device has its own app, its own dashboard, its own data silo. No unified view, no cross-device automation.
- **Surrendered sovereignty** — organizing effectively today requires giving personal data (finances, health, habits) to commercial SaaS products with opaque data practices.

People who care about organization face an impossible choice: stay disorganized, or hand their life data to services they don't control.

## The Solution

Devotion is a sovereign personal database with an AI-powered organizational layer:

**Core platform (Notion-like foundation):**
- Block-based editor with full content types (text, headings, lists, images, embeds, code, tables, toggles...)
- Structured databases with typed properties, semantic tags, and cross-database relations
- Local views (table, kanban, calendar, gallery, timeline) and global transversal views — a single calendar that pulls every deadline, appointment, and event from every database in the system

**AI layer (local-first):**
- Local LLM on the home server for sensitive data analysis and cross-domain correlations
- **Conversational personal memory** — the killer AI use case: "When did I last get my car serviced?", "What was the name of the plumber we used in 2024?", "Show me everything related to the kitchen renovation." A local LLM with access to the entire life database becomes the ultimate retrieval tool.
- Embedded micro-LLM on client devices for offline capture (OCR, voice structuring, quick categorization)
- Optional cloud LLM for heavy tasks on non-sensitive data, with explicit per-query unlock for sensitive access
- AI creates and suggests automation workflows in natural language, validated by the user before execution

**Proactive notification system:**
- Devotion actively reaches out — it doesn't wait for the user to check. Push notifications, daily digest, alert escalation for urgent items (overdue invoices, missed appointments, IoT alerts).
- Configurable per domain: daily morning briefing email, real-time push for critical events, weekly financial summary.
- Multi-channel delivery: native push, email digest, Telegram/Signal bot, dashboard alerts.
- Without proactive alerting, the system is passive and contradicts the "effort minimal" principle.

**Omnivore capture pipeline:**
- Passive sync (email, bank, Doctolib, wearables, IoT)
- Voice dictation, photo/scan with automatic categorization
- Email/SMS/WhatsApp forwarding
- Background monitoring and mass import
- Event-root deduplication: multiple sources feed the same real-world event, with priority-based conflict resolution

**Plugin architecture:**
- Domain plugins (Finance, Health, Home Automation, Media, Admin...) built on the core
- Each plugin = database templates + business logic + API connectors + custom blocks/views
- Plugins interact via event bus and shared databases, never direct coupling
- Declarative manifest system (Android-style) for permissions and capabilities

## What Makes This Different

**vs. Notion / productivity apps:** Devotion adds transversal global views (the unified calendar that no productivity app offers), AI-native data processing, IoT integration, and tiered encryption. It's not a productivity tool — it's a life operating system.

**vs. Home Assistant / specialized tools:** Devotion doesn't replace specialized tools — it orchestrates them. As a universal metadata layer, it connects to Home Assistant, Jellyfin, Immich, Vaultwarden via their APIs while maintaining its own indexed copy. If an external tool disappears, Devotion retains the metadata.

**vs. cloud-based solutions:** Full data sovereignty with three-tier encryption (zero-knowledge for critical data, server-encrypted for sensitive, at-rest for general). A local LLM processes sensitive data without it ever leaving the home server.

**The unfair advantage:** No existing product combines a Notion-like structured editor, cross-database query engine, IoT orchestration, AI-native capture, and zero-knowledge encryption in a single self-hosted package. Each feature exists somewhere; the integration is the moat.

## Who This Serves

**Primary user: Tech-savvy homeowner / self-hoster**
Someone who already runs or wants to run self-hosted services, values data ownership, and is frustrated by tool fragmentation. They don't want to spend hours organizing — they want a system that captures and organizes passively while they live their life. "Effort minimal" is existential: if it's complicated, they won't use it.

**Secondary users: Household members**
Family or housemates who need access to shared calendars, shopping lists, home controls, and shared documents — with Zanzibar-style granular permissions ensuring private data stays private. They interact through simplified views and dashboards, not the full admin interface.

**Tertiary: Occasional external access**
Doctors viewing specific health data, accountants accessing financial records, guests controlling home devices — all through time-limited, scope-restricted sharing.

## The Wall Dashboard — Flagship Experience

The connected wall dashboard is the tangible embodiment of Devotion's vision. A wall-mounted display (repurposed tablet, e-ink screen, or old iPad in kiosk mode) showing real-time data from all integrated APIs — temperature, weather, today's schedule, pending invoices, IoT status. It's the first thing you see when you walk through the door and the proof that everything is unified.

Hardware-agnostic by design: any device with a browser can serve as a dashboard. Ambient display mode for always-on screens, interactive mode for touch-capable devices. Household-safe touch targets for family members of all ages.

## Success Criteria

- **Daily utility** — Devotion is the first screen checked in the morning (dashboard with weather, schedule, pending tasks) and the natural destination for any new document, note, or appointment
- **Connected dashboard** — the wall-mounted display is live, connected to all integrated APIs, and genuinely useful to the household
- **Zero lost documents** — every invoice, contract, and administrative paper is captured, categorized, and retrievable in seconds
- **Conversational retrieval** — the AI answers questions about your life data accurately: "when did we buy the washing machine?", "what's the warranty on the TV?"
- **Reduced tool count** — measurable decrease in the number of separate apps used daily for organization tasks

## Scope

**In scope (7-milestone roadmap):**

| Milestone | Delivers |
|-----------|----------|
| J1 — Core editor | Block editor (ProseMirror engine) + databases + typed properties + local views |
| J2 — Killer feature | Global transversal views + unified calendar + CalDAV/CardDAV server |
| J3 — Pain point #1 | Finance plugin + capture pipeline (photo, email forward) + deduplication |
| J4 — AI native | Local LLM + query engine + automation workflows with risk-based validation |
| J5 — Offline & multi-device | 3-zone networking (LAN/WAN/offline) + CRDT sync + Tailscale tunnel |
| J6 — Extension | Domain plugins (IoT, health, media, photos) + static dashboards |
| J7 — Context | Multi-page dashboards + context-aware switching via automations + external calendar ingestion |

**Explicitly out of scope:**
- Reimplementing mature specialized tools (Jellyfin, Home Assistant, password managers) — connect, don't replace
- Mobile-native apps in early milestones — web-first with responsive design, Tauri desktop shell
- Collaborative real-time editing with external users — household multi-user yes, Google Docs-style collaboration no
- Commercial SaaS offering — this is a personal/household tool, not a startup

## Infrastructure & Hardware Requirements

**Server requirements (home server / NAS):**
- The local LLM is the heaviest component. Minimum viable: a machine capable of running a 7B-13B parameter model (16-32GB RAM, GPU recommended but not required with quantized models). For richer correlations and better accuracy, a 30B+ model on a dedicated GPU (RTX 3060+ or equivalent) is recommended.
- Storage scales with usage: documents, photos metadata, and databases are lightweight; file attachments and media metadata can grow. Start with 100GB, plan for 1TB+ long-term.
- The micro-LLM on client devices is a small model (~1-3B parameters) designed for basic tasks (OCR, categorization) — runs on any modern phone or laptop.

**Operational burden — the self-hosting tax:**
- Devotion must minimize its own operational cost. Automated backups, one-click updates, health monitoring dashboard for the system itself.
- Docker Compose as primary deployment — single `docker compose up` to run everything.
- Automated certificate management (Let's Encrypt via Caddy or Traefik).
- Database migrations handled automatically on version upgrades — no manual SQL.
- API connector breakage detection: when an upstream service changes its API, the plugin reports the issue clearly rather than silently failing.
- Goal: less than 30 minutes per month of system maintenance. If running Devotion becomes a chore, it fails its own "effort minimal" principle.

## Vision

**In 2-3 years, if Devotion succeeds:**

As a personal tool, Devotion becomes the invisible backbone of daily life — a system so well-integrated that organization happens automatically. Every document is captured and filed, every deadline is tracked, every device responds, and the AI surfaces insights ("your electricity bill is 30% higher than last quarter — the heating ran more because you were home sick that week"). The dashboard on the wall is the heartbeat of the home.

As an open-source project, Devotion attracts a community of self-hosters who build and share domain plugins — someone creates a plugin for garden irrigation, another for vehicle maintenance, another for pet health tracking. The plugin marketplace becomes the extension point that makes Devotion genuinely universal, driven by real-world needs rather than product roadmaps.

The endgame: your entire organized life runs on hardware you own, processed by AI that never leaves your network, extensible by a community that shares your values. Data sovereignty stops being a compromise and becomes the better experience.
