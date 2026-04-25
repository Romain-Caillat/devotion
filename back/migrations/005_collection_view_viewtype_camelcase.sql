-- Story 2.5 — Rename legacy `view_type` (snake_case) to `viewType`
-- (camelCase) on every existing `collection-view` block.
--
-- Background: Story 2.1's `BlockType::CollectionView::default_properties()`
-- emitted `{"view_type": "table"}` while Story 2.4's `ViewConfig`
-- serialization writes `{"viewType": ...}`. Story 2.5 aligns them on
-- camelCase. This migration walks every existing row that still carries
-- the legacy key and rewrites it in place. Idempotent: re-running after
-- the migration completes is a no-op (the NOT properties ? 'viewType'
-- guard prevents double-writes).

-- Two passes so a partial-write row that ended up with BOTH keys
-- (legacy snake_case + new camelCase) gets the dead `view_type` key
-- dropped without overwriting the camelCase value:
--
-- Pass 1 — rows with snake_case ONLY: rename in place.
UPDATE blocks
SET properties = (properties - 'view_type')
               || jsonb_build_object('viewType', properties -> 'view_type')
WHERE type = 'collection-view'
  AND properties ? 'view_type'
  AND NOT properties ? 'viewType';

-- Pass 2 — rows that already have camelCase but still carry the legacy
-- key: drop the dead key. The camelCase value is authoritative.
UPDATE blocks
SET properties = properties - 'view_type'
WHERE type = 'collection-view'
  AND properties ? 'view_type'
  AND properties ? 'viewType';
