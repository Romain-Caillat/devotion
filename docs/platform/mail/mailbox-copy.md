# Copying a mailbox

**State** : settled · 2026-10-01

**Resolves** : [The real mailbox is never altered](../../rules/mail/the-real-mailbox-is-never-altered.md)

**Solution** : A session that can only read copies the inbox and the sent folder.

**Diagram** :

```text
EXAMINE, FETCH BODY.PEEK -> Devotion's tables
```

**How** : (capture/sync-mailboxes, `back/src/services/mail/`.) Each rule is silent when broken:

- **Strictly read-only IMAP.** `imap::ReadOnlySession` can send only LOGIN, LIST, EXAMINE, UID SEARCH, UID FETCH and LOGOUT; folders open with EXAMINE (never SELECT), every fetch uses `BODY.PEEK`. STORE, EXPUNGE, MOVE, COPY, APPEND, DELETE are unreachable, and a test asserts the fake mailbox received no writing command and no non-PEEK body fetch.
- **The app password is sealed under its own HKDF domain** (AES-256-GCM, key from `DEVOTION_TOKEN_HMAC_KEY` with `SealPurpose::MailboxPassword`, the mailbox id as associated data), like a provider API key. Never the per-process fallback key; without a configured HMAC key no mailbox is added. Opened only to log in, never returned, logged, journaled or in a `Debug`. `async_imap`/`imap_proto` traces (which echo LOGIN) are silenced below WARN by `quiet_imap_logs`.
- **The address guard runs before any connection** (`net`): the host resolves once, every address must be public (the `outbound_http` SSRF rule) unless `DEVOTION_MAILBOXES_ALLOW_PRIVATE`, and the socket opens only to those checked addresses — no second resolution, no DNS rebinding. Implicit TLS, the certificate always checked.
- **A hostile server can neither crash nor freeze the host.** A read guard (`guard::Guarded`) under `async-imap` caps each response's structural nesting (depth 64) and size (64 KiB while testing/opening, 16 MiB while copying): the parser recurses once per `(` on a small-stack task and would otherwise overflow it, and it would buffer up to 512 MiB. A response the guard or the parser rejects reads as `protocol`, not `unreachable`; one message whose structure cannot be parsed is skipped (the folder mark steps past it), never the whole folder.

Reference: [mailboxes.md](../../mailboxes.md).

**Tickets** : [`capture/sync-mailboxes`](../../tickets/capture/sync-mailboxes.md), [`trials/try-the-mailbox`](../../tickets/trials/try-the-mailbox.md)
