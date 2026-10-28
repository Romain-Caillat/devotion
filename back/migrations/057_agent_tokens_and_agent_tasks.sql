-- intelligence/open-to-external-agents — an MCP client (Claude Code, a
-- script) reads and writes in a person's space through `/api/mcp`.
--
-- 1. `agent_tokens`: the agent's credential. Its own token space, like
--    app passwords: an agent token opens `/api/mcp` and nothing else, a
--    session token or an app password never opens `/api/mcp`. Minted by
--    the server (32 random bytes behind the `dva_` prefix), shown once,
--    stored only as its HMAC-SHA256 (`DEVOTION_TOKEN_HMAC_KEY`). Every
--    token expires: an agent left configured somewhere loses its access
--    on its own.
CREATE TABLE agent_tokens (
  id            UUID PRIMARY KEY DEFAULT gen_random_uuid(),
  user_id       UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  name          TEXT NOT NULL,
  token_hash    TEXT NOT NULL UNIQUE,
  expires_at    TIMESTAMPTZ NOT NULL,
  created_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
  last_used_at  TIMESTAMPTZ,
  revoked_at    TIMESTAMPTZ
);

CREATE INDEX idx_agent_tokens_user ON agent_tokens (user_id) WHERE revoked_at IS NULL;

-- 2. Who drives a task. `model`: Devotion's own loop (`assistant::runner`)
--    calls the household's model. `agent`: an external agent sends each
--    call over MCP; no loop runs on the server, so such a task is never
--    resumed by "Retry" nor interrupted by a restart while it is open.
--    Everything else is shared: the risk rule, the review and approval
--    screens, the change log and "Undo everything".
ALTER TABLE assistant_tasks ADD COLUMN driver TEXT NOT NULL DEFAULT 'model';
