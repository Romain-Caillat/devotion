# Devotion Security Model

**Version:** 2.0
**Date:** 2026-09-27
**Status:** Encryption levels decided; key management, the server data model and the protection, unlock and copy screens implemented (see the technical appendix); recovery card screens not yet

This document defines the security architecture for Devotion. It covers the encryption model, device management, authentication, and permission boundaries.

---

## Core Principle: Defense in Depth

Security is enforced at 3 independent layers that multiply together:

1. **Encryption layer** — Which field or file values the server can read (3 levels)
2. **Device layer** — What each physical device can access (3 levels)
3. **Permission layer** — What each user can see (Zanzibar-style)

Effective access = intersection of all 3 layers. Compromising one layer does not compromise the others.

---

## Encryption Model: 3 Protection Levels, per Field and per File

Decided by the owner on 27 Sept 2026 (ticket `access/enforce-encryption-tiers`;
rationale and recovery research in `docs/zero-knowledge-recovery.md`, section
*Décision retenue*). It replaces the earlier 4-tier, per-database model
(Vault / Zero-knowledge / Server-encrypted / At-rest). The per-block
`encryption_tier` column created by the first migration predated this
decision; migration 045 dropped it (GraphQL still answers
`Block.encryptionTier`, deprecated and always 4, for apps built before).

**Planned extension** (26 December 2026, not built): whole pages and
databases encrypted on the device, see `docs/protected-spaces.md`. The
installed app cannot use the server's passkeys and has its own unlock: the
Mac app opens Secret and YubiKey fields (YubiKey over USB, Touch ID for
Secret), the iPhone app Secret fields only, by Face ID (written, not tried
on an iPhone yet; `access/unlock-in-installed-app`).

### Level Overview

| Level | Share of data | Server can read | Unlock | Works on it |
|-------|---------------|-----------------|--------|-------------|
| **Ordinary** | ≈ 90 % | Yes | None beyond sign-in | Everything: search, semantic index, AI, CalDAV/CardDAV, dashboards |
| **Secret** | Chosen fields and files | No (clear preview only) | Face ID / Touch ID / any of the user's passkeys | Clear preview only |
| **YubiKey** | Chosen fields and files | No (clear preview only) | A YubiKey present (main or spare) | Clear preview only |

The level is chosen **per property value and per attached file**, not per
database. Titles, dates, page bodies and every unprotected property stay
ordinary, server-readable data. The former "Face ID **and** YubiKey" tier and
the "audited" tier are dropped.

### Ordinary data

Protected by the perimeter, not by end-to-end encryption:
- The server is reachable only over the NetBird private network.
- Sign-in is by passkey only (see `docs/passkeys.md`); no password exists.
- Disk encryption at rest: the server's system, database and files sit
  on a LUKS volume that the owner opens with a typed passphrase after
  every reboot, and swap is encrypted with a throwaway key
  (`docs/install.md`, Encrypt the disk). TLS in transit.
- Zanzibar permissions and device scopes apply as everywhere.

No friction: nothing to unlock, and every feature works on it.

Copied mails (`docs/mailboxes.md`) are ordinary data, read by the
person who connected the mailbox only. The mailbox's app password, like
a model provider's API key, is sealed on the server (AES-256-GCM under
a key derived from `DEVOTION_TOKEN_HMAC_KEY`, one key per purpose),
opened only to log in, and never shown, logged or journaled.

### Secret and YubiKey fields

**Keys.** One 256-bit key per level and per user:
- `K_secret` is wrapped by each trusted device's biometric-gated key (Secure
  Enclave / Keychain, Android Keystore + BiometricPrompt, Windows Hello / TPM),
  by each passkey through the WebAuthn PRF extension, by each YubiKey through
  CTAP2 `hmac-secret`, and by the paper recovery card.
- `K_yubikey` is wrapped by the YubiKeys only (`hmac-secret`).

Every wrapped copy is ciphertext stored on the server. A YubiKey never holds a
key; it derives the secret that unwraps the stored copy. Each value or file is
encrypted on the device (AES-256-GCM) under the level key, its associated data
binding the format version, the level and the key version (why not a per-field
key, nor the block and column: see the technical appendix at the end).

