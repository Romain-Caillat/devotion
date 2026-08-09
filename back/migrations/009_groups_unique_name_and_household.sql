-- Story 4.3 — Permission Sharing — Grant & Cascade Revocation.
--
-- Add a UNIQUE constraint on `groups.name` so the lazy-create
-- household primitive `permission_service::get_or_create_household_group`
-- can safely race-converge through `ON CONFLICT (name) DO NOTHING`.
-- The canonical household name is `foyer` but the table stays
-- generic so future stories can introduce more named groups
-- (e.g. `colocation`, `team`) without a schema change.
--
-- No SEED INSERT — the row is created lazily on the first user
-- click that needs it, so a fresh deployment without any sharing
-- still has zero rows in `groups`.

ALTER TABLE groups ADD CONSTRAINT groups_name_unique UNIQUE (name);
