-- Story 4.1 — User authentication & token management.
--
-- `users` is the canonical identity table for the User variant of
-- CallerIdentity (architecture.md § "Authentication & Device Security").
-- `sessions` stores HMAC-hashed access + refresh tokens so a DB dump
-- (or a read-only SQL injection) never yields usable raw tokens. The
-- HMAC key (DEVOTION_TOKEN_HMAC_KEY) is a separate secret from the
-- DB so a single compromise vector cannot open both.
--
-- Single-use refresh-token rotation defends against refresh-token
-- theft (legit user's next refresh fails when an attacker has used the
-- stolen token once). The rotation is atomic via transaction at the
-- service layer.

CREATE TABLE users (
  id            UUID PRIMARY KEY DEFAULT gen_random_uuid(),
  email         TEXT NOT NULL UNIQUE,
  password_hash TEXT NOT NULL,
  created_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
  updated_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- Case-insensitive lookup via expression index. The literal column
-- still has UNIQUE so two distinct stored cases are forbidden, but the
-- LOGIN flow does `WHERE LOWER(email) = LOWER($1)` so users can type
-- `Lina@Example.com` and match a stored `lina@example.com`.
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

-- Partial indexes restrict the search to the active set (revoked
-- sessions stay around for audit but should not slow lookups).
CREATE INDEX sessions_refresh_hash_idx
  ON sessions(refresh_token_hash) WHERE revoked_at IS NULL;
CREATE INDEX sessions_access_hash_idx
  ON sessions(access_token_hash)  WHERE revoked_at IS NULL;
