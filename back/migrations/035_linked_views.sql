-- databases/embed-linked-views — a `linked-view` block shows, inside a
-- host page, one view of a database living elsewhere. The block type
-- needs no DDL (no CHECK on `blocks.type`); this index serves the two
-- lookups by source: the sweep that removes a purged database's linked
-- views, and the duplicate of a page.
CREATE INDEX IF NOT EXISTS idx_blocks_linked_view_source
  ON blocks ((properties->>'sourceCollectionId'))
  WHERE type = 'linked-view';