**Clear preview.** At entry the user types a readable hint next to a protected
value: the last 4 digits of an IBAN, the expiry date of a passport. The hint is
an ordinary value, so search, identification and expiry reminders keep
working. Only the full value is protected.

**Unlock session.**
- Secret: one biometric check opens every Secret field on that device for
  15 minutes; `K_secret` is dropped when the screen sleeps.
- YubiKey: the key is asked for on every open; an opened value stays visible a
  few minutes, then `K_yubikey` is dropped.

**Copy without showing.** Copy asks for the same gesture as opening the field,
puts the value on the clipboard and clears it after 60 seconds.

**Where each level opens.**

| Client | Secret | YubiKey |
|--------|--------|---------|
| Installed app (Tauri), macOS | Yes | Yes |
| Installed app (Tauri), iPhone | Yes | Not at first: needs native NFC/Lightning YubiKey support (NOT MEASURED, per Yubico's docs Safari/iOS WebAuthn does not forward PRF to roaming authenticators) |
| Web app (browser) | Yes (accepted trade-off, see below) | No |
| Restricted device, guest link | No key: clear preview only | No key: clear preview only |

**Accepted trade-off: browser unlock.** The web app is served by the server
itself. A server compromised *while running* could serve a trapped page that
exfiltrates `K_secret` during an open session. Accepted for Secret fields
because the server is reachable only over NetBird. YubiKey fields never open
in the browser, so this attack does not reach them: the installed app ships
its own frontend.

**What the server never sees.** Secret and YubiKey values are opaque to the
server, hence to search, the derived semantic index, CalDAV/CardDAV and the AI
layer. Only the clear preview participates.

### Recovery

While the owner is alone:
- A **spare YubiKey** kept off-site: a full second copy, not a share. It
  unwraps both keys.
- A **paper recovery card**: it unwraps `K_secret` only.
- Side effect of "any passkey": a synced passkey (Apple or Google) wraps
  `K_secret` too, so recovering that Apple or Google account also recovers
  `K_secret`. Part of the Secret level's security is delegated to them.
- Losing both YubiKeys loses the YubiKey fields. There is no other path, by
  design.

Account recovery (the server-side recovery link, `docs/passkeys.md`) restores
**access**, never a key. Later, when the household joins, a separate recovery
vault (independent service on the Proxmox host, own delay counter, own alerts,
home-network-only requests) and household recovery contacts are added; see the
memo.

---

## Device Management

Every device that accesses Devotion is registered and managed by the master user (admin).

### Device Levels

| Level | Name | Examples | Auth method | Data access | Admin actions |
|-------|------|----------|-------------|-------------|---------------|
| **Trusted** | Personal interactive device | Desktop, phone, tablet | Refresh token + biometrics | Full user permissions, Secret key behind biometrics, YubiKey fields in the installed app | None (unless user is admin) |
| **Restricted** | Permanent display | Wall dashboard, kitchen iPad | Permanent device token | Assigned databases/dashboards only, read-only by default, clear previews only | None |
| **Guest** | Ephemeral access | Doctor, accountant, visitor | Signed URL with expiry | Scoped to specific blocks, read-only, clear previews only | None |

### Device Registration

```
devices
├── id                UUID
├── name              TEXT ("iPad Cuisine", "iPhone Rcaillat")
├── device_level      ENUM (trusted, restricted, guest)
├── owner_id          UUID (linked user, NULL for display devices)
├── allowed_databases UUID[] (explicit allowlist for restricted devices)
├── allowed_dashboards UUID[] (dashboards this device can show)
├── allowed_actions   ENUM[] (read, create_entry, update_entry, control_iot)
├── can_admin         BOOLEAN (always false for restricted/guest)
├── has_secret_key    BOOLEAN (holds a biometric-wrapped K_secret; false for restricted/guest)
├── token_hash        TEXT (hashed device token)
├── last_seen         TIMESTAMPTZ
├── active            BOOLEAN
├── created_at        TIMESTAMPTZ
├── revoked_at        TIMESTAMPTZ
```

### Permission Enforcement

Every API request is filtered through:

```
Effective access = User permissions (Zanzibar)
                 ∩ Device permissions (allowed_databases, allowed_actions)
                 ∩ Protection level (device holds the key? otherwise preview only)
```

A restricted device can never exceed its allowlist, even if the linked user has broader permissions.

### Master Controls

The admin (master) can:
- Register and name new devices
- Assign databases and dashboards to restricted devices
- Define allowed actions per device (read, create, update, IoT control)
- View all connected devices with last_seen timestamps
- Revoke any device instantly (token invalidated server-side)
- Receive alerts when an unknown device attempts connection

---

## Authentication Protocols

### Trusted Device (Desktop/Mobile)

1. **First login:** Passkey (Face ID / Touch ID / YubiKey), or approval by an already trusted device (see `docs/passkeys.md`). No password exists.
2. **Device receives:** Refresh token (long-lived, stored in OS keychain)
3. **Daily use:** Refresh token silently obtains access tokens (15-min TTL)
4. **Secret fields:** One biometric prompt unwraps `K_secret` for 15 minutes on that device; relocks on screen sleep
5. **YubiKey fields:** YubiKey touch on every open, installed app only
6. **Revocation:** Master invalidates refresh token server-side; device loses access on next token refresh

### Restricted Device (Wall Display)

1. **Setup:** Master clicks "Add display" in admin panel, QR code or 6-digit pairing code displayed
2. **Device receives:** Permanent device token (no expiry, no login prompt)
3. **Daily use:** Device token used for every request; no user interaction needed
4. **On server restart:** Device reconnects automatically with stored token
5. **Revocation:** Master revokes in admin panel; device shows blank screen immediately

### Guest Access (Shared Link)

1. **Creation:** User selects blocks, clicks "Share", chooses expiry (default 48h)
2. **Link generated:** Cryptographically signed URL containing scope + permissions + expiry
3. **Access:** Recipient opens link in browser; no account or login required
4. **Constraints:** Read-only, scoped to selected blocks, no navigation outside scope
5. **Expiry:** Automatic; also revocable manually by the sharing user
6. **Audit:** Every access logged (timestamp, IP, blocks viewed)

---

## Compromise Scenarios

### Scenario: Wall display compromised

**Attacker gains:** Device token, access to assigned databases (shopping list, IoT controls, family calendar)

**Attacker CANNOT:** See invoices/finances (not in allowed_databases), modify or delete data (read-only + limited allowed_actions), register new devices (can_admin=false), read Secret or YubiKey values (no keys, previews only), pivot to other devices (tokens are isolated per device)

**Response:** Master revokes device in admin panel. Token invalidated instantly.

### Scenario: Home server stolen, or read passively (disk, backup, root at rest)

**Attacker gains:** All ordinary data (titles, dates, page bodies, unprotected properties), clear previews, the derived semantic index, device token hashes, audit log, wrapped key copies (ciphertext)

**Attacker CANNOT:** Read any Secret or YubiKey value or file, unwrap `K_secret` or `K_yubikey` (wrapping secrets live in device secure hardware, passkeys, YubiKeys, the paper card), derive device tokens from hashes

**Mitigation:** A machine or disk taken while powered off gives nothing readable: the volume needs the owner's passphrase, the backups their own. Taken while running, or read by root, the volume is open and ordinary data relies on NetBird and passkeys; that is the accepted cost of search, AI and calendars working on it. Blocks the container freed before its move to the encrypted volume may still be readable in the host's storage pool.

### Scenario: Home server compromised while running (active attacker)

**Attacker gains:** Everything above, plus the ability to serve a trapped web app. If the user opens Secret fields in the browser during the compromise, `K_secret` can be exfiltrated.

**Attacker CANNOT:** Obtain `K_yubikey` (never unlocked in the browser; the installed app ships its own frontend), use the account recovery link to obtain any key

**Mitigation:** Accepted trade-off for Secret fields (server reachable over NetBird only). Put the most sensitive values at the YubiKey level. After a suspected compromise, rotate `K_secret` from the installed app.

**Offline app shell:** the web app is kept by a service worker so it starts without network, so a trapped page it kept would outlive the server's repair (it updates only when a new version is published and the page accepts it). After a server compromise, clearing each browser's site data (cache and service worker) is part of the procedure.

### Scenario: Phone stolen (unlocked)

**Attacker gains:** Ordinary data; Secret fields only if a Secret session is open (at most 15 minutes, closed when the screen sleeps) or if biometrics are bypassed; refresh token in keychain

**Attacker CANNOT:** Open YubiKey fields (YubiKey not present), act as admin (unless stolen phone belongs to admin)

**Response:** Master revokes the device remotely: refresh token invalidated, the device's wrapped key copy deleted. If attacker has no network access, the access token expires in 15 minutes.

### Scenario: YubiKey stolen

**Attacker gains:** The physical key

**Attacker CANNOT:** Decrypt anything without also having a signed-in session that serves the wrapped key copies and the encrypted values. The YubiKey alone holds no data and no key.

**Response:** Revoke that YubiKey from a trusted device (its wrapped copies are deleted), enrol a new one from the spare. Rotate `K_yubikey` if the thief may also have had account access.

### Scenario: Everything lost (phone, Mac, main YubiKey)

**Recovery:** Regain account access, then unwrap both keys with the off-site spare YubiKey, or `K_secret` only with the paper card. Without the spare YubiKey, YubiKey fields are lost by design.

---

## Audit Log

The audit log is a first-class, write-protected, queryable database:

- Records every copy of a protection key added or removed: `key_copies_added` (one batch, one gesture), `recovery_card_replaced`, `key_copy_removed`, and the copies a removed passkey took with it (`passkey_removed`, `keyCopies`). Who, which passkey or the card, which level and key version, and which passkey confirmed; never a salt, IV, ciphertext, KDF parameters or key id
- Proposal, not in the ticket yet: record Secret and YubiKey unlocks (timestamp, user, device, field; never the value). Unlocks need no server ceremony today, so the server does not see them
- Records all device registrations and revocations
- Records all guest link creations and accesses
- Records all permission changes
- Write-protected: entries can never be modified or deleted, even by admin
- Queryable: filterable by user, device, action, date range

---

## Design Decisions & Tradeoffs

| Decision | Rationale |
|----------|-----------|
| Protection per field and per file, not per database | Most of a database is ordinary (title, dates, status). Only a passport number or a scan needs protecting; per-database encryption would break search and calendars for nothing. |
| Ordinary data readable by the server | ≈ 90 % of data gets zero friction; search, AI, CalDAV/CardDAV work. Perimeter (NetBird, passkeys, disk encryption) protects it. |
| Clear preview typed at entry | Keeps identification, search and expiry reminders working on protected values without exposing the full value. |
| One key per level | A Secret unlock never opens YubiKey fields. Two keys, two gestures, no combined tier. |
| 15-minute Secret session, YubiKey every time | One Face ID covers a working session; YubiKey fields stay behind a physical gesture. |
| Secret fields unlock in the browser | Everyday usability over the trapped-page risk, accepted because the server is NetBird-only. YubiKey fields stay installed-app only. |
| Spare YubiKey + paper card as recovery | Works while the owner is alone, no third party. The separate recovery vault and household contacts come with the household. |
| Paper card does not open YubiKey fields | The YubiKey level promises "only with a YubiKey"; a paper path would break it. |
| Per-device token isolation | Compromising one device cannot escalate to others. Each token is independent. |
| Refresh token in OS keychain | Better than localStorage (encrypted by OS, behind biometrics). Tradeoff: if device is unlocked, token is accessible. |

---

## Summary

Devotion protects data at three levels. Ordinary data, the vast majority, is
server-readable and powers search, AI and calendars behind a private network
and passkeys. Chosen fields and files are encrypted on the device: Secret ones
open with a biometric check for a 15-minute session, YubiKey ones only with a
YubiKey in the installed app. A clear preview typed at entry keeps protected
values findable. Combined with per-device isolation and Zanzibar permissions,
the effective access is the intersection of three independent layers.

---

## Technical Appendix: Protected Values (key management and server data model)

Implemented by `access/enforce-encryption-tiers`, steps "key management
and wrapping" and the server data model (migration `039_wrapped_keys.sql`).
The protection, unlock and copy screens and the set-up and recovery screens
(Settings, "Data protection") are built on it.

### Invariants

1. **The server never decrypts.** It holds no level key and no secret that
   derives one. It stores ciphertext (wrapped key copies, envelopes,
   encrypted files) and hands it back to its owner.
2. **Ciphertext is opaque.** Every server path that reads a value as data
   (semantic index, view filters and sorts, formulas and rollups, CalDAV,
   CardDAV, CSV export) reads a protected value's `preview`, never its `ct`.
3. **The preview is the only clear part** of a protected value, and it is
   whatever the person chose to type as a hint.
4. **A keyless caller never receives ciphertext.** Restricted devices and
   guest links get `{v, level, preview?, redacted: true}` and no signed
   address for an encrypted file.

### Keys

| Key | Generated | Wrapped by | Unwraps where |
|-----|-----------|------------|---------------|
| `K_secret` (32 random bytes) | on the client | every passkey with PRF (platform passkeys and YubiKeys), the paper card | browser and installed app |
| `K_yubikey` (32 random bytes) | on the client | security keys only (client-declared `authenticator: "security-key"`, and refused for a passkey reported as not one; see *Registration mode*) | installed app only (the client refuses in a browser) |

- **Key id**: `HKDF-SHA256(K, salt = "", info = "devotion/key-id/v1")`,
  16 bytes, public. Every copy of one key version carries the same id; the
  server refuses a copy whose id disagrees with the version's
  (`KEY_ID_MISMATCH`) and a key id reused under another version.
- **Versions**: `key_version` counts rotations of a level key. Values carry
  the version they were encrypted under (`kv`). Old versions' copies stay
  until the client has re-encrypted and removes them.

### Wrapped copies (`wrapped_keys`)

```
KEK = HKDF-SHA256(ikm = secret, salt = copy.salt, info = "devotion/k-<level>/v1")
copy.ct = AES-256-GCM(KEK, iv = copy.iv, aad = "devotion/wrap/v1|<level>|<keyVersion>|<keyId>", K)
```

- `secret` is a passkey's **WebAuthn PRF** output for `copy.salt` (CTAP2
  `hmac-secret` on a YubiKey), or for the paper card
  `Argon2id(entropy of the 24 words, copy.salt, kdf)` (`kdf` stored with the
  copy; the server refuses less than 19 MiB and 2 passes; the client default
  is 64 MiB, 3 passes).
