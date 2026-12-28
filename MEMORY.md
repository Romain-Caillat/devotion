# MEMORY — Durable decisions, invariants, and traps

Long-lived knowledge for Devotion. Read this before touching the
backend, the permission layer, or the editor.

**What belongs here:** rules that outlive a ticket — architectural
constraints, invariants that are load-bearing, decisions that were
argued and settled, and traps that already cost someone a day.

**What does NOT belong here:** work to do (→ `TICKETS.md`), narration
of what was built (→ `archive/tickets/`), API documentation (→ code).

Rule of thumb: if it stops being true when a ticket closes, it is not
memory. If someone would re-litigate it in six months, it is.

---

## 1. Layering

Backend layers: `api/` → `services/` → `db/`.

- `api/` — HTTP shape only: body structs (`deny_unknown_fields`),
  extraction, status codes. No business rules.
- `services/` — all business rules: type checks, validation,
  permission checks, cross-record constraints. Kind-aware code lives
  here.
- `db/` — thin SQL adapter. Takes primitives (`&str`, `Uuid`,
  `&[Uuid]`). Knows nothing about block kinds.

### The one documented exception

`db::blocks::with_schema_locked` performs a
`block_type == BlockType::Collection` check inside `db/`, after a
`SELECT ... FOR UPDATE` row lock. It has to live there:

1. Collection schema mutations need a transactional
   read-modify-write under `FOR UPDATE` to close the lost-update race.
2. Hoisting the type check to `services/` requires a separate read
   before the transaction, re-introducing a TOCTOU window where a
   concurrent block-type change could let a non-collection slip past.
3. Reviewed by 3 reviewers, unanimous: keep the check inside the
   locked transaction.

**Do not "clean up" this exception.** Read the rationale inline in
`back/src/db/blocks.rs::with_schema_locked` first. It is the only
sanctioned `db/` ↔ `services/` violation; every attempt to add a
second one has been rejected.

### Locked read-modify-write: use explicit transactions

For any new locked read-modify-write that is *not* a schema mutation,
use the explicit-transaction primitives, each taking
`&mut Transaction<'_, Postgres>`, with the caller owning the commit:

- `lock_block_in_tx` — locks a block row, checks its expected type
- `create_block_in_tx`
- `list_collection_views_in_tx`
- `set_sort_orders_in_tx`
- `merge_block_properties_in_tx`

The closure form `with_block_locked(pool, id, expected_type, mutate)`
was attempted and **abandoned**: binding the mutate closure to
`sqlx::Transaction<'_, Postgres>` required
`unsafe { mem::transmute }` on the tx lifetime. Do not retry it
without a new sqlx capability.

---

## 2. Load-bearing invariants

Break one of these and the failure is silent, not loud.

### Single write source

**SQL writes happen FIRST (durability). In-memory mutations SECOND
(perf cache).**

Applies to every `PermissionGraph` mutation. Consequences, by design:
- SQL fails → the graph is untouched. Correct.
- In-memory fails → the SQL row stays; operational drift is detected
  at the next `build_from_db`. Acceptable.
- For cascades: the SQL transaction **commits**, then the in-memory
  removals fire. Never interleave.

### Strip-then-merge on JSONB properties

Any partial update of `blocks.properties` must strip the keys it owns
and merge the rest back **preserving every other key**. Getting this
wrong causes silent data loss on `title` or `schema`.

Canonical implementations: `set_view_config` (also strips
`hiddenProperties` and `hiddenOptions`; a new view key goes in its
strip list, in `set_view_config_any_state_in_tx`'s and in
`view_service::CONFIG_KEYS`), `set_collection_active_view_raw`,
`write_layout_in_tx`.

### 404 on deny, never 403 on read

An object the caller cannot read returns **404**, identical to a
non-existent object. No existence leak. A guest out of scope sees
exactly what a stranger sees.

`403` is reserved for *authenticated and visible but insufficient
role* on a mutation (grant/revoke/share).

### Tokens are never stored raw

Session tokens and share tokens are stored as **HMAC-SHA256** hashes
(key from `DEVOTION_TOKEN_HMAC_KEY`; per-process random + warning if
absent). A database dump must never yield a usable token.
There are no user-chosen passwords: pairing codes, recovery links, CalDAV app
passwords and new-device request secrets are random and stored as the
same HMAC; passkeys store only public keys.
A token minted outside the server process (`devotion-server recover`) must refuse without `DEVOTION_TOKEN_HMAC_KEY`: each process's fallback key is random, so the server would never recognise it.

### No account enumeration at the sign-in doors

Passkey sign-in names no account (the authenticator says whose
credential it is). Asking a trusted device answers an unknown email
exactly like a known one, with a request that can never be approved.

### The approver types the new device's number

The approving device never receives the new device's number: it types
it to get the step-up challenge (four digits, three misses per request,
counted under the row lock). Sending it back would make typing theatre.

### The installed app never runs WebAuthn in its own page

Its page is `tauri://localhost`, not the server's domain: the platform
refuses the passkeys bound to that domain there (access/sign-in-from-app).
The iPhone app signs in through the system sheet on `/app-sign-in` and a
one-time code bound to the app's secret (PKCE S256), traded at
`/api/auth/app-sign-in/exchange`. Never widen the `devotion://` link
handler for it (the sheet catches its own return; `app_link.rs` keeps
accepting `open/…` only), and never keep the code anywhere but the
in-memory ceremony table.

The Mac app reaches a YubiKey over USB instead (`security_key.rs`,
`front/src/lib/nativeUnlock.ts`, access/unlock-in-installed-app). No
browser checks the domain there: `checkedRpId` does, against the address
typed on the first-run screen. Never take the origin or the domain from
the server's answer alone, and never drop the PIN tries floor. The Touch
ID copy (Face ID on the iPhone) holds the Secret key only, never the
YubiKey key. The iPhone app has no other way in: only the recovery card
turns Face ID on there.

### Refresh tokens are single-use

