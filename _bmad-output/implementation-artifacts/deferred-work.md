# Deferred Work — Post-MVP / Future Epics

Items identified during Epic 1 gap analysis (2026-04-11) that are deferred to later milestones.

## Deferred from: code review of story-2-2-semantic-tags-decorators-behavioral-tags (2026-04-16)

- **All REST endpoints (pages, blocks, collections, files, properties) are unauthenticated — IDOR risk** — no auth infrastructure exists. Creating properties/tags requires no session/token. Applies to ALL routes, not just Story 2.2. Requires a dedicated auth epic (JWT/session extractor + middleware + user model). [back/src/main.rs, all REST handlers]
- **Controlled `<details>` race + `onToggle` stray events on popover unmount** — React 19 controlled `<details>` is fragile; the current `advancedOpen` state + `onToggle` workaround is acknowledged in Dev Notes. No concrete reproduction yet; revisit if test flakes appear. [front/src/features/database/PropertyEditor.tsx:243-250, 1536-1543]
- **`TagChipField` `onChange(next)` cannot use functional updater — stale closure on rapid back-to-back chip toggles** — speculative under React 19 batching; convert `onChange` to accept `(prev) => next` if a real-world drop-tag bug surfaces. [front/src/features/database/TagChipField.tsx:35-41]
- **Mid-air collision: another tab deletes/renames a property while `editingProperty` is open → 404 with no UI affordance to recover** — multi-tab concurrency outside MVP scope; today the popover stays open and Save 404s repeatedly. Belongs with the broader optimistic-concurrency story. [front/src/features/database/PropertyEditor.tsx:148-156, TableView.tsx]
- **No optimistic-concurrency token (ETag/version) on schema mutations** — cross-cutting concern broader than this story; the same gap exists for Story 2.1's POST. Add when sharing/multi-tab editing arrives. [back/src/api/rest/collections.rs]
- **Removing `tabIndex={0}` from `<th>` regresses Story 2.1's "header reachable for read-only screen-reader scan"** — every column header now promises an Edit action via the new `<button>`; users wanting to just read the column name still have to tab through the action button. Needs UX/a11y design discussion. [front/src/features/database/TableView.tsx]
- **`<legend>` inside `border-0` fieldset may be inconsistently announced by some AT despite axe-core passing** — speculative; revisit if VoiceOver QA surfaces it. [front/src/features/database/TagChipField.tsx:44]
- **No `max-h` / overflow on the chip flex container — overflows the popover when FR74 plugin tags arrive** — paired with FR74 (plugin-contributed tags), itself deferred. Add when the plugin-tag epic lands. [front/src/features/database/TagChipField.tsx:46]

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
