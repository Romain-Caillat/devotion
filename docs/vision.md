# Vision

**Devotion** is a self-hosted, AI-native personal life platform — a sovereign personal database with a Notion-like core (databases + documents with multi-property support) extended through domain-specific plugins. It replaces fragmented tools with one unified hub covering finances, admin/legal, home automation, health, media, and personal projects.

## Core Values (non-negotiable)

1. **Mental serenity** — offload cognitive burden, never forget anything
2. **Data sovereignty** — self-hosted, user owns everything, no opaque SaaS
3. **Minimal effort** — "you live your life, the tool follows"; passive capture, voice, photo/scan
4. **Reliability over automation** — AI organizes when confident, asks via simple pipeline when in doubt
5. **Full visibility** — single dashboard across all life domains
6. **Ease of use** — if it's complicated, it dies; simplicity is existential

## Architecture Strategy

- **Core** = relational database engine with documents, properties, views, filters (Notion-like)
- **AI layer** = plugged into the core (not plugins), understands everything natively
- **Security layer** = tiered encryption (zero-knowledge for critical data, granular access control)
- **Capture layer** = omnivore pipeline feeding the core (photo, voice, API sync, email forward, background watch)
- **Domain plugins** = Finances, Admin, IoT/Home, Health, Social, Media, Projects — each = views + business logic + API connectors
