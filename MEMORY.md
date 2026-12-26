# Decision log

Decisions in chronological order, oldest first. An entry is never rewritten: a later decision that
contradicts it is appended and added to *Reversals*. The rules in force are in `docs/rules/` and
`docs/platform/`: do not read this log to know how to code.

This log starts from the decisions dated in the old backlog. The rules and traps this file used to
hold are now platform sheets: [old headings and their sheet](docs/archive/before-doc-kit/README.md).

## Reversals

| Original decision | Reversing decision |
|---|---|
| Protection applies to fields and files (2026-09-27) | Whole pages may be protected later (2026-10-01), not built |
| The assistant is built inside Devotion, no outside agent (2026-10-01) | Outside agents are let in (2026-10-28) |
| Mails live apart, as plain text (2026-10-01) | Mails show their layout (2026-10-02) |
| Filing the sent copy is left to the provider (2026-10-02) | iCloud exception (2026-10-02) |
| The API stays off the internet (2026-11-13) | Only the agents' door is public (2026-11-24) |
| Widgets may overlap freely | Widgets step aside (2026-12-25) |

## Entries

Format: decision, why, cost, where it lives.

### 2026-09-26 No sign-in password

Passkeys and approval by a trusted device replace the password and its throttling, which let a stranger lock the owner out. Cost: passkeys are bound to the server's address. See [no-sign-in-password](docs/rules/sign-in/no-sign-in-password.md).

### 2026-09-26 A household member enters from their own device

The administrator approves with a passkey, and removing a member deletes the account. Cost: their pages move to the administrator. See [manage-household](docs/archive/tickets/access/manage-household.md).

### 2026-09-27 Protection applies to fields and files

Titles, dates and page bodies stay ordinary, so search and calendars keep working. Cost: a whole page cannot be protected. See [enforce-encryption-tiers](docs/archive/tickets/access/enforce-encryption-tiers.md).

### 2026-09-27 Two protection levels, one key each

Secret opens with any passkey for 15 minutes, YubiKey only in the installed app. "Face ID and YubiKey" and the audited level are dropped. Cost: a hacked server could trap the web page during an open session. See [enforce-encryption-tiers](docs/archive/tickets/access/enforce-encryption-tiers.md).

### 2026-09-27 Recovery by a spare YubiKey and a paper card

Enough while the owner is alone. Cost: the card does not open YubiKey values: both YubiKeys lost means those values lost. See [zero-knowledge-recovery](docs/zero-knowledge-recovery.md).

### 2026-09-27 One live level of embedded pages

Deeper pages show a sentence and Open. Cost: none. See [embed-editable-pages](docs/archive/tickets/editor/embed-editable-pages.md).

### 2026-09-28 Eight offline choices

Last sent wins and the other version is kept 30 days, kept when visited by default, no gesture for the browser's cache key. Cost: the browser's cache key does not protect a stolen disk. See [work-offline](docs/archive/tickets/platform/work-offline.md).

### 2026-10-01 The assistant is built inside Devotion

An outside agent has no native interface and would bring a second permission system. Cost: an engine to maintain. See [work-in-my-space](docs/archive/tickets/intelligence/work-in-my-space.md).

### 2026-10-01 One spending cap for the household, in euros

A task must not empty the owner's key. Cost: a remote model without a price is unusable. See [cap-model-spending](docs/archive/tickets/intelligence/cap-model-spending.md).

### 2026-10-01 Mails live apart, as plain text

A database is shared, a mailbox never is. Cost: layout and pictures are lost. See [sync-mailboxes](docs/archive/tickets/capture/sync-mailboxes.md).

### 2026-10-01 Whole pages may be protected later

A Health page should be protected in one gesture. Cost: no server search, assistant or calendar in these pages. See [encrypt-whole-pages](docs/tickets/access/encrypt-whole-pages.md).

### 2026-10-02 Mails show their layout

Plain text loses what makes a mail readable. The layout is cleaned and shown without scripts. Cost: the frame's safety rests on forbidding scripts. See [read-mails-as-sent](docs/archive/tickets/capture/read-mails-as-sent.md).

### 2026-10-02 Nothing is ever deleted in the real mailbox

Sending is the only write. Cost: filing the sent copy is left to the provider. See [the-real-mailbox-is-never-altered](docs/rules/mail/the-real-mailbox-is-never-altered.md).

### 2026-10-02 iCloud exception: Devotion files the sent copy

ICloud files nothing, seen on the owner's iPhone. Cost: one IMAP append. See [send-mails](docs/archive/tickets/capture/send-mails.md).

### 2026-10-07 A pinned answer is kept for the day

Opening the app must not pay the model again. Cost: it can outlive a withdrawn right by a day. See [cache-model-calls](docs/archive/tickets/intelligence/cache-model-calls.md).

### 2026-10-28 Outside agents are let in

With the assistant's own tools, risk rule and screens, so there is no second permission system. Cost: agents never delete nor rewrite a page. See [open-to-external-agents](docs/archive/tickets/intelligence/open-to-external-agents.md).

### 2026-11-12 Pictures from an agent are downloaded

A remote link breaks with time. Cost: 10 MB each. See [deposit-a-reflection](docs/archive/tickets/intelligence/deposit-a-reflection.md).

### 2026-11-13 The API stays off the internet

The owner refuses to expose it. Cost: claude.ai cannot reach Devotion. See [connect-claude-everywhere](docs/archive/tickets/intelligence/connect-claude-everywhere.md).

### 2026-11-24 Only the agents' door is public

Claude by voice on the phone must reach Devotion. The consent page and the rest stay on NetBird. Cost: four public paths, rate-limited. See [connect-claude-everywhere](docs/archive/tickets/intelligence/connect-claude-everywhere.md).

### 2026-11-24 An agent sees nothing by default

What it reads goes to its provider. Cost: each page is shared by hand. See [share-with-agents](docs/archive/tickets/intelligence/share-with-agents.md).

### 2026-12-25 A plugin is a separate service

Isolation without a WASM runtime. Cost: a plugin only has the parts Devotion can draw. See [plugins](docs/plugins.md).

### 2026-12-25 Widgets step aside

A widget dropped on another moves it. Free overlap is dropped. Cost: holes are never closed. See [deferrals](docs/deferrals.md).

### 2026-12-26 The documentation follows doc-kit

Tickets told what was done, and MEMORY mixed rules with history. Cost: tickets and rules are written in English from now on. See [index](docs/index.md).

### 2026-12-26 Eight tickets are given up

Plugins no longer run inside Devotion, and one alert channel done well comes before several. Cost: no app for other people, no start with the computer. See [dropped](docs/archive/tickets/dropped.md).

### 2026-12-26 Deadlines come before other new features

"Never forget anything" is the first promise, and nothing warns today. Cost: automations and the morning summary wait. See [send-push-notifications](docs/tickets/alerts/send-push-notifications.md).
