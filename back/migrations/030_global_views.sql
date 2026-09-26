-- global-query/save-global-views — saved cross-database queries are
-- blocks of type 'global-view' and appear in the sidebar tree and the
-- trash next to pages, databases and dashboards. The sidebar tree index
-- (026) is partial on the list of navigable kinds; widening the tree
-- query without widening the index predicate would stop the planner
-- from using it. Recreate it with the new list.
DROP INDEX IF EXISTS idx_blocks_page_tree_order;
CREATE INDEX IF NOT EXISTS idx_blocks_page_tree_order
    ON blocks ((parent_id IS NOT NULL), sort_order, id)
    WHERE type IN ('page', 'collection', 'dashboard', 'global-view') AND alive = true;
