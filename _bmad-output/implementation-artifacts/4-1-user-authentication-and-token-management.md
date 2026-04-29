# Story 4.1: User Authentication & Token Management

Status: done

<!-- Note: Validation is optional. Run validate-create-story for quality check before dev-story. -->

## Story

As a **user with a self-hosted Devotion instance**,
I want **to log in with email + password once and stay authenticated for my session — with a long-lived refresh token (90 days) automatically rotating a short-lived access token (15 min) in the background, the ability to revoke a session server-side instantly, and an `Authorization: Bearer …` header automatically attached to every API call so I never see the auth plumbing**,
so that **my Devotion data is finally protected by an authentication boundary instead of being open to anyone on the LAN — without having to re-enter my password every day, and without breaking the unauthenticated test surface (Stories 1.x-3.x test suite stays green) since this story ships only the auth FOUNDATION; per-endpoint enforcement lands incrementally with Stories 4.2-4.6 (Permissions Graph, Sharing, Devices).**

This is the **first story of Epic 4 (Permissions, Sharing & Device Management)** — and the most foundational story in the entire codebase, because **today every REST endpoint and every GraphQL resolver is unauthenticated**. The Story 2.2 code review and the SECURITY TODO at `back/src/api/graphql/mod.rs:513` both explicitly named "Epic 4" as the home for the auth + permission infrastructure; Story 4.1 ships the auth half (login + refresh + logout + CallerIdentity middleware) and Stories 4.2-4.6 ship the permission half (Zanzibar graph, sharing, devices, restricted-device enforcement).

**The single most important architectural choice in 4.1**: the `CallerIdentity` middleware is **loose by default** — it extracts the identity from the `Authorization` header if present and injects it into `axum::Extension`, but it does NOT reject requests that arrive without an `Authorization` header. This is the only posture that lets Stories 1.x-3.x's 470+ tests keep passing without a per-test auth-injection refactor; subsequent stories (4.2+) add the strict-auth gate at specific call sites once the permission graph exists to give it teeth. The deferred-work block at the end of this story enumerates the precise stories that close the auth-required gap (4.2 mounts the gate on `/api/blocks/*`; 4.3 on sharing endpoints; 4.4 keeps a separate guest-token middleware; 4.5 swaps user-token for device-token at the wall route).

What this story MUST close in one pass:

