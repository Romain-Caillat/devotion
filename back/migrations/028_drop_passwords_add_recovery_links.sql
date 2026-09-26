-- access/sign-in-without-password (stage 2) — no more sign-in passwords.
--
-- Passkeys and new-device approval are the only ways in. The column is
-- dropped, not merely left unused: a stored password hash that nothing
-- reads is still something a database dump leaks. CalDAV app passwords
-- (`app_passwords`) are a different table and stay.
--
-- An account that only had a password gets back in with a recovery link
-- (below), minted on the server with `devotion-server recover <email>`.
ALTER TABLE users DROP COLUMN password_hash;

-- Last-resort recovery links. The server operator mints one from the
-- command line; opening it lets that browser register a new passkey for
-- the account, which also signs it in as a trusted device.
--
-- - `token_hash` is the HMAC of the link's secret (like every token):
--   a dump never yields a usable link.
-- - Single use: `used_at` is set in the same transaction that stores the
--   new passkey, under a conditional UPDATE, so two tabs cannot both
--   redeem one link.
-- - Short-lived: `expires_at` (15 minutes after minting).
-- - Minting a new link for an account voids its unused earlier ones.
CREATE TABLE recovery_links (
  id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
  user_id     UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  token_hash  TEXT NOT NULL UNIQUE,
  created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
  expires_at  TIMESTAMPTZ NOT NULL,
  used_at     TIMESTAMPTZ
);

CREATE INDEX recovery_links_user_idx ON recovery_links (user_id);