- The distinct `info` per level means one PRF output never opens both
  levels' copies.
- The paper card never wraps `K_yubikey` (CHECK constraint and service
  rule): the YubiKey level promises "only with a YubiKey".
- `GET /api/keys`, `POST /api/keys`, `DELETE /api/keys/{id}`: user only
  (hidden from restricted devices, 401 for guests). Adding and removing
  need a step-up `POST /api/passkeys/step-up {purpose: "manage_keys"}`.
- **A passkey copy is bound to the passkey that answered the step-up**: the
  body names no passkey. The client evaluates the PRF in that same
  assertion (`extensions.prf.eval`), so one gesture proves the step-up and
  yields the wrapping secret; the PRF output never enters the JSON sent to
  the server.
- `POST /api/keys` takes `{copies: [...], stepUp}`: one or two copies, at
  most one per level, **each with its own salt**, stored all or none. One
  touch of a YubiKey gives both levels (PRF `first` and `second`), and one
  PRF output still never derives both KEKs.
- **One card at a time**: a new card copy deletes the previous card's in the
  same transaction, so regenerating the card makes the old words open
  nothing.
- The last copy of a level's newest key cannot be removed
  (`LAST_KEY_COPY`), neither directly nor by deleting the passkey that holds
  it (its copies go by FK cascade; the delete is refused instead).
