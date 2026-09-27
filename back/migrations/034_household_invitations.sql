-- access/manage-household — adding people to the household.
--
-- A member's display name. Accounts created before this (the owner
-- from the first-run setup) have none.
ALTER TABLE users ADD COLUMN name TEXT;

-- One row per person the administrator adds, for the whole way in:
--
--   'invited'      — the admin added (name, email); an invitation code
--                    (single use, `code_expires_at`) is shared with the
--                    person, as a link.
--   'requested'    — the person opened it on their own device and
--                    registered a passkey there: the code is spent, the
--                    verified public credential waits in `passkey`, and
--                    the device polls with `secret_hash` while showing
--                    `match_number` (until `request_expires_at`).
--   'approved'     — the admin typed the number and confirmed with a
--                    passkey step-up: the account (`user_id`) and its
--                    passkey now exist; the joining device may collect a
--                    session until `collect_expires_at`.
--   'collected'    — the joining device picked its session up (once).
--   'denied' / 'wrong_number' / 'revoked' — closed.
--
-- `user_id` is chosen when the invitation is created: it is the user
-- handle inside the passkey the person registers, and discoverable
-- sign-in finds the account by it, so the account is created with this
-- very id. No FK: the account does not exist before approval, and a
-- removed member's row is deleted.
--
-- Secrets (code, poll secret) are stored as HMACs, like every token.
-- `passkey` holds only the public credential (webauthn-rs `Passkey`).
CREATE TABLE household_invitations (
  id                 UUID PRIMARY KEY DEFAULT gen_random_uuid(),
  user_id            UUID NOT NULL UNIQUE,
  name               TEXT NOT NULL,
  email              TEXT NOT NULL,
  invited_by         UUID REFERENCES users(id) ON DELETE SET NULL,
  status             TEXT NOT NULL DEFAULT 'invited',
  code_hash          TEXT NOT NULL UNIQUE,
  code_expires_at    TIMESTAMPTZ NOT NULL,
  passkey            JSONB,
  description        TEXT,
  secret_hash        TEXT UNIQUE,
  match_number       SMALLINT,
  number_misses      SMALLINT NOT NULL DEFAULT 0,
  requested_at       TIMESTAMPTZ,
  request_expires_at TIMESTAMPTZ,
  decided_at         TIMESTAMPTZ,
  collect_expires_at TIMESTAMPTZ,
  created_at         TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- One open invitation per email (any case).
CREATE UNIQUE INDEX household_invitations_open_email_idx
  ON household_invitations (LOWER(email)) WHERE status IN ('invited', 'requested');
