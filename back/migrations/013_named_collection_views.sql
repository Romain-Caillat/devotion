-- databases/manage-named-views — a view is no longer "the one view of
-- this presentation" but a named, ordered, freely-created block.
--
-- Before: at most one `collection-view` per (collection, viewType),
-- lazily created the first time a presentation tab was clicked, and the
-- collection remembered the open tab as `activeViewType`.
--
-- After: every view carries a `name` and a distinct `sort_order`
-- (the tab order), and the collection remembers the open view by id
-- (`activeViewId`). Filters, sorts and group-by stay exactly where they
-- were: nothing about a view's configuration is rewritten here.

-- Pass 1 — name every view after its presentation and give the views
-- of each collection distinct positions, in the order the fixed tabs
-- used to show them (Table, Kanban, Calendar, Gallery, Timeline).
-- Trashed views are included so a later restore brings back a named
-- view. A view that already has a name keeps it (re-run safe).
WITH ranked AS (
    SELECT id,
           row_number() OVER (
               PARTITION BY parent_id
               ORDER BY CASE properties->>'viewType'
                            WHEN 'table' THEN 0
                            WHEN 'kanban' THEN 1
                            WHEN 'calendar' THEN 2
                            WHEN 'gallery' THEN 3
                            WHEN 'timeline' THEN 4
                            ELSE 5
                        END,
                        created_at, id
           ) - 1 AS pos
    FROM blocks
    WHERE type = 'collection-view'
)
UPDATE blocks b
SET sort_order = ranked.pos,
    properties = CASE
        WHEN b.properties ? 'name' THEN b.properties
        ELSE b.properties || jsonb_build_object(
            'name',
            CASE b.properties->>'viewType'
                WHEN 'kanban' THEN 'Kanban'
                WHEN 'calendar' THEN 'Calendar'
                WHEN 'gallery' THEN 'Gallery'
                WHEN 'timeline' THEN 'Timeline'
                ELSE 'Table'
            END
        )
    END
FROM ranked
WHERE b.id = ranked.id;

-- Pass 2 — the open tab: `activeViewType` becomes the id of the first
-- alive view of that presentation. When no such view exists (the tab
-- was remembered but its view was never created) the key is simply
-- dropped and the database opens on its first view.
UPDATE blocks c
SET properties = (c.properties - 'activeViewType') || COALESCE(
        (
            SELECT jsonb_build_object('activeViewId', v.id::text)
            FROM blocks v
            WHERE v.parent_id = c.id
              AND v.type = 'collection-view'
              AND v.alive = true
              AND v.properties->>'viewType' = c.properties->>'activeViewType'
            ORDER BY v.sort_order, v.created_at
            LIMIT 1
        ),
        '{}'::jsonb
    )
WHERE c.type = 'collection'
  AND c.properties ? 'activeViewType';
