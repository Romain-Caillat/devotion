-- access/sign-in-without-password (stage 1) — passkeys and new-device
-- approval.
--
-- An account created by the first-run setup has a passkey and no
-- password: `password_hash` becomes optional. Password sign-in keeps
-- working for accounts that have one (stage 2 removes it).
ALTER TABLE users ALTER COLUMN password_hash DROP NOT NULL;

-- A user's passkeys (Face ID / Touch ID / a YubiKey with its PIN).
-- `passkey` is the serialised public credential (webauthn-rs
-- `Passkey`): a public key and its metadata, nothing secret. The
-- credential id is unique across ALL accounts: one authenticator
-- credential never signs two people in.
-- `sign_count` is the authenticator's signature counter as last seen;
-- a counter that goes backwards means a cloned key and is refused.
CREATE TABLE passkeys (
  id            UUID PRIMARY KEY DEFAULT gen_random_uuid(),
  user_id       UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  credential_id TEXT NOT NULL UNIQUE,
  passkey       JSONB NOT NULL,
  name          TEXT NOT NULL,
  sign_count    BIGINT NOT NULL DEFAULT 0,
  created_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
  last_used_at  TIMESTAMPTZ
);

CREATE INDEX passkeys_user_idx ON passkeys (user_id);

-- A new device asking to be let in. It names an account (by email) and
-- gets back a secret to poll with (stored as an HMAC, like every token)
-- and a two-digit number it shows on screen. A signed-in trusted device
-- of that account sees the same number, approves with a fresh passkey
-- assertion and picks trusted or restricted.
--
-- `user_id` is NULL when the email matched no account: the request is
-- answered exactly like a real one and can never be approved.
--
-- `status` (a TEXT wire string, like `device_level`):
--   'pending'   — waiting for a decision (until `expires_at`)
--   'approved'  — decided; the kind and allowlist below are what the
--                 new device gets when it next polls
--   'denied'    — refused; the device gets nothing
--   'collected' — the device picked up its credential (single use)
--
-- No credential is minted at approval time: it is created when the
-- device collects it, in the same transaction that closes the request.
CREATE TABLE device_requests (
  id                 UUID PRIMARY KEY DEFAULT gen_random_uuid(),
  secret_hash        TEXT NOT NULL UNIQUE,
  user_id            UUID REFERENCES users(id) ON DELETE CASCADE,
  match_number       SMALLINT NOT NULL,
  description        TEXT NOT NULL,
  status             TEXT NOT NULL DEFAULT 'pending',
  device_level       TEXT,
  device_name        TEXT,
  allowed_databases  UUID[] NOT NULL DEFAULT '{}',
  allowed_dashboards UUID[] NOT NULL DEFAULT '{}',
  allowed_actions    TEXT[] NOT NULL DEFAULT '{}',
  decided_at         TIMESTAMPTZ,
  device_id          UUID REFERENCES devices(id) ON DELETE SET NULL,
  created_at         TIMESTAMPTZ NOT NULL DEFAULT now(),
  expires_at         TIMESTAMPTZ NOT NULL
);

CREATE INDEX device_requests_pending_idx
  ON device_requests (user_id, expires_at) WHERE status = 'pending';
