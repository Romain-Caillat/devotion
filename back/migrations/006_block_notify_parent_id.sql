-- Story 2.9 — extend the `block_changes` NOTIFY payload with `parentId`
-- and `collectionId` so subscribers can filter at the source instead of
-- refetching every open view on every page write across every database
-- (the N×M fan-out called out in deferred-work.md from Story 2.4).
--
-- Trigger statement (`blocks_notify_change`) is unchanged — only the
-- function body is replaced. CREATE OR REPLACE FUNCTION updates the
-- function pointer atomically, so a write happening at the migration
-- boundary either sees the old payload or the new one, never a torn
-- write.
--
-- collectionId resolution (single subquery, same `blocks` table):
--   block_type = 'collection'         → id itself
--   block_type = 'collection-view'    → parent_id  (its parent IS the collection)
--   block_type = 'page' AND parent is an alive collection → parent_id
--   anything else                     → NULL
-- Wrapped in COALESCE so a NULL parent yields NULL collectionId, not a
-- SQL error. One row-level cache hit per write — negligible at our
-- write rate (the (id, type, alive) tuple is covered by the PK + the
-- existing idx on parent_id; the lookup hits ≤2 index pages).

CREATE OR REPLACE FUNCTION notify_block_change()
RETURNS TRIGGER AS $$
DECLARE
  payload JSONB;
  resolved_collection_id UUID;
  row_id UUID;
  row_type TEXT;
  row_parent UUID;
BEGIN
  IF TG_OP = 'DELETE' THEN
    row_id := OLD.id;
    row_type := OLD.type;
    row_parent := OLD.parent_id;
  ELSE
    row_id := NEW.id;
    row_type := NEW.type;
    row_parent := NEW.parent_id;
  END IF;

  -- Resolve the enclosing collection.
  IF row_type = 'collection' THEN
    resolved_collection_id := row_id;
  ELSIF row_parent IS NOT NULL THEN
    SELECT id
      INTO resolved_collection_id
      FROM blocks
     WHERE id = row_parent
       AND type = 'collection'
       AND alive = true;
    -- resolved_collection_id stays NULL if the parent isn't a collection
    -- (regular page tree, top-level page, etc.).
  END IF;

  IF TG_OP = 'DELETE' THEN
    payload := jsonb_build_object(
      'id', OLD.id,
      'eventType', 'DELETE',
      'blockType', OLD.type,
      'parentId', OLD.parent_id,
      'collectionId', resolved_collection_id
    );
  ELSE
    payload := jsonb_build_object(
      'id', NEW.id,
      'eventType', TG_OP,
      'blockType', NEW.type,
      'parentId', NEW.parent_id,
      'collectionId', resolved_collection_id
    );
  END IF;
  PERFORM pg_notify('block_changes', payload::text);
  RETURN COALESCE(NEW, OLD);
END;
$$ LANGUAGE plpgsql;

-- The CREATE TRIGGER from migration 003 still binds to this function;
-- no DROP / re-CREATE needed.
