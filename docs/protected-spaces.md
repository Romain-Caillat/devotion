# Protected spaces

**Status**: design. The unlock it rests on passed its trial on the owner's Mac and is being built
in the app; no space exists yet. Direction agreed with the owner on 26 December 2026; points
marked *proposed* are not confirmed yet.
**Tickets**: `access/unlock-in-installed-app`, `access/encrypt-whole-pages`,
`dashboards/unlock-protected-widgets`, `intelligence/lend-to-agents`, `capture/collect-finances`.

A protected space is a page whose whole content (sub-pages, databases, entries, files) is
encrypted on the person's devices. The server stores it and cannot read it. It extends the
protection per field and per file described in `docs/security-model.md`, which stays.

## The case that drives it

The owner wants Devotion to collect bank transactions, payslips and everything else about their
money, then use it for statistics and tax returns.

- Collection runs while the owner is away.
- Nobody reads the data without Face ID or a YubiKey, **including someone live on the server**.
- No language model reads it, unless the owner lends it for a while.
- An ordinary dashboard can hold finance widgets. They stay locked while the others show.

Field protection does not fit: in a payments database almost everything is sensitive, down to the
merchant's name. A server-side lock (Face ID before the server answers) does not fit either: the
server would still read everything.

## The rule

> Protected data leaves a space only by a gesture of its owner, towards a recipient they name,
> for a scope and a duration they set.

It applies to a model, a widget, an export and, later, a household member. Two consequences:

- **Protection follows the data**, never the screen that shows it. A dashboard has no level.
- **Inside a space, work happens on the device**: search, filters, sorts, formulas, totals.

## What it protects against

| Attacker | Result |
| --- | --- |
| Someone live on the Devotion server, root in its container included | Reads no content. Sees the metadata below |
| Stolen session, unlocked phone left on a table | Sees locked spaces, unless one is open |
| An agent through `/api/mcp`, the server's assistant | Nothing |
| Root on the Proxmox host | 🔴 **Not covered for collected data**: the collector's memory and bank access are readable there |
| A compromised device of the owner, while a space is open | 🔴 Not covered |

**The server still sees** how many records a space holds, their size, when they arrive and
change, and which dashboard points at which space.

**A live attacker can still** delete, withhold or replay encrypted records. Signatures (see
*Keys*) stop forgery; a record counter kept on the device should reveal missing or replayed ones.
How far to go is settled in `access/encrypt-whole-pages`.

## Where a space opens

**In the installed app only**, by Face ID, Touch ID or YubiKey. In a browser the page itself comes
from the server, so a live attacker could serve one that steals the key. The browser shows the
locked space with "Open in the app".

The app must therefore not come from the server either: its builds and updates are signed
elsewhere, and it never runs code the server sends.

### Why the app needs its own unlock

Before `access/unlock-in-installed-app`, the installed app could open no key.

- The app's page is `tauri://localhost`, so the system refuses it the passkeys bound to the
  server's domain (`MEMORY.md`, *The installed app never runs WebAuthn in its own page*).
- The browser's unlock (`front/src/lib/crypto/prf.ts`) needs those passkeys. So Secret fields
  opened in a browser only, and YubiKey fields, refused in a browser, opened nowhere.
- The iPhone sign-in sheet is no way around it: it shows a page from the server.

What replaces it is native code in the Tauri shell:

| Gesture | Mechanism | State |
| --- | --- | --- |
| Touch ID on the Mac | A Secure Enclave key, usable only after a biometric check, kept as an opaque file | Works in the app |
| YubiKey on the Mac | CTAP2 `hmac-secret` spoken over USB by the Rust side | Works in the app |
| Face ID on the iPhone | Same code as Touch ID | Written, 🔴 NON MESURÉ on an iPhone |
| YubiKey on the iPhone | NFC or USB-C | Later, not in the first version |

**The trial, 26 December 2026** (two small programs, not kept): the owner reports that every
step passed on their Mac. The output was not kept, so the macOS version and the chip are unknown.

- Both programs were built on that Mac and run from a terminal, without entitlements and without
  the Keychain.
- **What the Mac app does with it** (tried on that Mac the same day, every step passed, reported by
  the owner):
  the YubiKey answers over USB for the passkeys it already holds, so the copies made in a browser
  open as they are and the server changes nothing. Touch ID opens a copy of `K_secret` kept on
  that Mac only, made after opening the key once with a YubiKey or the recovery card. It never
  opens YubiKey fields.
- **The iPhone app** keeps the same copy, opened by Face ID. It has no YubiKey to fall back on, so
  the recovery card is the only way to turn Face ID on, or on again after Face ID was set up
  anew. It opens no YubiKey field, and leaves passkeys and the card to the Mac app or a browser.

## Keys

```
Face ID / Touch ID ─┐
YubiKeys ───────────┼─ each unwraps ─► K_spaces ─ unwraps ─► private key of each space
Recovery card ──────┘                  (one per person)        its public key only encrypts
```

- **Each space has a key pair.** The public key encrypts; the private key reads. That is what
  lets a collector file records while the owner is away, without being able to read them back.
- **`K_spaces` is a new key, not `K_secret`.** `K_secret` opens in a browser: a trapped page would
  take the spaces with it. For the same reason the spaces have their own recovery card, and its
  words are only ever typed in the installed app.
- **Records are signed** by who wrote them: one of the owner's devices or a collector they
  approved. Anyone holding the public key could otherwise slip in false entries.
- **Private keys stay on the Rust side** of the app where possible. The web view gets the
  decrypted records it shows, never a key.
- The construction comes from a reviewed library (HPKE, RFC 9180, *proposed*), not from our own
  assembly.

**First version**: Face ID, Touch ID and YubiKey open the same spaces. A space that only a YubiKey
opens would need a second root key; it is left out until asked for.

