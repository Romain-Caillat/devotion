-- editor/anchor-live-editing-server-side — the shared (Yjs) document of
-- each page body, kept by the server.
--
-- A page's live document is the list of its Yjs updates, in `seq`
-- order; merging them all rebuilds it. The server appends one row per
-- save window and, past a few dozen rows, replaces them with a single
-- merged row. `blocks.properties.content` is derived from this document
-- in the same transaction as each append, so the two never disagree.
--
-- No row for a page means it was never opened for live editing: the
-- first open converts its stored body into the first row.
--
-- Rows are only ever written by a transaction that already holds the
-- page's row lock (`SELECT ... FOR UPDATE`), so the foreign key's
-- key-share lock is on a row the writer owns and cannot deadlock.

CREATE TABLE page_live_doc_updates (
    seq         BIGSERIAL PRIMARY KEY,
    page_id     UUID NOT NULL REFERENCES blocks(id) ON DELETE CASCADE,
    data        BYTEA NOT NULL,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX idx_page_live_doc_updates_page ON page_live_doc_updates (page_id, seq);
