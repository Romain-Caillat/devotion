# Devotion Security Model

**Version:** 2.0
**Date:** 2026-09-27
**Status:** Design — encryption levels decided, not implemented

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
`encryption_tier` column created by the first migration predates this decision
and is read by nothing; the implementation will replace it.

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
- Disk encryption at rest, TLS in transit.
- Zanzibar permissions and device scopes apply as everywhere.

No friction: nothing to unlock, and every feature works on it.

### Secret and YubiKey fields

**Keys.** One 256-bit key per level and per user:
- `K_secret` is wrapped by each trusted device's biometric-gated key (Secure
  Enclave / Keychain, Android Keystore + BiometricPrompt, Windows Hello / TPM),
  by each passkey through the WebAuthn PRF extension, by each YubiKey through
  CTAP2 `hmac-secret`, and by the paper recovery card.
- `K_yubikey` is wrapped by the YubiKeys only (`hmac-secret`).

Every wrapped copy is ciphertext stored on the server. A YubiKey never holds a
key; it derives the secret that unwraps the stored copy. Each value or file is
encrypted on the device (AEAD, associated data binding block, property and
schema version) under a per-field data key wrapped by the level key.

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

**Mitigation:** Ordinary data relies on NetBird, passkeys and disk encryption; that is the accepted cost of search, AI and calendars working on it.

### Scenario: Home server compromised while running (active attacker)

**Attacker gains:** Everything above, plus the ability to serve a trapped web app. If the user opens Secret fields in the browser during the compromise, `K_secret` can be exfiltrated.

**Attacker CANNOT:** Obtain `K_yubikey` (never unlocked in the browser; the installed app ships its own frontend), use the account recovery link to obtain any key

**Mitigation:** Accepted trade-off for Secret fields (server reachable over NetBird only). Put the most sensitive values at the YubiKey level. After a suspected compromise, rotate `K_secret` from the installed app.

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

- Proposal, not in the ticket yet: record Secret and YubiKey unlocks and copies (timestamp, user, device, field; never the value)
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
