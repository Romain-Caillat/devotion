# Story 4.4: Guest Access via Shared Links

Status: review

<!-- Note: Validation is optional. Run validate-create-story for quality check before dev-story. -->

## Story

As a **user**,
I want **to mint cryptographically-signed, time-limited, scope-restricted sharing links for a specific block (page / database / dashboard) so an external person with no Devotion account can open the link, read ONLY the scoped block and its descendants in a chromeless read-only surface, be silently bounced (404) if they try to navigate anywhere outside the scope, and be hard-cut (401) the instant the link expires or is revoked**,
so that **the External Guest journey (PRD Journey 3 — "Rcaillat generates a 48h `viewer` link scoped to vaccination records for Dr. Martin; the link expires automatically; access revocation is logged") works end-to-end, closing FR38 ("share specific entries or databases with time-limited, scope-restricted links that require no account creation"), FR39 ("shared links expire automatically and access revocation is logged"), and NFR11 ("shared access links use cryptographically secure tokens with enforced expiry; no enumeration possible"). Story 4.4 fills the third mode of the `<ShareDialog>` Flow 5 that Story 4.3 shipped as a `coming in Story 4.4` placeholder, and lights up the `CallerIdentity::Guest` arm + the `scoped_blocks` field that Stories 4.1-4.3 stubbed but never populated.**

Story 4.4 is the FIRST story in Epic 4 to introduce a **second, non-user authentication path**. Until now `CallerIdentity` has only ever been a logged-in `User` (Story 4.1) resolved from a session-backed access token. Story 4.4 adds the `Guest` arm: a guest presents a signed share-token (in the URL, not an `Authorization` header — the link must be openable by pasting it into any browser), the backend validates the token's HMAC + expiry + revocation against the new `share_tokens` table, and synthesises a `CallerIdentity { subject_type: Guest, scoped_blocks: Some([...]), expires_at: Some(...) }`. The guest's read authorization is NOT resolved through the Zanzibar tuple graph (a guest has no `users(id)` row, no tuple) — it is resolved through a **separate, scope-list primitive** `can_guest_access(scoped_blocks, target_block)` that returns true iff `target_block` is one of the `scoped_blocks` OR a descendant of one (walking the same `parents` map `can_access` walks, so a guest scoped to a database can read its entries but not its siblings).

The single most important architectural choice in 4.4: **the share token is the bearer of BOTH identity AND scope**. There is no guest session, no guest user row, no guest tuple. The token IS the grant. This is the architecture spec's "Cryptographically signed URL with scope + expiry — No account needed, read-only, auto-expires, audit logged" (line 187) made concrete. Revocation is a single `UPDATE share_tokens SET revoked_at = now()` — the next request bearing that token resolves to `Ok(None)` and the guest is cut. Expiry is enforced at validation time (`expires_at <= now()` → `Ok(None)` → 401), mirroring exactly how Story 4.1's `caller_identity_for_access_token` enforces `access_expires_at`.

What this story MUST close in one pass:

