# Devotion — Request Flow Architecture

**Version:** 1.0
**Date:** 2026-04-11
**Status:** Design — Pre-implementation

This document describes the complete path of a user action from the UI to the database and back.

---

## Overview

```
User Action (click, type, voice, photo)
       │
       ▼
┌──────────────┐
│ React UI     │  Frontend (runs in Tauri webview or browser)
│ + shadcn/ui  │
└──────┬───────┘
       │ HTTP request (always, even from Tauri)
       ▼
┌──────────────┐
│ Axum Router  │  HTTP layer (runs only on the self-hosted server)
└──────┬───────┘
       │ extracts CallerIdentity from token
       ▼
┌──────────────┐
│ Service      │  Business logic (permissions, validation, encryption)
│ Layer        │
└──────┬───────┘
       │ SQL via sqlx
       ▼
┌──────────────┐
│ PostgreSQL   │  Storage (blocks table + derived indexes)
└──────────────┘
```

All clients (Tauri desktop, Tauri mobile, web browser, wall display, guest link) use the same HTTP path. There is no alternative access path.

---

## Detailed Flow: Read Operation

Example: Lina opens the "Courses" database on her phone.

```
1. FRONTEND
   Lina taps "Courses" in the UI
   React sends: GET /api/blocks/{courses-id}/children
   Headers: Authorization: Bearer {access_token}

2. AXUM ROUTER
   Receives the HTTP request
   Middleware extracts the token → resolves CallerIdentity:
     {
       subject_id: lina-uuid,
       subject_type: User,
       device_id: iphone-lina-uuid,
       device_level: Trusted
     }
   Routes to the appropriate handler

3. HANDLER (thin adapter)
   async fn get_children(caller: CallerIdentity, block_id: Uuid)
     → calls service.get_children(caller, block_id)

4. SERVICE LAYER
   a. Permission check (Zanzibar graph in memory):
      can_access(lina, courses-id, Viewer) → true
      (Lina is in group:foyer, and database:courses#editor@group:foyer exists)
   
   b. Device check:
      device:iphone-lina is Trusted → no additional restriction
      (if it were the iPad Cuisine, check allowed_databases)
   
   c. Fetch from DB:
      SELECT * FROM blocks
      WHERE parent_id = {courses-id} AND alive = true
      ORDER BY sort_order
   
   d. Filter results:
      For each child block, verify can_access(lina, child_id, Viewer)
      Remove any blocks Lina cannot see
      (Gap #13: invisible blocks are silently excluded, not "access denied")
   
   e. Encryption handling:
      If database is Tier 1 (ZK): meta is in clear, content is encrypted blob
      → return encrypted content as-is, client will decrypt
      If database is Tier 2/3: return everything in clear
   
   f. Return filtered block list

5. RESPONSE
   Axum serializes → HTTP response → React receives → UI renders
   If Tier 1: React uses key from keychain to decrypt content for display

```

---

## Detailed Flow: Write Operation

Example: Rcaillat adds a new invoice entry to the "Factures" database.

```
1. FRONTEND
   Rcaillat fills in: Emitter="EDF", Amount=125.50, Date=2026-04-15
   React sends: POST /api/blocks
   Body: {
     type: "page",
     parent_id: "{factures-collection-id}",
     properties: {
       meta: { title: "Facture EDF", values: { ... } },
       content: "{encrypted_blob}"   ← client encrypted if Tier 1
     }
   }
   Headers: Authorization: Bearer {access_token}

2. AXUM ROUTER
   Extracts CallerIdentity (Rcaillat, trusted desktop)

3. SERVICE LAYER
   a. Permission check:
      can_access(rcaillat, factures-collection-id, Editor) → true
   
   b. Device check:
      Trusted device → no restriction
   
   c. Validate block:
      - parent exists and is a collection
      - properties match the collection schema
      - required fields present
   
   d. Write to DB (single transaction):
      INSERT INTO blocks (id, type, parent_id, properties, ...)
      VALUES (new-uuid, 'page', factures-id, {...}, ...)
   
   e. Update derived semantic index:
      Extract semantic tags from the collection schema
      INSERT INTO semantic_index (block_id, collection_id, semantic_tag, value_date, ...)
      VALUES (new-uuid, factures-id, 'is-deadline', '2026-04-15', ...)
      VALUES (new-uuid, factures-id, 'is-amount', 125.50, ...)
   
   f. Update permission graph (in memory):
      New block inherits from parent → no tuple to create
   
   g. Emit event on event bus:
      { type: "block.created", block_id: new-uuid, collection_id: factures-id }
      → listeners (dashboard, notifications) will receive if they have permissions
   
   h. Return created block

4. RESPONSE
   HTTP 201 → React updates UI

```

---

## Detailed Flow: Offline Write + Sync

Example: Lina adds "Lait" to the shopping list while in the metro (no network).