- Unlocking needs no server ceremony: the client lists the copies, asks
  `navigator.credentials.get` with a local challenge, `allowCredentials` =
  the copies' credential ids and `prf.evalByCredential` = their salts, then
  unwraps the answering one.
- Every add and remove goes to the audit log (see *Audit Log*), built field
  by field: never a salt, IV, ciphertext, KDF parameters or key id.

### Registration mode (`passkeys.attachment`, `transports`, `aaguid`, `backup_eligible`)

Migration 044. Every registration path (set-up, adding a passkey, a
recovery link, joining the household) keeps what the browser and the
authenticator reported: `authenticatorAttachment` and
`response.transports` as `PublicKeyCredential.toJSON()` places them, and,
read by the server from the attestation object's authenticator data, the
AAGUID (an all-zero one is stored as NULL) and the BE ("may be synced")
flag.

`POST /api/keys` refuses a `K_yubikey` copy (`NOT_A_SECURITY_KEY`) when the
passkey that signed the step-up was reported as:
- a platform authenticator (`attachment = platform`: Face ID, Touch ID,
  Windows Hello);
- a built-in one (`internal` among its transports);
- a phone reached by QR code (`hybrid`), which answers an assertion as
  `cross-platform`, so the client alone cannot tell it from a YubiKey;