**Losing everything**: the spare YubiKey or the recovery card brings `K_spaces` back. Without
either, the content is lost, by design. A space cannot be created before one of the two exists.

## What is encrypted

Titles, page bodies, cell values, files with their names, **column names, select options, views
and filters, and the settings of any widget that reads the space**. Otherwise an ordinary
dashboard would say "sum of Salary where Employer is…" in clear.

The server keeps ids, the parent link, dates, sizes and the space's display name, which its owner
chooses knowing it is readable (*proposed*: "Finances", with a padlock).

Other people see nothing, not even the padlock, as for any object they cannot read.

## What stops working in a space

| Today, on the server | In a space |
| --- | --- |
| Search, semantic index | Search on the device, over opened spaces |
| Filters, sorts, formulas, rollups | Computed on the device |
| Live co-editing, merged by the server | None in the first version: one person, last write wins with the other version kept |
| Page history, trash | Kept as encrypted versions |
| CalDAV, CardDAV, clear export | None |
| Reading a photo or PDF with the server's model | None, unless lent (below) |
| Share links, wall displays | None |

**First version**: one person, new empty spaces, created and edited in the app. Moving existing
pages in is separate work: their clear copies must also leave the history, the trash, the live
documents and the indexes, and backups keep them until they expire.

**The device's offline copy** holds these records still encrypted under the space's key. The
vault's own key (`K_cache`) needs no gesture, so it is not enough.

**The web view needs a content security policy.** It has none today (`"csp": null` in
`src-tauri/tauri.conf.json`), so an injected script could send opened data anywhere.

## Dashboards

The dashboard stays ordinary. Each widget takes the protection of its source.

```
┌ Calendar ─────────┐ ┌ Tasks ────────────┐
│ shown             │ │ shown             │
└───────────────────┘ └───────────────────┘
┌ Finances 🔒 ──────┐ ┌ Finances 🔒 ──────┐
│ [ Unlock ]        │ │ [ Unlock ]        │   one gesture opens both
└───────────────────┘ └───────────────────┘
```

- A locked widget shows the space's name and a button: no title of its own, no number, no size
  that hints at one.
- One gesture opens every widget of the owner's spaces, for 15 minutes or until the screen sleeps.
- Totals are computed on the device. The current metric widget stops at 1,000 entries; a sum of
  payments that stops silently is wrong, so spaces read every record.
- A wall display never opens a space.

## Lending to a model

Nothing by default. The owner lends, from the app:

```
What    Payments 2026, Payslips        (chosen databases, or totals only)
Rights  read / read and create pages
For     30 minutes, or until "Stop"
To      Claude on this Mac
        └─► Face ID or YubiKey
```

A banner with "Stop" stays visible, and a log on the device lists what was read. Pages the model
creates are encrypted in the space.

| Path | Used by | Does the server see the data? | When |
| --- | --- | --- | --- |
| **Local**: the Mac app serves the MCP tools itself | Claude Desktop, Claude Code, a local model | No | First |
| **Remote**: `/api/mcp`, as today | Claude on the web or the phone | 🔴 **Yes, everything read during the loan** | Later, with that warning before the gesture |

- The local server listens on the loopback address only and asks for a token made for the loan,
  since any program on the Mac can reach it.
- **A loan has its own lifetime.** The current session closes when the window is hidden, which
  happens as soon as Claude is in front. The loan is held by the Rust side; the lent databases
  are readable by it alone, and the rest of the space locks as usual.
- ⚠️ Stopping prevents new reads. It takes nothing back: what the model received stays in the
  conversation and, for an online model, with its provider. Lending totals or one year rather than
  everything is the real protection.

## Collecting

```
Bank, payslips ─► Collector (its own container) ─► Devotion ─► the app
                  encrypts with the public key,    stores      opens
                  signs, forgets                   ciphertext
```

- **The collector lives outside Devotion**, like `knob-hub`: its own container, no login from
  Devotion, a firewall that only lets it out to its sources and to Devotion's deposit address.
- **It can only file.** Its token creates records in one space; it reads and changes nothing.
- **The public key is installed by hand**, checked by its fingerprint shown in the app. Fetched
  from Devotion, a live attacker could hand over their own and read everything filed from then on.
- 🔴 **It is the weak point.** It sees the data in clear on arrival and holds the bank access, so
  whoever controls it can also ask the bank for past transactions. Its access must be read-only.
- **Duplicates**: it cannot read what it filed. It keeps keyed fingerprints of transactions, and
  the app settles the remaining doubts once open.
- **Payslips by mail**: mails copied into Devotion are readable by the server
  (`docs/mailboxes.md`). They must reach the collector without that copy, or the space protects a
  second copy of something already readable.
- ⚠️ A bank aggregator, if one is needed, sees the transactions too.

How to reach the bank and where payslips come from are open, see `capture/collect-finances`. A
file import made in the app needs no collector and comes first.

## Order

`access/unlock-in-installed-app -> access/encrypt-whole-pages -> dashboards/unlock-protected-widgets -> intelligence/lend-to-agents -> capture/collect-finances`

The first one decides the rest. If neither Face ID nor a YubiKey can release a key in the app,
the promise "even the server cannot read" does not hold and this design is reopened.

## Decided with the owner, 26 December 2026

- The threat to cover is someone live on the server, not a stolen database.
- No model reads a space by default. The owner chooses which one may, a Claude MCP client
  included, for as long as the work takes.
- Face ID or YubiKey opens a space.
- A dashboard has no level; only the widgets reading protected data are locked.

## Proposed, to confirm

- Spaces open in the installed app only, never in a browser.
- The local path first for loans; the remote one later.
- One person per space in the first version, no household sharing.
- The space's display name stays readable by the server.
