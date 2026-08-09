-- Story 4.4 — Guest Access via Shared Links.
--
-- One row per minted guest-sharing link. The raw token is NEVER stored
-- — only its HMAC-SHA256 hash (same `DEVOTION_TOKEN_HMAC_KEY` +
-- `hmac_token` helper as Story 4.1's session tokens) so a DB dump
-- cannot reconstruct a live link (NFR11 — cryptographically secure,
-- no enumeration possible).
--
-- `scoped_blocks` is the explicit read-scope: a guest can read any
-- block in this array OR a descendant of one (`can_guest_access` walks
-- the same parents map as `can_access`). Defaults at mint time to
-- `[object_id]` for the v1 "share this whole block" flow.
--
-- `relation` is always 'viewer' in v1 (read-only, FR38). The column
-- carries the value so a future commenter/editor-link doesn't need a
-- migration.
--
-- `object_id` / `created_by` are intentionally NOT foreign keys —
-- mirror of the `permissions` table decision (the architecture allows
-- future `object_type='view'` scopes). `block_service::permanent_delete_block`
-- issues an explicit `DELETE FROM share_tokens WHERE object_id = $1 OR
-- $1 = ANY(scoped_blocks)` so a hard-deleted block leaves no dangling
-- live link.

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

-- Hot path: guest-token validation looks up the active row by hash.
-- Partial index on the live set (non-revoked) keeps it tight.
CREATE INDEX idx_share_tokens_active_hash ON share_tokens (token_hash) WHERE revoked_at IS NULL;

-- The `<ShareDialog>` "active links" list + the permanent-delete
-- cleanup both filter by `object_id`.
CREATE INDEX idx_share_tokens_object ON share_tokens (object_id);