- a synced passkey (BE set), which a YubiKey never is.

What this guarantees, and what it does not:
- It is the browser's report, not a proof. Devotion asks for the "none"
  attestation, so no manufacturer key signs any of it. It stops an honest
  mistake (an honest browser, the wrong authenticator touched); a hostile
  or compromised client can report anything and is not stopped. The
  YubiKey level's guarantee against such a client stays the installed
  app.
- **Unknown is accepted**: a passkey whose mode was never reported (every
  passkey registered before migration 044, or a browser that reports
  nothing) is accepted as before, with only the client's own check. For
  those, migration 044 recovered the BE flag from the stored webauthn-rs
  credential (`passkey.cred.backup_eligible`), so a synced one is still
  refused.
- Existing copies are never touched: the check runs only when a copy is
  added, and the last-copy rule (`LAST_KEY_COPY`) is unchanged.
- It runs once the signer is known, so a refused attempt spends its
  gesture. Nothing is stored.

### Enrolment flows (`front/src/lib/crypto/enrol.ts`)

Re-wrapping needs the raw key, which the unlock session never gives back
(non-extractable `CryptoKey`). Each flow opens the copies it needs, wraps,
and wipes the raw bytes before returning.

| Flow | Gestures |
|------|----------|
| First set-up | 1: the passkey touched receives `K_secret` (and `K_yubikey`, made then, when it is a YubiKey in the installed app) |
| Recovery card | 1 after Argon2id: the step-up assertion carries `prf.evalByCredential`, so it both proves the step-up and opens `K_secret` |
| Backup YubiKey | 3: an existing passkey (proof to add a passkey + opens its copies), the new YubiKey to register, the new YubiKey to receive both keys (prompt narrowed to it). Plus the main YubiKey when the first gesture did not open `K_yubikey` |
| New device's passkey | 2: another passkey, or the card's words (checked before any gesture), then the passkey to give access |

