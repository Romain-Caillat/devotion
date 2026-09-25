-- global-query/maintain-semantic-index — derived index of database
-- entry values by semantic tag (is-deadline, is-amount, ...), so a
-- query across every database reads one indexed table instead of
-- walking every collection's JSONB.
--
-- DERIVED DATA. `blocks` stays the only source of truth: this table
-- can be emptied and rebuilt from it at any time
-- (`devotion-server reindex`, or `POST /api/semantic-index/rebuild`,
-- see services/semantic_index_service.rs).
--
-- Why a trigger and not a service hook: the index must change in the
-- SAME transaction as the block write and must never diverge. Block
-- writes go through many paths (pool-level INSERTs, in-tx merges, the
-- trash cascade and restore CTEs, the Select option-rename bulk
-- UPDATE, move, duplicate, restore-from-backup, imports). A row
-- trigger on `blocks` is the one place none of them can skip. The
-- extraction rule lives in exactly one function
-- (`semantic_index_entry_rows`), used by the trigger AND the rebuild,
-- so a rebuild produces the same rows by construction.
--
-- What is indexed: one row per (entry, tagged property, value) for
-- every alive `page` whose parent is an alive `collection`, for each
-- schema property that carries at least one semantic tag. Values are
-- typed into one of three columns:
--   date               → value_date   (unparseable dates are skipped)
--   number             → value_number (NUMERIC, never float: finance)
--   text, select       → value_text
--   boolean            → value_text 'true' / 'false'
--   multi-select       → one row per item, value_text
-- NOT indexed:
--   formula / rollup   — computed per reader, never stored (MEMORY)
--   relation / file    — a filter on a hidden target would be an
--                        oracle for relations the reader cannot see
--   properties decorated zero-knowledge / encrypted-* — their plaintext
--                        must not be copied into a second table
--
-- No owner column: permissions change without any block write, so a
-- denormalized owner would diverge. Readers filter by the permission
-- graph at query time (by collection).
--
-- Concurrency. One lock order, everywhere:
--
--   collection row  ->  entry rows (id order)  ->  collection advisory
--   lock (shared for an entry write, exclusive for a collection-wide
--   recompute)  ->  the entry's index rows
--
-- 1. Only a transaction holding an entry's row lock writes that
--    entry's index rows (the rebuild holds it too, see
--    db/semantic_index.rs). So a writer never waits on index rows.
-- 2. An exclusive advisory holder never waits on a `blocks` row: a
--    collection-wide recompute locks every entry of the collection
--    BEFORE taking the exclusive lock. This is also why the table has
--    NO foreign key to `blocks`: an FK makes every index INSERT take
--    FOR KEY SHARE on the entry and the collection, a hidden row wait
--    that deadlocked against a cell save holding `FOR UPDATE` on its
--    entry. Hard deletes are cleaned by `semantic_index_on_block_delete`.
-- 3. Trashing a collection touches no index row itself: its cascade
--    updates every alive entry, and each entry's own trigger (under its
--    row lock) removes its rows. Deleting them from the collection
--    trigger locked index rows before the entry rows and deadlocked
--    against a cell save of an entry of the trashed collection.

CREATE TABLE semantic_index (
    -- No FK to blocks on purpose: see "Concurrency" above.
    block_id      UUID NOT NULL,
    collection_id UUID NOT NULL,
    property      TEXT NOT NULL,
    tag           TEXT NOT NULL,
    value_text    TEXT,
    value_number  NUMERIC,
    value_date    TIMESTAMPTZ
);

CREATE INDEX idx_semantic_index_block ON semantic_index (block_id);
CREATE INDEX idx_semantic_index_collection ON semantic_index (collection_id);
CREATE INDEX idx_semantic_index_tag_date ON semantic_index (tag, value_date)
    WHERE value_date IS NOT NULL;
CREATE INDEX idx_semantic_index_tag_number ON semantic_index (tag, value_number)
    WHERE value_number IS NOT NULL;
-- Text values go up to 10 000 characters, above the btree row limit:
-- index a prefix so a long text can never make a user's save fail.
-- Queries compare `left(value_text, 200)` to use it.
CREATE INDEX idx_semantic_index_tag_text ON semantic_index (tag, left(value_text, 200))
    WHERE value_text IS NOT NULL;

-- Advisory-lock namespace for semantic-index collection locks.
CREATE OR REPLACE FUNCTION semantic_index_lock_key(collection UUID)
RETURNS INT AS $$
    SELECT hashtext(collection::text);
$$ LANGUAGE sql IMMUTABLE;

-- A stored date string → timestamptz, or NULL when it does not parse.
-- Never raises: a malformed legacy value must not fail the user's save.
CREATE OR REPLACE FUNCTION semantic_index_parse_date(s TEXT)
RETURNS TIMESTAMPTZ AS $$
BEGIN
    IF s IS NULL OR s !~ '^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}(:\d{2}(\.\d+)?)?(Z|[+-]\d{2}:\d{2})$' THEN
        RETURN NULL;
    END IF;
    RETURN s::timestamptz;
