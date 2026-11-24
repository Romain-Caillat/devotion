-- intelligence/show-agent-activity — what an agent read and what of its
-- work was taken back, for the Activity panel.
--
-- 1. `agent_reads`: one row per read call of an agent (`/api/mcp`): the
--    tool and the blocks whose content went out, never the content.
--    Kept 90 days (pruned by `agent_activity_service`).
CREATE TABLE agent_reads (
  id          BIGSERIAL PRIMARY KEY,
  token_id    UUID NOT NULL REFERENCES agent_tokens(id) ON DELETE CASCADE,
  user_id     UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  tool        TEXT NOT NULL,
  block_ids   UUID[] NOT NULL,
  created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX idx_agent_reads_token ON agent_reads (token_id, created_at DESC);

-- 2. A change undone on its own, from the panel. "Undo everything"
--    skips it; the panel shows it struck through.
ALTER TABLE assistant_task_changes ADD COLUMN undone_at TIMESTAMPTZ;