Refresh rotates under one transaction: revoke old + insert new.
Defends against refresh-token theft. **Consequence:** any code path
that can fire two concurrent refreshes will log the user out — see
the React StrictMode trap below ("React StrictMode ↔ single-use
refresh tokens").

A token rotated less than `REFRESH_REUSE_GRACE_SECONDS` (60 s) ago
still renews: it rotates the live end of its chain (tabs sharing the
cookie, a response lost while the server went down). Past the window
it is a replay and ends the sign-in. A chain ended by sign-out or a
revoked device gets no grace.

Client side, only a **401 on refresh** signs out. A refresh with no
answer (network, 502/503/504) is retried with backoff inside the one
shared `refreshSession`; a request that still cannot renew fails with
503 `SESSION_UNAVAILABLE`; the restore on load waits for an answer.
Refreshes are serialised across tabs (Web Locks) and a tab hands its
new access token to the others (BroadcastChannel): each rotation
revokes the access token it replaces, so without that the tabs
ping-pong 401s.

### Defence in depth on the generic PATCH

Endpoints with a dedicated validated path (widgets, layout, views)
are *also* reachable through the generic `PATCH /api/blocks/{id}`.
Every shape rule therefore exists twice: once in the specialised
service, once in `block_service::validate_field_values`.

This duplication is **deliberate** (two write paths, different
concerns: DB lookups vs pure shape). It is also a real drift risk —
a rule edited in one place and not the other is a live bug. The
agreed fix is a pure shared shape-checker in `shared/`, with each
layer adding its own concerns on top. Until then: edit both.

### Depth and volume caps are safety belts, not tuning

- `MAX_DEPTH = 64` on every graph walk (`can_access`,
  `can_guest_access`, `descendants`) — warn-and-deny on cap hit.
- `MAX_CASCADE_VISITS = 256` on revoke cascades.
- 200 ids per `blocksByIds` request.
- 1 000 entries client-side aggregation soft cap.

They exist to make a future parent-cycle bug non-fatal. Do not raise
them to "fix" a symptom.

### Titles save through `lib/saveQueue.ts`; live bodies never do

Never call `updateBlock` for `title` / `content` from a component
timer. The queue's timers outlive components (leaving a page flushes,
it never cancels), mirrors unsaved edits in localStorage per user, and
replays them only onto the value they were made on (`base`). Compare
values with `serializeField`: JSONB reorders keys, plain
`JSON.stringify` reports false conflicts. A body goes through the
queue only when no live session runs (`liveBody.contentSaveMode`).

**A page body with a live document has one write source, that server-held document (`live_doc_service.rs`): `content` is derived from it, REST body writes are patched into it, and the client never seeds it nor sends the same edits both as Yjs and as REST (that doubles text).**

Traps around that document, each already cost a review round:
- A REST body write must carry the body it was edited from (`base`
  next to `properties`): the server merges only that writer's changes.
  Without it the body is taken as is, and a stale writer puts back
  everything others typed since.
- Never apply a peer's Yjs update straight to the room's document: yrs
  panics on some updates it decodes fine, and a panic inside a
  transaction half-applies it (its `Drop` commits). Updates are tried
  on the room's shadow copy first.
- Store the document's diff since the last save, never the merged raw
  updates: those keep the characters of text deleted inside the window.
- "Socket connected" is not "saved": the client keeps a local copy of
  every edit until a REST push is answered.

### Computed columns are never stored, and are computed per reader

Formula and rollup values are recomputed on every read and never
written to `blocks.properties`. Every path that returns entries goes
through `view_service::list_filtered_entries(pool, viewer, …)` or
`compute_service::with_computed_values`, **after** hidden relations are
stripped for that reader: a path that skips it drops the cells, a path
that computes before stripping leaks rollup counts of entries the
reader cannot see. Page history stores raw values only; the export's
CSV carries the values computed for the exporting reader, its
`devotion-blocks.json` stays raw.

### Backups outlive the database they protect

`services/backup_service.rs` (see `docs/backup.md`):
- Run status lives in `status.json` **next to the archives**, never in
  a table: the sidebar must still tell the truth when the database is
  what broke. Do not "move it into Postgres".
- Every archive carries `DEVOTION_TOKEN_HMAC_KEY`. Tokens are stored
  as HMACs, so a restore under a different key silently kills every
  share link. Restore prints the key to install on mismatch.
- Archives are written as `*.partial` and renamed last; anything that
  lists backups must ignore `.partial` and `.staging-*`.
- Restore replaces a blank install (no blocks, no uploads) freely and
  needs `--force` otherwise; old uploads are moved aside, not deleted.

### Unused uploads are deleted, a month late

`upkeep_service` deletes an upload once no table has named its id for
30 days. It searches every table except `NOT_KEEPERS`: a new feature
that stores a file id as text, JSON or UUID is covered; one that stores
it in `BYTEA`, or inside ciphertext, is not, and would lose its files
(File columns are not protectable).

### Protected values: the server never decrypts

(access/enforce-encryption-tiers; design in `docs/security-model.md`,
technical appendix.) The server holds no level key and nothing that
derives one: only wrapped copies (`wrapped_keys`), envelopes
(`{v, level, alg, kv, iv, ct, preview?}` in `values`) and encrypted file
bytes. Three rules follow, each silent when broken:
- **Ciphertext is opaque.** Any new server path that reads a cell as data
  (index, filter, sort, formula, DAV, CSV, AI) goes through
  `protected_value::cleartext` and sees the preview only. `->>` on an
  envelope returns the whole object, ciphertext included.
- **The preview is the only clear part.** Never add a clear field to the
  envelope; the validator refuses unknown keys on purpose.
- **Keyless callers never get ciphertext.** Restricted devices and guest
  links get the redacted shape through `hide_unreadable_relations` (the
  one chokepoint every entry response passes); a new route returning
  entries must pass there too. No signed URL for an encrypted file.
- A path that writes a cell back from a reader that only saw the preview
  (CardDAV) must skip protected cells, or it overwrites the ciphertext.
  Client side too: views place a protected cell by its hint
  (`lib/crypto/protect.ts::cellClearValue`), and a drag or reschedule
  of a protected date is ignored, since it would write the date in clear.
- A protected attachment's page node keeps the hint as `name` and the
  public header as `encryption`; the real name lives only inside the
  ciphertext. The page body is ordinary data.
- A passkey copy is bound to the passkey that signed the `manage_keys`
  step-up, never to an id in the body. The last copy of a level's newest
  key is never deleted, directly or through its passkey.
- Two copies in one batch never share a salt: one PRF output must not
  derive both levels' KEKs. One card at a time: a new card copy replaces
  the old one in the same transaction.
- Re-wrapping opens the raw key inside the flow and wipes it in `finally`
  (`lib/crypto/enrol.ts`); never make the session's keys extractable to
  "save a gesture", and never hold raw keys or card words in storage.
- A cell turning protected erases its clear values from history in the
  same transaction; raising a column erases the trash's too. Backups keep
  them until they expire.
- **The key-copy journal carries no key material.** `key_copies_added`,
  `key_copy_removed`, `recovery_card_replaced` hold which passkey, level
  and version only (`key_service::added_details`); never a salt, IV,
  ciphertext, KDF or key id. Same for `column_protection_lowered`
  (column, from, to, confirming passkey): never a value.
- **"YubiKey only" is the browser's word, not a proof.** A YubiKey copy
  (`NOT_A_SECURITY_KEY`), and lowering a YubiKey column
  (`PROTECTION_LOWER_NEEDS_YUBIKEY`), are refused when the signer's
  registration reported a platform authenticator, `internal`/`hybrid`
  transports or the BE flag (`Connection::not_a_security_key`); a passkey
  with nothing recorded (before migration 044) passes. It stops an
  honest mistake (a phone by QR code answers `cross-platform`), not a
  hostile client. Every registration path must store the connection
  (`Connection::reported`): one that does not makes the check pass in
  silence.
- **Lowering a column takes more than raising it.** To ordinary, or
  YubiKey to Secret: owner of the database, a fresh step-up for
  `LowerProtection`, decided under the collection lock
  (`collection_service::lowers`), journaled. Raising stays at write.
