# Before doc-kit

`TICKETS.md` and `MEMORY.md` as they were on 26 December 2026. Code comments and migrations that cite
a heading of MEMORY find its new home here.

| Heading in the old MEMORY | Now |
|---|---|
| 1. Layering | [Backend layers](../../platform/server/layering.md) |
| The one documented exception | [Backend layers](../../platform/server/layering.md) |
| Locked read-modify-write: use explicit transactions | [Locked read-modify-write](../../platform/server/locked-read-modify-write.md) |
| Single write source | [SQL first, memory second](../../platform/server/single-write-source.md) |
| Strip-then-merge on JSONB properties | [Strip-then-merge on JSONB properties](../../platform/server/strip-then-merge.md) |
| 404 on deny, never 403 on read | [Unreadable answers 404](../../platform/access/unreadable-answers-404.md) |
| Tokens are never stored raw | [Tokens](../../platform/sign-in/tokens.md) |
| No account enumeration at the sign-in doors | [Sign-in doors](../../platform/sign-in/sign-in-doors.md) |
| The approver types the new device's number | [Sign-in doors](../../platform/sign-in/sign-in-doors.md) |
| The installed app never runs WebAuthn in its own page | [Sign-in from the installed app](../../platform/sign-in/installed-app.md) |
| Refresh tokens are single-use | [Session renewal](../../platform/sign-in/session-renewal.md) |
| Defence in depth on the generic PATCH | [Two write paths check every shape](../../platform/server/generic-patch.md) |
| Depth and volume caps are safety belts, not tuning | [Depth and volume caps](../../platform/server/safety-caps.md) |
| Titles save through `lib/saveQueue.ts`; live bodies never do | [Live page body](../../platform/server/live-page-body.md) |
| Computed columns are never stored, and are computed per reader | [Computed columns](../../platform/server/computed-columns.md) |
| Backups outlive the database they protect | [Backups](../../platform/operations/backups.md) |
| Unused uploads are deleted, a month late | [Unused uploads](../../platform/operations/unused-uploads.md) |
| Protected values: the server never decrypts | [Copies of the protection keys](../../platform/protection/key-copies.md) |
| Protected values: the server never decrypts | [Protected values](../../platform/protection/sealed-values.md) |
| Protected values: the server never decrypts | [Raising and lowering a protection](../../platform/protection/raising-and-lowering.md) |
| Language models: one engine, sealed keys, redacted prompts | [Model engine](../../platform/assistant/model-engine.md) |
| Model spending: counted by the engine, capped for the household | [Model spending](../../platform/assistant/model-spending.md) |
| Questions to Devotion: tools read as the asker, answers kept only in the reader's vault | [Questions to Devotion](../../platform/assistant/questions.md) |
| Assistant tasks: idempotent writes, the risk rule in code | [Assistant tasks: running and undoing](../../platform/assistant/tasks-running.md) |
| Assistant tasks: idempotent writes, the risk rule in code | [Assistant tasks: writing](../../platform/assistant/tasks-writing.md) |
| External agents (MCP): the assistant's tools, a task, its own token | [Calendars served to the phone](../../platform/calendar/phone-calendar.md) |
| External agents (MCP): the assistant's tools, a task, its own token | [Files and images from an agent](../../platform/agents/agent-files.md) |
| External agents (MCP): the assistant's tools, a task, its own token | [The agents' door](../../platform/agents/the-mcp-door.md) |
| External agents (MCP): the assistant's tools, a task, its own token | [What an agent sees](../../platform/agents/agent-rights.md) |
| External agents (MCP): the assistant's tools, a task, its own token | [What an agent writes](../../platform/agents/agent-tasks.md) |
| Plugins: Devotion calls them, and trusts nothing they say | [Plugin calls](../../platform/plugins/plugin-calls.md) |
| Mailboxes: read-only, sealed, guarded, apart | [Copying a mailbox](../../platform/mail/mailbox-copy.md) |
| Mailboxes: read-only, sealed, guarded, apart | [Reading a mail](../../platform/mail/mail-reading.md) |
| Mailboxes: read-only, sealed, guarded, apart | [Sending a mail](../../platform/mail/mail-sending.md) |
| Offline writes: replays, losers, resume points | [Replays seen by the server](../../platform/offline/server-replays.md) |
| Local vault: key, order, held copies | [Local vault](../../platform/offline/local-vault.md) |
| Offline catch-up: answers, not just blocks | [Catch-up and walls](../../platform/offline/catch-up.md) |
| Semantic index lock order | [Semantic index lock order](../../platform/server/semantic-index.md) |
| 3. Data model | [Block storage](../../platform/server/block-storage.md) |
| Wire strings vs enums | [Block storage](../../platform/server/block-storage.md) |
| Serde posture | [Block storage](../../platform/server/block-storage.md) |
| An entry's `dav` key is the contacts app's resource name | [Contacts served to the phone](../../platform/calendar/contacts.md) |
| An embedded page is stored as `synced_block` | [Embedded pages](../../platform/web-app/embedded-page.md) |
| Destructive re-targeting is not supported | [Re-targeting is destroy and recreate](../../platform/server/re-targeting.md) |
| Model | [Permission model](../../platform/access/permission-model.md) |
| Guests: the token IS the grant | [Guests](../../platform/access/guests.md) |
| Deny by default: identity at the door, role at the handler | [Doors: identity, then role](../../platform/access/doors.md) |
| Linked views: reading takes the page AND the source | [Linked views](../../platform/access/linked-views.md) |
| Household members (access/manage-household) | [Household members](../../platform/access/household-members.md) |
| Ordering constraint at boot | [Permission graph upkeep](../../platform/access/permission-upkeep.md) |
| Last-owner protection is direct-level only | [Permission graph upkeep](../../platform/access/permission-upkeep.md) |
| No foreign keys on `object_id` | [Permission graph upkeep](../../platform/access/permission-upkeep.md) |
| React StrictMode ↔ single-use refresh tokens | [Session renewal](../../platform/sign-in/session-renewal.md) |
| Chunk splitting duplicates module-level singletons | [Front-end traps](../../platform/web-app/front-end-traps.md) |
| Plate is upstream, never forked | [Editor](../../platform/web-app/editor.md) |
| Tailwind v4 has no `contain-*` utility | [Front-end traps](../../platform/web-app/front-end-traps.md) |
| Global rem scaling needs a class on `<html>` | [Pages without the app around them](../../platform/web-app/chromeless-pages.md) |
| Chromeless surfaces are routed, not conditioned | [Pages without the app around them](../../platform/web-app/chromeless-pages.md) |
| Grid units are not grid columns | [Dashboard grid](../../platform/web-app/dashboard-grid.md) |
| Realtime must be paused during local edits | [Dashboard grid](../../platform/web-app/dashboard-grid.md) |
| LIKE escaping must be mirrored exactly | [Text search and case](../../platform/server/text-search.md) |
| Case folding is not Unicode-aware | [Text search and case](../../platform/server/text-search.md) |
| mail-parser's `html_to_text` only knows bare tags | [Reading a mail](../../platform/mail/mail-reading.md) |
| `sr-only` inside a scroll area that is not positioned | [Front-end traps](../../platform/web-app/front-end-traps.md) |
| IEEE-754 sums in a finance product | [Computed columns](../../platform/server/computed-columns.md) |
| 6. Conventions | [Error codes](../../platform/server/error-codes.md) |
| 6. Conventions | [Interface text](../../platform/web-app/interface-text.md) |
| 6. Conventions | [Item menus](../../platform/web-app/item-menus.md) |
| 7. Standing deferrals | [Standing deferrals](../../deferrals.md) |
