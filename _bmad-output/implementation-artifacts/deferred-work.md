# Deferred Work — Post-MVP / Future Epics

Items identified during Epic 1 gap analysis (2026-04-11) that are deferred to later milestones.

## Deferred from: code review of story-2-1-create-database-with-schema (2026-04-13)

- **Rename `db::list_page_tree` to reflect that it returns pages AND collections** — the function name is acknowledged-wrong in its own doc comment. Renaming touches the REST handler, GraphQL resolver, frontend client, and several tests. File when the next refactor sweep on the sidebar tree happens.
- **Real concurrency test for `add_property`** — the current `add_property_round_trip_preserves_order` test runs sequential `oneshot` calls. A genuine race test needs `tokio::join!` with two parallel adds against the same collection. Belongs with whichever fix lands for the schema race window decision item.
- **Byte-length cap on property names (currently character cap only)** — `chars().count() > 128` accepts up to ~512 bytes for wide codepoints. No current downstream byte-length constraint, so this is purely future-proofing. Add when we ship CSV/iCal export or any text-typed downstream that cares about byte length.

## Page Features (post-MVP)

- **Page history / version history** — timestamped snapshots, browse & restore previous versions. Requires backend versioning infrastructure (append-only log or snapshot table). Target: J3+ milestone.
- **Page analytics** — word count, view count, last viewed/edited timestamps. Requires analytics tracking infrastructure. Target: post-MVP.
- **Full-width / small text toggle** — per-page setting to toggle between narrow (720px) and full-width content layout, and between normal and small font size. Minor UX polish.
- **Font selection** — per-page font choice (Default/Serif/Mono). Minor UX polish.

## Multi-User Features (requires auth system)

- **@mention person** — `@name` inline mention that notifies the mentioned user. Requires user authentication and notification system (Epic 3+).
- **Real-time collaboration cursors** — show other users' cursor positions. Plate CursorOverlayKit is installed but needs Yjs backend. Target: Story 1.12 + Yjs infrastructure.
- **Sharing & permissions** — share pages with specific users, permission levels, public sharing. Requires Zanzibar permission system (architecture spec). Target: J2 milestone.
- **Page lock** — prevent accidental edits. Requires permission system.

## Infrastructure (future milestones)

- **Web clipper** — browser extension to clip web pages into Devotion. Requires browser extension development. Target: post-MVP.
- **Mobile-specific UI** — bottom nav, FAB capture, swipe actions, simplified toolbar. Target: J3 (mobile milestone).
- **Notion-style automations** — database triggers + actions. Target: J5+ (automation milestone).
- **Connections / integrations** — Slack, GitHub, Google Drive, etc. Target: post-MVP plugin system.