- **Protecting an attached file erases the readable copy, so it is
  narrow** (`file_protection_service`): owner of the page only (keys are
  per person: an editor would lock the owner out for good); the erasure
  rewrites only trash, revisions and stored live documents of blocks the
  caller owns, and captures that are theirs or filed into the page
  (`FILE_KEPT_ELSEWHERE`), since the caller writes the body that cites
  the file; every open room is saved before the check and before the
  transaction; a failure after the live swap puts the replaced node back
  (`undo_live_swaps`). Only media nodes become the protected node; a
  link is unwrapped. The client downloads the readable file `no-store`.
- Erasing a capture erases only the examples made from it
  (`document_examples.capture_id`, migration 046); a row with no
  capture id falls back to the old person-and-summary match.
- **"Make ordinary" never goes through the offline queue**: queued, the
  decrypted value would wait in the vault and, refused at replay, be kept
  there as a version to recover. Offline or with a write pending on the
  entry, it is refused before the gesture.

### Language models: one engine, sealed keys, redacted prompts

(intelligence/configure-models, `back/src/services/llm/`.) Each rule is
silent when broken:
- **Provider API keys are sealed with AES-256-GCM under HKDF(`DEVOTION_TOKEN_HMAC_KEY`)**,
  the provider id as associated data (`llm::secret`). Never under the
  per-process fallback key: a restart would make every key unreadable.
  Without a configured HMAC key the server refuses to store a key
  (`LLM_SERVER_SECRET_MISSING`); backups carry the HMAC key, so a restore
  opens them again. A key is never returned: `apiKeyLast4` only.
- **Every prompt built from block data goes through `llm::redact`**
  (protected values as their preview or nothing). Permission filtering is
  NOT done there: the caller passes only what the asking person can read,
  through the same chokepoints as REST.
- **Every model call goes through `ModelSession::stream`**, which journals
  `model_called` (who, model, egress; never content) and applies the
  timeouts. A feature that calls a provider client directly skips both.
- **Provider addresses may be private on purpose** (Ollama on the LAN):
  the SSRF guard of `outbound_http` does not apply, but redirects are
  never followed (the key would ride along) and environment proxies are
  ignored.
- The egress label is derived from the literal host (no DNS) and stored
  only when the owner overrides it, so a new address re-derives it.
- **A document is confirmed by its capture id, never a file id**
  (capture/photograph-documents, `document_service`): `block_file_urls`
  signs every upload an entry points at, so a confirm taking a raw file id
  would let anyone attach, then download, someone else's upload. Only
  writable databases are offered to the model, never a protected,
  computed, link or file column; correction examples are stored redacted.
- `FakeProvider` exists only under the `fake-llm` feature, enabled by
  the crate's self dev-dependency; `cargo tree -e normal` must never
  show it.

### Model spending: counted by the engine, capped for the household

(intelligence/cap-model-spending, `back/src/services/llm/spending.rs`.)
- **Only `ModelSession` counts and refuses.** `open` refuses an unpriced
  remote model (`LLM_MODEL_UNPRICED`) and a paid one at the cap;
  `stream` checks the cap again before *every* call (a task stops at its
  next round) and records the call's usage before yielding its last
  item. A feature that calls a provider directly escapes the cap.