```
1. FRONTEND (offline)
   Lina types "Lait" and taps add
   React detects: no network available
   
2. TAURI LOCAL QUEUE
   Instead of HTTP request, Tauri stores the change locally:
   {
     action: "create_block",
     parent_id: "{courses-collection-id}",
     properties: { meta: { title: "Lait", values: {} } },
     timestamp: "2026-04-11T08:32:00Z",
     device_id: "iphone-lina-uuid"
   }
   
   UI shows the item immediately (optimistic update)
   Badge: "offline — 1 change pending"

3. NETWORK RETURNS
   Tauri detects network available
   Sends queued changes to Axum via HTTP:
   POST /api/sync/push
   Body: [{ action: "create_block", ... }]

4. SERVICE LAYER (server)
   a. Permission check: can Lina create in Courses? → yes
   b. Conflict check (CRDT): any conflicting changes since timestamp?
   c. Apply change → INSERT INTO blocks
   d. Update semantic index
   e. Emit event
   f. Return sync result

5. TAURI
   Receives confirmation
   Clears the change from local queue
   Badge disappears

```

---

## Detailed Flow: Wall Display

Example: The kitchen iPad displays the family dashboard.

```
1. STARTUP
   iPad boots → browser opens in kiosk mode → loads Devotion web app
   Authenticates with permanent device token (stored in localStorage)
   
2. AXUM ROUTER
   Extracts CallerIdentity:
   {
     subject_id: ipad-cuisine-uuid,
     subject_type: Device,
     device_id: ipad-cuisine-uuid,
     device_level: Restricted
   }

3. SERVICE LAYER
   a. Permission check:
      Device is Restricted → check allowed_dashboards
      dashboard:cuisine is in the list → OK
   
   b. Fetch dashboard blocks + widget data
   
   c. For each widget's data source:
      Check: is this database in device's allowed_databases?
      YES → include data
      NO → skip silently (Gap #13: widget shows nothing, no error)
   
   d. Encryption check:
      Restricted device has no ZK key → Tier 1 content is not returned
      Tier 1 meta IS returned (if database is in allowed_databases)
      Tier 0 data is never returned to restricted devices
   
   e. Return dashboard + filtered widget data

4. REAL-TIME UPDATES
   iPad opens SSE/WebSocket connection for live updates
   Server filters events by device permissions before sending
   Dashboard widgets update in real-time

5. COMPROMISE SCENARIO
   Someone taps the iPad and tries to access /api/blocks/{factures-id}
   Service layer: factures-id NOT in allowed_databases → 404 Not Found
   No escalation possible: device token has no admin rights

```

---

## Detailed Flow: Guest Access

Example: Dr. Martin opens a shared health record link.

```
1. LINK
   Dr. Martin receives: https://devotion.local/share/TOKEN_ABC123

2. AXUM ROUTER
   Extracts CallerIdentity from the signed share token:
   {
     subject_id: share-token-uuid,
     subject_type: Guest,
     device_id: null,
     device_level: Guest,
     scoped_blocks: [page-rdv-1, page-rdv-2, page-vaccines],
     expires_at: "2026-04-13T00:00:00Z",
     relation: Viewer
   }

3. SERVICE LAYER
   a. Check expiry: is the token still valid? → yes
   b. Check scope: is the requested block in scoped_blocks? → yes
   c. Fetch block data
   d. Encryption: Guest has no ZK key → Tier 1 content not returned
      (if sharing Tier 1 data, the sharer must have decrypted
       and re-encrypted specifically for the share link — or share
       only meta)
   e. Return block data (read-only)

4. NAVIGATION ATTEMPT
   Dr. Martin tries to navigate to the parent database
   Service: parent-database-id NOT in scoped_blocks → 404 Not Found
   No breadcrumb, no parent link shown in the UI

5. EXPIRY
   After 48h, any request with this token → 401 Unauthorized
   Audit log: "Share token TOKEN_ABC123 expired"

```

---

## CallerIdentity Structure

Every request is resolved to a single identity:

```rust
struct CallerIdentity {
    // Who
    subject_id: Uuid,
    subject_type: SubjectType,    // User, Device, Guest
    
    // From where
    device_id: Option<Uuid>,
    device_level: DeviceLevel,    // Trusted, Restricted, Guest
    
    // Restrictions (for restricted devices and guests)
    allowed_databases: Option<Vec<Uuid>>,
    allowed_dashboards: Option<Vec<Uuid>>,
    allowed_actions: Option<Vec<Action>>,
    
    // Scope (for guest links)
    scoped_blocks: Option<Vec<Uuid>>,
    expires_at: Option<DateTime>,
}
```

The service layer uses this single struct for ALL permission decisions. It does not care whether the request came from a Tauri app, a web browser, a wall display, or a share link.

---

## Architecture Summary

| Principle | Implementation |
|-----------|---------------|
| Single access path | All clients use HTTP to Axum. No Tauri commands bypass. |
| Single permission check point | Service layer. Handlers are thin adapters. |
| Single identity model | CallerIdentity covers users, devices, and guests. |
| Invisible denial | Inaccessible objects return 404, not 403. Never appear in lists, search, or autocomplete. |
| Offline = client queue | Tauri stores changes locally, syncs via HTTP when network returns. No backend logic on client. |
| Backend stays on server | Axum + PostgreSQL run only in Docker on the self-hosted server. Clients are pure consumers. |
