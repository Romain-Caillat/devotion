# Devotion Security Model

**Version:** 1.0
**Date:** 2026-04-11
**Status:** Design — Pre-implementation

This document defines the security architecture for Devotion. It covers the encryption model, device management, authentication, and permission boundaries.

---

## Core Principle: Defense in Depth

Security is enforced at 3 independent layers that multiply together:

1. **Encryption layer** — What data is readable by whom (4 tiers)
2. **Device layer** — What each physical device can access (3 levels)
3. **Permission layer** — What each user can see (Zanzibar-style)

Effective access = intersection of all 3 layers. Compromising one layer does not compromise the others.

---

## Encryption Model: 4 Tiers

Each database in Devotion declares an encryption tier at creation. The tier determines who can read the data and under what conditions.

### Tier Overview

| Tier | Name | Meta (structured values) | Content (body, files, notes) | Unlock mechanism |
|------|------|------------------------|----------------------------|-----------------|
| 0 | **Vault** | Encrypted (YubiKey) | Encrypted (YubiKey) | Physical YubiKey (FIDO2/WebAuthn) |
| 1 | **Zero-knowledge** | Clear on server | Encrypted (client-side) | Biometrics (Touch ID, Face ID, Windows Hello) |
| 2 | **Server-encrypted** | Clear on server | Clear on server (audited) | Standard login |
| 3 | **At-rest** | Clear on server | Clear on server | None (transparent) |

### Meta vs Content Separation

Every block's `properties` JSONB is logically divided into two zones:

- **Meta** — Structured property values (title, amount, date, status, emitter). Used by the dashboard, calendar, query engine, LLM, and derived semantic index.
- **Content** — Rich text body, attached files (PDFs, scans), detailed notes, comments. The sensitive payload.

This separation allows Tier 1 (zero-knowledge) databases to participate in cross-database queries, dashboards, and notifications via their metadata while keeping the actual content encrypted and client-only.

### Tier 0: Vault (YubiKey-protected)

**Purpose:** The most sensitive data — testament, legal documents, recovery keys, critical credentials.

**Mechanism:**
- Encryption key is derived from the YubiKey via HMAC-SHA256
- The key is NEVER stored anywhere — not on disk, not in keychain, not in memory after use
- Both meta and content are encrypted; the server stores opaque blobs
- To read: the YubiKey must be physically present (USB or NFC)
- After the user closes the Vault, the decryption key is zeroed from memory

**Constraints:**
- Not in the derived semantic index (server cannot read meta)
- Not visible on dashboards without YubiKey present
- Not accessible to the LLM without YubiKey present
- Not syncable server-side (CRDT merge must happen client-side with YubiKey)
- Only accessible on trusted devices

### Tier 1: Zero-Knowledge (Revised)

**Purpose:** Private data that benefits from metadata visibility — invoices, health records, personal finances.

**Mechanism:**
- Meta (property values) is stored in clear on the server and indexed normally
- Content (page body, files, notes) is encrypted client-side with a per-user key stored in the OS keychain
- The server never sees the content; it stores an encrypted blob
- To read content: biometric unlock required (key retrieved from keychain)

**What the server CAN do:**
- Index meta in the derived semantic index
- Show "3 invoices overdue" on the dashboard
- Include deadlines in the global calendar
- Let the LLM answer "which invoices are overdue?" (using meta only)
- Send notifications based on meta values

**What the server CANNOT do:**
- Read the PDF scan of the invoice
- Read personal notes attached to a health record
- Access the rich text body of any page

### Tier 2: Server-Encrypted

**Purpose:** Sensitive data that the server needs to process — administrative documents, detailed financial records.

**Mechanism:**
- Both meta and content are readable by the server
- All access is logged in the write-protected audit log (timestamp, user, device, action)
- The local LLM can access this data for queries and correlations
- Data is encrypted at rest on disk and in transit (TLS 1.3)

### Tier 3: At-Rest

**Purpose:** Household-shared data with standard protection — shopping lists, IoT controls, family calendar, media.

**Mechanism:**
- Standard encryption at rest (disk-level) and in transit (TLS 1.3)
- No additional access logging beyond standard server logs
- Accessible to all household members with appropriate permissions

---

## Device Management

Every device that accesses Devotion is registered and managed by the master user (admin).

### Device Levels