- **`ChatEvent::Usage` never leaves the engine.** Providers report
  running totals; the guard folds them (`Usage::merge`) and swallows
  them. A stream dropped mid-answer still records what it got (the
  meter's `Drop` spawns the insert).
- **Free means `egress == local`**, the effective label. Overriding the
  label of a home model to a name makes it paid (it then needs a price).
- **Amounts are integer micro-euros** (a price per million tokens is
  micro-euros per token), rounded up per call. Never floats in sums.
- **`Usage::input_tokens` is all billed input, cache included**; the
  cache read and write parts are subsets (intelligence/cache-model-calls).
  The two wire formats differ: the standard format's `prompt_tokens`
  already includes `cached_tokens`, Anthropic's `input_tokens` does not
  include `cache_read_input_tokens` / `cache_creation_input_tokens`
  (the parser sums them). An unpriced cache read costs the input price,
  an unpriced cache write 1.25 × input: never cheaper than the bill.
- **The cap is soft by the calls in flight**: checked before, counted
  after. Concurrent calls may pass it by their own cost; nothing more.
- `llm_usage.user_id` is SET NULL when a member is removed and
  `provider_id` has no FK: removing someone or a provider must not
  lower the month.

### Questions to Devotion: tools read as the asker, answers kept only in the reader's vault

(intelligence/answer-questions, `back/src/services/questions/`.) Each
rule is silent when broken:
- **Every tool reads through the REST chokepoints for the asker**
  (`semantic_index_service::answer`, `readable_collections`, read role
  then `list_filtered_entries`, linked-view gate then role then
  `hide_unreadable_relations_one`), and every value goes through
  `llm::redact`. A signed-in user holds keys, so `hide_unreadable_relations`
  leaves envelopes in place: `redact` is the only thing keeping
  ciphertext out of a prompt. Unreadable answers `tools::NOT_FOUND`,
  byte-identical to missing.
- **Only ids a tool returned during the question become citations.** An
  id the model writes is never looked up: resolving it would hand out the
  title of a block the asker cannot read.
- **A pinned question stores the question only** (`question` widget,
  `{question}`). A dashboard is shared; an answer is its reader's: never
  in the layout, never on the server. Since intelligence/cache-model-calls
  (owner's go, 7 Oct 2026) a finished answer is also kept in the
  reader's own sealed vault (`features/dashboard/keptAnswers.ts`), so
  opening the app again does not pay the model again; the first display
  of a new day, or Refresh, asks again. It goes in `meta` (a read-cache
  store, wiped at sign-out), never in `queries` (the catch-up replays
  every record there), under a hashed id, and carries `blockIds` (cited
  blocks and their databases) so the store's chokepoint refuses it, and
  `purgeNever` drops it, when one is "never". The ids come from the
  server's `sources` frame (every block a tool returned, cited or not,
  and its database; sent before `done`), not only the citations: an
  entry read but not cited must count too. Never in a wall's vault;
  without a vault, the tab's memory only.
- **One loop, one `done`.** The SSE of a question frames several model
  rounds; only the very last frame is `done`/`error` (the client reader
  stops at the first). The last round is sent without tools.
- **Automatic tags exist twice**: `semantic_index_service::auto_tags` at
  column creation, and migration 042 (one-time backfill). A tag someone
  removes stays removed; never re-run the rule at startup.

### Assistant tasks: idempotent writes, the risk rule in code

(intelligence/work-in-my-space, `back/src/services/assistant/`.) Each
rule is silent when broken:
- **Every write tool goes through `actions`**: Editor on the target with
  the linked-view gate first (refusals read like `tools::NOT_FOUND`),
  never a deletion, never a protected or computed column. Reads reuse
  `questions::tools`, so they stay redacted and as the asker.
- **The risk rule lives in code, never in the prompt.** Creating runs
  alone; a batch or a doubtful value returns `Pending::Review`; changing
  what the task did not create returns `Pending::Validation`. A page
  saying "change this" can only make the model *ask*. A new write tool
  must pick its rule here.
- **Record, then write, under derived ids.** `record_change` (ON
  CONFLICT DO NOTHING, keyed by the model's call) runs *before* the
  write, and created blocks take `derived_id(task, call)`: a call run
  again after a restart finds its block (`*_as` replay) and keeps the
  first `before`. A write tool that skips either duplicates on Retry or
  undoes to the wrong value.
- **A date is never guessed**: only a full ISO day is stored
  (`actions::iso_date`); anything else is flagged and left empty until
  the person types it. The reviewed rows are checked again server-side.
- **A call's key is the server's, never the provider's.** Each saved
  call is renamed `r<round>c<index>_<provider id>` (`runner::call_key`):
  the key feeds the change log and the risk rule, and a server that
  omits or reuses ids would otherwise let a change skip its approval.
- **One run per task per process** (`runner::RUNNING`, released before
  the task waits); boot moves every `running` task, and every `waiting`
  one whose answer was claimed but not saved, to `interrupted`.
- **An answer claims the question before writing** (`claim_pending`):
  Approve against Decline in two tabs, only one acts. Undo claims the
  task too (`claim_for_undo`), so no Retry runs during it.
- **A task starts from the person's own words.** The question loop's
  `start_task` carries no request: the client starts the task with what
  the person typed, never with text the model wrote.
- **Undo compares before it restores**: a cell is put back only while
  it still holds what the task wrote; created blocks edited since by
  someone else (page history authors) are kept and named.
- **A task is its owner's**: every query takes the owner's id (404
  otherwise). `messages` keeps what the tools read (redacted) for that
  person only; erasing a task drops its files and change log.

### External agents (MCP): the assistant's tools, a task, its own token

(intelligence/open-to-external-agents, `api/mcp.rs`,
`services/assistant/agent.rs`.) Each rule is silent when broken:
- **No second set of tools.** `/api/mcp` lists `questions::tools::specs()`
  and `actions::specs()` (plus `start_task`, `task_status`, `finish_task`)
  and runs them through `Tools::run` / `actions::run`. A tool added to the
  assistant reaches agents with it; a write tool that bypasses `actions`
  bypasses the risk rule, the change log and undo.
- **An agent writes only inside an agent task** (`driver = 'agent'`),
  never inside a task of the household's model (404). Only the person
  answers a review or an approval, in the Tasks screen; `decide` does not
  spawn the runner for an agent task, the agent reads the outcome.
- **No loop runs for an agent task.** It stays `running` between calls:
  `interrupt_running` skips it, `retry` refuses it (it would start
  Devotion's model on it). Each call takes the task's run slot
  (`runner::hold`), so calls never interleave and undo/erase wait.
- **Token spaces never cross.** `/api/mcp` takes an agent token (`dva_…`)
  and nothing else; an agent token opens nothing else (the middleware,
  before the session path). So a leaked token cannot mint its successor
  or reach REST. Agent tokens always expire (≤ 365 days).
- The MCP transport is stateless (one JSON answer per POST) and checks
  `Host` (`DEVOTION_MCP_ALLOWED_HOSTS`, else loopback and the frontend
  hosts): a public address the front is not served from must be listed.
- **A connector's grant is an agent token row** (connect-claude-everywhere,
  `oauth_service.rs`): OAuth refresh rotates both hashes on the *same*
  row, so `AgentAuth.token_id` and the tasks it drives survive renewal.
  A new row per refresh would orphan the agent's open task. Refresh
  tokens (`dvr_…`) never open `/api/mcp`.
- **Only the MCP door is public** (owner decision 2026-11-24, opened
  2026-11-28): PCT 100's `devotion-mcp` router passes `/api/mcp`,
  `/api/oauth/register|token` and `/.well-known/oauth-*` to Caddy's
  `:8480` site on LXC 104 (published on the LAN address only, 403 to
  any source but PCT 100); the consent page and the rest stay on
  NetBird. In a Caddyfile, `handle` runs before `respond` unless both
  sit in a `route`: the first `:8480` site's address guard never
  applied. No allow list on Anthropic's addresses (the Freebox rewrites
  sources).
- **An agent sees only what was shared with it** (share-with-agents,
  `permission_service`). A token sets `CallerIdentity.agent` to the
  person's agent subject (`agent_subject_id`: UUID v5 under the user id,
  `local` for `dva_…` tokens, `mobile` for OAuth grants), and
  `ensure_can_read` / `ensure_role` / `ensure_can_write` require the
  person's relation **and** that subject's (`agent_allows`). A path that
  calls `graph.can_access(caller.subject_id, …)` directly skips the agent
  half: everything reachable from `/api/mcp` must go through the
  `ensure_*` gates. An agent tuple grants nothing alone (agent ids never
  equal a user id). What an agent creates is shared with it
  (`share_with_agent`) **right after creation, before any other write on
  it**, or its own next step is refused. A person shares with their own
  agent without being Admin, never above their own role nor Editor;
  someone else's agent is never a target.
- **No preview of a protected value for an agent**: `api::mcp` runs each
  call inside `redact::without_previews` (a task-local). A write path
  that spawns a task loses the flag and would send previews again.
- **Agent activity** (show-agent-activity): reads are journaled in
  `api::mcp` from the read tool's *result* (`id` / `…Id` keys holding a
  UUID), so a read tool whose result names blocks under another key is
  invisible to the panel. One change undone alone gets `undone_at`;
  "Undo everything" skips those, and `undo_change` takes the task's run
  slot like an agent call.
- **Implicit tasks** (let-agents-continue-their-work): a write without
  `taskId` goes into the agent's running task (same token), opened on the
  first write; tasks idle 30 min are closed `done` on the next call.
- **What a person's agents made stays theirs** until someone else's hand:
  `store::agent_owned` = created in an agent task of the same person, and
  `blocks.updated_at` ≤ the last agent change + 10 s (changes are
  recorded *before* the write). Agent-only: Devotion's own assistant
  keeps "this task's creations". `blocks.updated_at` is set by the store,
  so tests age the change log instead.
- **Risk rule, new databases** (deposit-a-reflection): entries into a
  database the task (or an agent of the person, see above) created are
  written at once; doubtful rows are ticked in a boolean "À vérifier" /
  "To check" column, never stored as a guess. Elsewhere the review stays.
- **Images are downloaded, never linked** (`add_images`, through
  `outbound_http::fetch_public`, 10 MB, image magic bytes), only onto
  blocks the agent owns; the address never appears in an error.
- **An agent's file comes through a one-time address, and is named by
  its upload id** (attach-files-from-agents, `agent_upload_service`):
  `request_upload` → `PUT /api/mcp/uploads/{token}` → `add_files` /
  `add_images`. Never accept a raw `files.id` from an agent: it could
  attach, then read, someone else's upload. The route is public (the
  token is the grant) and checks the token *before* reading the body. It
  sits under `/api/mcp/` because the proxies pass that prefix only.
