-- access/register-devices — registered devices.
--
-- Two kinds (`device_level`, a TEXT wire string like `relation`):
--   - 'trusted'    — a personal device paired by QR / link. Pairing
--                    mints an ordinary user session tagged with the
--                    device (`sessions.device_id`); the device acts as
--                    its owner. Revoking it revokes those sessions.
--   - 'restricted' — a permanent display (wall, kitchen tablet). It
--                    holds a permanent device token (`token_hash`) and
--                    sees only its allowlist, intersected with what its
--                    owner may see (access/enforce-device-scope).
--
-- Tokens and pairing codes are stored as HMAC-SHA256 hashes, never raw
-- (same posture as sessions and share tokens).
--
-- `allowed_databases` / `allowed_dashboards` hold block ids with no
-- foreign key, like `permissions.object_id`: a deleted block simply
-- stops matching. `allowed_actions` lists the write actions granted on
-- top of reading ('create_entry', 'update_entry'); empty = read-only.
CREATE TABLE devices (
  id                 UUID PRIMARY KEY DEFAULT gen_random_uuid(),
  owner_id           UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  name               TEXT NOT NULL,
  device_level       TEXT NOT NULL,
  allowed_databases  UUID[] NOT NULL DEFAULT '{}',
  allowed_dashboards UUID[] NOT NULL DEFAULT '{}',
  allowed_actions    TEXT[] NOT NULL DEFAULT '{}',
  token_hash         TEXT UNIQUE,
  pairing_code_hash  TEXT UNIQUE,
  pairing_expires_at TIMESTAMPTZ,
  paired_at          TIMESTAMPTZ,
  last_seen_at       TIMESTAMPTZ,
  revoked_at         TIMESTAMPTZ,
  created_at         TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX devices_owner_idx ON devices (owner_id) WHERE revoked_at IS NULL;

-- A trusted device's sessions carry its id so a revoke can end them,
-- and so refresh rotation keeps the link.
ALTER TABLE sessions ADD COLUMN device_id UUID REFERENCES devices(id) ON DELETE SET NULL;

CREATE INDEX sessions_device_idx ON sessions (device_id) WHERE device_id IS NOT NULL;