EXCEPTION WHEN others THEN
    RETURN NULL;
END;
$$ LANGUAGE plpgsql STABLE;

-- The typed values one cell contributes. Never raises.
CREATE OR REPLACE FUNCTION semantic_index_cell_values(ptype TEXT, v JSONB)
RETURNS TABLE (value_text TEXT, value_number NUMERIC, value_date TIMESTAMPTZ) AS $$
DECLARE
    d TIMESTAMPTZ;
BEGIN
    IF v IS NULL OR jsonb_typeof(v) = 'null' THEN
        RETURN;
    END IF;
    IF ptype = 'number' THEN
        IF jsonb_typeof(v) = 'number' THEN
            RETURN QUERY SELECT NULL::TEXT, v::NUMERIC, NULL::TIMESTAMPTZ;
        END IF;
    ELSIF ptype = 'date' THEN
        IF jsonb_typeof(v) = 'string' THEN
            d := semantic_index_parse_date(v #>> '{}');
            IF d IS NOT NULL THEN
                RETURN QUERY SELECT NULL::TEXT, NULL::NUMERIC, d;
            END IF;
        END IF;
    ELSIF ptype = 'boolean' THEN
        IF jsonb_typeof(v) = 'boolean' THEN
            RETURN QUERY SELECT v #>> '{}', NULL::NUMERIC, NULL::TIMESTAMPTZ;
        END IF;
    ELSIF ptype = 'multi-select' THEN
        IF jsonb_typeof(v) = 'array' THEN
            RETURN QUERY
                SELECT x #>> '{}', NULL::NUMERIC, NULL::TIMESTAMPTZ
                  FROM jsonb_array_elements(v) AS x
                 WHERE jsonb_typeof(x) = 'string' AND x #>> '{}' <> '';
        END IF;
    ELSIF ptype IN ('text', 'select') THEN
        IF jsonb_typeof(v) = 'string' AND v #>> '{}' <> '' THEN
            RETURN QUERY SELECT v #>> '{}', NULL::NUMERIC, NULL::TIMESTAMPTZ;
        END IF;
    END IF;
END;
$$ LANGUAGE plpgsql STABLE;

-- THE extraction rule: the rows the entries `entry_ids` contribute,
-- read from their current state. Entries that do not qualify (trashed,
-- not under an alive collection, not a page) contribute nothing.
CREATE OR REPLACE FUNCTION semantic_index_entry_rows(entry_ids UUID[])
RETURNS TABLE (
    block_id UUID, collection_id UUID, property TEXT, tag TEXT,
    value_text TEXT, value_number NUMERIC, value_date TIMESTAMPTZ
) AS $$
    SELECT e.id, c.id, prop->>'name', t.tag, v.value_text, v.value_number, v.value_date
      FROM blocks e
      JOIN blocks c
        ON c.id = e.parent_id AND c.type = 'collection' AND c.alive
     CROSS JOIN LATERAL jsonb_array_elements(
            CASE WHEN jsonb_typeof(c.properties->'schema') = 'array'
                 THEN c.properties->'schema' ELSE '[]'::jsonb END) AS prop
     CROSS JOIN LATERAL (
            SELECT DISTINCT x AS tag
              FROM jsonb_array_elements_text(
                    CASE WHEN jsonb_typeof(prop->'semanticTags') = 'array'
                         THEN prop->'semanticTags' ELSE '[]'::jsonb END) AS x) AS t
     CROSS JOIN LATERAL semantic_index_cell_values(
            prop->>'type',
            CASE WHEN jsonb_typeof(e.properties->'values') = 'object'
                 THEN e.properties->'values'->(prop->>'name') END) AS v
     WHERE e.id = ANY(entry_ids)
       AND e.type = 'page'
       AND e.alive
       AND jsonb_typeof(prop) = 'object'
       AND prop->>'name' IS NOT NULL
       AND NOT (COALESCE(prop->'decorators', '[]'::jsonb)
                ?| ARRAY['zero-knowledge', 'encrypted-server', 'encrypted-rest']);
$$ LANGUAGE sql STABLE;

-- Recompute the rows of these entries. Caller holds the lock(s).
CREATE OR REPLACE FUNCTION semantic_index_refresh_entries(entry_ids UUID[])
RETURNS VOID AS $$
BEGIN
    DELETE FROM semantic_index WHERE block_id = ANY(entry_ids);
    INSERT INTO semantic_index
        (block_id, collection_id, property, tag, value_text, value_number, value_date)
    SELECT * FROM semantic_index_entry_rows(entry_ids);
END;
$$ LANGUAGE plpgsql;

-- Recompute every row of one collection. Called with the collection's
-- row lock held (the trigger fires on its UPDATE). Locks the entries
-- first, then the exclusive advisory lock: see "Concurrency" above.
CREATE OR REPLACE FUNCTION semantic_index_refresh_collection(collection UUID)
RETURNS VOID AS $$
BEGIN
    PERFORM 1 FROM blocks WHERE parent_id = collection AND type = 'page'
      ORDER BY id FOR NO KEY UPDATE;
    PERFORM pg_advisory_xact_lock(semantic_index_lock_key(collection));
    DELETE FROM semantic_index WHERE collection_id = collection;
    INSERT INTO semantic_index
        (block_id, collection_id, property, tag, value_text, value_number, value_date)
    SELECT * FROM semantic_index_entry_rows(
        ARRAY(SELECT id FROM blocks WHERE parent_id = collection AND type = 'page'));
END;
$$ LANGUAGE plpgsql;

-- The part of a collection schema the index depends on. Editing an
-- option colour, a formula or a footer total leaves it unchanged, so
-- it does not reindex every entry of the collection.
CREATE OR REPLACE FUNCTION semantic_index_schema_key(schema JSONB)
RETURNS JSONB AS $$
    SELECT COALESCE(jsonb_agg(jsonb_build_array(
               p->'name', p->'type', p->'semanticTags', p->'decorators')), '[]'::jsonb)
      FROM jsonb_array_elements(
            CASE WHEN jsonb_typeof(schema) = 'array' THEN schema ELSE '[]'::jsonb END) AS p
     WHERE jsonb_typeof(p) = 'object'
       AND jsonb_typeof(p->'semanticTags') = 'array'
       AND jsonb_array_length(p->'semanticTags') > 0;
$$ LANGUAGE sql IMMUTABLE;

CREATE OR REPLACE FUNCTION semantic_index_on_block_change()
RETURNS TRIGGER AS $$
BEGIN
    -- A collection whose indexed shape or liveness changed: all of its
    -- entries are recomputed. Except a plain trash (alive -> false):
    -- the trash cascade updates every alive entry right after, and
    -- each entry's own trigger removes its rows under its row lock.
    IF NEW.type = 'collection' OR (TG_OP = 'UPDATE' AND OLD.type = 'collection') THEN
        IF TG_OP = 'INSERT'
           OR OLD.type IS DISTINCT FROM NEW.type
           OR (NOT OLD.alive AND NEW.alive)
           OR (NEW.alive
               AND semantic_index_schema_key(OLD.properties->'schema')
                   IS DISTINCT FROM semantic_index_schema_key(NEW.properties->'schema')) THEN
            PERFORM semantic_index_refresh_collection(NEW.id);
        END IF;
    END IF;

    -- An entry (or a page that may have become / stopped being one).
    IF NEW.type = 'page' OR (TG_OP = 'UPDATE' AND OLD.type = 'page') THEN
        IF TG_OP = 'UPDATE' AND OLD.parent_id IS NOT NULL THEN
            PERFORM pg_advisory_xact_lock_shared(semantic_index_lock_key(OLD.parent_id));
        END IF;
        IF NEW.parent_id IS NOT NULL THEN
            PERFORM pg_advisory_xact_lock_shared(semantic_index_lock_key(NEW.parent_id));
        END IF;
        PERFORM semantic_index_refresh_entries(ARRAY[NEW.id]);
    END IF;
    RETURN NULL;
END;
$$ LANGUAGE plpgsql;

-- Only writes that can change the index fire the trigger: a page body
-- autosave (content, title) costs nothing.
CREATE TRIGGER blocks_semantic_index_insert
    AFTER INSERT ON blocks
    FOR EACH ROW
    WHEN (NEW.type IN ('page', 'collection'))
    EXECUTE FUNCTION semantic_index_on_block_change();

CREATE TRIGGER blocks_semantic_index_update
    AFTER UPDATE ON blocks
    FOR EACH ROW
    WHEN ((NEW.type IN ('page', 'collection') OR OLD.type IN ('page', 'collection'))
          AND (OLD.alive IS DISTINCT FROM NEW.alive
               OR OLD.type IS DISTINCT FROM NEW.type
               OR OLD.parent_id IS DISTINCT FROM NEW.parent_id
               OR OLD.properties->'values' IS DISTINCT FROM NEW.properties->'values'
               OR OLD.properties->'schema' IS DISTINCT FROM NEW.properties->'schema'))
    EXECUTE FUNCTION semantic_index_on_block_change();

-- Hard delete (empty the trash, restore from backup): the deleter
-- holds the entry's row, so it may drop the entry's rows.
CREATE OR REPLACE FUNCTION semantic_index_on_block_delete()
RETURNS TRIGGER AS $$
BEGIN
    DELETE FROM semantic_index WHERE block_id = OLD.id;
    RETURN NULL;
END;
$$ LANGUAGE plpgsql;

CREATE TRIGGER blocks_semantic_index_delete
    AFTER DELETE ON blocks
    FOR EACH ROW
    WHEN (OLD.type = 'page')
    EXECUTE FUNCTION semantic_index_on_block_delete();

-- Existing data.
SELECT semantic_index_refresh_collection(id) FROM blocks WHERE type = 'collection' AND alive;