- **`add_files` writes a body with `base`**, like any late writer, and
  waits for approval on a page the agent does not own; its undo removes
  the node by its address, wherever it was moved in the page.
- **Calendar events carry only the title unless the database says so**
  (`properties.calendarEvent` = {location?, description?, alarmMinutes?},
  enrich-calendar-events): columns are named, read through
  `protected_value::cleartext`.

### Plugins: Devotion calls them, and trusts nothing they say

(plugins/connect-services, `services/plugin_service.rs`,
`docs/plugins.md`.) Each rule is silent when broken:
- **A plugin gets nothing of Devotion**: no address, token, user or data.
  A feature that sends it a block or a name needs its own approval line
  in the manifest first.
- **Every route goes through `Access::admin_in_person`**, the stream
  included. A shared dashboard shares the widget's place, not the plugin.
- **What was approved is stored, what is offered is compared**
  (`Manifest`, known fields only). A new field that widens what a plugin
  may do must enter that struct, or it changes without anyone asked.
- **`lib/plugins.ts` is the only reader of a plugin's state.** Never
  render its markup, open its links or load a picture by address: an SVG
  is safe because it sits in an `<img>` from a `data:` URL.
- The stream ends every 10 minutes on purpose: that is when rights and
  manifest are checked again.

### Mailboxes: read-only, sealed, guarded, apart

(capture/sync-mailboxes, `back/src/services/mail/`.) Each rule is silent
when broken:
- **Strictly read-only IMAP.** `imap::ReadOnlySession` can send only
  LOGIN, LIST, EXAMINE, UID SEARCH, UID FETCH and LOGOUT; folders open
  with EXAMINE (never SELECT), every fetch uses `BODY.PEEK`. STORE,
  EXPUNGE, MOVE, COPY, APPEND, DELETE are unreachable, and a test asserts
  the fake mailbox received no writing command and no non-PEEK body fetch.
- **The app password is sealed under its own HKDF domain** (AES-256-GCM,
  key from `DEVOTION_TOKEN_HMAC_KEY` with `SealPurpose::MailboxPassword`,
  the mailbox id as associated data), like a provider API key. Never the
  per-process fallback key; without a configured HMAC key no mailbox is
  added. Opened only to log in, never returned, logged, journaled or in a
  `Debug`. `async_imap`/`imap_proto` traces (which echo LOGIN) are
  silenced below WARN by `quiet_imap_logs`.
- **The address guard runs before any connection** (`net`): the host
  resolves once, every address must be public (the `outbound_http` SSRF
  rule) unless `DEVOTION_MAILBOXES_ALLOW_PRIVATE`, and the socket opens
  only to those checked addresses — no second resolution, no DNS
  rebinding. Implicit TLS, the certificate always checked.
- **A hostile server can neither crash nor freeze the host.** A read
  guard (`guard::Guarded`) under `async-imap` caps each response's
  structural nesting (depth 64) and size (64 KiB while testing/opening,
  16 MiB while copying): the parser recurses once per `(` on a small-stack
  task and would otherwise overflow it, and it would buffer up to 512 MiB.
  A response the guard or the parser rejects reads as `protocol`, not
  `unreachable`; one message whose structure cannot be parsed is skipped
  (the folder mark steps past it), never the whole folder.
- **Mails live apart and are never shared.** Dedicated tables, not blocks
  (`047_mailboxes.sql`): a database is shared, a mailbox never is. Every
  read takes the owner's id; another person's mailbox or mail answers 404.
  Routes are private, hidden from restricted devices and share-link
  guests. The journal records who and which mailbox (by id), never the
  address — another member's address must not reach the owner-read
  journal.
- **A layout runs nothing, fetches nothing on its own.** (Replaces "plain
  text only", 2 Oct 2026, capture/read-mails-as-sent.) Three walls:
  ammonia at copy time (`html.rs`: no script/handler/form/frame/meta/
  base/link, CSS that can fetch nothing, **no image address left in the
  HTML**: `cid:` only); the frame sandboxed **without `allow-scripts`**
  (`allow-same-origin` only to measure and place images — never add
  `allow-scripts` next to it); the frame's own policy (`img-src blob:`
  only). Remote images: the server fetches the `n`-th address of the
  owner's own mail, never one the client sends (else an open proxy).
  An attachment opens in place only as PDF or raster image: a `blob:`
  page runs under the app's origin.
- **Read state is the person's.** `seen` (Devotion) apart from
  `server_seen` (the mailbox flag last read): a copy turns a mail read
  only on an unread→read change of the flag, never unread. Never STORE.
  New copy-time columns go in `store_batch`'s DO UPDATE list;
  per-person state never does.
- **Never delete in the real mailbox, even once sending exists.** The
  owner's rule (2 Oct 2026): no delete, move, trash or expunge, ever.
  Sending (`capture/send-mails`, SMTP) is the only write admitted, plus
  one IMAP exception: for mailboxes marked `files_sent` (iCloud, which
  files nothing), APPEND of the sent message to Sent, by `SentFiler`
  only (EXAMINE, search, APPEND), searched by Message-ID first so a lost
  answer never doubles it. Never STORE, never a delete. Devotion keeps
  its own copy of what it sends, merged with the provider's by
  Message-ID.
- **A mail leaves at most once by Devotion's own doing.** The outbox
  claims a draft (`queued` → `sending`, `FOR UPDATE SKIP LOCKED`) before
  any byte goes out; a lost answer after DATA, or a `sending` older than
  the lease (a restart), becomes `unknown`, never `queued` again. Only
  the person's "Envoyer quand même" sends it anew. Devotion's Sent copies
  (`sent_by_devotion`) are excluded from `reset_folder`, else a re-copy
  loses the mails the provider never filed (iCloud).
- **The text is computed once, at copy time; the message is not kept.**
  A change to the reduction (`content.rs`) reaches copied mails only by a
  new copy: a migration sets every `mailbox_folders.last_uid` to 0 (050
  did) and `store_batch` rewrites each mail in place (ON CONFLICT DO
  UPDATE, same id). Never make that insert DO NOTHING again.

### Offline writes: replays, losers, resume points

(platform/work-offline, server half.) Each rule is silent when broken:
- **A client-chosen id never probes existence.** Creates insert with
  `ON CONFLICT (id) DO NOTHING` (a plain insert's unique violation is a
  distinct 400) and resolve a taken id in `block_service::resolve_replayed_create`:
  same author (`blocks.created_by`, written by these creates only), same
  parent, alive page → the existing block, 200; anything else →
  `replay_refused()`, byte-identical to `ensure_can_read`'s 404.
- **A superseded value keeps its own version.** A write that overwrote a
  value it was not made on records through `history_service::record_superseding_in_tx`,
  never `record_in_tx`: extending the open editing window would rewrite
  the very version holding the loser.
- **`superseded` leaves outside the entry, so it takes the entry's
  filter** (`visible_superseded` → `hide_one`): no ciphertext to a keyless
  caller, no link to an unreadable entry.
- **`updated_at` is the transaction's start time.** A delta cursor built
  from it can pass a write that commits late; `changedSince.resumeFrom`
  therefore stays `offline_service::RESUME_OVERLAP` behind now. Never hand
  out a sync point closer to now.