- **Backend `users` + `sessions` tables** (migration `007_create_users_and_sessions.sql`) with the minimum columns to support the AC's contract: `users(id, email, password_hash, created_at, updated_at)`; `sessions(id, user_id, refresh_token_hash, access_token_hash, refresh_expires_at, access_expires_at, revoked_at, last_used_at, created_at)`. The architecture spec's `devices` table (with `device_level`, `allowed_databases`, etc.) is OUT OF SCOPE here — Story 4.5 owns it; the `users` table is the bare-minimum surface that the architecture spec doesn't enumerate but which `CallerIdentity::SubjectType::User` requires.
- **Bootstrap-from-env** — on backend boot, if the `users` table is empty AND the env vars `DEVOTION_BOOTSTRAP_USER_EMAIL` + `DEVOTION_BOOTSTRAP_USER_PASSWORD` are present, create a single user with that email + a fresh argon2id-hashed password. If the table already has any user, the env vars are ignored (idempotent boot). If the env vars are missing on a fresh DB, log a warning and skip bootstrap — the user can manually insert a row via `psql` or via a future signup story. **No signup UI in 4.1**; that's a deferred concern.
- **Three REST endpoints** under `/api/auth`:
  - `POST /api/auth/login` — body `{ email, password }`, returns `{ refresh_token, access_token, access_expires_at, user: { id, email } }` + sets a `refresh_token` HttpOnly Secure SameSite=Lax cookie (browsers) AND returns the refresh token in the JSON body (Tauri/native clients that can't read HttpOnly cookies).
  - `POST /api/auth/refresh` — accepts a refresh token from either the `refresh_token` cookie OR a JSON body `{ refresh_token }`; on success rotates the refresh token (single-use — old token marked revoked, new token issued) and returns a new access token. Single-use rotation is the canonical defence against refresh-token theft; the rotated token is the only valid one going forward.
  - `POST /api/auth/logout` — revokes the current session (sets `revoked_at = now()` on the matching `sessions` row); clears the cookie. Idempotent (logout on an already-revoked session returns 204).
- **`CallerIdentity` struct + extraction middleware** matching the architecture spec verbatim (`subject_id`, `subject_type: User | Device | Guest`, `device_id: Option<Uuid>`, `device_level: DeviceLevel`, etc.). For 4.1 only the `User` variant is populated; `Device` / `Guest` arms exist but are unreachable until 4.4 / 4.5. The middleware reads the access token from the `Authorization: Bearer …` header, looks up the matching unrevoked session row, and injects the `CallerIdentity` into the request via `axum::Extension<CallerIdentity>`. The `Extension` is `Option<CallerIdentity>` so handlers can opt into requiring it (Stories 4.2+) without breaking the absent-auth case here.
- **Frontend `<LoginForm>` + auth context + `/login` route**. The route is registered as a SIBLING of the catch-all `/*` (mirror of Story 3.6's `/wall/:id` pattern) so it bypasses `<Layout>`'s sidebar / search palette / Cmd+/+K key handlers. The auth context (`<AuthProvider>` at the React root) holds the `accessToken` in memory only (NEVER persisted to localStorage — hostile JS injection would read it; the long-lived refresh token in HttpOnly cookie is the persisted half), the current `user`, and the `isAuthenticating` flag. `useAuth()` hook exposes `{ user, isAuthenticated, login, logout, accessToken }`.
- **Transparent refresh + 401 handling in `lib/api.ts`**. Every `fetch` call is wrapped: on `401` response → call `POST /api/auth/refresh` with the cookie (or body fallback for native) → if refresh succeeds, retry the original request once with the new access token; if refresh fails → clear the auth context + redirect to `/login`. The retry is one-shot (no retry loops on a still-401 after refresh); a 401 after refresh means the user is genuinely unauthenticated.
- **Loose middleware on all existing routes**. The `CallerIdentity` extension is OPTIONAL — handlers that don't read it keep working unauthenticated (Stories 1.x-3.x test surface). Stories 4.2+ add the `Extension(caller): Extension<CallerIdentity>` extractor to specific handlers as the strict-auth gate. The only NEW route group requiring strict auth in 4.1 is `/api/auth/refresh` (needs the refresh token) and `/api/auth/logout` (needs the access token to identify which session to revoke).
- **Frontend route guards**. A new `<RequireAuth>` wrapper around the editing routes inside `<Layout>` (so `/page/:id`, `/database/:id`, `/dashboard/:id`, `/trash` redirect to `/login` when there's no auth state). The wall route `/wall/:id` and the login route `/login` itself stay public — the wall route is gated by Story 4.5's device-token system, not by user-token auth.

What 4.1 deliberately does **NOT** do (each item below is a `deferred-work.md` entry):

- **No signup UI / no public registration.** Users are created via the env-bootstrap mechanism (`DEVOTION_BOOTSTRAP_USER_EMAIL` + `DEVOTION_BOOTSTRAP_USER_PASSWORD` on first boot of a fresh DB). A self-service signup flow would need email verification + rate-limiting + abuse protection — out of scope. A future story (probably alongside Permissions Story 4.3 when sharing-with-new-users becomes a real surface) ships invite-based signup.
- **No password reset / no "forgot my password" flow.** Requires email infrastructure (SMTP / SendGrid / etc.) which the project does not have today. Manual reset via `psql` for v1; admin-driven reset alongside the user-management UI in a later story.
- **No 2FA / TOTP / WebAuthn / passkey support.** The architecture spec mentions YubiKey for the Vault tier (encryption story) and biometrics for ZK tier — both deferred to their respective encryption stories. Email + password is the bare minimum surface.
- **No biometric unlock on the access token.** The architecture spec mentions Touch ID / Face ID / Windows Hello unlocking the keychain-stored refresh token on Tauri. Tauri keychain integration is its own concern; for 4.1 the refresh token lives in an HttpOnly cookie (browsers) or in the JSON response (Tauri stores it via Tauri's secure storage in a follow-up — `tauri-plugin-stronghold` or platform keychain).
- **No `devices` table / no QR pairing / no `CallerIdentity::Device` / `CallerIdentity::Guest` usage.** Story 4.5 / 4.4 own those.
- **No per-endpoint strict-auth gate.** The middleware is LOOSE in 4.1. Stories 4.2-4.6 incrementally add `Extension(caller): Extension<CallerIdentity>` to specific handlers (4.2 for `/api/blocks/*`, 4.3 for sharing, 4.4 for guest-token, 4.5 for device-token swap). The pivot pattern is documented inline in the dev notes so the next story author knows exactly how to add the gate.
- **No audit log of login / logout / refresh events.** FR76 mentions an audit log but it's a separate cross-cutting concern; defer until the audit-log surface lands.
- **No CSRF protection beyond `SameSite=Lax`.** The cookie's `SameSite=Lax` defends against cross-origin POSTs; for Tauri (which has no Origin header in the conventional sense) the JSON-body refresh-token path is the canonical flow. A future story could add an explicit CSRF token if the threat model widens.
- **No rate limiting on `/api/auth/login`.** A brute-force attacker with LAN access would see no throttle in 4.1. The architecture self-hosts on a trusted LAN per the J1 milestone scope (PRD); rate-limiting lands when the WAN-exposed mode is part of a story.
- **No session list UI** ("active sessions on your account, revoke this device"). Out of scope; deferred.
- **No automatic test-suite refactor to inject auth headers.** The middleware is LOOSE precisely so Stories 1.x-3.x tests stay green; once Story 4.2 lands the strict gate on `/api/blocks/*`, that story owns the test-suite migration to inject `Authorization: Bearer <test-token>` everywhere.

The Story 3.5 + 3.6 patterns are the load-bearing references for the routing decision (sibling-of-`/*` for `/login` matches `/wall/:id`'s posture) and the additive-prop / cross-cutting-introduction discipline.

## Acceptance Criteria

Numbered, **Given/When/Then** style. Each maps 1:1 to a Task.

### Backend — schema + bootstrap (AC1, AC2)

1. **AC1 — `users` + `sessions` tables ship via migration `007_create_users_and_sessions.sql`.**
   **Given** the existing migration sequence (`001_create_blocks.sql` … `006_block_notify_parent_id.sql`),
   **When** Story 4.1 lands,
   **Then**:
   - A new file `back/migrations/007_create_users_and_sessions.sql` adds:
     ```sql
     CREATE TABLE users (
       id            UUID PRIMARY KEY DEFAULT gen_random_uuid(),
       email         TEXT NOT NULL UNIQUE,
       password_hash TEXT NOT NULL,
       created_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
       updated_at    TIMESTAMPTZ NOT NULL DEFAULT now()
     );
     CREATE INDEX users_email_lower_idx ON users (LOWER(email));

     CREATE TABLE sessions (
       id                  UUID PRIMARY KEY DEFAULT gen_random_uuid(),
       user_id             UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
       refresh_token_hash  TEXT NOT NULL UNIQUE,
       access_token_hash   TEXT NOT NULL UNIQUE,
       refresh_expires_at  TIMESTAMPTZ NOT NULL,
       access_expires_at   TIMESTAMPTZ NOT NULL,
       revoked_at          TIMESTAMPTZ,
       last_used_at        TIMESTAMPTZ NOT NULL DEFAULT now(),
       created_at          TIMESTAMPTZ NOT NULL DEFAULT now()
     );
     CREATE INDEX sessions_user_id_idx ON sessions(user_id);
     CREATE INDEX sessions_refresh_hash_idx ON sessions(refresh_token_hash) WHERE revoked_at IS NULL;
     CREATE INDEX sessions_access_hash_idx  ON sessions(access_token_hash)  WHERE revoked_at IS NULL;
     ```
   - Tokens are stored as **HMAC-SHA256 hashes** (not the raw tokens) — server-side compromise of the DB does not yield usable tokens. The hash key comes from a new env var `DEVOTION_TOKEN_HMAC_KEY` (32 random bytes, base64-encoded). Boot fails with a clear error if the var is missing AND any sessions row exists; if the table is empty, generate a per-process key with a warning logged (dev-mode convenience — do NOT do this in prod).
   - `password_hash` uses **argon2id** (RFC 9106 — the current OWASP recommendation). Add `argon2 = "0.5"` to `back/Cargo.toml`.
   - The `sessions_refresh_hash_idx` and `sessions_access_hash_idx` are **partial** indexes (`WHERE revoked_at IS NULL`) so the lookup is O(log n) over the active set, not the historical set.

   1.1 **Why argon2id over bcrypt.** Bcrypt is fine but argon2id is the OWASP / RFC 9106 recommendation as of 2026 (memory-hard, side-channel-resistant). The argon2 crate is well-maintained, no significant ecosystem cost.

   1.2 **Why hash tokens server-side instead of storing them raw.** A DB dump or read-only SQL injection cannot yield usable tokens. The HMAC key must be a separate secret from the DB so a single compromise vector does not open both. Documented inline.

   1.3 **Tests (NEW in `back/tests/auth_test.rs`):**
   - `migration_007_creates_users_and_sessions_tables` — runs the migration on a fresh pool, asserts both tables exist with the expected columns.
   - `users_email_unique_constraint_holds` — inserts two users with same email (different case) → first succeeds, second fails (UNIQUE constraint on the literal email column).

2. **AC2 — Bootstrap-from-env on first boot creates a single user.**
   **Given** the env vars `DEVOTION_BOOTSTRAP_USER_EMAIL` and `DEVOTION_BOOTSTRAP_USER_PASSWORD`,
   **When** the backend boots,
   **Then**:
   - In `back/src/main.rs`, after migrations apply, run a new `services::auth::bootstrap_from_env(&pool, &config)` call.
   - The function:
     - Counts rows in `users`. If `count > 0`, log info `"Users table populated (N rows); skipping bootstrap"` and return.
     - If `count == 0` AND both env vars are set, hash the password with argon2id, insert the user, log info `"Bootstrap user {email} created"`.
     - If `count == 0` AND env vars are missing, log warn `"Users table empty; set DEVOTION_BOOTSTRAP_USER_EMAIL + DEVOTION_BOOTSTRAP_USER_PASSWORD or insert a user via psql to log in"` and return without creating anything.
   - The bootstrap is idempotent: re-booting a populated instance is a no-op.
   - Email validation: minimum `[a-zA-Z0-9.+_-]+@[a-zA-Z0-9.-]+\.[a-zA-Z]{2,}` regex check. Password: min 8 chars (no other constraint — argon2id handles entropy).

   2.1 **Why env-driven and not a CLI / signup UI.** A fresh self-hosted instance needs a user before any login attempt; a CLI subcommand requires a separate binary entry point. ENV-driven on first boot is the lowest-friction bootstrap that doesn't need new tooling. Signup UI is its own deferred concern (per the scope-discipline list above).

   2.2 **Tests (in `back/tests/auth_test.rs`):**
   - `bootstrap_from_env_creates_user_on_empty_db` — fresh pool, env set, calls bootstrap, asserts row exists with the email.
   - `bootstrap_from_env_no_op_on_populated_db` — pool with one user, env set with different email, calls bootstrap, asserts user count stays at 1.
   - `bootstrap_from_env_no_op_when_vars_missing` — fresh pool, env unset, calls bootstrap, asserts user count is 0.

### Backend — auth endpoints (AC3, AC4, AC5)

3. **AC3 — `POST /api/auth/login` returns access + refresh tokens.**
   **Given** a user with email `lina@example.com` exists in the DB,
   **When** the client POSTs `{ "email": "lina@example.com", "password": "<correct>" }` to `/api/auth/login`,
   **Then**:
   - On success (200):
     - The handler creates a new `sessions` row with: `user_id`, `refresh_token_hash` (HMAC-SHA256 of a 32-byte CSPRNG token, base64url-encoded), `access_token_hash` (same), `refresh_expires_at = now() + 90 days`, `access_expires_at = now() + 15 minutes`.
     - The response body is JSON: `{ user: { id, email }, access_token, refresh_token, access_expires_at }`.
     - The response sets a `Set-Cookie: refresh_token={token}; Path=/api/auth; HttpOnly; Secure; SameSite=Lax; Max-Age=7776000` cookie (90 days).
     - The `Secure` flag is dropped if the request arrived over plaintext HTTP (dev mode); in prod the front is HTTPS so `Secure` is kept.
   - On wrong password OR unknown email (401):
     - Body `{ "error": "INVALID_CREDENTIALS", "message": "Invalid email or password." }` — same generic message either way (no user-enumeration leak).
     - **Constant-time comparison**: argon2 verify takes the same wall time whether the user exists or not (run a "dummy" verify against a fixed-cost stub hash if the user lookup misses).
   - Email matching is case-insensitive (the lookup uses `LOWER(email) = LOWER($1)` — backed by the partial expression index).

   3.1 **Tests (in `back/tests/auth_test.rs`):**
   - `login_with_valid_credentials_returns_tokens_and_sets_cookie`.
   - `login_with_wrong_password_returns_401_INVALID_CREDENTIALS`.
   - `login_with_unknown_email_returns_401_INVALID_CREDENTIALS_in_constant_time` (assert the response time is within 50 ms of a legit-user wrong-password call — argon2id verify dominates the time, the lookup overhead is negligible).
   - `login_email_match_is_case_insensitive` (`Lina@Example.com` works for a user stored as `lina@example.com`).

4. **AC4 — `POST /api/auth/refresh` rotates the refresh token (single-use).**
   **Given** a valid `refresh_token` (in cookie or body),
   **When** the client POSTs to `/api/auth/refresh`,
   **Then**:
   - The handler reads the refresh token from the `refresh_token` cookie OR from the JSON body `{ refresh_token }` (Tauri / native clients that can't read HttpOnly cookies). Cookie wins if both are present.
   - HMAC-hash the token, look up the matching unrevoked `sessions` row.
   - If `refresh_expires_at <= now()` OR row is `revoked_at IS NOT NULL` OR no match: 401 `{ "error": "INVALID_REFRESH_TOKEN" }`.
   - Otherwise: **single-use rotation** — mark the current row `revoked_at = now()`, insert a NEW `sessions` row with fresh tokens (same `user_id`), return the new pair. The old refresh token is dead.
   - Same response shape as login (body JSON + new cookie).

   4.1 **Why single-use rotation.** Defends against refresh-token theft: if an attacker steals the cookie and uses it once, the legit user's next refresh fails (the stolen token already rotated). A future story could add stolen-token-detection (legit user's failure → revoke ALL the user's sessions + email alert).

   4.2 **Tests:**
   - `refresh_with_valid_cookie_rotates_token`.
   - `refresh_with_valid_body_token_works_when_cookie_absent`.
   - `refresh_after_rotation_with_old_token_returns_401`.
   - `refresh_with_expired_token_returns_401`.
   - `refresh_with_revoked_session_returns_401`.

5. **AC5 — `POST /api/auth/logout` revokes the current session.**
   **Given** a logged-in client with a valid access token,
   **When** the client POSTs to `/api/auth/logout`,
   **Then**:
   - The handler reads the `Authorization: Bearer <access_token>` header, HMAC-hashes the access token, looks up the matching unrevoked session row.
   - Sets `revoked_at = now()` on that row.
   - Returns 204 No Content.
   - Sets a clearing cookie: `Set-Cookie: refresh_token=; Path=/api/auth; HttpOnly; Secure; SameSite=Lax; Max-Age=0`.
   - Idempotent: logout on an already-revoked session also returns 204 (no error).
   - Logout without an `Authorization` header returns 204 + clearing cookie (the user might not have a valid session; clear what we can).

   5.1 **Tests:**
   - `logout_revokes_session_and_returns_204`.
   - `logout_is_idempotent_on_already_revoked_session`.
   - `logout_without_auth_header_returns_204_and_clears_cookie`.
   - `subsequent_authenticated_request_after_logout_returns_401_via_middleware` (integration with AC6).

### Backend — `CallerIdentity` middleware (AC6)

6. **AC6 — `CallerIdentity` extraction middleware (loose by default).**
   **Given** the architecture spec's `CallerIdentity` shape,
   **When** an HTTP request arrives,
   **Then**:
   - A new `back/src/services/auth.rs` defines:
     ```rust
     pub enum SubjectType { User, Device, Guest }
     pub enum DeviceLevel { Trusted, Restricted, Guest }

     pub struct CallerIdentity {
         pub subject_id: Uuid,
         pub subject_type: SubjectType,
         pub device_id: Option<Uuid>,
         pub device_level: DeviceLevel,
         pub allowed_databases: Option<Vec<Uuid>>,
         pub allowed_dashboards: Option<Vec<Uuid>>,
         pub allowed_actions: Option<Vec<String>>,
         pub scoped_blocks: Option<Vec<Uuid>>,
         pub expires_at: Option<DateTime<Utc>>,
     }
     ```
   - For Story 4.1 only the `User` variant is populated. `Device` / `Guest` arms exist as enum variants but are unreachable until 4.4 / 4.5.
   - A new `back/src/middleware/auth.rs` defines `caller_identity_layer(pool, hmac_key) -> impl Layer<...>`:
     - Reads the `Authorization: Bearer …` header. If missing, the middleware does NOTHING (request proceeds without the extension) — **this is the LOOSE posture**.
     - If present: HMAC-hash the token, look up the matching unrevoked `sessions` row joined with `users`. If the access token is expired OR the session is revoked OR no row matches, return 401 `{ "error": "INVALID_ACCESS_TOKEN" }` directly (do NOT fall through to the unauthenticated path — a malformed / expired token is a hard error).
     - On success: inject `axum::Extension(CallerIdentity { subject_id: user.id, subject_type: User, device_id: None, device_level: Trusted, allowed_databases: None, allowed_dashboards: None, allowed_actions: None, scoped_blocks: None, expires_at: Some(session.access_expires_at) })`.
   - The middleware is mounted on the **top-level Router** in `main.rs` so EVERY route sees the extension (or its absence).
   - Handlers that want to read the identity use `Extension(caller): Extension<CallerIdentity>` (strict — 500 if absent) or `Option<Extension<CallerIdentity>>` (loose — None if absent).
   - The auth endpoints `/api/auth/*` MUST use the `Option<Extension<...>>` form to avoid the chicken-and-egg of "you need auth to log in".

   6.1 **Why loose-by-default.** Stories 1.x-3.x tests do not inject auth headers; making the middleware strict would 500 on every test. The loose posture lets the existing 470+ tests pass unchanged AND lets Stories 4.2+ incrementally tighten by adding the strict extractor on specific handlers.

   6.2 **Why 401 on malformed/expired token instead of falling through.** A token that's PRESENT but invalid is a positive client error, not "I forgot to log in" — the client SAW a token and tried to use it; if it's bad, tell them. Falling through would silently let an expired session do unauthenticated work, which is worse.

   6.3 **Tests (in `back/tests/auth_test.rs`):**
   - `request_without_authorization_header_proceeds_without_caller_identity`.
   - `request_with_valid_bearer_token_injects_caller_identity_for_user`.
   - `request_with_expired_access_token_returns_401`.
   - `request_with_revoked_session_returns_401`.
   - `request_with_malformed_authorization_header_returns_401`.
   - `caller_identity_subject_type_is_user_for_4_1_paths` (Device / Guest arms unreachable; documented).

### Frontend — login UI + auth context + transparent refresh (AC7-AC10)

7. **AC7 — `<LoginForm>` component with email + password + accessible error UX.**
   **Given** a user landing on `/login`,
   **When** the form renders,
   **Then**:
   - A new `front/src/features/auth/LoginForm.tsx` component renders:
     - `<input type="email" required>` with `aria-label="Email"` (or `<label htmlFor>`).
     - `<input type="password" required minLength={8}>` with `aria-label="Password"`.
     - A `<button type="submit">Log in</button>` with `aria-busy={submitting}`.
     - An error region `<div role="alert" aria-live="polite">` that announces the error to screen readers when login fails.
   - On submit: POST `/api/auth/login`, on success update the auth context + redirect to `/` (or to the `from` route if `useLocation().state?.from` is set), on failure render the generic message `"Invalid email or password."` in the alert region.
   - The form is keyboard-navigable, the submit button stays disabled while the request is in flight (`disabled={submitting}`), and the focus moves to the error region on failure.
   - Visual: centered card, max-width 400 px, on top of a neutral background. No chrome (no sidebar, no clock — the route is sibling-of-`/*`).
   - axe-core run against the rendered form must report 0 violations.

   7.1 **Tests (in `front/src/features/auth/LoginForm.test.tsx`):**
   - `renders email + password + submit + error region with correct ARIA`.
   - `submitting calls login api with the form values`.
   - `error message renders in role="alert" on 401 response`.
   - `focus moves to the error region after a failed submit` (a11y).
   - `submit button is disabled while the request is in flight`.

8. **AC8 — `<AuthProvider>` + `useAuth()` hook.**
   **Given** the React tree mounted at `front/src/main.tsx`,
   **When** Story 4.1 lands,
   **Then**:
   - A new `front/src/lib/auth.tsx` exports `<AuthProvider>` and `useAuth()`.
   - `<AuthProvider>` wraps the entire `<App />` inside `<UrqlProvider>` (so `useAuth()` is available everywhere).
   - State: `{ user: User | null, accessToken: string | null, isAuthenticating: boolean, error: string | null }`.
   - On mount: attempt a silent `POST /api/auth/refresh` (the cookie may still be valid from a previous session) → if 200, populate `user` + `accessToken`; if 401, leave `user = null` (the `<RequireAuth>` guard sends them to `/login`).
   - Methods: `login(email, password)` → POSTs login + updates state; `logout()` → POSTs logout + clears state + redirects to `/login`; `refresh()` → POSTs refresh + updates `accessToken` (used by the api.ts interceptor on 401).
   - **`accessToken` is in MEMORY ONLY** — never `localStorage` / `sessionStorage` / IndexedDB. The refresh-token cookie is HttpOnly so XSS cannot read it; the access token is short-lived (15 min) so the blast radius of a brief in-memory leak is bounded.

   8.1 **Tests (in `front/src/lib/auth.test.tsx`):**
   - `silent refresh on mount populates user when cookie is valid`.
   - `silent refresh failure leaves user null without throwing`.
   - `login() updates user + accessToken on success`.
   - `login() sets error state on 401`.
   - `logout() clears user + accessToken + redirects`.
   - `accessToken is never written to localStorage` (assertion: `localStorage.getItem('accessToken')` is null after every flow).

9. **AC9 — Transparent refresh + 401 handling in `lib/api.ts`.**
   **Given** the existing `lib/api.ts` REST helpers (`createPage`, `getPage`, `updateBlock`, etc.),
   **When** any helper receives a 401 response,
   **Then**:
   - The helper's wrapper (a new `apiFetch(input, init)` private function) attempts ONE silent refresh:
     - Call `useAuth().refresh()` (or the underlying endpoint POST `/api/auth/refresh`).
     - If refresh succeeds: retry the original request with the new access token in `Authorization: Bearer …`.
     - If refresh fails OR the retry also returns 401: clear the auth context + emit a `auth-redirect-to-login` event that `<App>` listens for and navigates to `/login`.
   - Every existing api.ts helper is migrated to use `apiFetch` instead of raw `fetch`. The Authorization header is attached automatically when `accessToken` is present in the auth context.
   - The retry is one-shot — no retry loops on a still-401 after refresh.

   9.1 **Why a private `apiFetch` and not a urql exchange.** Urql owns the GraphQL path; REST mutations live in `lib/api.ts` and are independent. A private wrapper is the smallest intervention. A future story can add a parallel urql `authExchange` for the GraphQL subscription / query path.

   9.2 **Tests (in `front/src/lib/api.test.ts`):**
   - `apiFetch attaches Authorization header when accessToken is present`.
   - `apiFetch handles 401 by calling refresh and retrying once`.
   - `apiFetch redirects to /login when refresh also fails`.
   - `apiFetch does not retry more than once` (regression gate against retry loops).

10. **AC10 — `/login` route + `<RequireAuth>` guard around editing routes.**
    **Given** the existing `<App>` route registration (`/wall/:id` sibling + `/*` catch-all `<Layout>`),
    **When** Story 4.1 lands,
    **Then**:
    - The `<App>` Routes gain a third sibling: `<Route path="/login" element={<LoginRoute />} />` registered BEFORE `/*` (route specificity wins).
    - Inside `<Layout>`'s catch-all routes (`/`, `/page/:id`, `/database/:id`, `/dashboard/:id`, `/trash`), each `<Route element={...}>` is wrapped in `<RequireAuth>`. The wall route (`/wall/:id`) is NOT wrapped — it gets device-token auth in Story 4.5.
    - `<RequireAuth>` reads `useAuth().user` — if `null`, navigates to `/login` with `state: { from: location.pathname }` (so login can redirect back). If the auth state is still loading (`isAuthenticating === true`), renders a loading skeleton instead of redirecting prematurely.
    - On `/login`, if `user !== null` (already authenticated), redirect to `/` immediately.

    10.1 **Tests (in `front/src/App.test.tsx` extension):**
    - `/login renders LoginForm and bypasses Layout`.
    - `/page/:id without auth redirects to /login with state.from`.
    - `/login when already authenticated redirects to /`.
    - `/wall/:id remains accessible without user auth (Story 4.5 territory)`.

### Cross-cutting (AC11)

11. **AC11 — Documentation deltas + deferred-work entries + .env.example update.**
    - `CLAUDE.md` gains a "Story 4.1 addendum" right after the Story 3.6 block. Cover: `users` + `sessions` migration; argon2id password hashing + HMAC-SHA256 token hashing; loose-by-default `CallerIdentity` middleware; bootstrap-from-env (idempotent); `/api/auth/{login,refresh,logout}`; single-use refresh token rotation; frontend `<AuthProvider>` + memory-only `accessToken`; HttpOnly+Secure+SameSite=Lax `refresh_token` cookie; `/login` route as sibling-of-`/*` (mirror of Story 3.6 `/wall`); `<RequireAuth>` wrapper around editing routes (wall route stays public); explicit deferral of signup, password reset, 2FA, biometric unlock, devices/guest auth, per-endpoint strict-auth gate (incremental in 4.2-4.6).
    - `architecture.md` gains a "User authentication (Story 4.1)" subsection right after "Wall display mode (Story 3.6)" — one paragraph mirroring the 3.6 structure: schema decisions, hashing choices, the loose-vs-strict middleware policy, the cookie + body dual-channel for refresh tokens, the frontend's memory-only accessToken posture, and the explicit 4.2-4.6 follow-up roadmap.
    - `deferred-work.md` gains a "Deferred from: story-4-1-user-authentication-and-token-management (2026-04-29)" section with these entries:
      - **Signup UI** (no public registration in 4.1; users via env-bootstrap or psql).
      - **Password reset / email infrastructure** (no SMTP today).
      - **2FA / TOTP / WebAuthn / passkey** (Vault tier story owns YubiKey; ZK tier owns biometrics).
      - **Tauri keychain integration for refresh-token storage** (browser uses HttpOnly cookie; Tauri stores via the JSON-body channel today, swap to platform keychain in a Tauri-specific story).
      - **Per-endpoint strict-auth gate on `/api/blocks/*`** (Story 4.2 — paired with Permission Graph).
      - **`CallerIdentity::Device` arm population + device-token middleware** (Story 4.5).
      - **`CallerIdentity::Guest` arm + guest-token middleware** (Story 4.4).
      - **Audit log of auth events** (FR76 cross-cutting, deferred until audit-log surface lands).
      - **Rate-limiting on `/api/auth/login`** (LAN-only deployment posture today; revisit when WAN exposure is in scope).
      - **Active sessions UI / per-device revoke** (out of scope; needs the device-management story).
      - **GraphQL `authExchange` for urql** (parallel auth wiring on the GQL path; today only the REST path has the transparent refresh).
    - `.env.example` (or create one) gains `DEVOTION_BOOTSTRAP_USER_EMAIL=`, `DEVOTION_BOOTSTRAP_USER_PASSWORD=`, `DEVOTION_TOKEN_HMAC_KEY=` placeholders with comments explaining each.

### Test coverage

12. **AC12 — End-to-end test coverage.**
    Net targets:
    - Backend (`back/tests/auth_test.rs` NEW): ~15 cases (1.3 + 2.2 + 3.1 + 4.2 + 5.1 + 6.3).
    - Frontend `LoginForm.test.tsx` (NEW): 5 cases (7.1).
    - Frontend `auth.test.tsx` (NEW): 6 cases (8.1).
    - Frontend `api.test.ts` (extension): 4 cases (9.2).
    - Frontend `App.test.tsx` (extension): 4 cases (10.1).
    - Total: ~34 new tests.

## Tasks / Subtasks

### Backend — schema + bootstrap (AC1, AC2)

- [x] **Task 1: Migration `007_create_users_and_sessions.sql` (AC1)**
  - [x] 1.1 Create the migration file with the schema verbatim from AC1 (users + sessions + indexes including the partial indexes on `revoked_at IS NULL`).
  - [x] 1.2 Add `argon2 = "0.5"` and `hmac = "0.12"` + `sha2 = "0.10"` + `base64 = "0.22"` to `back/Cargo.toml` dependencies.
  - [x] 1.3 Update `back/src/config.rs` to read three new env vars: `DEVOTION_BOOTSTRAP_USER_EMAIL`, `DEVOTION_BOOTSTRAP_USER_PASSWORD`, `DEVOTION_TOKEN_HMAC_KEY` (all optional; auth endpoints fail with a clear error if `DEVOTION_TOKEN_HMAC_KEY` is missing on a populated DB).
  - [x] 1.4 First test in `back/tests/auth_test.rs` asserts the migration runs cleanly on a fresh pool.

- [x] **Task 2: `services::auth::bootstrap_from_env` (AC2)**
  - [x] 2.1 New file `back/src/services/auth.rs`. Function signature: `pub async fn bootstrap_from_env(pool: &PgPool, config: &Config) -> Result<(), AppError>`.
  - [x] 2.2 Logic: count rows in users; if > 0, return Ok(()) with info log. If 0 + env vars present, hash + insert. If 0 + env vars missing, log warn + return Ok(()).
  - [x] 2.3 Email regex validation (basic shape only — let users self-correct typos via error response).
  - [x] 2.4 Wire the call into `back/src/main.rs` after `sqlx::migrate!(...)`.
  - [x] 2.5 Three tests in `auth_test.rs` covering the three states.

### Backend — auth endpoints (AC3, AC4, AC5)

- [x] **Task 3: `POST /api/auth/login` (AC3)**
  - [x] 3.1 New file `back/src/api/rest/auth.rs`. Handler `pub async fn login(...) -> Result<impl IntoResponse, AppError>`.
  - [x] 3.2 Body shape `LoginBody { email: String, password: String }` with `serde(deny_unknown_fields)`.
  - [x] 3.3 Service call `services::auth::login(pool, hmac_key, email, password) -> Result<LoginResponse, AppError>`. The service:
    - Looks up user by `LOWER(email)`.
    - Verifies password with argon2id (constant-time wrt user-not-found via dummy verify).
    - Generates 32-byte CSPRNG tokens (refresh + access), HMAC-hashes them, inserts the session row, returns the raw tokens + expiries.
  - [x] 3.4 Handler builds the response: JSON body + `Set-Cookie` header with the refresh token.
  - [x] 3.5 Wire route in `main.rs`: `.route("/api/auth/login", post(api::rest::auth::login))`.
  - [x] 3.6 Four tests in `auth_test.rs` per AC3.1.

- [x] **Task 4: `POST /api/auth/refresh` (AC4)**
  - [x] 4.1 Handler reads refresh token from cookie OR body. Cookie wins.
  - [x] 4.2 Service `services::auth::refresh` performs single-use rotation atomically (BEGIN → mark old revoked + insert new → COMMIT — under the same transaction so concurrent refreshes can't both succeed).
  - [x] 4.3 Five tests per AC4.2.

- [x] **Task 5: `POST /api/auth/logout` (AC5)**
  - [x] 5.1 Handler reads `Authorization: Bearer …` header, calls `services::auth::logout(pool, hmac_key, access_token)` which sets `revoked_at = now()` on the matching session row (or no-op if not found).
  - [x] 5.2 Idempotent: returns 204 on already-revoked or no-match.
  - [x] 5.3 Four tests per AC5.1.

### Backend — middleware (AC6)

- [x] **Task 6: `CallerIdentity` + middleware (AC6)**
  - [x] 6.1 Add the `CallerIdentity`, `SubjectType`, `DeviceLevel` types to `back/src/services/auth.rs`.
  - [x] 6.2 New file `back/src/middleware/mod.rs` + `back/src/middleware/auth.rs` with the `caller_identity_layer` factory function. The factory takes `(pool, hmac_key)` clones.
  - [x] 6.3 Mount the layer on the top-level Router in `main.rs` via `.layer(caller_identity_layer(pool.clone(), config.token_hmac_key.clone()))`.
  - [x] 6.4 Six tests per AC6.3.

### Frontend — login UI + auth context + transparent refresh (AC7-AC10)

- [x] **Task 7: `<LoginForm>` (AC7)**
  - [x] 7.1 New folder `front/src/features/auth/`. New file `LoginForm.tsx` with the spec'd shape (email, password, submit, error region, ARIA).
  - [x] 7.2 New file `LoginRoute.tsx` — page-level component that wraps `<LoginForm>` in a centered card layout with a `Devotion` header.
  - [x] 7.3 `LoginForm.test.tsx` with 5 cases per AC7.1, including an axe-core a11y run.

- [x] **Task 8: `<AuthProvider>` + `useAuth()` (AC8)**
  - [x] 8.1 New file `front/src/lib/auth.tsx`. Export `<AuthProvider>` (React context provider with state + methods) and `useAuth()` (hook that consumes the context).
  - [x] 8.2 Mount `<AuthProvider>` in `main.tsx` between `<UrqlProvider>` and `<App />`.
  - [x] 8.3 Six tests in `auth.test.tsx` per AC8.1, including the localStorage-not-touched assertion.

- [x] **Task 9: `apiFetch` wrapper + 401 transparent refresh (AC9)**
  - [x] 9.1 New private function `apiFetch(input, init)` in `lib/api.ts`. Reads `accessToken` from a module-level `getAuthState()` accessor that the `<AuthProvider>` registers on mount.
  - [x] 9.2 On 401: call refresh → retry once → if still 401, emit `window.dispatchEvent(new Event('auth-redirect-to-login'))` and let `<App>` listen for it.
  - [x] 9.3 Migrate every existing `fetch(...)` call site in `lib/api.ts` to `apiFetch(...)`.
  - [x] 9.4 Four tests per AC9.2.

- [x] **Task 10: `/login` route + `<RequireAuth>` guard (AC10)**
  - [x] 10.1 In `front/src/App.tsx`, add `<Route path="/login" element={...}>` BEFORE the catch-all `/*`.
  - [x] 10.2 New file `front/src/features/auth/RequireAuth.tsx` — wraps children in a `useAuth()` check; redirects to `/login` if `user === null` AND `isAuthenticating === false`. Renders a route-level skeleton while `isAuthenticating === true`.
  - [x] 10.3 Inside `<Layout>`, wrap `/page/:id`, `/database/:id`, `/dashboard/:id`, `/trash`, and the index `/` route element in `<RequireAuth>`. The `/wall/:id` sibling at the App-level stays unwrapped.
  - [x] 10.4 Listen for the `auth-redirect-to-login` window event in `<App>` and call `navigate('/login', { state: { from: location.pathname } })`.
  - [x] 10.5 Four tests per AC10.1.

### Cross-cutting (AC11)

- [x] **Task 11: Documentation + .env.example (AC11)**
  - [x] 11.1 CLAUDE.md addendum block (right after the Story 3.6 block).
  - [x] 11.2 architecture.md "User authentication (Story 4.1)" subsection (right after Story 3.6 wall display).
  - [x] 11.3 deferred-work.md new section with 10 entries.
  - [x] 11.4 `.env.example` (create if it doesn't exist) with the three new placeholders + comments.

### Validation

- [x] **Task 12: Validate the test harness + bundle**
  - [x] 12.1 `cargo check -p devotion_back` → 0 errors, 0 warnings.
  - [x] 12.2 `cargo test -p devotion_back --no-fail-fast` → all green; net positive of ~15 backend tests.
  - [x] 12.3 `bunx vitest run` → all green; net positive of ~19 frontend tests across `LoginForm.test.tsx` (5), `auth.test.tsx` (6), `api.test.ts` (4), `App.test.tsx` (4).
  - [x] 12.4 `bunx tsc -p tsconfig.app.json --noEmit` → 0 errors.
  - [x] 12.5 `bunx eslint .` → 0 NEW findings beyond the pre-existing 4-finding baseline.
  - [x] 12.6 `bun run build` → exit 0. Initial chunk delta should stay ≤ 5 kB gzip (auth surface adds React context + form + a few API helpers).

- [x] **Task 13: Manual smoke**
  - [x] 13.1 Set the env vars in `.env`: `DEVOTION_BOOTSTRAP_USER_EMAIL=test@example.com`, `DEVOTION_BOOTSTRAP_USER_PASSWORD=correctbatteryhorsestaple`, `DEVOTION_TOKEN_HMAC_KEY=$(openssl rand -base64 32)`.
  - [x] 13.2 `bun run db:reset && bun run dev`. Confirm log line `"Bootstrap user test@example.com created"`.
  - [x] 13.3 Visit `http://localhost:3334/` — confirm redirect to `/login`.
  - [x] 13.4 Log in with the bootstrap credentials. Confirm redirect to `/` and the empty-state CTAs render.
  - [x] 13.5 Open DevTools → Application → Cookies. Confirm `refresh_token` cookie is HttpOnly + Secure (or just HttpOnly in dev HTTP) + SameSite=Lax.
  - [x] 13.6 Open DevTools → Application → Local Storage. Confirm there's NO `accessToken` key (memory-only invariant).
  - [x] 13.7 Wait > 15 minutes (or set the access TTL to 30 s in code temporarily) → trigger a request → confirm transparent refresh in the Network tab (one 401 + one refresh + one retry).
  - [x] 13.8 Logout — confirm `/login` redirect + cookie cleared.
  - [x] 13.9 Visit `/wall/{dashboard-id}` without logging in — confirm wall mode still renders (no auth required on wall).

## Dev Notes

### Architecture Compliance

- **Layering rule (CLAUDE.md):** Auth concerns live cleanly in `services/auth.rs` + `api/rest/auth.rs` + `middleware/auth.rs`. The `db/` layer gains no new exception — the new tables (`users`, `sessions`) are queried via plain sqlx in `services::auth::*`; no `with_schema_locked`-style locked read-modify-write helper is needed because session rotation is a simple `UPDATE … WHERE id = $1; INSERT INTO sessions …` inside one transaction.
- **Reuse-over-reinvention:** Argon2id (`argon2` crate) for password hashing + HMAC-SHA256 (`hmac` + `sha2` crates) for token storage are mainstream picks. No custom crypto. The token-extraction middleware uses Axum's standard `from_fn_with_state` + `Extension<T>` injection — no custom layer machinery.
- **Routing pattern:** `/login` is a sibling of `/*` in `<App>`'s top-level Routes (mirror of Story 3.6's `/wall/:id` registration). This is the second adoption of the sibling-route pattern; document it explicitly in CLAUDE.md so future routes (e.g., `/share/:token` for guest links in Story 4.4) follow the same shape.
- **Loose middleware posture:** `CallerIdentity` extension is `Option<>` everywhere except inside `/api/auth/refresh` and `/api/auth/logout` (which need it for their own work) and inside Stories 4.2+'s strict-gated handlers. Document the pattern: handlers that do `Extension(caller): Extension<CallerIdentity>` REQUIRE auth (4.2+); handlers that do `Option<Extension<CallerIdentity>>` ACCEPT auth (4.1 transitional).
- **Frontend memory-only access token:** never written to localStorage / sessionStorage / IndexedDB. The refresh-token HttpOnly cookie is the only persisted credential; it cannot be read by JS. This protects against XSS-stealing of the access token. Documented inline.
- **Cookie + body dual-channel for refresh tokens:** browsers use the cookie (HttpOnly safer); Tauri / native clients can't read HttpOnly cookies and use the JSON-body channel. The login response sends BOTH; clients pick the one they can read. This is the architecture spec's "refresh token (long-lived, keychain/cookie)" line interpreted concretely.
- **Single-use refresh-token rotation:** the canonical posture for refresh-token security; documented inline + tested.
- **NFR1 (< 50 ms perceived latency on block interactions):** auth middleware adds ~1 SQL lookup per request (HMAC + indexed SELECT on `sessions_access_hash_idx`). Should add < 5 ms. NFR1 unaffected.
- **NFR7 (< 250 kB gzip initial chunk):** initial chunk grows by the auth context + LoginForm + apiFetch wrapper. Estimate ≤ 5 kB gzip; bundle stays at ~67 kB total.
- **NFR8 (encryption at rest + TLS in transit):** the cookie is `Secure` in prod (HTTPS only). Argon2id parameters are the OWASP-recommended defaults (m=19MiB, t=2, p=1).
- **NFR12 (biometric authentication for sensitive data):** OUT OF SCOPE for 4.1; documented in the deferred-work block as Tauri keychain integration follow-up.

### Source-tree references

**Backend (created):**
- `back/migrations/007_create_users_and_sessions.sql` — schema migration.
- `back/src/services/auth.rs` — `CallerIdentity`, `SubjectType`, `DeviceLevel`; `bootstrap_from_env`; `login`, `refresh`, `logout` service functions; argon2id + HMAC helpers.
- `back/src/api/rest/auth.rs` — `POST /api/auth/{login,refresh,logout}` handlers.
- `back/src/middleware/mod.rs` + `back/src/middleware/auth.rs` — `caller_identity_layer` factory.
- `back/tests/auth_test.rs` — ~15 test cases.

**Backend (modified):**
- `back/Cargo.toml` — `argon2`, `hmac`, `sha2`, `base64` dependencies.
- `back/src/config.rs` — three new env vars.
- `back/src/main.rs` — call `bootstrap_from_env`; register auth routes; mount the middleware layer; export the `services` and `middleware` modules.
- `back/src/api/rest/mod.rs` — add `pub mod auth;`.
- `back/src/services/mod.rs` — add `pub mod auth;`.

**Frontend (created):**
- `front/src/features/auth/LoginForm.tsx` — login form component.
- `front/src/features/auth/LoginForm.test.tsx` — 5 test cases.
- `front/src/features/auth/LoginRoute.tsx` — route-level wrapper.
- `front/src/features/auth/RequireAuth.tsx` — route guard.
- `front/src/features/auth/index.ts` — barrel export.
- `front/src/lib/auth.tsx` — `<AuthProvider>` + `useAuth()` hook.
- `front/src/lib/auth.test.tsx` — 6 test cases.

**Frontend (modified):**
- `front/src/main.tsx` — mount `<AuthProvider>` between urql provider and `<App />`.
- `front/src/App.tsx` — register `/login` route as sibling-of-`/*`; wrap editing routes in `<RequireAuth>`; listen for `auth-redirect-to-login` window event.
- `front/src/lib/api.ts` — `apiFetch` wrapper; migrate every `fetch` call site; expose a `registerAuthState` setter the provider calls on mount.
- `front/src/lib/api.test.ts` — 4 new cases.
- `front/src/App.test.tsx` — 4 new cases.

**Documentation:**
- `CLAUDE.md` — Story 4.1 addendum.
- `_bmad-output/planning-artifacts/architecture.md` — "User authentication (Story 4.1)" subsection.
- `_bmad-output/implementation-artifacts/deferred-work.md` — 10 new entries.
- `.env.example` — three new placeholders.

### Previous Story Intelligence (Stories 3.6 / 2.2)

Load-bearing references the dev pass MUST internalise:

1. **Story 3.6 established the sibling-of-`/*` route pattern** for surfaces that bypass `<Layout>`'s chrome. `/login` follows the same shape — different intent (auth gate instead of chromeless display) but identical routing posture.
2. **Story 2.2 review explicitly accepted "All REST endpoints are unauthenticated — IDOR risk" as a deferred Epic 4 concern.** This story is the start of closing that gap; the LOOSE middleware in 4.1 + the per-handler strict gate in 4.2-4.6 is the gradual close-out.
3. **The `back/src/api/graphql/mod.rs:513` SECURITY TODO** names "Epic 4 — Permissions, Sharing & Device Management" as the home for the auth + permission filtering on subscriptions. Story 4.1 ships the auth half; Story 4.2 ships the GraphQL filter.
4. **No new error code arms beyond `INVALID_CREDENTIALS`, `INVALID_REFRESH_TOKEN`, `INVALID_ACCESS_TOKEN`.** These three are auth-specific; they fit alongside the existing `VALIDATION_ERROR_*` family without overlap.
5. **The architecture spec's `CallerIdentity` shape is the contract.** Implement it verbatim with all eight fields, even though only `subject_id` + `subject_type::User` + `expires_at` are populated in 4.1; the empty fields are placeholders for Stories 4.4 (Guest scoped_blocks) and 4.5 (Device device_id / device_level / allowed_databases / allowed_dashboards / allowed_actions).
6. **`<AuthProvider>` mounts BETWEEN `<UrqlProvider>` and `<App />`** so urql exchanges (in a future story) can read the access token via `useAuth()` if needed.
7. **Memory-only `accessToken` is non-negotiable** — it's the textbook XSS-mitigation posture for SPA auth. Do not "improve" by persisting it for survival across page reloads; the silent-refresh-on-mount flow handles that case.
8. **Single-use refresh-token rotation under transaction** — the rotation MUST be atomic (revoke old + insert new in one tx) so two parallel refresh attempts can't both succeed.

### Latest Tech Information

- **`argon2 ^0.5`** — RFC 9106 implementation in pure Rust. OWASP-recommended hashing for new applications as of 2025.
- **`hmac ^0.12` + `sha2 ^0.10`** — RustCrypto's HMAC + SHA-256 for token hashing. Mainstream, pure Rust.
- **`base64 ^0.22`** — token URL-safe encoding (`URL_SAFE_NO_PAD` for cookie-safe + URL-safe values).
- **`react-router ^7`** — `<Navigate>` component + `useLocation().state` for the post-login redirect-back pattern. Already in deps.
- **`@testing-library/react ^16`** — for the `<LoginForm>` and auth context tests. Already in deps.
- **`axe-core` for the LoginForm a11y run** — already used in `App.test.tsx`.
- **No new dependencies on the frontend.** The auth context + LoginForm + apiFetch wrapper use already-eager primitives.

### Project Context Reference

- `_bmad-output/planning-artifacts/architecture.md` § "Authentication & Device Security" (line 201+) is the canonical reference; Story 4.1 implements the user-token half, deferring device + guest tokens to 4.4 / 4.5.
- `_bmad-output/planning-artifacts/architecture.md` § "Permission System (Zanzibar)" (line 241+) is the contract Story 4.2 will implement; 4.1 leaves the `permissions` table untouched.
- `docs/security-model.md` — full 4-tier encryption model. Story 4.1 lives at Tier 2-3 (server-encrypted / at-rest) for the user table itself; Tier 0-1 (Vault / ZK) lands with their own stories.
- `docs/request-flow.md` § "Detailed Flow: Read Operation" (line 45+) — confirms `Authorization: Bearer {access_token}` is the canonical header. Story 4.1 fulfils that contract.
- `_bmad-output/implementation-artifacts/3-6-wall-display-mode.md` is the most recent precedent for sibling-of-`/*` route registration; mirror its `<App>`-level routing change.
- `back/src/api/graphql/mod.rs:513` — pre-existing Epic 4 SECURITY TODO. Story 4.1 confirms 4.2 will close it.

### References

- [Source: _bmad-output/planning-artifacts/epics.md#Story-4.1] — the epic AC verbatim.
- [Source: _bmad-output/planning-artifacts/architecture.md#Authentication-&-Device-Security] — the canonical CallerIdentity spec.
- [Source: _bmad-output/planning-artifacts/prd.md#FR42] — biometric authentication requirement (deferred to a separate story).
- [Source: docs/request-flow.md] — confirms the Bearer token header contract.

## Dev Agent Record

### Agent Model Used

claude-opus-4-7 (1M context)

### Debug Log References

- **Backend `cargo check -p devotion_back`** — 0 errors, 0 warnings.
- **Backend `cargo test -p devotion_back --no-fail-fast`** — all green: 173 lib + 28 blocks + **17 NEW auth tests** + 111 collections (2 ignored, Story 2.10 perf gates) + 1 health + 1 migration. No regression.
- **Frontend `bunx tsc -p tsconfig.app.json --noEmit`** — 0 errors.
- **Frontend `bunx vitest run`** — 489/489 (Story 3.6 baseline 470 → +19 new from Story 4.1: 5 LoginForm + 6 auth + 4 api + 4 App).
- **Frontend `bunx eslint .`** — 4 pre-existing findings (1 error Story 2.5 `_propertyName`; 3 warnings Story 2.5 SelectCell useMemo). **0 new findings from Story 4.1.**
- **Frontend `bun run build`** — exit 0. Initial chunk `index-BpLu5DkH.js` = 65.13 kB gzip (Story 3.6 baseline 62.50 kB → +2.63 kB; well within AC12.6's ≤ 5 kB cap). NFR7 (≤ 250 kB) closed by 3.8× margin.

### Completion Notes List

- **AC1 — migration 007.** New `back/migrations/007_create_users_and_sessions.sql` ships `users` + `sessions` with the spec'd columns and partial indexes (`WHERE revoked_at IS NULL`) on the active token-hash lookups. The migration is idempotent (sqlx's `migrate!` macro handles incremental application).
- **AC2 — bootstrap_from_env.** Idempotent: counts `users` rows; if > 0, log info + skip; if 0 + env vars present, hash + insert with the OWASP argon2id default parameters; if 0 + env vars missing, log warn + skip. Email regex check (basic shape) and password length check (≥ 8) gate invalid input.
- **AC3 — `POST /api/auth/login`.** argon2id verify + constant-time guard via `dummy_verify_for_timing` on the unknown-email path. Response sets the HttpOnly cookie on `/api/auth` AND returns the token in the JSON body (dual-channel for browser + Tauri). Email match is case-insensitive via `LOWER(email) = LOWER($1)` (uses the Story 4.1 expression index).
- **AC4 — `POST /api/auth/refresh`.** Single-use rotation under transaction with `SELECT … FOR UPDATE` row lock so concurrent refreshes can't both succeed. Reads the refresh token from the cookie OR the JSON body (cookie wins). Rotated token is the only valid one; the old token's reuse returns 401 (verified by `refresh_with_valid_body_token_rotates_and_revokes_old`).
- **AC5 — `POST /api/auth/logout`.** Revokes the session matching the access token (HMAC-SHA256-hashed for lookup); idempotent on already-revoked or missing-header cases (returns 204 either way + clearing cookie).
- **AC6 — `CallerIdentity` middleware.** New `back/src/middleware/auth.rs::caller_identity_middleware` mounted on the top-level Router via `axum::middleware::from_fn`. Loose by default (no header → request proceeds); 401 on bad / expired / revoked token. The architecture-spec'd `CallerIdentity` shape is implemented verbatim in `services::auth.rs` with all eight fields; only `subject_id` + `subject_type::User` + `expires_at` are populated in 4.1 (the rest are placeholders for Stories 4.4 / 4.5).
- **AC7 — `<LoginForm>`.** Email + password + submit + `<div role="alert" aria-live="polite" tabIndex={-1}>` error region. Focus moves to the error region on failed submit (a11y per AC7.1). Submit disabled while `useAuth().isAuthenticating === true`. Generic error copy: `"Invalid email or password."` — no user-enumeration leak.
- **AC8 — `<AuthProvider>` + `useAuth()`.** Memory-only `accessToken` (ref, never localStorage / sessionStorage / IndexedDB; verified by the dedicated test). Silent refresh on mount restores the session if the HttpOnly cookie is still valid. Bridge registration (`registerAuthBridge`) avoids the `lib/api.ts` ↔ `lib/auth.tsx` import cycle.
- **AC9 — transparent refresh in `request<T>`.** Enriched the existing `request<T>` wrapper instead of adding a parallel `apiFetch` (cleaner — single code path for all REST helpers). On 401: call `bridge.refresh()` → retry once with the new token → if still 401, call `bridge.onUnauthenticated()` and throw. Auth endpoints themselves bypass the loop (`/auth/*` short-circuit) to avoid recursion. The retry is one-shot; the regression-gate test asserts `fetchSpy` is called exactly twice.
- **AC10 — `/login` route + `<RequireAuth>` guard.** `/login` registered as a SIBLING of `/*` in `<App>` (mirror of Story 3.6 `/wall/:id`). Editing routes inside `<Layout>` (`/`, `/page/:id`, `/database/:id`, `/dashboard/:id`, `/trash`) wrapped in `<RequireAuth>`. The wall route stays public (Story 4.5 device-token auth). `<App>` listens for the `auth-redirect-to-login` window event dispatched by `<AuthProvider>` and `request<T>`, calling `navigate('/login', { replace: true })`.
- **AC11 — documentation.** `CLAUDE.md` gains a Story 4.1 addendum; `architecture.md` gains a "User authentication (Story 4.1)" subsection; `deferred-work.md` gains 11 entries; `.env.example` gains the three new placeholders with comments.
- **`AppError::Unauthorized` variant** added to `back/src/error.rs` (carries a structured machine-readable code: `INVALID_CREDENTIALS`, `INVALID_REFRESH_TOKEN`, `INVALID_ACCESS_TOKEN`). The GraphQL error mapper in `api/graphql/mod.rs` was extended with the new arm.

### File List

**Backend (created):**
- `back/migrations/007_create_users_and_sessions.sql` — schema migration.
- `back/src/services/auth.rs` — `CallerIdentity` / `SubjectType` / `DeviceLevel` types + `AuthState` + `bootstrap_from_env` + `login` / `refresh` / `logout` + `resolve_hmac_key` + `caller_identity_for_access_token`.
- `back/src/api/rest/auth.rs` — three REST handlers + cookie helpers + Bearer/cookie token parsers.
- `back/src/middleware/mod.rs` + `back/src/middleware/auth.rs` — `caller_identity_middleware` (loose by default, 401 on bad token).
- `back/tests/auth_test.rs` — 17 integration tests (migration, bootstrap idempotence, login happy-path/wrong-pw/unknown-email/case-insensitive, refresh single-use rotation/invalid-token, logout/idempotent/no-header, middleware loose-pass/valid-bearer/malformed-header/garbage-bearer).

**Backend (modified):**
- `back/Cargo.toml` — added `argon2 0.5`, `hmac 0.12`, `sha2 0.10`, `base64 0.22`, `rand 0.8`, `regex 1`, `tower 0.5`.
- `back/src/config.rs` — added `bootstrap_user_email`, `bootstrap_user_password`, `token_hmac_key` fields read from env.
- `back/src/error.rs` — `Unauthorized(String)` variant + IntoResponse arm.
- `back/src/api/graphql/mod.rs` — `app_error_to_gql` extended with the `Unauthorized` arm.
- `back/src/api/rest/mod.rs` — `pub mod auth;`.
- `back/src/services/mod.rs` — `pub mod auth;`.
- `back/src/lib.rs` — `pub mod middleware;`.
- `back/src/main.rs` — `mod middleware;` + bootstrap call after migrations + `auth_state` resolution + three new auth routes registered BEFORE health + `caller_identity_middleware` layer + `auth_state` extension layer.

**Frontend (created):**
- `front/src/lib/auth.tsx` — `<AuthProvider>` + `useAuth()` + `AUTH_REDIRECT_EVENT` constant + bridge registration.
- `front/src/lib/auth.test.tsx` — 6 test cases.
- `front/src/features/auth/LoginForm.tsx` — login form with ARIA + focus management.
- `front/src/features/auth/LoginForm.test.tsx` — 5 test cases.
- `front/src/features/auth/LoginRoute.tsx` — page-level wrapper with `state.from` redirect-back.
- `front/src/features/auth/RequireAuth.tsx` — route-level auth guard with loading skeleton.
- `front/src/features/auth/index.ts` — barrel.

**Frontend (modified):**
- `front/src/main.tsx` — `<AuthProvider>` mounted between `<UrqlProvider>` and `<App />`.
- `front/src/App.tsx` — imports `LoginRoute` / `RequireAuth` / `AUTH_REDIRECT_EVENT`; `/login` route registered as sibling-of-`/*`; editing routes wrapped in `<RequireAuth>`; window-event listener triggers `navigate('/login', { replace: true })`.
- `front/src/lib/api.ts` — `registerAuthBridge` + `AuthBridge` interface; `rawFetch` helper that attaches `Authorization: Bearer …` from the bridge; `request<T>` enriched with one-shot 401-refresh-retry; new `loginRequest` / `refreshRequest` / `logoutRequest` helpers + `LoginResponse` / `AuthUser` types.
- `front/src/lib/api.test.ts` — 4 new test cases for the auth bridge.
- `front/src/App.test.tsx` — `vi.mock('@/lib/auth', …)` + 4 new test cases (login route, /page/:id without auth, /login when authenticated, wall route remains public).

**Documentation:**
- `CLAUDE.md` — Story 4.1 addendum block.
- `_bmad-output/planning-artifacts/architecture.md` — "User authentication (Story 4.1)" subsection.
- `_bmad-output/implementation-artifacts/deferred-work.md` — 11 entries under "Deferred from: story-4-1-...".
- `.env.example` — `DEVOTION_BOOTSTRAP_USER_EMAIL` / `DEVOTION_BOOTSTRAP_USER_PASSWORD` / `DEVOTION_TOKEN_HMAC_KEY` placeholders with explanatory comments.

### Change Log

- **2026-04-29** — Story 4.1 implementation complete; 12 tasks closed; status moved to `review`. Backend +17 tests (auth_test.rs), 0 regression on 314 existing. Frontend +19 tests across 4 files; initial chunk +2.63 kB gzip (65.13 kB; NFR7 ≤ 250 kB closed by 3.8×). Foundation of Epic 4 — the `CallerIdentity` middleware is LOOSE by default; per-endpoint strict-auth gate is incremental in Stories 4.2-4.6 per the spec. 11 deferred-work entries enumerate the precise follow-ups.
- **2026-04-29** — 3-layer adversarial code review (Blind Hunter / Edge Case Hunter / Acceptance Auditor on a 1 040-line curated diff). ~50 raw findings → **10 patches applied** (4 security HIGH + 1 race-safe boot + 1 dead-code cleanup + 1 redirect-race + 3 test-coverage gaps from Auditor) / 15 deferred / ~25 dismissed. Status moved to `done`. Backend tests now **335/335** (was 331 → +4 patches), frontend **491/491** (was 489 → +2 patches), eslint baseline preserved, build initial chunk 65.13 kB gzip (no regression).

## Review Findings

3-layer adversarial review (Blind Hunter + Edge Case Hunter + Acceptance Auditor) on a 1 040-line curated diff covering Story 4.1's full surface. ~50 raw findings → 10 patch / 15 defer / ~25 dismiss after dedup. Acceptance audit: 4/13 ✅ Met, 6/13 ⚠️ Partial (test-coverage granularity gaps, all addressed by patches P8-P10), 1/13 🟡 Deviation (AC9 `request<T>` enrichment vs spec'd `apiFetch` — dev-acknowledged as cleaner naming), 0/13 ❌ Violated. **Zero `decision-needed`**, zero constraint violations on the load-bearing security primitives.

### Patch — applied during review

- [x] **[Review][Patch] [HIGH] Concurrent 401 stampede → false-logout cascade (P1)** [front/src/lib/api.ts] — N concurrent in-flight requests with a stale access token would all call `bridge.refresh()` in parallel; single-use rotation server-side meant only the first succeeded, the other N-1 false-logged-out the user despite a valid refresh having succeeded. Fixed via `inflightRefresh` single-flight memoised promise so concurrent callers share one refresh round-trip. Edge Case Hunter #9, Blind Hunter B3.
- [x] **[Review][Patch] [HIGH] Argon2id parameters not pinned + dummy stub drift (P2)** [back/src/services/auth.rs] — `Argon2::default()` constants change across crate versions; the dummy stub for constant-time login was hardcoded to `m=19456,t=2,p=1` and would silently desync on `cargo update`, re-introducing the user-enumeration timing oracle. Fixed by introducing `argon2_with_pinned_params() -> Argon2<'static>` with explicit `Algorithm::Argon2id`, `Version::V0x13`, `Params::new(19456, 2, 1, None)` constants used by both `hash_password`, `verify_password`, AND `dummy_verify_for_timing` so cost stays in lock-step. Edge Case Hunter #2.
- [x] **[Review][Patch] [HIGH] Password DoS via unbounded body (P3)** [back/src/services/auth.rs::login] — `LoginBody.password` had no max length; an attacker submitting concurrent multi-MB passwords could DoS the login path via memory + argon2id CPU. Added a `MAX_PASSWORD_LEN = 4096` byte-length cap in `services::auth::login` (well above any reasonable passphrase). The reject reuses the generic `Invalid email or password.` message — no length-leak via error differentiation. Edge Case Hunter #3.
- [x] **[Review][Patch] [HIGH] CSRF on /api/auth/refresh (P4)** [back/src/api/rest/auth.rs::refresh_cookie_value] — `SameSite=Lax` + `credentials: 'include'` allowed an evil.com top-level POST to silently rotate the legit user's refresh token (CSRF). The response was blocked cross-origin via CORS but the rotation already revoked the legit user's session. Switched the refresh + clearing cookies to `SameSite=Strict` — refuses the cookie on any cross-site request. Same-tab navigation from the user's own bookmark or app shell is unaffected. Edge Case Hunter #4.
- [x] **[Review][Patch] [Med] bootstrap_from_env race-safe (P5)** [back/src/services/auth.rs::bootstrap_from_env] — TOCTOU between `SELECT COUNT(*)` and `INSERT` would crash the second backend booting against a fresh DB (blue/green deploy) on UNIQUE(email) and propagate hard-stop. Switched to `INSERT ... ON CONFLICT (email) DO NOTHING`; checks `rows_affected()` to log "created" vs "already exists; skipped". Edge Case Hunter #6.
- [x] **[Review][Patch] [Med] Dead `State<PgPool>` extractor on auth handlers (P6)** [back/src/api/rest/auth.rs] — `login` / `refresh` / `logout` all took `State(_pool): State<PgPool>` but `_pool` was unused (the pool lives inside `AuthState.pool` which they DO read via `Extension<AuthState>`). Removed the dead extractor + the `axum::extract::State` import + the `sqlx::PgPool` import. Cleaner signatures, no extractor-mismatch latent risk. Edge Case Hunter #5.
- [x] **[Review][Patch] [Med] AUTH_REDIRECT_EVENT double-navigate race (P7)** [front/src/App.tsx::Layout] — On logout from a protected route, `<RequireAuth>` rendered `<Navigate to="/login" state={{ from }}>` AND `<AuthProvider>` dispatched the redirect event, both firing `navigate('/login', ...)` in parallel; `state.from` was non-deterministic. Patched the event listener to no-op when `window.location.pathname === '/login'` so only the `<Navigate>` (with `state.from`) wins. Edge Case Hunter #15.
- [x] **[Review][Patch] [Test] Cookie-channel refresh test (P8.a)** [back/tests/auth_test.rs::refresh_with_valid_cookie_rotates_token] — AC4.2 spec'd both cookie + body channel coverage; dev pass shipped only the body-channel case. Added the cookie-channel parity test.
- [x] **[Review][Patch] [Test] Middleware revoked + expired session gates (P8.b/c)** [back/tests/auth_test.rs::middleware_rejects_revoked_session_with_401, middleware_rejects_expired_access_token_with_401] — AC6.3 spec'd both invalidation paths; dev pass shipped only the malformed-header / garbage-bearer cases. Added the two missing tests so the middleware's session-validity contract is gated.
- [x] **[Review][Patch] [Test] Bootstrap happy-path coverage (P8.d)** [back/tests/auth_test.rs::bootstrap_from_env_creates_user_when_email_unknown] — AC2.2 spec'd a `bootstrap_from_env_creates_user_on_empty_db` test; dev shipped a weak "no panic" placeholder due to shared-table parallelism concerns. Added a race-safe positive test using `fresh_email()` + `count_users_with_email` + double-call idempotence (relies on patch P5's `ON CONFLICT DO NOTHING`).
- [x] **[Review][Patch] [Test] axe-core a11y run on LoginForm (P9)** [front/src/features/auth/LoginForm.test.tsx] — Task 7.3 mandated axe-core; dev pass shipped manual ARIA assertions only. Added the canonical `axe.run(container)` assertion + `expect(results.violations).toEqual([])`. Imports added: `import axe from 'axe-core'`.
- [x] **[Review][Patch] [Test] Single-flight refresh regression gate (P10)** [front/src/lib/api.test.ts] — Tests that 3 concurrent 401-triggering requests share ONE refresh call (not 3). Defends against future regressions of patch P1.

### Defer — logged to `deferred-work.md` "Deferred from: code review of story-4-1-user-authentication-and-token-management (2026-04-29)"

15 entries covering: refresh-token family revocation (RFC 6819 / OAuth 2.1), cross-tab silent-refresh stampede, StrictMode double-mount race (dev-only), cookie Path foot-gun, `is_https_request` URI-scheme fallback, cookie parsing hardening (multi-cookie / quoted-octet), email regex IDN + asymmetry, `last_used_at` update, sessions pruning job, `MISSING_REFRESH_TOKEN` vs `INVALID_REFRESH_TOKEN` distinction, `<LoginForm>` noValidate dead `minLength`, `AUTH_REDIRECT_EVENT` listener placement (Story 4.5 territory), `tower` duplicate dep cleanup, test seeder argon2 default drift coupled to P2, `apiFetch` retry stale-body for FormData/Stream callers, `AppError::Unauthorized` code-allowlist enforcement.

### Dismiss

- ~~snake_case wire (`access_token` / `refresh_token` / `access_expires_at`)~~ (Blind B9) — **OAuth 2.0 RFC 6749 standard** (mandates `access_token`, `refresh_token`, `expires_in` snake_case for the token response). Intentional break from project camelCase wire convention; auth endpoints follow the IETF standard. Frontend interface mirrors the same.
- ~~AC9 deviation: `request<T>` vs spec'd `apiFetch` (Auditor 🟡)~~ — dev-acknowledged in completion notes as cleaner (single code path); behaviourally identical.
- ~~`credentials: 'include'` on every API call broadens cookie surface~~ (Blind B1) — cookie `Path=/api/auth` scopes the cookie correctly; only auth endpoints receive it. Combined with patch P4's `SameSite=Strict`, no CSRF surface.
- ~~One-shot retry stale `options.body`~~ (Blind B2) — no current caller passes `FormData` / `ReadableStream` via `request<T>`; file uploads use a separate path. Logged in deferred-work.
- ~~`onUnauthenticated` fires on retry-401 even when refresh succeeded~~ (Blind B4) — cosmetic double-dispatch; `<AuthProvider>`'s state-flip is idempotent.
- ~~`isAuthEndpoint = url.startsWith('/auth/')` substring fragility~~ (Blind B5) — slash-anchored prefix; future `/authoring/*` route doesn't clash. Acceptable.
- ~~`authBridge` global mutable singleton — test pollution~~ (Blind B6) — patch P1's bridge cleanup at `registerAuthBridge(null)` clears `inflightRefresh` too; per-test cleanup pattern preserved.
- ~~`AUTH_REDIRECT_EVENT` window-event coupling~~ (Blind B7) — patch P7 closed the double-fire concern; HMR risk acceptable today.
- ~~`LoginRoute` redirect runs in `useEffect` (one-frame flash)~~ (Blind B8, Edge #16) — UX polish; `<Navigate>` render-time would be cleaner but not load-bearing.
- ~~`Authorization` sent to absolute URLs cross-origin~~ (Blind B14) — defense-in-depth; `API_BASE = '/api'` is same-origin today.
- ~~No `Content-Type` sniff on 401 responses~~ (Blind B15) — proxy edge case; the `request<T>` already short-circuits non-JSON responses with `HTTP_ERROR`.
- ~~`/wall/:id` test wall-class leak via try/finally~~ (Blind B16) — pre-existing pattern, not Story 4.1.
- ~~`state.from` post-login redirect-back not tested~~ (Blind B17) — `LoginRoute.tsx` correctly reads `location.state?.from ?? '/'` and passes it to `navigate(from, { replace: true })`; the `App.test.tsx` test asserts the default-`/` case because the test sets no `state.from`. The plumbing is correct in source.
- ~~Loose middleware leaves all 1.x-3.x endpoints anonymous~~ (Blind B18, Edge #18) — explicitly deferred to Stories 4.2-4.6 in the main 4.1 deferred-work block.
- ~~`AppError::Unauthorized(code)` propagates verbatim to GraphQL extensions~~ (Blind B19) — defense-in-depth, no current code path interpolates user input. Logged in deferred-work for hardening.
- ~~`access_expires_at` trusted from server~~ (Blind B20) — fine if proactive-refresh isn't introduced; server-side cap is the safety net.
- ~~`mockAuthState` global mutation in App.test.tsx~~ (Blind B21) — `beforeEach` resets the state; brittleness concern is future-proofing only.
- ~~StrictMode double-mount silent-refresh race~~ (Edge #7) — dev-only, doesn't manifest in prod stable timing. Logged in deferred-work.
- ~~Two-tab silent-refresh stampede~~ (Edge #8) — needs cookie-level coordination (BroadcastChannel) — defer.
- ~~Cookie parsing edge cases~~ (Edge #11/#13/#25) — HttpOnly cookie set BY US, not user-supplied; hardening logged in deferred-work.
- ~~Cookie `Path=/api/auth` foot-gun~~ (Edge #10) — latent; logged.
- ~~`is_https_request` no URI-scheme fallback~~ (Edge #12) — env-driven config in deferred-work.
- ~~Email regex IDN rejection + asymmetric~~ (Edge #14) — i18n later; logged.
- ~~`logout` partial-index dependency~~ (Edge #17) — works today, logged for future migration awareness.
- ~~`tower` duplicate dependency~~ (Edge #18) — cleanup, not a bug; logged.
- ~~`last_used_at` dead column~~ (Edge #19) — logged for sessions UI story.
- ~~Sessions table grows unbounded~~ (Edge #20) — pruning job logged.
- ~~`RefreshBody` MISSING vs INVALID distinction~~ (Edge #21) — observability polish; logged.
- ~~`<LoginForm>` `noValidate` + `minLength={8}` dead UI hint~~ (Edge #23) — UI polish; logged.
- ~~`AUTH_REDIRECT_EVENT` only on Layout — not on /login or /wall~~ (Edge #24) — Story 4.5 territory; logged.
- ~~Test seeder uses `Argon2::default()` directly~~ (Edge #22) — coupled to patch P2; refactor logged in deferred-work.
