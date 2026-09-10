-- databases/nest-in-pages — cascade to trash.
--
-- A page (or any block) can now carry a nested database (or sub-page)
-- as a descendant. Trashing a block must sweep its living descendants
-- along with it, and restoring it must bring back only the descendants
-- that were swept in BY THAT SAME trash action — not ones that were
-- independently trashed before or after.
--
-- `cascade_root_id` records that: it is set ONLY on a block that became
-- trashed as a side effect of trashing one of its ancestors, and it
-- points at the id of the block that was directly targeted (the "root"
-- of that trash action). The directly-trashed block itself keeps
-- `cascade_root_id = NULL` — it is not a cascade victim of anything.
--
-- No FK: the root block can itself later be hard-deleted
-- (`permanent_delete_block`) while cascade-trashed descendants still
-- reference its id historically; a dangling id is harmless here since
-- the column is only ever compared against `blocks.id`, never joined
-- for referential integrity.
ALTER TABLE blocks ADD COLUMN cascade_root_id UUID;

CREATE INDEX idx_blocks_cascade_root_id ON blocks (cascade_root_id) WHERE cascade_root_id IS NOT NULL;
