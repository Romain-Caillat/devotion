-- editor/restore-page-history — successive states of a page (or a
-- database entry), one row per editing session rather than per save.
--
-- `properties` holds only the restorable part of the page (title,
-- content, entry values), never the whole JSONB row: favouriting a page
-- or changing its width is not an edit worth a version.
--
-- `block_id` cascades: a page deleted for good takes its history with
-- it. `authors` lists everyone whose saves went into the version, in
-- order; empty for the state kept from before history was recorded.
-- No foreign key, like `blocks.created_by`: an author may be a device
-- or a since-removed user, and the history must survive either.

CREATE TABLE block_revisions (
    id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    block_id    UUID NOT NULL REFERENCES blocks(id) ON DELETE CASCADE,
    authors     UUID[] NOT NULL DEFAULT '{}',
    properties  JSONB NOT NULL,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- Serves the history list, the newest-revision lookup on every save,
-- and the retention purge (which compares each revision to its successor).
CREATE INDEX idx_block_revisions_block ON block_revisions (block_id, created_at DESC, id DESC);
