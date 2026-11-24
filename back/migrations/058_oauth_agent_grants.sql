-- intelligence/connect-claude-everywhere — an MCP client such as a
-- claude.ai connector gets its agent token through OAuth 2.1
-- (authorization code + PKCE) instead of a token pasted by hand, so the
-- same connector works from every device the person uses Claude on.
--
-- 1. `oauth_clients`: registered by the client itself (RFC 7591 dynamic
--    registration). Public clients only: no secret, PKCE is the proof.
CREATE TABLE oauth_clients (
  id             TEXT PRIMARY KEY,
  name           TEXT NOT NULL,
  redirect_uris  TEXT[] NOT NULL,
  created_at     TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- 2. `oauth_codes`: the one-time code handed to the client's redirect
--    after the person consents. Stored as its HMAC, lives 5 minutes.
CREATE TABLE oauth_codes (
  code_hash       TEXT PRIMARY KEY,
  client_id       TEXT NOT NULL REFERENCES oauth_clients(id) ON DELETE CASCADE,
  user_id         UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  redirect_uri    TEXT NOT NULL,
  code_challenge  TEXT NOT NULL,
  expires_at      TIMESTAMPTZ NOT NULL,
  used_at         TIMESTAMPTZ
);

-- 3. A consent IS an agent token: one row per grant, listed and revoked
--    in Settings › Agents like any other. Refreshing rotates both hashes
--    on the same row, so the tasks an agent drives stay its own across
--    renewals. `expires_at` is the short-lived access token's;
--    `refresh_expires_at` slides with use and is when the grant dies if
--    left unused.
ALTER TABLE agent_tokens
  ADD COLUMN oauth_client_id    TEXT REFERENCES oauth_clients(id) ON DELETE CASCADE,
  ADD COLUMN refresh_hash       TEXT UNIQUE,
  ADD COLUMN refresh_expires_at TIMESTAMPTZ;