In a browser, `K_yubikey` is never minted or opened: set-up and a backup
YubiKey there cover the Secret level only.

### Protected value envelope

Stored in the entry's `properties.values.<column>`:

```json
{ "v": 1, "level": "secret", "alg": "A256GCM", "kv": 1,
  "iv": "<12 bytes b64url>", "ct": "<ciphertext+tag b64url>", "preview": "…4521" }
```

- `ct = AES-256-GCM(K_level, iv, aad = "devotion/value/v1|<level>|<kv>", UTF-8(JSON(value)))`.
- **Deviation from the research note** (per-field DEK, AAD binding block
  and property): values are encrypted directly under the level key, and the
  AAD binds the header only. A per-field DEK wrapped by the level key buys
  nothing here (rotating the level key rewrites as many rows either way, and
  nothing is shared per field). Binding the block id would make duplicated
  pages and templates undecryptable (they copy `properties` wholesale), and
  binding the column name would break on rename. ⚠️ Accepted consequence: a
  server that is compromised *while running* could swap two ciphertexts of
  the same user and level between cells. It still reads nothing, and the
  same attacker can already trap the web page (see *Accepted trade-off:
  browser unlock*).
- Server validation (`services/protected_value.rs`): exact key set,
  `v = 1`, `alg = A256GCM`, sizes of `iv` and `ct`, `preview` typed like the
  column (a date preview is a date, so deadlines and CalDAV still work;
  text previews at most 200 characters). Only text, number and date columns
  can hold envelopes.