### Local vault: key, order, held copies

(platform/work-offline, client half, `front/src/lib/offline/store.ts`.)
- **The cache key survives every wipe but revocation.** It sits in `meta`
  under a reserved id that `get`/`list`/`clear` skip: clearing `meta`
  with it would leave the outbox, kept versions and pending bodies
  sealed under a key that no longer exists, with no error.
- **One write chain per vault; after a failed write, deletes are
  withheld.** A kept version always lands before the queue deletes its
  own copy (the kept.ts invariant, now async). A copy may be left twice,
  never lost.
- **Queues hydrate before their user is set** (`vaultSession.activateAccount`).
  A replay against an empty mirror writes an empty copy back.
- **Held vs pending page bodies.** A confirmed body stays in `live_docs`
  as a held copy (`pending: false`): it opens the page offline, and is
  never merged into the server's document on reconnect (only pending
  copies are; merging a held copy into a regenerated server doc would
  double the text). The `'never'` chokepoint refuses held copies, never
  pending ones.
- **Replays ask the server, not the vault** (`fetchPage`, not `getPage`):
  deciding a conflict on a cached block keeps a version for nothing.
- **Two writers share the `outbox` store.** The engine (`outbox.ts`)
  owns numeric ids, the save queue owns `setTitle:<id>` / `setBody:<id>`.
  Each lists the store and must skip the other's ids: both use the kind
  `setTitle` with different payloads, and a crossed read sends an
  empty title.
- **One write chokepoint for screens** (`features/offline/writes.ts`):
  a write goes to the outbox offline *and* whenever the outbox still
  holds an op on that block; a direct call would overtake it (older
  value wins) or 404 on a block whose create is still queued. Saves
  and body pushes of a page created offline wait for `onCreateSent`.
- **Title bases are sent parsed.** The save queue stores `base` in its
  `serializeField` form (a quoted JSON string); `replayTitle` needs the
  raw title, or every save comes back `superseded`.

### Offline catch-up: answers, not just blocks

(platform/work-offline, `front/src/lib/offline/sync.ts`.)
- **Offline database reads come from `queries`, not `blocks`.** A view's
  entries are one kept answer keyed by hash(name, text, variables);
  updating `blocks` alone leaves the table stale offline. Every kept
  GraphQL answer carries its `request` (sealed), so the catch-up asks it
  again and filters/sort stay the server's; in-place patching (replace
  by id, drop gone ids) is only the stopgap.
- **Same text, same key.** The catch-up builds its reads with
  `requestOf` (the `queries.ts` document through `createRequest`) and
  `filteredEntriesVariables`, exactly what the screens send; any other
  spelling writes an answer no screen will ever find.
- **A stale copy of a database resets its policy.** `noteBlocks` trusts
  whatever copy it is fed; on a switch to "never", the database's own
  records go first (`forgetCollection`), then `purgeNever`.
- **Reconcile and trash never remove pending work** (queued op, pending
  title, pending page body).
- **A paired wall owns the tab's vault slot** (`deviceVault.ts`,
  `store.setDeviceSlot`, `vaultSession.holdAccountVault`). While it is
  on screen, `currentVault()` is the device vault or null, never an
  account's, and `activateAccount` is only remembered (replayed when
  the wall goes); the outbox and kept versions run under the device
  key `device-<id>`. Anything that starts the account outbox must not
  start it while `deviceSlotActive()`. The device vault's door keeps
  only its scope (allowed dashboards, their widgets' databases, what
  sits under them) and refuses any record holding an envelope.
- **Only `INVALID_DEVICE_TOKEN` wipes a wall's vault**, and a refusal
  (any status but 502/503/504) is never covered by a kept answer:
  `vaultExchange` falls back only when the server gave no answer.

### Semantic index lock order

