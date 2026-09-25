-- platform/import-existing-data — what an import already brought in,
-- so replaying the same export creates no duplicates.
--
-- One row per (importer, source item): a Notion page id, a file path in
-- the archive, a CSV row, or the hash of an attached file. Scoped by
-- user: another person importing the same export gets their own copy,
-- and never learns that someone else imported it first.
--
-- `target_id` is a block or a file (`target_kind`), so it carries no
-- foreign key: the import checks the target still exists (and is still
-- writable by the importer) before trusting a row, and re-points the
-- row when it has to create the item again.

CREATE TABLE import_sources (
    user_id      UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    source_key   TEXT NOT NULL,
    target_kind  TEXT NOT NULL,
    target_id    UUID NOT NULL,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (user_id, source_key)
);