- **Column protection**: `schema[].protection = "secret" | "yubikey"`
  (absent = ordinary). A protected column refuses clear values and
  envelopes of the other level, re-checked under the entry's row lock.
  `PUT /api/blocks/{id}/property-protection {name, level}` raises it only
  once no alive entry holds a clear value (`CLEAR_VALUES_REMAIN`): the
  client re-writes each value encrypted first, which an ordinary column
  accepts. Raising takes write access on the database. Lowering (to
  ordinary, or YubiKey to Secret) lets every value written next in
  clear, or at the weaker level, so it takes more: an owner of the
  database (403 `PROTECTION_LOWER_OWNER_ONLY`), a fresh passkey gesture
  in the same request (`stepUp` for `POST /api/passkeys/step-up
  {purpose: "lower_protection"}`, 403 `STEP_UP_REQUIRED` without it),
  and for a YubiKey column a passkey not reported as Face ID / Touch ID,
  a phone or a synced passkey (403 `PROTECTION_LOWER_NEEDS_YUBIKEY`). Decided under
  the collection's lock, and journaled (`column_protection_lowered`:
  column, from, to, the confirming passkey's name; never a value). A
  stolen session or an editor holding no key cannot lower a column. ⚠️
  The YubiKey rule rests on what the browser reported at registration,
  not on a proof: it stops a person touching the wrong authenticator,
  not a hostile client. Lowering changes nothing stored: the envelopes
  stay until the client writes them back readable, which the column
  accepts again.
- **History and trash**: a cell written as an envelope has its clear values
  erased from every revision of that page, in the same transaction.
  Raising a column erases the clear values left in trashed entries (they
  cannot be written by the client) and in every entry's history. ⚠️ Backups
  taken before keep the clear value until they expire.
- **Exports** keep the envelope (ciphertext) in `devotion-blocks.json`; the
  CSV shows the preview.

### Encrypted files

- Upload: multipart part `encryption` = `{v, level, alg, kv, iv, preview?}`
  before the `file` part (the ciphertext). No content sniffing; stored as
  `protected.bin`, `application/octet-stream`, always served as a download.
- Plaintext framing: `u32 BE header length || JSON {name, type} || bytes`,
  so the real name and type are encrypted too. AAD
  `"devotion/file/v1|<level>|<kv>"`.
- `files.encryption` holds the header. `GET /api/blocks/{id}/file-urls`
  signs no encrypted file for a keyless caller. Encrypted uploads record
  their uploader (`files.uploaded_by`).