Collection row → entry rows (id order) → collection advisory lock →
the entry's index rows; only the holder of an entry's row lock writes
its `semantic_index` rows, and `semantic_index` has no FK to `blocks`
(an FK's hidden `FOR KEY SHARE` deadlocked cell saves). Migration 016,
"Concurrency", has the why; never break it from a new write path.

---

## 3. Data model

Everything is a block. One `blocks` table, JSONB `properties`,
`BlockType` discriminating pages, text blocks, collections, entries,
views, dashboards. Soft delete via `alive`. Realtime, sidebar,
and trash plumbing are shared by all kinds — **never add parallel
storage for a new kind**, widen the `type IN (...)` filter in
`db::blocks::list_page_tree` instead.

### Wire strings vs enums

The `db/` layer takes canonical wire strings (`"table"`, `"kanban"`,
`"owner"`, `"user"`) so it stays kind-agnostic. The enum ↔ wire
mapping lives in services (`view_service::view_type_wire_str`,
`Relation::from_wire_str`). Unknown values **skip with a warning**,
they never panic — a future version can add a role name without a
schema migration.

`relation` and `subject_type` are TEXT columns for exactly this
reason. Do not convert them to Postgres ENUMs.

### Serde posture

- New optional fields: `skip_serializing_if = "Option::is_none"` so
  existing rows round-trip bit-identically.
- New required fields on stored structs: `#[serde(default = "...")]`
  so older rows still deserialise (`WidgetLayoutEntry.config`).
- Request bodies: `deny_unknown_fields`. A stray client field must
  400, never be silently dropped.

### An entry's `dav` key is the contacts app's resource name

CardDAV apps choose a new contact's file name and expect it back
byte for byte (`docs/carddav.md`). It lives in the entry's top-level
`dav` property (`{name, uid}`), written in the same insert as the entry
(`collection_service::create_entry_with`). The generic PATCH must keep
refusing the key, and any path that copies an entry's `properties`
wholesale must drop it (`duplicate_page` does): two entries with one
name make one of them unreachable from the phone.

### An embedded page is stored as `synced_block`

The editable embedded page (editor/embed-editable-pages) keeps the old
node type and field (`synced_block`, `sourcePageId`). Page bodies are
server-held Yjs documents, so renaming a node type means rewriting
every stored document; a SQL pass over `content` would be undone by the
next save. Do not "rename it properly".

Its body is a second `PlateEditor` (`embedded`) on the target's own
live document. Anything reacting to an editor event must act on the
page that editor belongs to (`LinkedViewPlugin.hostPageId`,
`editorFlush`), never the route's page: a slash command typed in an
embedded page otherwise creates its sub-page under the page open.

### Destructive re-targeting is not supported

Changing a Relation property's target collection, or a widget's type,
would orphan existing cell values. Both are **destroy-and-recreate**
by design, and the request bodies reject the field outright (hard 400)
rather than offering a half-working path. Revisit only with a real
UX for the orphan flow.

---

## 4. Access control

### Model

Zanzibar-style tuples: `(object_type, object_id, relation,
subject_type, subject_id)`, unique on
`(object_id, relation, subject_type, subject_id)` so re-grants are
idempotent. Roles are ordered by numeric `Ord`:
`Owner > Admin > Editor > Commenter > Viewer`.

Resolution walks the block's **parent chain upward**, checking direct
user tuples and group tuples. Sub-blocks and entries inherit; they get
no tuple of their own.

`PermissionGraph` is an in-memory cache (`RwLock` over three maps:
parents, tuples, groups), rebuilt from 3 SQL reads at boot via
`build_from_db`, which is idempotent.

### Guests: the token IS the grant

A guest has no `users` row and no tuple. Authorization is the share
token's `scoped_blocks` list, resolved by `can_guest_access` — same
parents walk as `can_access`, but checking scope membership instead
of tuples. True iff the target is a scoped block or a descendant of
one. Guests are read-only; `ensure_can_write` returns 404 for any
guest.

### Deny by default: identity at the door, role at the handler

The middleware (`middleware/auth.rs`) refuses any request without a
valid identity unless its route is on `is_public` (auth, health
probes, first-run setup, device pairing, CalDAV/CardDAV (which
authenticate themselves with app passwords), GraphiQL in debug). **A new route is
private unless added there.** Files are no longer public: they are
served only through a short-lived signed URL (`docs/file-urls.md`).
A restricted device reaches only the closed list in `device_route`:
a new read route a wall needs must be added there too.

Handlers take the `api::rest::access::Access` extractor and call
`read` / `write` / `own` on the target block (plus `write` on a new
parent, `read` on a widget's data source). Lists go through
`Access::visible`. GraphQL uses `read_gate_single` /
`read_filter_blocks`. A check placed **before** validation is
deliberate: an unknown id and an unreadable one must both 404.

Moving a block to another parent takes its **owner**, not an editor:
roles come down from the parent, so whoever picks the parent picks who
owns the block. Reordering in place stays an edit.

The two WebSocket routes (`/api/collab/{id}`, `/api/graphql/ws`)
take the access token as `?access_token=` because the browser API
cannot send headers. The frontend renews the 15-minute token every
10 minutes so reconnects stay valid.

**Group membership:** only `users.is_admin` adds/removes members (`ensure_group_access`, before body validation: non-member 404, member 403 `INSUFFICIENT_ROLE_TO_MANAGE_GROUP`); `/api/permissions*`, `/api/groups*`, `/api/users` are user-only (guests/devices 401); revoke is capped at the caller's own role like grant.

### Linked views: reading takes the page AND the source

A `linked-view` block (databases/embed-linked-views) is a child of its
host page, so the graph lets any page reader through. Every handler
taking an arbitrary block id calls `Access::linked_view_gate` **before**
its role check (404, never a 403 that confirms it exists); GraphQL uses
`read_gate_single` / `retain_readable_linked_views`, the subscription
re-checks `linked-view` events. A new route taking a block id must do
the same. A linked view is never a grant or share-link target.

### Household members (access/manage-household)

A member is a `users` row: one instance is one household. Joining is
invitation code → passkey registered on the person's own device
(the code is spent then) → admin types the number and steps up → the
account is created **with the id chosen at invitation time**, because
it is the passkey's user handle and discoverable sign-in resolves the
account by it. Never create the member under a fresh id.

Removing a member **deletes the account row** (credentials cascade:
nothing left to authenticate against, no `removed_at` for every auth
path to remember). Rule for what has no FK, in the same transaction:
pages the member owned directly go to the **removing administrator**;
grants the member made stay, `granted_by` re-pointed to that admin;
share links they created are revoked. Nobody removes themselves, so an
administrator always remains. See `services/household_service.rs`.

### Ordering constraint at boot

`PermissionGraph::build_from_db` must run **before** the orphan-owner
backfill, so the graph reflects the post-backfill state on the same
boot.

The backfill targets root blocks only (`parent_id IS NULL`) —
descendants inherit. It refuses to guess with more than one user in
the table (warn + skip); a multi-user install runs the equivalent SQL
manually with a chosen owner.

### Last-owner protection is direct-level only

Revoking the only *direct* user-owner tuple on an object is refused.
Inheritance from a parent does **not** count as protection. Conscious
v1 narrowing; the parent-chain-aware variant is a future enhancement.

### No foreign keys on `object_id`

Neither `permissions` nor `share_tokens` has an FK to `blocks(id)`,
because the model allows future non-block object types (`view`, ...)
which an FK would forbid. **Consequence:** deleting a block must
explicitly delete its tuples and share tokens. There is no CASCADE to
save you.

---

## 5. Traps

Each of these has already cost real time.

### React StrictMode ↔ single-use refresh tokens

StrictMode double-invokes mount effects in dev. Two concurrent
refresh calls means the first rotates the cookie and the second — on
the now-stale token — 401s and clobbers the good session with a
logged-out state. A `cancelled` flag is **not** enough: the request
is already in flight. Guard with a ref that survives the fake
unmount/remount pair, so only the first invocation ever sends.

**A signed-in route never answers 401 for a refused check** (a bad passkey, a spent ceremony): the client reads 401 as an expired session, refreshes, retries and signs the user out. Use 403 with a code.

### Chunk splitting duplicates module-level singletons

Route-level `React.lazy` made the bundler emit two copies of `sonner`,
each with its own internal `toastStore`. The eager `<Toaster />`
never reads the store the lazy chunk writes to, so every toast from a
lazy route is silently dropped. Server actions still succeed — the
failure is invisible.

Any library holding module-level state (toasts, stores, singletons)
must be forced into a shared chunk. Check this whenever a new lazy
boundary lands.

### Plate is upstream, never forked

The runtime is 100% upstream `platejs` + `@platejs/*`. The
customisation surface is `front/src/components/editor/plugins/` (kit
glue) and `front/src/components/ui/` (scaffolded from Plate's shadcn
registry, then owned). Expect churn there on upgrade, none in
business logic.

- **Plate releases the whole package graph as one major.** Never bump
  piecemeal — a partial bump leaves stale peer ranges and breaks at
  runtime.
- **Plugins cannot be lazy-loaded.** `usePlateEditor({ plugins })`
  builds the schema once at mount; runtime registration would need an
  editor remount (losing focus and undo history) or upstream support
  that does not exist. Route-level splitting is the only lever.
- `@platejs/autoformat` is deprecated upstream: markdown shortcuts
  move to per-plugin `inputRules`. That rewrite is the single biggest
  cost of the version bump.

### Tailwind v4 has no `contain-*` utility

`contain: layout paint` is applied via inline `style` on
`EditorContainer` and `DashboardGrid`. That is intentional, not a
TODO waiting for cleanup.

### Global rem scaling needs a class on `<html>`

Wall mode scales every rem-based utility at once via
`html.wall { font-size: 24px }`. Per-element overrides were rejected:
too many surfaces, guaranteed drift.

### Chromeless surfaces are routed, not conditioned

`/wall/:id`, `/login`, and `/share/:token` are **siblings** of the
catch-all route, never nested under `<Layout>`. That is the
structural guarantee that the sidebar, the search palette, and the
global key handlers never mount. A `hideChrome` prop would be a lie —
the components would still mount and bind keys.

### Grid units are not grid columns

One layout unit of `w` renders as **3 grid columns** of 12. The
boundary rule is therefore `x + w*3 <= 12`, not `x + w <= 12`. The
naive rule let a widget pass validation and render off-grid.
`block_service::validate_geometry_fields` is the single source of
truth for the caps (`w`, `h` in 1..=4).

### Realtime must be paused during local edits

Cross-tab UPDATE events clobber in-progress user edits. Layout
edit-mode pauses its subscription through a ref. Any future
direct-manipulation surface needs the same guard.

### LIKE escaping must be mirrored exactly

Search resolvers escape `\`, `%`, `_` with `ESCAPE '\'`. A user
query of `100%` must match a literal-`%` row, not widen the match.
`db::blocks::search_pages` is the reference; any new search path
copies it verbatim.

### Case folding is not Unicode-aware

Property lookups use `to_lowercase()`, which is wrong for Turkish-i
and friends. Known and accepted; do not "fix" one call site in
isolation — the whole family moves together or not at all.

### mail-parser's `html_to_text` only knows bare tags

It skips `<head>`, `<style>`, `<script>` and breaks at `<br>` only when
the tag has **no attribute**: `<style type="text/css">` in a
newsletter's body put its CSS at the top of the text and the snippet.
It also drops a plain space typed after a tag at the start of a line.
`content.rs` removes those elements and normalises `<br>` before the
reduction, spaces cells with `&#32;`, then tidies lines (invisible
padding, blank runs). Mails written by hand in tests are not enough:
put the trap in `content.rs`'s tests and in the fake newsletter.

### `sr-only` inside a scroll area that is not positioned

`sr-only` is `position: absolute`. In a list that scrolls but has no
positioned ancestor, each hidden label sits at its row's place below the
scroll area and stretches the **document**: the Mails page grew to
4516 px for a 768 px window and the whole app scrolled. A scroll area
holding `sr-only` elements gets `relative`.

### IEEE-754 sums in a finance product

Client-side aggregation reduces over JS doubles. Sums approaching
2^53 lose precision silently. The fix is SQL-side aggregation with
`NUMERIC`, not more JS.

---

## 6. Conventions

- **Language:** conversation and tickets in **French**. Code,
  comments, commit messages, and technical docs in **English**.
- **Naming:** epics and tickets are **named**, never numbered.
  Ticket id = `epic/verb-object`, kebab-case English.
- **Error codes:** structured string codes on the wire
  (`VALIDATION_ERROR_*`, `INSUFFICIENT_ROLE_TO_GRANT`). One variant
  covers a family; do not mint an HTTP-status-specific code when an
  existing family fits. A new refusal that reaches a screen uses
  `AppError::refused(code, message).with(key, value)`: the values go
  out as `details.params` (GraphQL: `params`) and fill the translated
  text. Beware: `error::classify_validation` matches on message
  needles — the arm order is load-bearing and fragile; do not add
  needles when `refused` fits. A caller that turns a refusal into
  something else must match `Refused` too (`AppError::as_refusal`):
  matching `ValidationError(_)` alone silently misses coded ones.
  Failures stored as data (import problems, backup status, external
  calendar) carry `code` + `params` too; screens read them with
  `codeText`.
- **Additive props over forks.** New behaviour on a shared component
  ships as an optional prop with a default that keeps every existing
  caller byte-identical (`density`, `wallMode`, `readOnly`). Forking
  the component is the wrong answer.
- **Tests earn their place.** A test must fail on a plausible bug in
  observable behaviour. Never assert wiring, field copies, defaults,
  forwarding, or source text. An existing test that pins wording or
  implementation gets deleted, not re-pinned.
- **Clean cutover.** Migrate every caller; no shims, aliases, or
  deprecated paths left behind.
- **Item menus.** An item's actions (tab, row, card, event, list
  entry) open by right-click, long press and Shift+F10 / Menu key,
  through `components/ui/item-menu.tsx` (database entries:
  `features/database/EntryMenu.tsx`). Never a "..." button on the
  item, never a hover-only control. Exception: the page header menu,
  because the title is editable text and must keep the native menu.
  Exception: a dashboard widget's header also has a "..." button (same
  menu), because nothing else hints at the only way to set it up.
  A long press on a drag grip means drag, not menu. Exception: the
  editor's block grip and table row grip open their menu on long
  press, because the editor's drag-and-drop is mouse-only; moving the
  finger cancels the hold.