- **`share_tokens` table (migration 010).** Stores one row per minted link. The raw token is NEVER stored — only its **HMAC-SHA256 hash** (same `hmac_token` helper + same `DEVOTION_TOKEN_HMAC_KEY` as Story 4.1's session tokens), so a DB dump can't reconstruct a live link. Columns: `id UUID PK`, `object_id UUID` (the block the link was generated FROM — the anchor shown in the share dialog), `scoped_blocks UUID[]` (the explicit read-scope; defaults to `[object_id]` for the v1 "share this whole page" flow), `relation TEXT` (always `'viewer'` in v1 — the schema carries the column so a future `commenter`-link doesn't need a migration), `created_by UUID` (the minting user), `token_hash TEXT NOT NULL`, `expires_at TIMESTAMPTZ NOT NULL`, `revoked_at TIMESTAMPTZ`, `last_used_at TIMESTAMPTZ`, `created_at TIMESTAMPTZ NOT NULL DEFAULT now()`. Partial index `CREATE INDEX ... ON share_tokens (token_hash) WHERE revoked_at IS NULL` for the hot validation lookup. **No FK on `object_id`** — mirror of the `permissions.object_id` decision (the architecture allows future `object_type='view'` scopes; `permanent_delete_block` already issues an explicit `DELETE FROM permissions WHERE object_id = $1` and Story 4.4 adds the parallel `DELETE FROM share_tokens WHERE object_id = $1 OR $1 = ANY(scoped_blocks)` so a hard-deleted block doesn't leave a dangling live link).

- **`db::share_tokens` pure-SQL adapter** (`back/src/db/share_tokens.rs`, NEW). Helpers, all taking plain `Uuid` / `&str` / `&[Uuid]` args (no kind-aware logic — layering rule preserved, NO new `db/` ↔ `services/` exception): `insert_share_token(pool, object_id, scoped_blocks, relation, created_by, token_hash, expires_at) -> Uuid`; `find_active_by_hash(pool, token_hash) -> Option<ShareTokenRow>` (the validation hot path — `WHERE token_hash = $1 AND revoked_at IS NULL`); `touch_last_used(pool, id)` (best-effort `UPDATE ... SET last_used_at = now()`); `list_by_object(pool, object_id) -> Vec<ShareTokenRow>` (for the dialog's "active links" list); `find_by_id(pool, id) -> Option<ShareTokenRow>`; `revoke_by_id(pool, id) -> u64` (returns affected-row count for the idempotent-revoke discriminator); `delete_by_object_or_scope(pool, object_id) -> u64` (a plain-pool sibling of `db::permissions::delete_tuples_by_object` — `permanent_delete_block` calls them sequentially, NOT in a single tx; see Task 1.4). `ShareTokenRow` is `pub(crate)` (mirror of `TupleRow` from Story 4.3); the row→domain mapping lives in `services::share_token_service`.

- **`services::share_token_service` (NEW module).** The kind-aware surface:
  - `mint(pool, graph, caller_id, object_id, scoped_blocks, expires_in_seconds) -> Result<MintOutput, AppError>`:
    1. Caller authorization: `caller_role = graph.effective_relation(caller_id, object_id)`. `None` → `404 NotFound` (Gap #13 — can't share what you can't see). `< Admin` → `403 INSUFFICIENT_ROLE_TO_SHARE` (a new `AppError::Forbidden` code — mirror of `INSUFFICIENT_ROLE_TO_GRANT`; sharing externally is at least as privileged as granting internally).
    2. Scope validation: every id in `scoped_blocks` MUST be `object_id` itself OR a descendant of `object_id` in the graph (`graph.descendants(object_id)` ∋ id). A scope that escapes the anchor → `400 VALIDATION_ERROR_SHARE_SCOPE_ESCAPES_ANCHOR`. Empty `scoped_blocks` → default to `vec![object_id]`. This prevents a 4.4-era bug where an Admin on page A mints a link scoped to page B they don't control.
    3. Expiry validation: `expires_in_seconds` must be in `[MIN_SHARE_TTL_SECONDS = 300 (5 min), MAX_SHARE_TTL_SECONDS = 7_776_000 (90 days)]`. Out of range → `400 VALIDATION_ERROR_SHARE_TTL_OUT_OF_RANGE`. `expires_at = now() + Duration::seconds(expires_in_seconds)`.
    4. Mint: `let raw = random_token();` (reuse Story 4.1's `random_token()` — 32 CSPRNG bytes, 43-char URL-safe base64, satisfies NFR11 "no enumeration possible"). `let hash = hmac_token(hmac_key, &raw);`. `db::share_tokens::insert_share_token(...)` with `relation = "viewer"`. **NOTE: `random_token` + `hmac_token` are currently PRIVATE (`fn`) in `auth.rs` — promote BOTH to `pub(crate)` so `share_token_service` can call them (they were module-private because Story 4.1 only used them inside `auth.rs`). The `mint` signature therefore takes `hmac_key: &[u8]` (from `AuthState.hmac_key`).
    5. Return `MintOutput { id, raw_token: raw, expires_at }`. **The raw token is returned EXACTLY ONCE** — at mint time — and never persisted. The caller (handler) builds the shareable URL `{frontend_origin}/share/{raw_token}`.
  - `validate(pool, hmac_key, raw_token) -> Result<Option<GuestContext>, AppError>`:
    1. `let hash = hmac_token(hmac_key, raw_token);`
    2. `db::share_tokens::find_active_by_hash(pool, &hash)` → `None` → `Ok(None)` (no live token; the middleware turns this into 401).
    3. `if row.expires_at <= Utc::now() { return Ok(None); }` (expired → treated identically to "not found" — no information leak about whether a token ever existed).
    4. Best-effort `db::share_tokens::touch_last_used(pool, row.id)` (fire-and-forget; a touch failure must NOT fail the request — log + continue. This is the FR39/Journey-3 "records exactly what was viewed and when" partial trail until the Story 4.8 audit log lands).
    5. `Ok(Some(GuestContext { scoped_blocks: row.scoped_blocks, relation: Relation::Viewer, expires_at: row.expires_at, share_token_id: row.id }))`.
  - `list_by_object(pool, graph, caller_id, object_id) -> Result<Vec<ShareLinkRow>, AppError>`: caller must have `>= Admin` on `object_id` (sharing surface is admin-only — a Viewer shouldn't enumerate who else has a link). Returns the active (non-revoked, non-expired) links with `{ id, scopedBlocks, expiresAt, createdAt, lastUsedAt }`. **The raw token is NOT returned** (it doesn't exist server-side — only its hash). A link in the list can be revoked but NOT re-displayed; this is the textbook "show the token once" UX.
  - `revoke(pool, graph, caller_id, token_id) -> Result<(), AppError>`: load via `find_by_id`. Not found → `404`. Caller must have `>= Admin` on the token's `object_id` (else `404` if `< Viewer`, `403 INSUFFICIENT_ROLE_TO_REVOKE_SHARE` if Viewer/Editor/Commenter). `db::share_tokens::revoke_by_id` → 0 rows affected (already revoked) → still `204` (idempotent, mirror of Story 4.1 logout). **No cascade** — a share token has no `granted_by` chain; revoking one link affects only that link.

- **`CallerIdentity::Guest` arm — `auth::caller_identity_for_share_token`.** A NEW function in `back/src/services/auth.rs` (sibling of `caller_identity_for_access_token`). Given a raw share-token, calls `share_token_service::validate(...)` and on `Some(ctx)` returns:
  ```rust
  CallerIdentity {
      subject_id: ctx.share_token_id,   // the token id IS the guest's pseudo-identity (stable per-link, used for audit + can_guest_access keying)
      subject_type: SubjectType::Guest,
      device_id: None,
      device_level: DeviceLevel::Guest,
      allowed_databases: None,
      allowed_dashboards: None,
      allowed_actions: None,             // read-only is enforced by the gate (Guest → Viewer ceiling), not by an action list in v1
      scoped_blocks: Some(ctx.scoped_blocks),
      expires_at: Some(ctx.expires_at),
  }
  ```
  This is the architecture-spec `CallerIdentity` shape (line 227-238) finally populating `subject_type: Guest` + `scoped_blocks` + `expires_at`.

- **Guest-token extraction in the middleware.** The share token arrives as a **query parameter** `?st=<raw_token>` (NOT an `Authorization` header — a guest pasting a URL into a browser can't set headers). `caller_identity_middleware` is extended: after the existing `Authorization: Bearer` branch (which stays the User path), add a fallback branch — if no Bearer header BUT the request carries a `?st=` query param (OR an `X-Share-Token` header for the SPA's `fetch`/GraphQL calls which CAN set headers and prefer not to leak the token in query-string server logs), resolve via `caller_identity_for_share_token`. Resolution rules mirror the User path: present-but-invalid/expired/revoked token → hard `401 INVALID_SHARE_TOKEN`; no token at all → loose pass (no extension injected). **Precedence: a valid Bearer User token wins over a share token if both are present** (an authenticated user opening a share link is still themselves, with their full tuple-based access — not downgraded to guest scope).

- **`can_guest_access` scope primitive — `PermissionGraph::can_guest_access(scoped_blocks, target_block) -> bool`.** A NEW method on `PermissionGraph` (sibling of `can_access`, reads the same `parents` map under the same `RwLock` read guard). Returns true iff `target_block ∈ scoped_blocks` OR `target_block` has an ancestor in `scoped_blocks` (walk up the parent chain from `target_block`, bounded by the existing `MAX_DEPTH = 64`, return true on the first ancestor that's in the `scoped_blocks` set). This is the guest analogue of the tuple walk: a guest scoped to a collection reads its entries (children) but a sibling page (not under any scoped block) resolves false → 404.

- **Gate helpers branch on `subject_type`.** `ensure_can_read` (Story 4.3's `#[allow(dead_code)]` helper) is rewritten to take the full `&CallerIdentity` instead of a bare `caller_id: Uuid`, and branches:
  - `SubjectType::User` → `graph.can_access(caller.subject_id, block_id, Relation::Viewer)` (the existing tuple walk).
  - `SubjectType::Guest` → `graph.can_guest_access(caller.scoped_blocks.as_deref().unwrap_or(&[]), block_id)` AND `caller.expires_at > now()` (defence-in-depth on expiry, even though the middleware already rejected expired tokens — the request could have been in-flight across the expiry boundary).
  - `SubjectType::Device` → unreachable in 4.4 (`unreachable!()` or a conservative `false`; the Device arm lands in 4.5). Document the `false` (fail-closed) choice inline.
  - Returns `404 NotFound("Block not found")` on deny (Gap #13 — a guest navigating outside scope sees the SAME 404 a logged-out stranger sees; no leak of "this block exists but you can't see it").
  - **`ensure_can_write` for a Guest ALWAYS returns `404`** — guests are read-only (FR38 "read-only views"). A guest hitting any write endpoint gets the invisible-denial 404, never a 403 that would confirm the block exists. (This is moot in v1 because guest read happens through the GraphQL read surface which has no write resolvers, but the gate is the belt-and-braces.)

- **GraphQL read surface gated for guests.** Story 4.3 deferred the per-resolver gate flip to "4.3b'". Story 4.4 does NOT flip the whole `/api/blocks/*` REST gate (that mechanical ~110-test refactor stays 4.3b's job) — instead it gates the **specific read resolvers the `<GuestView>` consumes** (`block`, `pages` restricted to the guest's scoped subtree, `collectionEntries` / `collectionViews` / `collectionViewByViewType` / `defaultCollectionView`, `blocksByIds`, and the dashboard data path). Each reads `Option<CallerIdentity>` from `ctx` (already bridged in Story 4.3) and runs the `subject_type`-branching gate. For a Guest:
  - `block(id)` → `ensure_can_read(caller, graph, id)`; deny → 404-shaped GraphQL error.
  - `pages` → filter the tree to only blocks the guest `can_guest_access`. In practice this returns the scoped subtree only — the guest's sidebar (if any) shows only what they're scoped to. v1: `<GuestView>` doesn't render a sidebar at all, so this resolver is defence-in-depth.
  - `collectionEntries(collectionId)` / view resolvers → gate on the collection id.
  - `blocksByIds(ids)` → filter to `can_guest_access` ids (mirror of the User-path filter Story 4.3 specced).
  - `block_changed` subscription → the Story 4.3 `filter_map` is extended: for a Guest caller, the per-event predicate is `can_guest_access(scoped_blocks, event.id)` instead of `can_access`. A guest viewing a shared dashboard gets live widget updates for in-scope blocks only.

- **`<GuestView>` chromeless read-only surface.** A NEW component mounted at `/share/:token` as a **SIBLING of `/*`** in `<App>` (mirror of Story 3.6's `/wall/:id` and Story 4.1's `/login` — so `<Layout>`'s `<Sidebar>` / `<SearchPalette>` / `Cmd+K`/`Cmd+/` handlers + `<RequireAuth>` never mount). The route is **PUBLIC** (no `<RequireAuth>` wrapper — that's the whole point: no account needed). `<GuestView>`:
  1. Reads `:token` from the route param, stores it in a guest-token ref/context, and registers it with `lib/api.ts` so every GraphQL request from this surface carries `X-Share-Token: <token>` (a guest variant of the Story 4.1 `registerAuthBridge` — call it `registerGuestToken(token)`). On unmount, `registerGuestToken(null)`.
  2. Does a probe query (`block(id)` via the token, or the new `shareTokenContext` query — see below) to resolve the anchor `object_id` + its `block.type`, then dispatches by type to a **read-only** variant of the existing view: a page → `<PageView readOnly />`, a database → `<DatabaseView readOnly />`, a dashboard → `<DashboardView wallMode />` (reuse the Story 3.6 `wallMode` read-only posture — it already suppresses editing chrome + makes chip/row clicks no-op). For a page/database, thread a NEW additive `readOnly?: boolean` prop (mirror of Story 3.3's `density` / Story 3.6's `wallMode` additive-prop precedent — default `false`, behaviour-identical for existing callers).
  3. **Navigation containment**: any in-content link that would navigate to a block OUTSIDE the scope must NOT navigate (the backend would 404 anyway, but the frontend shouldn't even try — clicking a page-link to an out-of-scope page is a no-op, same posture as `wallMode`'s no-op clicks). In-scope navigation (e.g. a guest scoped to a database clicking into one of its entries) DOES work and updates the URL to `/share/:token/block/:blockId` (a nested route under `<GuestView>` so the token context persists). Out-of-scope or unknown block → render a `<GuestNotFound />` ("This link doesn't give you access to that page").
  4. **Expiry / revocation UX**: any GraphQL request returning `401 INVALID_SHARE_TOKEN` (expired mid-session OR revoked by the owner mid-session) flips `<GuestView>` to a `<GuestLinkExpired />` state ("This sharing link has expired or been revoked. Ask the person who shared it for a new link."). No retry, no login prompt (a guest has no account to log into).
  5. Chromeless header: a minimal banner showing the Devotion logo + "Shared with you — read only" + the anchor block's title. No edit affordances anywhere.

- **`<ShareDialog>` Link section — replace the Story 4.3 placeholder.** Section 3 (`data-testid="share-link-placeholder"`, currently the literal `Generate a sharing link → coming in Story 4.4`) becomes the live link generator:
  - Expiry picker: a `<Select>` with presets `1 hour / 24 hours / 48 hours / 7 days / 30 days` (mapping to `expires_in_seconds`). Default `48 hours` (matches PRD Journey 3's "expires in 48 hours"). v1 omits a custom date-picker (presets cover the journey; custom expiry is a deferred enhancement).
  - Scope: v1 ships the **"this whole {page|database|dashboard}" scope only** (`scoped_blocks = [object_id]`, the default). The PRD Journey-3 "select specific entries" granular-scope picker is a deferred enhancement (the backend `scoped_blocks UUID[]` + `can_guest_access` already support multi-block scope — only the UI picker is deferred). Show a muted note "Shares this {pageType} and everything inside it."
  - `Generate link` button → `createShareLink({ objectId, expiresInSeconds })` → returns `{ id, url, expiresAt }`. Render the URL in a read-only `<Input>` + a `Copy` button (reuse the existing clipboard pattern). Toast `Sharing link created — expires {relativeTime}`. The raw URL is shown ONCE; reopening the dialog shows the link in the "active links" list WITHOUT the token (only `Revoke` + the expiry/last-used metadata).
  - **Active links list**: below the generator, list `listShareLinks(objectId)` rows — each `{ scope summary, expires {relativeTime}, last used {relativeTime|never}, Revoke }`. `Revoke` → shadcn `<AlertDialog>` confirm ("Revoke this link? Anyone holding it will immediately lose access.") → `revokeShareLink(tokenId)` → refetch.
  - The Link section is gated the same as the rest of the dialog (only rendered when `effectiveAtLeast(role, 'admin')` — the `useEffectiveRole` hook Story 4.3 shipped).

- **Audit logging — PARTIAL in 4.4, full log deferred to Story 4.8.** FR39 ("access revocation is logged") + the PRD Journey-3 "audit log entry records exactly what was viewed and when" require an audit trail. Story 4.8 owns the first-class write-protected audit-log database (FR76). Story 4.4 ships the PARTIAL trail that 4.8 will formalise: (a) `share_tokens.last_used_at` records last access (the "when" of "what was viewed and when" at link granularity); (b) `tracing::info!` structured log lines on mint / validate-success / validate-reject / revoke (`share_token.minted`, `share_token.access`, `share_token.rejected`, `share_token.revoked` with `token_id`, `object_id`, `caller_id` where applicable). The full per-block-view audit-log ROWS (FR76's queryable database) are explicitly deferred to 4.8; document the seam.

What 4.4 deliberately does **NOT** do (each item below is a `deferred-work.md` entry):

- **No granular entry-level scope picker UI** — the backend `scoped_blocks UUID[]` + `can_guest_access` support arbitrary multi-block scope; v1's `<ShareDialog>` only mints whole-block scope (`[object_id]`). The "select specific entries" picker from PRD Journey 3 is deferred.
- **No custom expiry date-picker** — v1 ships presets (1h / 24h / 48h / 7d / 30d). A free-form date-time picker is deferred.
- **No `commenter` / `editor` share links** — v1 links are always `viewer` (read-only, FR38). The `share_tokens.relation` column carries the value so a future story can add write-capable links without a migration; the `<GuestView>` write path + the `allowed_actions` enforcement land then.
- **No full audit-log database** — Story 4.8. Story 4.4 ships `last_used_at` + `tracing::info!` only.
- **No `/api/blocks/*` REST strict-auth gate flip** — still Story 4.3b's deferred job. Story 4.4 gates only the GraphQL read resolvers the `<GuestView>` actually consumes. A guest never hits `/api/blocks/*` (read happens via GraphQL; there are no guest writes).
- **No guest access to file attachments / signed URLs** — Story 4.9 owns signed-URL file access. A shared page containing an image attachment shows a broken/placeholder image for a guest in v1; document the gap. (The `/api/files/*` route gating against the share token's scope is 4.9's job.)
- **No rate-limit on `POST /api/share-tokens`** — same trusted-LAN posture as Story 4.1's deferred login rate-limit and Story 4.3's deferred grant rate-limit.
- **No share-link analytics** beyond `last_used_at` — view counts, per-IP access logs, geo are out of scope (and arguably privacy-hostile for a sovereignty-first product).
- **No email-the-link integration** — v1 generates a URL + copy button; the user pastes it wherever. An in-app "email this link" flow is deferred.
- **No device-token auth** — Story 4.5. Guest links and device tokens are independent auth paths; 4.4 ships only the guest path.
- **No encryption-tier intersection** — Story 4.7. A guest link to a Level-1 (zero-knowledge) block would need the tier check; v1 guest links are only meaningful for Level-2/3 content. Document that 4.4 doesn't enforce the tier ceiling (4.7 does).
- **No revocation of a guest's IN-FLIGHT GraphQL subscription** — when an owner revokes a link, an already-open `block_changed` subscription for that guest keeps its WebSocket until the next event (the per-event `can_guest_access` filter will then start returning false because… actually the token is revoked, but the subscription's `GuestContext` was captured at connect time). v1 posture: the subscription's per-event filter re-checks scope (which is unchanged by revocation) but NOT live revocation status; the guest's NEXT HTTP query hits 401 and flips to `<GuestLinkExpired />`, tearing down the page (and the subscription). A dedicated live-revocation subscription kill is deferred (parallel of Story 4.3's deferred `permissionChanged` channel).

The Stories 4.1 / 4.2 / 4.3 patterns are the load-bearing references: the HMAC-hash-the-token-never-store-raw posture (4.1 sessions), the `random_token()` CSPRNG helper (4.1), the `hmac_token` + `DEVOTION_TOKEN_HMAC_KEY` resolution (4.1), the `expires_at <= now() → Ok(None)` validation shape (4.1 `caller_identity_for_access_token`), the loose-then-strict middleware extension pattern (4.1), the `AppError::Forbidden(code)` 403 variant + `app_error_to_gql` arm (4.3), the `effective_relation` / `descendants` graph primitives (4.3), the `Option<Extension<CallerIdentity>>` GraphQL bridge (4.3), the additive read-only prop precedent (`wallMode` 3.6, `density` 3.3), the sibling-of-`/*` public route precedent (`/wall/:id` 3.6, `/login` 4.1), the "no new `db/` ↔ `services/` exception" invariant, and the explicit deferred-work block.

## Acceptance Criteria

Numbered, **Given/When/Then** style. Each maps 1:1 to a Task.

### Backend — share_tokens schema + adapter (AC1)

1. **AC1 — `share_tokens` table (migration 010) + `db::share_tokens` pure-SQL adapter.**
   **Given** no share-token storage exists,
   **When** Story 4.4 lands,
   **Then**:
   - Migration `010_create_share_tokens.sql`:
     ```sql
     CREATE TABLE share_tokens (
       id            UUID PRIMARY KEY DEFAULT gen_random_uuid(),
       object_id     UUID NOT NULL,
       scoped_blocks UUID[] NOT NULL,
       relation      TEXT NOT NULL DEFAULT 'viewer',
       created_by    UUID NOT NULL,
       token_hash    TEXT NOT NULL,
       expires_at    TIMESTAMPTZ NOT NULL,
       revoked_at    TIMESTAMPTZ,
       last_used_at  TIMESTAMPTZ,
       created_at    TIMESTAMPTZ NOT NULL DEFAULT now()
     );
     CREATE INDEX idx_share_tokens_active_hash ON share_tokens (token_hash) WHERE revoked_at IS NULL;
     CREATE INDEX idx_share_tokens_object ON share_tokens (object_id);
     ```
     No FK on `object_id` / `created_by` (mirror of `permissions` — future `object_type` flexibility).
   - `back/src/db/share_tokens.rs` (NEW) exposes: `insert_share_token`, `find_active_by_hash`, `touch_last_used`, `list_by_object`, `find_by_id`, `revoke_by_id`, `delete_by_object_or_scope_in_tx`. All pure SQL adapters (plain `Uuid` / `&str` / `&[Uuid]` / `DateTime<Utc>` args). `ShareTokenRow` is `pub(crate)`.
   - Registered in `back/src/db/mod.rs`.

   1.1 **Tests** (via service-layer integration — no direct db-layer tests, mirror of Story 4.3 Task 4.3): covered by AC2-AC5 below.

### Backend — share_token_service (AC2)

2. **AC2 — `share_token_service::mint` + `validate` + `list_by_object` + `revoke`.**
   **Given** the `db::share_tokens` adapter,
   **When** a caller with `>= Admin` on `object_id` mints a link,
   **Then**:
   - `mint(pool, hmac_key, graph, caller_id, object_id, scoped_blocks, expires_in_seconds) -> Result<MintOutput, AppError>` enforces: caller `>= Admin` (else 404 if `< Viewer`, `403 INSUFFICIENT_ROLE_TO_SHARE` if `Viewer`/`Commenter`/`Editor`); every `scoped_blocks` id ∈ `{object_id} ∪ descendants(object_id)` (else `400 VALIDATION_ERROR_SHARE_SCOPE_ESCAPES_ANCHOR`); `expires_in_seconds ∈ [300, 7_776_000]` (else `400 VALIDATION_ERROR_SHARE_TTL_OUT_OF_RANGE`); empty `scoped_blocks` → `[object_id]`. Returns `MintOutput { id, raw_token, expires_at }` — raw token returned once, only its HMAC hash persisted.
   - `validate(pool, hmac_key, raw_token) -> Result<Option<GuestContext>, AppError>`: hash → `find_active_by_hash` → `None`/expired → `Ok(None)`; valid → best-effort `touch_last_used` (failure logged, NOT fatal) → `Ok(Some(GuestContext { scoped_blocks, relation: Viewer, expires_at, share_token_id }))`.
   - `list_by_object(pool, graph, caller_id, object_id) -> Result<Vec<ShareLinkRow>, AppError>`: caller `>= Admin` (else 404/403 per Gap #13); returns active (non-revoked, non-expired) links WITHOUT the raw token; sorted by `created_at DESC`.
   - `revoke(pool, graph, caller_id, token_id) -> Result<(), AppError>`: load by id (404 if missing); caller `>= Admin` on the token's `object_id`; `revoke_by_id`; idempotent (0 rows → still Ok).

   2.1 **Tests** (`back/tests/share_tokens_test.rs` NEW):
   - `mint_as_owner_succeeds_returns_raw_token_once`.
   - `mint_as_admin_succeeds`.
   - `mint_as_editor_returns_403_insufficient_role_to_share`.
   - `mint_caller_no_view_returns_404`.
   - `mint_scope_escaping_anchor_returns_400`.
   - `mint_scope_descendant_of_anchor_succeeds`.
   - `mint_empty_scope_defaults_to_anchor`.
   - `mint_ttl_below_min_returns_400`.
   - `mint_ttl_above_max_returns_400`.
   - `mint_persists_only_hash_not_raw_token` (assert `token_hash != raw_token`; assert no column holds the raw).
   - `validate_valid_token_returns_guest_context`.
   - `validate_unknown_token_returns_none`.
   - `validate_expired_token_returns_none`.
   - `validate_revoked_token_returns_none`.
   - `validate_touches_last_used_at`.
   - `list_by_object_as_admin_returns_active_links_without_raw_token`.
   - `list_by_object_excludes_revoked_and_expired`.
   - `list_by_object_as_editor_returns_403`.
   - `revoke_as_admin_succeeds_204`.
   - `revoke_unknown_token_returns_404`.
   - `revoke_already_revoked_is_idempotent`.
   - `revoke_as_editor_returns_403`.

### Backend — CallerIdentity::Guest + middleware (AC3)

3. **AC3 — `auth::caller_identity_for_share_token` + guest-token middleware extraction.**
   **Given** the loose `caller_identity_middleware` that only resolves Bearer User tokens,
   **When** Story 4.4 lands,
   **Then**:
   - `auth::caller_identity_for_share_token(pool, hmac_key, raw_token) -> Result<Option<CallerIdentity>, AppError>` calls `share_token_service::validate` and on `Some(ctx)` synthesises the `CallerIdentity` with `subject_id = ctx.share_token_id`, `subject_type = Guest`, `device_level = Guest`, `scoped_blocks = Some(ctx.scoped_blocks)`, `expires_at = Some(ctx.expires_at)`, everything else `None`.
   - `caller_identity_middleware` extended: after the existing Bearer-User branch, if NO valid Bearer user was resolved AND the request carries a share token (query param `?st=<raw>` OR header `X-Share-Token: <raw>`), resolve via `caller_identity_for_share_token`. Present-but-invalid/expired/revoked share token → `401 INVALID_SHARE_TOKEN`. No token at all → loose pass (existing behaviour). **A valid Bearer User token takes precedence** over a share token if both present.

   3.1 **Tests** (`back/tests/share_tokens_test.rs` extension):
   - `middleware_valid_share_token_query_param_injects_guest_identity`.
   - `middleware_valid_share_token_header_injects_guest_identity`.
   - `middleware_invalid_share_token_returns_401`.
   - `middleware_expired_share_token_returns_401`.
   - `middleware_revoked_share_token_returns_401`.
   - `middleware_no_token_proceeds_loose` (no extension injected).
   - `middleware_bearer_user_takes_precedence_over_share_token`.

### Backend — can_guest_access + gate branching (AC4)

4. **AC4 — `PermissionGraph::can_guest_access` + `ensure_can_read`/`ensure_can_write` subject-type branching.**
   **Given** the tuple-only `can_access` resolver,
   **When** Story 4.4 lands,
   **Then**:
   - `PermissionGraph::can_guest_access(scoped_blocks: &[Uuid], target: Uuid) -> bool`: true iff `target ∈ scoped_blocks` OR `target` has an ancestor in `scoped_blocks` (walk up `parents` from `target`, bounded by `MAX_DEPTH = 64`, return true on first ancestor in the set; warn-and-false on cap-hit). Reads the same `RwLock` read guard as `can_access`.
   - `ensure_can_read(graph, caller: &CallerIdentity, block_id) -> Result<(), AppError>` (signature changes from `caller_id: Uuid` to `&CallerIdentity`): branches on `caller.subject_type` — User → `can_access(.., Viewer)`; Guest → `can_guest_access(scoped_blocks, block_id)` AND `expires_at > now()`; Device → fail-closed `false` (404). Deny → `404 NotFound("Block not found")`.
   - `ensure_can_write(graph, caller: &CallerIdentity, block_id)`: User → `can_access(.., Editor)`; Guest → ALWAYS `404` (read-only); Device → fail-closed. Deny → 404.
   - All existing `ensure_can_read`/`ensure_can_write` call sites updated to pass `&CallerIdentity` (only the new GraphQL guest-gated resolvers call these in 4.4; the helpers were `#[allow(dead_code)]` in 4.3, so the blast radius is small).

   4.1 **Tests** (`back/tests/share_tokens_test.rs` extension):
   - `can_guest_access_target_in_scope_true`.
   - `can_guest_access_descendant_of_scope_true`.
   - `can_guest_access_sibling_outside_scope_false`.
   - `can_guest_access_ancestor_of_scope_false` (a guest scoped to a child can't read the parent).
   - `can_guest_access_unrelated_block_false`.
   - `ensure_can_read_guest_in_scope_ok`.
   - `ensure_can_read_guest_out_of_scope_404`.
   - `ensure_can_read_guest_expired_404`.
   - `ensure_can_write_guest_always_404`.

### Backend — REST endpoints (AC5)

5. **AC5 — `POST /api/share-tokens` + `GET /api/share-tokens/by-object/{object_id}` + `DELETE /api/share-tokens/{token_id}`.**
   **Given** the service layer,
   **When** the endpoints are mounted,
   **Then**:
   - `POST /api/share-tokens` — strict-auth (User only — a guest can't mint links). Body `{ "objectId": uuid, "scopedBlocks": [uuid]?, "expiresInSeconds": number }` with `deny_unknown_fields`. Returns `201` with `{ "data": { "id": uuid, "url": "{origin}/share/{raw_token}", "expiresAt": iso8601 } }`. The handler builds the URL using a configured `frontend_origin` (new `DEVOTION_FRONTEND_ORIGIN` config var, defaults to the first `ALLOWED_ORIGINS` entry).
   - `GET /api/share-tokens/by-object/{object_id}` — strict-auth (User). Returns `{ "data": [{ "id", "scopedBlocks", "expiresAt", "createdAt", "lastUsedAt" }] }`. No raw token.
   - `DELETE /api/share-tokens/{token_id}` — strict-auth (User). `204` on success, idempotent.
   - All three resolve `caller_or_unauthorized(caller)` on entry (Story 4.3's strict-auth helper); the `PermissionGraph` extension is required.
   - Mounted in `main.rs`.

   5.1 **Tests** (`back/tests/share_tokens_test.rs` extension):
   - `post_share_token_as_admin_returns_201_with_url`.
   - `post_share_token_no_caller_returns_401`.
   - `post_share_token_guest_caller_returns_401` (a guest token can't mint — the mint endpoint is User-strict; a `Guest` identity is rejected by `caller_or_unauthorized`'s User expectation OR an explicit subject-type check → document which).
   - `get_share_tokens_by_object_returns_active_links`.
   - `delete_share_token_revokes_204`.
   - `post_share_token_url_uses_frontend_origin`.

### Backend — GraphQL guest gating + subscription filter (AC6)

6. **AC6 — Guest gating on the read resolvers `<GuestView>` consumes + `block_changed` guest filter + `shareTokenContext` query.**
   **Given** the Story 4.3 GraphQL caller bridge,
   **When** Story 4.4 lands,
   **Then**:
   - A NEW resolver `shareTokenContext: ShareTokenContextObject!` returns `{ objectId, blockType, scopedBlocks, expiresAt }` for the CURRENT request's guest caller (read from `ctx.data::<Option<CallerIdentity>>()`). Used by `<GuestView>` to resolve the anchor block + dispatch by type. Non-guest caller → error.
   - `block`, `pages`, `collectionEntries`, `collectionViews`, `collectionViewByViewType`, `defaultCollectionView`, `blocksByIds` resolvers gate via `ensure_can_read(caller, graph, id)` / the `can_guest_access` filter for list-shaped ones. Guest out-of-scope → 404-shaped error (single-shape) or filtered-out (list-shape).
   - `block_changed` subscription `filter_map` (Story 4.3) extended: for a Guest caller, the per-event predicate is `can_guest_access(scoped_blocks, event.id)`; for a User, the existing `can_access`. Unauthenticated → empty stream (unchanged).
   - **Scope of the gate flip in 4.4**: ONLY the resolvers above (the `<GuestView>` consumption set). The full per-resolver User-path gate flip + the `/api/blocks/*` REST gate stay Story 4.3b' deferred. The guest-path gate is additive and doesn't require the ~110-test refactor (guest tests use the new `share_tokens_test.rs` harness).

   6.1 **Tests** (`back/tests/share_tokens_test.rs` extension):
   - `gql_share_token_context_returns_anchor_for_guest`.
   - `gql_share_token_context_non_guest_errors`.
   - `gql_block_guest_in_scope_returns_block`.
   - `gql_block_guest_out_of_scope_returns_not_found`.
   - `gql_collection_entries_guest_in_scope_returns_entries`.
   - `gql_blocks_by_ids_guest_filters_out_of_scope`.
   - `gql_subscription_guest_receives_in_scope_events_only`.

### Frontend — guest API + GuestView (AC7)

7. **AC7 — Guest token API plumbing + `<GuestView>` + read-only view variants.**
   **Given** the backend guest surface,
   **When** Story 4.4 lands,
   **Then**:
   - **`lib/api.ts`**: `registerGuestToken(token: string | null)` (sibling of `registerAuthBridge`); the `request<T>` / GraphQL transport attaches `X-Share-Token: <token>` when a guest token is registered (and SKIPS the `Authorization` header in guest mode). A `401 INVALID_SHARE_TOKEN` response from any guest request invokes a `onShareTokenInvalid` callback (set by `<GuestView>` to flip to the expired state). NEW client functions: `createShareLink({ objectId, scopedBlocks?, expiresInSeconds })`, `listShareLinks(objectId)`, `revokeShareLink(tokenId)`, `getShareTokenContext()` (GraphQL).
   - **`lib/queries.ts`**: `SHARE_TOKEN_CONTEXT_QUERY`.
   - **`<App>` route**: `/share/:token` mounted as a SIBLING of `/*`, PUBLIC (no `<RequireAuth>`), with a nested `/share/:token/block/:blockId` for in-scope navigation. `<GuestView>` is `React.lazy` (mirror of the Story 3.1 route-split posture).
   - **`<GuestView>`** (`front/src/features/guest/GuestView.tsx`, NEW): reads `:token`, `registerGuestToken(token)`, `getShareTokenContext()` → resolves `{ objectId, blockType }` → dispatches: page → `<PageView readOnly />`, database → `<DatabaseView readOnly />`, dashboard → `<DashboardView wallMode />`. Chromeless header banner. `onShareTokenInvalid` → `<GuestLinkExpired />`. Out-of-scope/unknown block → `<GuestNotFound />`.
   - **Read-only prop**: additive `readOnly?: boolean` on `<PageView>` / `<DatabaseView>` (default `false`, behaviour-identical for existing callers). When `true`: suppress editing affordances (slash menu, drag handles, inline cell edit, `+ New`, property editor, Share button), make page-link / row clicks navigate ONLY within scope (in-scope → `/share/:token/block/:id`; out-of-scope → no-op), debounced autosave early-returns.
   - **`<GuestLinkExpired />`, `<GuestNotFound />`** (`front/src/features/guest/`): minimal messages, no login prompt, no retry.

   7.1 **Tests** (`front/src/features/guest/GuestView.test.tsx` NEW):
   - `guest_view_resolves_context_and_renders_page_readonly`.
   - `guest_view_dashboard_renders_in_wall_mode`.
   - `guest_view_database_renders_readonly`.
   - `guest_view_expired_token_shows_expired_state`.
   - `guest_view_out_of_scope_navigation_shows_not_found`.
   - `guest_view_no_edit_affordances_rendered` (no slash menu, no `+ New`, no Share button).
   - `guest_view_registers_and_unregisters_token`.

### Frontend — ShareDialog Link section (AC8)

8. **AC8 — `<ShareDialog>` Link section (replaces the Story 4.3 placeholder).**
   **Given** the Story 4.3 `<ShareDialog>` with a `coming in Story 4.4` placeholder,
   **When** Story 4.4 lands,
   **Then**:
   - Section 3 replaces the placeholder with: expiry `<Select>` (1h / 24h / 48h [default] / 7d / 30d), a muted scope note ("Shares this {pageType} and everything inside it."), a `Generate link` button → `createShareLink(...)` → renders the URL in a read-only `<Input>` + `Copy` button + toast (`Sharing link created — expires {relativeTime}`).
   - **Active links list** below: `listShareLinks(objectId)` rows `{ scope summary, expires {relativeTime}, last used {relativeTime|never}, Revoke }`. `Revoke` → `<AlertDialog>` confirm → `revokeShareLink(tokenId)` → refetch.
   - The raw URL shows ONCE (at generation); the list never re-displays the token.
   - Gated by `effectiveAtLeast(role, 'admin')` (existing dialog gate).
   - The `data-testid="share-link-placeholder"` element is REMOVED; the Story 4.3 test `share_dialog_link_section_shows_placeholder_for_story_4_4` is replaced with the live-section assertions.

   8.1 **Tests** (`front/src/features/permissions/ShareDialog.test.tsx` extension):
   - `share_dialog_link_section_generates_link_and_shows_url`.
   - `share_dialog_link_section_copy_button_copies_url`.
   - `share_dialog_link_section_default_expiry_is_48h`.
   - `share_dialog_active_links_list_renders_existing_links`.
   - `share_dialog_revoke_link_confirms_then_calls_revoke`.
   - `share_dialog_link_url_shown_once_not_in_list`.
   - (UPDATE) `share_dialog_link_section_shows_placeholder_for_story_4_4` → DELETE / replace.

### Cross-cutting (AC9-AC11)

9. **AC9 — `AppError::Forbidden` new codes + config var.**
   - New `Forbidden` codes flowing through the existing variant (no new enum variant — Story 4.3 added `Forbidden(String)`): `INSUFFICIENT_ROLE_TO_SHARE`, `INSUFFICIENT_ROLE_TO_REVOKE_SHARE`. New `Unauthorized` code: `INVALID_SHARE_TOKEN`. New `ValidationError`-classified codes: `VALIDATION_ERROR_SHARE_SCOPE_ESCAPES_ANCHOR`, `VALIDATION_ERROR_SHARE_TTL_OUT_OF_RANGE` (added to `error::classify_validation`'s table).
   - New config var `DEVOTION_FRONTEND_ORIGIN` (`Config` extension; defaults to the first `ALLOWED_ORIGINS` entry when unset) — used to build the share URL host.

   9.1 **Tests**: `share_token_error_codes_serialise_correctly` (unit, `back/src/error.rs`).

10. **AC10 — Documentation deltas.**
    - `CLAUDE.md` gains a "Story 4.4 addendum" after the Story 4.3 block. Cover: `share_tokens` table + HMAC-hash posture; `db::share_tokens` adapter; `share_token_service` (mint/validate/list/revoke); `CallerIdentity::Guest` arm + `caller_identity_for_share_token`; the `?st=` / `X-Share-Token` middleware branch + Bearer precedence; `can_guest_access` scope primitive; `ensure_can_read`/`ensure_can_write` subject-type branching; the three REST endpoints; the GraphQL guest gating + `shareTokenContext` query + subscription guest filter; `<GuestView>` + read-only view variants + the `/share/:token` sibling route; the `<ShareDialog>` Link section; partial audit (`last_used_at` + `tracing::info!`, full log → 4.8); the explicit deferrals; the "no new `db/` ↔ `services/` exception" note.
    - `_bmad-output/planning-artifacts/architecture.md` gains a "Guest Access via Shared Links (Story 4.4)" subsection after "Permission Sharing & Cascade Revocation (Story 4.3)".
    - `docs/permission-gaps.md`: Gap #18 (File attachments accessible by URL) note that guest file access is explicitly deferred to 4.9; any guest-scope gap entries added.
    - `_bmad-output/implementation-artifacts/deferred-work.md` gains a "Deferred from: story-4-4-guest-access-via-shared-links" section.

11. **AC11 — Test coverage.**
    - Backend `share_tokens_test.rs` (NEW): ~45 tests (AC2.1 ~22 + AC3.1 7 + AC4.1 9 + AC5.1 6 + AC6.1 7 - overlap).
    - Backend `error.rs`: 1 unit test for the new codes.
    - Frontend `GuestView.test.tsx` (NEW): ~7 tests.
    - Frontend `ShareDialog.test.tsx` (extension): ~6 new tests (1 deleted placeholder test).
    - Existing backend + frontend suites: 0 regressions (the `ensure_can_read` signature change touches only `#[allow(dead_code)]` 4.3 helpers + the new guest resolvers).

## Tasks / Subtasks

### Backend — schema + adapter + service (AC1, AC2)

- [x] **Task 1: Migration 010 + `db::share_tokens` adapter (AC1)**
  - [x] 1.1 `back/migrations/010_create_share_tokens.sql` per AC1 (table + two indexes, no FKs).
  - [x] 1.2 `back/src/db/share_tokens.rs` (NEW): `ShareTokenRow` (`pub(crate)`) + `insert_share_token`, `find_active_by_hash`, `touch_last_used`, `list_by_object`, `find_by_id`, `revoke_by_id`, `delete_by_object_or_scope`. Pure SQL adapters.
  - [x] 1.3 Register `share_tokens` in `back/src/db/mod.rs`.
  - [x] 1.4 Extend `block_service::permanent_delete_block` (`back/src/services/block_service.rs:869`) to call `db::share_tokens::delete_by_object_or_scope(pool, id)` right after the existing best-effort `db::permissions::delete_tuples_by_object(pool, id)` call (`:880`). NOTE: this function uses SEQUENTIAL pool calls, NOT a single transaction — mirror that existing best-effort posture (log-on-error, don't fail the delete).

- [x] **Task 2: `share_token_service` (AC2)**
  - [x] 2.1 `back/src/services/share_token_service.rs` (NEW): `MintOutput`, `GuestContext`, `ShareLinkRow` structs + `MIN_SHARE_TTL_SECONDS` / `MAX_SHARE_TTL_SECONDS` consts.
  - [x] 2.2 `mint` per AC2 (role check via `effective_relation`; scope-escapes-anchor check via `descendants`; TTL bounds; `random_token()` + `hmac_token` reuse).
  - [x] 2.3 `validate` per AC2 (hash → `find_active_by_hash` → expiry check → best-effort `touch_last_used` → `GuestContext`).
  - [x] 2.4 `list_by_object` + `revoke` per AC2.
  - [x] 2.5 Register module in `back/src/services/mod.rs`.
  - [x] 2.6 Tests per AC2.1 (`back/tests/share_tokens_test.rs` NEW — ~22 cases).

### Backend — guest identity + gate (AC3, AC4)

- [x] **Task 3: `CallerIdentity::Guest` + middleware (AC3)**
  - [x] 3.1 `auth::caller_identity_for_share_token` per AC3.
  - [x] 3.2 Extend `caller_identity_middleware`: `?st=` query param + `X-Share-Token` header branch; Bearer-User precedence; present-but-invalid → `401 INVALID_SHARE_TOKEN`.
  - [x] 3.3 Thread `hmac_key` into the middleware (already in `AuthState`).
  - [x] 3.4 Tests per AC3.1 (7 cases).

- [x] **Task 4: `can_guest_access` + gate branching (AC4)**
  - [x] 4.1 `PermissionGraph::can_guest_access(scoped_blocks, target)` per AC4 (parent-chain walk, `MAX_DEPTH = 64`).
  - [x] 4.2 Rewrite `ensure_can_read` / `ensure_can_write` to take `&CallerIdentity` + branch on `subject_type` (User / Guest / Device-fail-closed). Remove the `#[allow(dead_code)]` (now has guest-resolver callers).
  - [x] 4.3 Update existing call sites (only the new guest GraphQL resolvers in 4.4).
  - [x] 4.4 Tests per AC4.1 (9 cases).

### Backend — REST + GraphQL (AC5, AC6)

- [x] **Task 5: REST endpoints (AC5)**
  - [x] 5.1 `back/src/api/rest/share_tokens.rs` (NEW): `create`, `list_by_object`, `revoke` handlers (strict-auth via `caller_or_unauthorized`).
  - [x] 5.2 `create` builds the URL from `DEVOTION_FRONTEND_ORIGIN` (new config var).
  - [x] 5.3 Mount the module in `back/src/api/rest/mod.rs` + routes in `main.rs`.
  - [x] 5.4 A guest caller hitting `POST /api/share-tokens` is rejected (User-strict — document the subject-type check or rely on `caller_or_unauthorized`).
  - [x] 5.5 Tests per AC5.1 (6 cases).

- [x] **Task 6: GraphQL guest gating + subscription filter + `shareTokenContext` (AC6)**
  - [x] 6.1 `shareTokenContext` resolver + `ShareTokenContextObject` output type.
  - [x] 6.2 Gate `block`, `pages`, `collectionEntries`, `collectionViews`, `collectionViewByViewType`, `defaultCollectionView`, `blocksByIds` via `ensure_can_read`/`can_guest_access` filter (guest path only; User-path full gate stays 4.3b').
  - [x] 6.3 Extend the `block_changed` `filter_map` to branch on `subject_type` (Guest → `can_guest_access`).
  - [x] 6.4 Tests per AC6.1 (7 cases).

### Frontend — GuestView + ShareDialog (AC7, AC8)

- [x] **Task 7: Guest API + `<GuestView>` + read-only variants (AC7)**
  - [x] 7.1 `lib/api.ts`: `registerGuestToken`, `X-Share-Token` attach + `Authorization` skip in guest mode, `onShareTokenInvalid` hook, `createShareLink`, `listShareLinks`, `revokeShareLink`, `getShareTokenContext`.
  - [x] 7.2 `lib/queries.ts`: `SHARE_TOKEN_CONTEXT_QUERY`.
  - [x] 7.3 `<App>`: `/share/:token` sibling-of-`/*` PUBLIC route + nested `/share/:token/block/:blockId`; `React.lazy` `<GuestView>`.
  - [x] 7.4 `front/src/features/guest/GuestView.tsx` (NEW): token registration, context resolution, type dispatch, chromeless banner, expired/not-found states.
  - [x] 7.5 Additive `readOnly?: boolean` on `<PageView>` / `<DatabaseView>` (suppress editing affordances + Share button; scope-bounded navigation; autosave early-return). `<DashboardView wallMode />` reused for dashboards.
  - [x] 7.6 `<GuestLinkExpired />` + `<GuestNotFound />`.
  - [x] 7.7 Tests per AC7.1 (7 cases).

- [x] **Task 8: `<ShareDialog>` Link section (AC8)**
  - [x] 8.1 Replace Section 3 placeholder with expiry `<Select>` + scope note + `Generate link` button + URL display + `Copy` + toast.
  - [x] 8.2 Active links list + per-row `Revoke` → `<AlertDialog>` confirm → `revokeShareLink` → refetch.
  - [x] 8.3 Remove the `data-testid="share-link-placeholder"` element + the Story 4.3 placeholder test.
  - [x] 8.4 Tests per AC8.1 (6 new; 1 deleted).

### Cross-cutting (AC9, AC10, AC11)

- [x] **Task 9: Error codes + config var (AC9)**
  - [x] 9.1 Add `INVALID_SHARE_TOKEN` (Unauthorized), `INSUFFICIENT_ROLE_TO_SHARE` / `INSUFFICIENT_ROLE_TO_REVOKE_SHARE` (Forbidden codes), `VALIDATION_ERROR_SHARE_SCOPE_ESCAPES_ANCHOR` / `VALIDATION_ERROR_SHARE_TTL_OUT_OF_RANGE` (classify_validation table).
  - [x] 9.2 `DEVOTION_FRONTEND_ORIGIN` config var in `back/src/config.rs` (default = first `ALLOWED_ORIGINS`).
  - [x] 9.3 Unit test per AC9.1.

- [x] **Task 10: Documentation (AC10)**
  - [x] 10.1 `CLAUDE.md` Story 4.4 addendum.
  - [x] 10.2 `architecture.md` "Guest Access via Shared Links (Story 4.4)" subsection.
  - [x] 10.3 `docs/permission-gaps.md` guest-scope + file-access (4.9) notes.
  - [x] 10.4 `deferred-work.md` "Deferred from: story-4-4-..." section.

### Validation

- [x] **Task 11: Validate the harness + bundle**
  - [x] 11.1 `cargo check -p devotion_back` → 0 errors, 0 warnings.
  - [x] 11.2 `cargo test -p devotion_back --no-fail-fast` → all green; ~45 new tests in `share_tokens_test.rs`; existing suite stays green.
  - [x] 11.3 `bunx vitest run` → ~13 new frontend tests (GuestView 7 + ShareDialog 6); 1 placeholder test removed.
  - [x] 11.4 `bunx tsc -p tsconfig.app.json --noEmit` → 0 errors.
  - [x] 11.5 `bunx eslint .` → unchanged baseline.
  - [x] 11.6 `bun run build` → exit 0. `<GuestView>` is a lazy route chunk.

- [ ] **Task 12: Manual smoke (Chrome MCP if available)**
  - [ ] 12.1 `bun run db:reset && bun run dev`. Confirm migration 010 applied.
  - [ ] 12.2 Log in as bootstrap user, open a page, open `<ShareDialog>`, generate a 48h link, copy the URL.
  - [ ] 12.3 Open the URL in an incognito window (no login) → `<GuestView>` renders the page read-only, no edit affordances, no sidebar.
  - [ ] 12.4 In the guest window, click a link to an out-of-scope page → `<GuestNotFound />` (no navigation).
  - [ ] 12.5 Share a database → guest can open it + click into an in-scope entry (`/share/:token/block/:id`).
  - [ ] 12.6 Revoke the link from the dialog → guest's next action flips to `<GuestLinkExpired />`.
  - [ ] 12.7 Generate a 5-minute link (or temporarily a tiny TTL), wait for expiry, confirm the guest is cut (401 → expired state).
  - [ ] 12.8 Confirm `tracing::info!` lines for `share_token.minted` / `.access` / `.revoked` in the backend log.

## Dev Notes

### Architecture Compliance

- **Layering rule (CLAUDE.md):** All mint/validate/list/revoke + scope logic lives in `services::share_token_service` and `PermissionGraph::can_guest_access`. `db::share_tokens` is a pure SQL adapter (UUIDs / strings / arrays in, rows out). **No new `db/` ↔ `services/` exception** — `db::blocks::with_schema_locked` stays the only documented one.
- **Token-never-stored-raw posture:** the raw share token is HMAC-SHA256-hashed with the SAME `DEVOTION_TOKEN_HMAC_KEY` + `hmac_token` helper as Story 4.1 session tokens. A DB dump yields hashes, not live links (NFR11). The raw token is returned exactly once at mint time and rebuilt into a URL by the handler.
- **CSPRNG token:** reuse Story 4.1's `random_token()` (32 CSPRNG bytes → 43-char URL-safe base64). Satisfies NFR11 "no enumeration possible" (2^256 keyspace).
- **Expiry enforcement mirror:** `validate`'s `expires_at <= now() → Ok(None)` is the exact shape of Story 4.1's `caller_identity_for_access_token`'s `access_expires_at` check. Defence-in-depth: the gate ALSO re-checks `caller.expires_at` (request could straddle the expiry boundary).
- **Guest scope is NOT a tuple:** a guest has no `users(id)` row, no `permissions` tuple. Authorization is the `can_guest_access(scoped_blocks, target)` scope-walk, a sibling of `can_access` but reading `scoped_blocks` instead of tuples. The token IS the grant (architecture line 187).
- **404-on-deny (Gap #13) for guests too:** a guest navigating outside scope sees the SAME 404 a logged-out stranger sees. No leak of "this block exists but you're out of scope". The only 403s are at the MINT surface (`INSUFFICIENT_ROLE_TO_SHARE` — the minter has `>= Viewer` so existence is non-secret to THEM).
- **Read-only is enforced by the gate, not trusted from the client:** `ensure_can_write` returns 404 for ANY guest. Even if a malicious guest crafts a write request, the gate cuts it. The frontend read-only props are UX, not security.
- **Bearer precedence:** a logged-in User opening a share link is still themselves with full tuple access — NOT downgraded to guest scope. The middleware resolves Bearer-User first; the share token is the fallback.
- **Additive read-only prop precedent:** `readOnly?: boolean` on `<PageView>`/`<DatabaseView>` mirrors Story 3.3's `density` + Story 3.6's `wallMode` — default-false, behaviour-identical for existing callers, zero existing-test churn.
- **Sibling-of-`/*` public route precedent:** `/share/:token` mounts like Story 3.6's `/wall/:id` + Story 4.1's `/login` — outside `<Layout>` and `<RequireAuth>`, so no sidebar / search / auth-redirect mounts on the guest surface.
- **Single-write-source invariant:** mint = one SQL insert; revoke = one SQL update; no in-memory cache to mirror (share tokens are NOT in the `PermissionGraph` — they're validated by direct DB lookup per request, like sessions). This is intentionally different from the tuple path: a share token is rare-write / rare-read (a guest session), not the hot `can_access` path.
- **NFR1 (<50ms):** guest validation is one indexed lookup on `share_tokens (token_hash) WHERE revoked_at IS NULL` + the `can_guest_access` parent-walk (bounded 64). Sub-millisecond.
- **NFR11:** CSPRNG token + HMAC hash + enforced expiry + no raw storage. ✓
- **FR38 / FR39:** time-limited (`expires_at`), scope-restricted (`scoped_blocks` + `can_guest_access`), no-account (public `/share/:token`), auto-expiry (validate-time check), revocation logged (`tracing::info!` + `last_used_at`; full audit → 4.8).

### Source-tree references

**Backend (created):**
- `back/migrations/010_create_share_tokens.sql`
- `back/src/db/share_tokens.rs`
- `back/src/services/share_token_service.rs`
- `back/src/api/rest/share_tokens.rs`
- `back/tests/share_tokens_test.rs`

**Backend (modified):**
- `back/src/config.rs` — `DEVOTION_FRONTEND_ORIGIN`.
- `back/src/error.rs` — new codes (`INVALID_SHARE_TOKEN` Unauthorized; `INSUFFICIENT_ROLE_TO_SHARE` / `_REVOKE_SHARE` Forbidden; `SHARE_SCOPE_ESCAPES_ANCHOR` / `SHARE_TTL_OUT_OF_RANGE` validation) + unit test.
- `back/src/services/auth.rs` — `caller_identity_for_share_token`; promote `hmac_token` + `random_token` to `pub(crate)`.
- `back/src/services/mod.rs` — register `share_token_service`.
- `back/src/services/permission_service.rs` — `PermissionGraph::can_guest_access`; `ensure_can_read`/`ensure_can_write` rewritten to take `&CallerIdentity` + subject-type branch.
- `back/src/services/block_service.rs` — `permanent_delete_block` (`:869`) drops dangling share tokens via a best-effort sequential `db::share_tokens::delete_by_object_or_scope` call (mirror of the `:880` permissions cleanup; NOT a tx).
- `back/src/db/mod.rs` — register `share_tokens`.
- `back/src/middleware/auth.rs` — `?st=` / `X-Share-Token` branch + Bearer precedence.
- `back/src/api/rest/mod.rs` — mount `share_tokens` module.
- `back/src/api/graphql/mod.rs` — `shareTokenContext` query + `ShareTokenContextObject`; guest gating on the `<GuestView>` read resolvers; `block_changed` guest filter branch.
- `back/src/main.rs` — mount the 3 REST routes; thread `frontend_origin`.

**Frontend (created):**
- `front/src/features/guest/GuestView.tsx`
- `front/src/features/guest/GuestLinkExpired.tsx`
- `front/src/features/guest/GuestNotFound.tsx`
- `front/src/features/guest/index.ts`
- `front/src/features/guest/GuestView.test.tsx`

**Frontend (modified):**
- `front/src/lib/api.ts` — `registerGuestToken`, `X-Share-Token` attach, `onShareTokenInvalid`, `createShareLink`, `listShareLinks`, `revokeShareLink`, `getShareTokenContext`.
- `front/src/lib/queries.ts` — `SHARE_TOKEN_CONTEXT_QUERY`.
- `front/src/lib/types.ts` — `ShareLink`, `ShareTokenContext` types.
- `front/src/App.tsx` — `/share/:token` (+nested `/block/:blockId`) public sibling route, lazy `<GuestView>`.
- `front/src/features/editor/PageView.tsx` — additive `readOnly?` prop.
- `front/src/features/database/DatabaseView.tsx` — additive `readOnly?` prop.
- `front/src/features/permissions/ShareDialog.tsx` — live Link section + active-links list.
- `front/src/features/permissions/ShareDialog.test.tsx` — Link-section tests (placeholder test removed).

**Documentation:**
- `CLAUDE.md` — Story 4.4 addendum.
- `_bmad-output/planning-artifacts/architecture.md` — "Guest Access via Shared Links (Story 4.4)" subsection.
- `docs/permission-gaps.md` — guest-scope + 4.9 file-access notes.
- `_bmad-output/implementation-artifacts/deferred-work.md` — "Deferred from: story-4-4-..." section.

### Previous Story Intelligence (Stories 4.3 / 4.2 / 4.1 / 3.6)

Load-bearing references the dev pass MUST internalise:

1. **Story 4.1 is the token blueprint.** `caller_identity_for_share_token` is a verbatim structural sibling of `caller_identity_for_access_token` (`back/src/services/auth.rs:468`). Reuse `hmac_token` (line 150), `random_token` (line 157), `resolve_hmac_key` / `AuthState.hmac_key`. **`hmac_token` + `random_token` are currently module-PRIVATE (`fn`) — promote BOTH to `pub(crate)`** so `share_token_service` (a different module) can call them. The `expires_at <= now() → Ok(None)` shape (line 487) is the validation contract.
2. **Story 4.1 middleware is loose-then-strict.** `caller_identity_middleware` (`back/src/middleware/auth.rs:39`) only resolves Bearer User today. Story 4.4 ADDS the share-token fallback branch — do NOT rip out the Bearer path; the share token is the FALLBACK, and Bearer-User WINS if both present.
3. **Story 4.1 sibling-route + public-route precedent.** `/login` is a sibling of `/*` in `<App>` (NOT under `<Layout>`/`<RequireAuth>`). Story 3.6's `/wall/:id` is the same pattern. `/share/:token` follows BOTH — public, chromeless, outside Layout.
4. **Story 3.6 `wallMode` is the read-only-dashboard primitive.** `<DashboardView wallMode />` already suppresses editing chrome + no-ops chip/row clicks. REUSE it for guest dashboards — don't build a parallel read-only dashboard. The additive-prop pattern (`wallMode`, `density`) is the precedent for the new `readOnly?` on PageView/DatabaseView.
5. **Story 4.3 shipped `AppError::Forbidden(String)` + `app_error_to_gql` arm** (`back/src/error.rs:29`, `:222`; `back/src/api/graphql/mod.rs:696`). Story 4.4 adds new CODES through that variant — NO new enum variant needed.
6. **Story 4.3 shipped `effective_relation` + `descendants` on `PermissionGraph`** (`back/src/services/permission_service.rs:452`, `:388`). `mint`'s role check uses `effective_relation`; the scope-escapes-anchor check uses `descendants`. Don't reinvent the parent-walk.
7. **Story 4.3 shipped `ensure_can_read`/`ensure_can_write` as `#[allow(dead_code)]`** (`back/src/services/permission_service.rs:917`, `:932`) taking `caller_id: Uuid`. Story 4.4 REWRITES them to take `&CallerIdentity` + branch on subject_type, and REMOVES the dead-code allow (now wired by guest resolvers). Small blast radius — they had no production callers in 4.3.
8. **Story 4.3 shipped the GraphQL caller bridge** (`caller_from_ctx`, `require_caller`, `permission_graph_from_ctx` in `back/src/api/graphql/mod.rs:50-66`). The guest resolvers read `Option<CallerIdentity>` the same way. The `block_changed` `filter_map` (`:643`) is extended, not rewritten.
9. **Story 4.3 deferred the `/api/blocks/*` REST gate flip + the full per-resolver User-path gate to "4.3b'".** Story 4.4 does NOT do that work — it gates ONLY the guest-consumed read resolvers (additive, no ~110-test refactor). Keep the two concerns separate.
10. **Story 4.3's `<ShareDialog>` has the Link placeholder at `ShareDialog.tsx:248-254`** (`data-testid="share-link-placeholder"`, literal `coming in Story 4.4`). Story 4.4 replaces exactly that section. The Story 4.3 test `share_dialog_link_section_shows_placeholder_for_story_4_4` (`ShareDialog.test.tsx`) is deleted/replaced.
11. **`CallerIdentity` already has the `Guest` arms stubbed** (`SubjectType::Guest`, `DeviceLevel::Guest`, `scoped_blocks: Option<Vec<Uuid>>`, `expires_at` — `back/src/services/auth.rs:99,106,118`). Story 4.4 POPULATES them; the struct doesn't change.
12. **`block_service::permanent_delete_block` (`:869`) already calls `db::permissions::delete_tuples_by_object(pool, id)` best-effort (`:880`)** after `blocks::permanent_delete_block(pool, id)`. These are SEQUENTIAL pool calls, NOT a single transaction. Story 4.4 adds `db::share_tokens::delete_by_object_or_scope(pool, id)` as a sibling best-effort call right after — mirror the log-on-error posture, don't fail the delete, don't introduce a tx.

### Latest Tech Information

- **`hmac` + `sha2` + `base64` crates** — already pinned (Story 4.1 token hashing). No new dep.
- **`rand` `thread_rng().fill_bytes`** — already used by `random_token()`. No new dep.
- **`sqlx 0.8` `UUID[]` arrays** — Postgres `uuid[]` ↔ Rust `Vec<Uuid>` is supported natively by sqlx (`Vec<Uuid>` binds to `uuid[]`). The `scoped_blocks` column round-trips without a custom type.
- **`async-graphql 7.x`** — `ctx.data::<Option<CallerIdentity>>()` bridge (Story 4.3) is the canonical guest-caller read. No new crate.
- **`react-router` (v7 `react-router`)** — already used. Nested route `/share/:token/block/:blockId` uses the existing `<Routes>`/`<Route>` nesting. `useParams` reads `:token` + `:blockId`.
- **`@base-ui/react` `<Select>`** — already used (view switcher, role select). The expiry preset picker reuses it. No new dep.
- **shadcn `<AlertDialog>`** — already used (revoke confirm, delete confirm). The link-revoke confirm reuses it.

### Project Context Reference

- `_bmad-output/planning-artifacts/architecture.md` § "Authentication & Device Security" (line 201+) — the `CallerIdentity` shape + guest-access decision (line 187).
- `_bmad-output/planning-artifacts/architecture.md` § "Permission System (Zanzibar)" (line 241+) — the tuple model the guest path sits ALONGSIDE (not inside).
- `_bmad-output/planning-artifacts/architecture.md` § "Permission Sharing & Cascade Revocation (Story 4.3)" (line 1216+) — the upstream consume-side context.
- `_bmad-output/planning-artifacts/ux-design-specification.md` § "Flow 5: Permission Sharing" (line 371) + § "ShareDialog" (line 439) + the Guest persona (line 39) — the UX contract for the Link section + `<GuestView>`.
- `_bmad-output/planning-artifacts/prd.md` Journey 3 (line 111+) — the External Guest journey driving 4.4. FR38 (line 446), FR39 (line 447), FR76 (line 505 — audit, deferred to 4.8), NFR11 (line 533).
- `docs/security-model.md` — full 4-tier model; 4.4 is the guest-access path only.
- `docs/permission-gaps.md` — Gap #18 (file URL access — guest file access deferred to 4.9).
- `_bmad-output/implementation-artifacts/4-3-permission-sharing-grant-and-cascade-revocation.md` — Story 4.3's spec; the deferred-work block names `<GuestView>` + share tokens as 4.4's territory (deferred-work.md:509-514).
- `_bmad-output/implementation-artifacts/4-1-user-authentication-and-token-management.md` — Story 4.1's spec; the token-hashing + middleware patterns 4.4 mirrors.

### References

- [Source: _bmad-output/planning-artifacts/epics.md#Story-4.4] — the epic AC verbatim ("Signed URL with scope + expiry; guest views read-only scoped content; navigation outside scope → 404; expired → 401; audit logged").
- [Source: _bmad-output/planning-artifacts/architecture.md#Authentication-Device-Security] — `CallerIdentity` shape + guest-access decision (line 187).
- [Source: _bmad-output/planning-artifacts/architecture.md#Permission-Sharing-Cascade-Revocation-Story-4.3] — upstream context.
- [Source: _bmad-output/planning-artifacts/prd.md#Journey-3-External-Guest] — the driving journey (line 111).
- [Source: _bmad-output/planning-artifacts/prd.md#Permissions-Security] — FR38, FR39, NFR11.
- [Source: _bmad-output/planning-artifacts/ux-design-specification.md#ShareDialog] — Link section spec (line 439).
- [Source: _bmad-output/implementation-artifacts/deferred-work.md] — the 4.3 handover naming 4.4 (lines 150, 168, 509-514).
- [Source: back/src/services/auth.rs:468] — `caller_identity_for_access_token`, the blueprint for `caller_identity_for_share_token`.
- [Source: back/src/middleware/auth.rs:39] — the loose middleware 4.4 extends.
- [Source: back/src/services/permission_service.rs:388] — `descendants` (scope-escape check); :452 `effective_relation` (role check); :917 `ensure_can_read` (rewritten).
- [Source: front/src/features/permissions/ShareDialog.tsx:248] — the Story 4.3 Link placeholder 4.4 replaces.
- [Source: front/src/App.tsx] — the sibling-of-`/*` route pattern (`/wall/:id`, `/login`) `/share/:token` follows.

## Dev Agent Record

### Agent Model Used

claude-opus-4-7[1m] via `/bmad-dev-story`.

### Debug Log References

- 2026-05-28 — backend built clean (`cargo check` 0 warnings after pruning unused `relation`/`revoked_at` from the row struct), full `cargo test` green (175 lib + 175 bin + auth 21 + 28 + collections 111/2-ignored + 70 + **share_tokens 43** + error unit), 0 regressions. Test DB: local `postgres:17` on `localhost:5432` (the project default).
- 2026-05-28 — integration tests can only touch `pub` API (separate crate), so `db::share_tokens` (`pub(crate)`) is exercised via the service layer; expired-token validation forces past `expires_at` with a raw `UPDATE` keyed on the minted id (mint enforces the 5-min TTL floor, so an expired token can't be minted directly).
- 2026-05-28 — frontend: `tsc` clean, `vitest` 515 passed (504 + GuestView 6 + ShareDialog Link 6 − 1 placeholder test removed), `eslint` baseline unchanged (4 pre-existing in untouched files), `build:front` exit 0 with a lazy `guest-*.js` chunk.

### Completion Notes List

**Backend (Tasks 1–9):**
1. **Migration 010 + `db::share_tokens`** — HMAC-hash-only storage, partial active-hash index, no FKs; `permanent_delete_block` drops dangling links best-effort.
2. **`share_token_service`** — `mint`/`validate`/`list_by_object`/`revoke` with role (`>= Admin`), scope-escapes-anchor, and TTL [5min, 90d] validation; raw token returned once; `auth::hmac_token`/`random_token` promoted to `pub(crate)` and reused.
3. **`CallerIdentity::Guest`** — `auth::caller_identity_for_share_token`; middleware `?st=`/`X-Share-Token` fallback branch with Bearer-User precedence; `INVALID_SHARE_TOKEN` 401.
4. **`can_guest_access` + gate** — new `PermissionGraph::can_guest_access` scope-walk; `ensure_can_read`/`ensure_can_write` rewritten to take `&CallerIdentity` and branch on `subject_type` (Guest read-only, Device fail-closed). `#[allow(dead_code)]` removed from `ensure_can_read`.
5. **REST** — `POST/GET/DELETE /api/share-tokens*` (User-only via `require_user`); `FrontendOrigin` extension from `DEVOTION_FRONTEND_ORIGIN`.
6. **GraphQL** — `shareTokenContext` query + `ShareTokenContextObject`; `guest_gate_single`/`guest_filter_blocks` on the 8 guest-consumed read resolvers (no-op for User/anon — full User gate stays 4.3b'); `block_changed` branches on `subject_type`.
7. **Error/config** — `INVALID_SHARE_TOKEN` / `INSUFFICIENT_ROLE_TO_SHARE` / `_REVOKE_SHARE` codes + two `VALIDATION_ERROR_SHARE_*` `classify_validation` arms; `DEVOTION_FRONTEND_ORIGIN` config.
8. **Tests** — 43 integration tests in `share_tokens_test.rs` (mint 11, validate 5, list/revoke 7, can_guest_access 5, ensure_* 4, caller-identity 2, middleware 5, GraphQL 5) + 1 error unit test. `auth_test.rs` `make_config` updated for the new config field.

**Frontend (Tasks 10–11):**
9. **Guest plumbing** — `registerGuestToken` (threads `X-Share-Token` to REST `rawFetch` + urql `fetchOptions` + WS `?st=` upgrade); `createShareLink`/`listShareLinks`/`revokeShareLink`/`getShareTokenContext`; `SHARE_TOKEN_CONTEXT_QUERY`; `ShareLink`/`ShareTokenContext` types.
10. **`<GuestView>`** at `/share/:token` (+ nested `/block/:blockId`), PUBLIC lazy sibling-of-`/*`; dispatches page→`PageView readOnly`, collection→`DatabaseView readOnly`, dashboard→`DashboardView wallMode`; `<GuestLinkExpired>`/`<GuestNotFound>`. Additive `readOnly?`/`blockId?` props on PageView/DatabaseView; `readOnly` on `<PlateEditor>` (collab+persistence off); `readOnly` threaded into all 5 DB view children (TableView fully — inline-add hidden + cell-commit guarded; Kanban/Calendar/Gallery/Timeline guard create/drag/cell handlers).
11. **`<ShareDialog>` Link section** — expiry preset Select (default 48h), `Generate link` → one-time URL + Copy, active-links list with revoke-confirm. Placeholder + its test removed.

**Scoping decisions (transparent):**
- The **`/api/blocks/*` REST strict-auth gate flip + full User-path GraphQL gate stay Story 4.3b'** (unchanged). Story 4.4 gates only the guest-consumed resolvers (additive). A guest never hits `/api/blocks/*` by UX; guest reads are GraphQL-gated.
- **Deep per-cell read-only** across the 4 non-Table DB views guards the write HANDLERS (create/drag/cell-commit) but does not strip every cell-editor affordance — the robust enforcement is the 4.3b' REST write gate (404s guest writes server-side). Tracked in `deferred-work.md`.
- **Task 12 (manual Chrome MCP smoke) NOT run** — needs the full auth+DB+frontend stack up (same posture as Story 4.3's deferred smoke). Left unchecked; recommend running before merge.
- `bun run build:front` verified (exit 0); the full `bun run build` (Rust release) was validated via `cargo check` (clean) rather than a release compile.

### File List

**Created:**
- `back/migrations/010_create_share_tokens.sql`
- `back/src/db/share_tokens.rs`
- `back/src/services/share_token_service.rs`
- `back/src/api/rest/share_tokens.rs`
- `back/tests/share_tokens_test.rs`
- `front/src/features/guest/GuestView.tsx`
- `front/src/features/guest/GuestLinkExpired.tsx`
- `front/src/features/guest/GuestNotFound.tsx`
- `front/src/features/guest/index.ts`
- `front/src/features/guest/GuestView.test.tsx`

**Modified (backend):**
- `back/src/config.rs` — `frontend_origin` field + `resolve_frontend_origin`.
- `back/src/error.rs` — share-token `classify_validation` arms + `share_token_error_codes_serialise_correctly` test.
- `back/src/services/auth.rs` — `caller_identity_for_share_token`; `hmac_token`/`random_token` → `pub(crate)`.
- `back/src/services/mod.rs` — register `share_token_service`.
- `back/src/services/permission_service.rs` — `can_guest_access`; `ensure_can_read`/`ensure_can_write` take `&CallerIdentity` + subject-type branch.
- `back/src/services/block_service.rs` — `permanent_delete_block` drops dangling share tokens.
- `back/src/db/mod.rs` — register `share_tokens`.
- `back/src/middleware/auth.rs` — `?st=`/`X-Share-Token` extraction + Bearer precedence.
- `back/src/api/rest/mod.rs` — register `share_tokens` module.
- `back/src/api/graphql/mod.rs` — `shareTokenContext` + `ShareTokenContextObject`; guest gating helpers + per-resolver application; `block_changed` guest branch.
- `back/src/main.rs` — 3 share-token routes + `FrontendOrigin` extension.
- `back/tests/auth_test.rs` — `make_config` gains `frontend_origin: None`.

**Modified (frontend):**
- `front/src/lib/graphql.ts` — guest-token registry (`setGuestToken`) on `fetchOptions` + WS url.
- `front/src/lib/api.ts` — `registerGuestToken`; `X-Share-Token` on `rawFetch`; `INVALID_SHARE_TOKEN` → `onShareTokenInvalid`; `createShareLink`/`listShareLinks`/`revokeShareLink`/`getShareTokenContext`.
- `front/src/lib/queries.ts` — `SHARE_TOKEN_CONTEXT_QUERY`.
- `front/src/lib/types.ts` — `ShareLink`, `ShareTokenContext`.
- `front/src/App.tsx` — lazy `GuestView` + `/share/:token`(+`/block/:blockId`) public routes.
- `front/src/features/editor/PlateEditor.tsx` — `readOnly` prop.
- `front/src/features/editor/PageView.tsx` — `readOnly`/`blockId` props.
- `front/src/features/database/DatabaseView.tsx` — `readOnly`/`blockId` props + thread to children.
- `front/src/features/database/TableView.tsx` — `readOnly` (inline-add hidden, cell-commit guarded).
- `front/src/features/database/KanbanView.tsx` — `readOnly` (drag + inline-commit guarded).
- `front/src/features/database/CalendarView.tsx` — `readOnly` (cell-click + chip-drop guarded).
- `front/src/features/database/GalleryView.tsx` — `readOnly` (create guarded).
- `front/src/features/database/TimelineView.tsx` — `readOnly` (bar-drag + lane-click guarded).
- `front/src/features/dashboard/DashboardView.tsx` — `blockId` prop.
- `front/src/features/permissions/ShareDialog.tsx` — live Link section + active-links list + revoke confirm.
- `front/src/features/permissions/ShareDialog.test.tsx` — Link-section tests (placeholder test removed).

**Documentation:**
- `CLAUDE.md` — Story 4.4 addendum.
- `_bmad-output/planning-artifacts/architecture.md` — "Guest Access via Shared Links (Story 4.4)" subsection.
- `docs/permission-gaps.md` — guest-links note (Gap #18 file access → 4.9).
- `_bmad-output/implementation-artifacts/deferred-work.md` — "Deferred from: story-4-4-..." section.