- **Protecting a file already attached** (`services/file_protection_service.rs`):
  `POST /api/blocks/{id}/protect-file {fileId, protectedFileId?}`, by the
  page's owner only: an editor gets 403 `FILE_PROTECT_OWNER_ONLY`, since
  the file would go under the editor's own key and the owner could never
  open it again (nothing readable is left to restore). Without `protectedFileId` it only answers whether it
  may be done. With it, the page's node becomes the protected one and the
  readable upload is erased: trashed blocks and every revision get the
  protected node in its place, a document capture whose original it is
  goes (with its summary and the example made from it), imports forget
  it, its row and bytes are deleted, all in one transaction (a page never
  edited live has its body changed in that transaction too; a live page
  changes through its room first). The stored live document of that page,
  and of any other page whose updates mention the file, is compacted: the
  garbage-collected state keeps neither the old address nor the real
  name. A reference anywhere else alive (another page or entry, the
  page's own cover or a cell) refuses it before anything changes,
  `FILE_USED_ELSEWHERE`, naming no page. The erasure only touches what
  the caller owns: a trashed block, a revision or a trashed page's stored
  live document of a block they do not own, or a document capture someone
  else made (and did not file into this page), refuses it the same way,
  `FILE_KEPT_ELSEWHERE`. The body is written by the caller, so citing a
  file there proves nothing about it. Every open live room is saved
  before the check and again before the erasing transaction, so a copy
  pasted elsewhere a moment ago counts. A failure after a live page took
  the protected node (open editors already see it) puts the replaced node
  back and drops the encrypted upload: the refusal's "nothing changed" is
  true, and the block menu offers the action again. The replacement must be the
  caller's own encrypted upload, attached in no other live block. ⚠️
  Backups taken before keep the readable copy until they expire.

### Client (`front/src/lib/crypto/`)

- `keys.ts` (generation, key id, KEK, wrap/unwrap), `values.ts`, `files.ts`,
  `prf.ts` (PRF on top of `lib/webauthn.ts`; every registration now asks
  for the `prf` extension, since a YubiKey credential must be created with
  `hmac-secret`), `recovery.ts` (BIP-39 English words, Argon2id through
  `@noble/hashes`), `session.ts`, `clipboard.ts`, `unlock.ts` (the flows).
- **Unlock session**: in memory only, as non-extractable `CryptoKey`s (page
  script can use them, not read them out). Secret: 15 minutes from the
  unlock. YubiKey: 3 minutes after each use, and refused outside the
  installed app (`__TAURI_INTERNALS__`). Everything drops when the page is
  hidden or frozen, and on sign-out. Nothing in localStorage or IndexedDB.
- **Copy without showing**: clipboard cleared after 60 seconds, unless it no
  longer holds the value; cleared anyway when the page may not read it.
- A passkey that answers without a PRF output raises `PRF_UNAVAILABLE`
  (translated under `errors:crypto.*`), distinct from a wrong key.

### Screens (`front/src/features/protection/`)

- A cell is protected when its column has `protection` or its value is
  an envelope; `CellRenderer` sends both to `ProtectedValue`: masked
  hint, Show / Copy / Edit, re-masked on lock. A keyless reader sees the
  hint only; a YubiKey value in a browser offers the installed app.
- `lib/crypto/protect.ts`: `ensureUnlocked` (one prompt per level at a
  time; `create` makes the level's first key, wrapped for the passkey
  that answers, then opens it), `sealValue` / `openValue`,
  `sealFile` / `openFile`, and `cellClearValue`, the client mirror of the
  server's `cleartext`.
- Opening a YubiKey value or file asks for the key every time
  (`fresh`); the key held for a few minutes after that gesture only
  serves saving what was just opened. The auto-lock clock uses
  `sweep`, which is not a use, so the held key does expire.
- Raising an existing column (`protectColumn.ts`): open the level, list
  the entries, write each clear value back sealed, then
  `PUT property-protection`; one more pass on `CLEAR_VALUES_REMAIN`.
  Bulk hints: none, or the last 4 characters for text columns (a number
  or date hint would be the value itself).
- Protected attachments: the file node holds `url`, `name` = the hint,
  and `encryption` = the public header; preview only for raster images
  and PDFs (never a type that could run script in the app's origin).
- Making a value ordinary again ("Rendre ordinaire…", `makeOrdinary.ts`):
  one value is opened and written back readable; in a protected column
  the whole column goes: every level used is opened (one gesture each),
  every value decrypted first (one that does not open changes nothing),
  the column lowered, then each value written back readable. Stopped
  midway, the remaining values stay protected one by one. The decrypted
  value goes straight to the server, never through the offline queue,
  where it would wait on the device and, refused at replay, be kept there
  as a version to recover: offline, or with a write still queued on that
  entry, it is refused before the gesture (`OFFLINE_MAKE_ORDINARY`).
- Protecting a file already attached ("Protéger ce fichier…" in the
  block menu, `fileProtection.ts::protectAttachedFile`): ask the server,
  open the level, download, encrypt, upload, swap; the editor changes its
  node in place (never remove and insert: a live page that already got
  the server's change must keep a single node). A link in the text to the
  same upload keeps its words and loses its address, on the server and in
  the editor alike: turned into a file block it would land mid-paragraph.
- An unlock that fails with no copy answering, or with the passkey
  prompt closed without an answer (all a device whose passkey holds no
  copy can do), offers "Autoriser une clé d'accès": Settings › Data
  protection with the grant form open (`/settings?protection=grant#protection`).

### Not measured

- Which browsers report `authenticatorAttachment`, transports, a non-zero
  AAGUID and the BE flag at registration, for a YubiKey, Face ID / Touch ID
  and a phone by QR code: the check is exercised with reported values in
  tests, never with real authenticators.

- PRF in real browsers and in Tauri's WKWebView / Android WebView; whether
  `prf.enabled` at registration is reported; `hmac-secret` through Safari to
  a roaming YubiKey (documented as not forwarded on iOS).
- webauthn-rs tolerating the `hmac-secret` authenticator extension on
  registration and assertion: read in its source (it logs extensions and
  does not refuse unsolicited ones), not exercised: the software
  authenticator used in tests has no PRF.
- Unlock uses the page's host as relying party id; a server configured
  with a different `DEVOTION_WEBAUTHN_RP_ID` needs it passed explicitly.