- **No UI text in code.** Every word a person reads (labels, aria
  labels, placeholders, toasts, errors) comes from `t()` with a key in
  both `front/src/i18n/locales/fr/<ns>.json` and `en/<ns>.json`; French
  is the typed reference, a parity test guards English. Keys are
  `ns:componentOrScreen.element`; one namespace per zone; `common` for
  shared verbs. Plurals use `_one`/`_other`, plus `_many` in French
  (without it i18next prints the raw key for large counts). Whole
  sentences with `{{vars}}`, never concatenation. Dates, numbers and
  money only through `lib/format.ts` (no `Intl`/`toLocale*`/`'fr-FR'`/
  `date-fns/locale` in features). Server errors are shown by code via
  `apiErrorMessage(err, ns)`; the server's English message is logs-only.
  Tests run in English. The language choice is stored on the account
  (`users.language`, `PUT /api/me/language`) and applied when the
  account arrives at sign-in; the device choice (localStorage) is the
  fallback before sign-in and keeps the last account language.

---

## 7. Standing deferrals

Cross-cutting work consciously postponed, with the reason. These are
*not* tickets; they are the answer to "why isn't this done".

- **Rate limiting** — setup code, pairing, passkey sign-in, recovery
  links, household invitation codes, new-device requests and CalDAV app
  passwords are throttled
  in-process (20 per address; 5 per account where one is typed; lock
  doubling from 30 s to 15 min, one audit line per lock). Grant and
  share-token mint are not. Known trade-off: anyone knowing the owner's
  email can block "ask a trusted device" (and CalDAV by username), but
  not passkey sign-in, which names no account.
- **Pagination** — tree, trash, history and audit routes share one
  `{ data, nextCursor }` shape (500 per page); callers must follow the
  cursor. GraphQL collection entries and household-sized admin lists
  (devices, users, permissions, share tokens, app passwords) are still
  unbounded.
- **Encryption levels** — key management, the server data model, the
  protection, unlock, copy, make-ordinary and set-up screens are built
  (see "Protected values" above); the per-block `encryption_tier` column
  is gone (migration 045). Still deferred: the Secret key behind each
  device's own biometrics (Secure Enclave, Keystore) and handing it to a
  new device, which need native code (`access/enforce-encryption-tiers`).
- **Accessibility auditing** — no axe-core in the suite. Adding the
  dependency and retrofitting the existing test files is
  cross-cutting work.
- **Compaction of the dashboard grid** — a dragged or resized widget makes
  the ones it covers step aside (`placeWidget`, owner decision of
  25 December 2026, replacing free overlap), but holes are never closed:
  an empty space is a choice. The server still accepts an overlap. A new
  widget takes the first free spot (`widget_service::add_widget`).
