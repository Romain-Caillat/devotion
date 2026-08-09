-- Story 4.2 — Permission Graph & Inheritance.
--
-- The Zanzibar-style permission tuple table backing the in-memory
-- `PermissionGraph` (architecture.md § "Permission System"). The graph
-- is the canonical resolver at runtime; this table is the durable
-- source-of-truth that the graph rebuilds from on boot.
--
-- The `relation` and `subject_type` columns are TEXT (not Postgres
-- ENUMs) so future stories can add new role names (e.g. a "guest"
-- relation) without a schema migration. Validation lives in the Rust
-- `Relation` / `PermissionSubjectType` enums; rows with unrecognised
-- values are skipped-with-warn at graph build time (defence in depth).
--
-- `permissions.object_id` is intentionally NOT a foreign key on
-- `blocks.id`. Reasoning: the architecture allows future
-- `object_type='view'` (per-view ACL) without altering the FK; the
-- service layer issues an explicit `DELETE FROM permissions WHERE
-- object_id = $1` from `permanent_delete_block` to drop orphaned
-- tuples (Story 4.2 Task 7.3).

CREATE TABLE permissions (
  id            UUID PRIMARY KEY DEFAULT gen_random_uuid(),
  object_type   TEXT NOT NULL,
  object_id     UUID NOT NULL,
  relation      TEXT NOT NULL,
  subject_type  TEXT NOT NULL,
  subject_id    UUID NOT NULL,
  granted_by    UUID,
  created_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
  UNIQUE (object_id, relation, subject_type, subject_id)
);

-- Hot path: `can_access` walks the parent chain and checks tuples by
-- `object_id` at each step. The `permissions_object_id_idx` is the
-- backing index for that lookup.
CREATE INDEX permissions_object_id_idx ON permissions(object_id);

-- Story 4.3's "what does this user have access to?" surface uses the
-- composite (subject_type, subject_id) for an indexed lookup.
CREATE INDEX permissions_subject_idx ON permissions(subject_type, subject_id);

-- Story 4.3's cascade revocation walks `granted_by` recursively.
-- Partial index on the populated rows only.
CREATE INDEX permissions_granted_by_idx ON permissions(granted_by) WHERE granted_by IS NOT NULL;

CREATE TABLE groups (
  id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
  name        TEXT NOT NULL,
  created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE group_members (
  group_id    UUID NOT NULL REFERENCES groups(id) ON DELETE CASCADE,
  user_id     UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  added_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
  PRIMARY KEY (group_id, user_id)
);

CREATE INDEX group_members_user_idx ON group_members(user_id);