| Level | Name | Examples | Auth method | Data access | Admin actions |
|-------|------|----------|-------------|-------------|---------------|
| **Trusted** | Personal interactive device | Desktop, phone, tablet | Refresh token + biometrics | Full user permissions, ZK key in keychain, Vault with YubiKey | None (unless user is admin) |
| **Restricted** | Permanent display | Wall dashboard, kitchen iPad | Permanent device token | Assigned databases/dashboards only, read-only by default, NO ZK/Vault | None |
| **Guest** | Ephemeral access | Doctor, accountant, visitor | Signed URL with expiry | Scoped to specific blocks, read-only, NO ZK/Vault | None |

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
├── has_zk_key        BOOLEAN (false for restricted/guest)
├── has_vault_access  BOOLEAN (true only for trusted devices with YubiKey)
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
                 ∩ Encryption tier accessibility (device has key?)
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
4. **Sensitive data (Tier 1):** Biometric prompt to retrieve ZK decryption key from keychain
5. **Vault data (Tier 0):** YubiKey touch required (FIDO2)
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

**Attacker CANNOT:** See invoices/finances (not in allowed_databases), modify or delete data (read-only + limited allowed_actions), register new devices (can_admin=false), access ZK or Vault data (no keys), pivot to other devices (tokens are isolated per device)

**Response:** Master revokes device in admin panel. Token invalidated instantly.

### Scenario: Home server compromised (root access)

**Attacker gains:** All Tier 2 and 3 data in clear, derived semantic index (meta values), device token hashes, audit log, Tier 1 meta (property values in clear)

**Attacker CANNOT:** Read Tier 1 content (encrypted client-side, key in client keychain), read any Tier 0 data (encrypted with YubiKey-derived key, never on server), derive device tokens from hashes

**Mitigation:** Tier 0 and 1 content are safe. Tier 1 meta exposure is the tradeoff for dashboard/calendar/LLM functionality.

### Scenario: Phone stolen (unlocked)

**Attacker gains:** Access to Tier 1 data if biometric is bypassed (device already unlocked), refresh token in keychain

**Attacker CANNOT:** Access Vault data (YubiKey not present), act as admin (unless stolen phone belongs to admin)

**Response:** Master revokes the device remotely. Refresh token invalidated. If attacker has no network access, the access token expires in 15 minutes.

### Scenario: YubiKey stolen

**Attacker gains:** The physical key

**Attacker CANNOT:** Decrypt Vault data without also having access to a trusted device with the encrypted blobs. The YubiKey alone is useless — it derives a key, but the encrypted data is on the server/client, not on the key.

**Response:** User registers a new YubiKey via a recovery procedure, re-encrypts Vault data with the new key. Old YubiKey-derived key no longer matches.

---

## Audit Log

The audit log is a first-class, write-protected, queryable database:

- Records all access to Tier 2 data (timestamp, user, device, action, blocks accessed)
- Records all Vault unlock events
- Records all device registrations and revocations
- Records all guest link creations and accesses
- Records all permission changes
- Write-protected: entries can never be modified or deleted, even by admin
- Queryable: filterable by user, device, action, date range

---

## Design Decisions & Tradeoffs

| Decision | Rationale |
|----------|-----------|
| Tier 1 meta in clear on server | Enables dashboards, calendar, notifications, LLM queries without constant biometric prompts. Content remains encrypted. Pragmatic tradeoff. |
| Tier 0 fully opaque to server | For truly critical data, even metadata is sensitive (knowing a testament exists is information). No compromise. |
| Per-device token isolation | Compromising one device cannot escalate to others. Each token is independent. |
| No Tier 0/1 data in derived index when encrypted | The semantic index contains values in clear. Tier 0 meta cannot be indexed. Tier 1 meta can because it's stored in clear. |
| Refresh token in OS keychain | Better than localStorage (encrypted by OS, behind biometrics). Tradeoff: if device is unlocked, token is accessible. |
| CRDT sync of encrypted data deferred to J5 | Client-side merge of Tier 0/1 data is a hard problem. Not needed until multi-device sync. |

---

## Summary

Devotion's security model provides 4 levels of data protection, from transparent (Tier 3) to physically-gated (Tier 0). Combined with per-device isolation and Zanzibar permissions, the effective access is the intersection of three independent layers.

The key innovation is the **meta/content separation at Tier 1**: metadata participates in the system's intelligence (queries, dashboards, LLM) while content remains zero-knowledge. This avoids the usual tradeoff between "fully encrypted but dumb" and "fully readable but exposed."

For a self-hosted personal platform, this model exceeds the security of cloud-hosted alternatives (Notion, Obsidian Sync) while preserving the full-featured experience that makes Devotion useful as a daily tool.
