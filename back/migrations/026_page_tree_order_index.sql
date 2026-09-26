-- platform/adapt-mobile-layout — the sidebar tree is paged in the
-- order (roots first, sort_order, id); this index serves each page as
-- an index range scan instead of sorting every page of the install.
CREATE INDEX IF NOT EXISTS idx_blocks_page_tree_order
    ON blocks ((parent_id IS NOT NULL), sort_order, id)
    WHERE type IN ('page', 'collection', 'dashboard') AND alive = true;
