-- calendar-server/serve-caldav — per-application passwords.
--
-- Calendar apps (iOS/macOS Calendar, DAVx5, Thunderbird) speak HTTP
-- Basic, not the SPA's short-lived Bearer tokens. Each app gets its own
-- password, minted by the server (32 random bytes), shown once, and
-- revocable on its own without touching the account password.
--
-- Like session and share tokens, only the HMAC-SHA256 of the password
-- is stored (`DEVOTION_TOKEN_HMAC_KEY`): a database dump never yields a
-- usable credential. The password is random, so a keyed hash is enough
-- (no argon2 needed, and the lookup stays an index hit).

CREATE TABLE app_passwords (
  id            UUID PRIMARY KEY DEFAULT gen_random_uuid(),
  user_id       UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  name          TEXT NOT NULL,
  token_hash    TEXT NOT NULL UNIQUE,
  created_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
  last_used_at  TIMESTAMPTZ,
  revoked_at    TIMESTAMPTZ
);

CREATE INDEX idx_app_passwords_user ON app_passwords (user_id) WHERE revoked_at IS NULL;
