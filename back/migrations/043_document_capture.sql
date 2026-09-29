-- capture/photograph-documents — a document a person sent to their
-- documents model, and the corrections kept as examples.
--
-- `document_captures`: one row per document read. The file is an
-- ordinary upload (`files`); only the person who sent it may confirm it
-- into an entry (the confirm takes the capture id, never a file id, so
-- nobody attaches someone else's upload). `entry_id` is set once the
-- document became an entry (confirmed, or created alone).
CREATE TABLE document_captures (
    id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id     UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    file_id     UUID NOT NULL REFERENCES files(id) ON DELETE CASCADE,
    mime_type   TEXT NOT NULL,
    summary     TEXT NOT NULL DEFAULT '',
    entry_id    UUID,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX document_captures_user_idx ON document_captures (user_id, created_at DESC);

-- `document_examples`: the last confirmed proposals of a person for one
-- database (document summary → final values), put back in the prompt
-- the next time that database is offered. Values are stored redacted
-- (protected cells never reach this table). No foreign key to `blocks`
-- on purpose (MEMORY "Semantic index lock order": an FK's hidden lock on
-- `blocks` already deadlocked cell saves); readers keep only examples of
-- databases they may still write.
CREATE TABLE document_examples (
    id            UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id       UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    collection_id UUID NOT NULL,
    summary       TEXT NOT NULL,
    title         TEXT NOT NULL,
    "values"      JSONB NOT NULL DEFAULT '{}'::jsonb,
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX document_examples_lookup_idx
    ON document_examples (user_id, collection_id, created_at DESC);
