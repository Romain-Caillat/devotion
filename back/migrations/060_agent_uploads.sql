-- intelligence/attach-files-from-agents — a file an agent has at hand (a
-- picture it drew, a PDF) reaches Devotion through a one-time address:
-- a model cannot write megabytes into a tool call, but its shell can
-- send them. `request_upload` makes the row, `PUT /api/mcp/uploads/{token}`
-- fills it once, `add_files` / `add_images` place the file by `id`.
--
-- The agent names this row, never a raw `files.id`: an id picked from
-- elsewhere would let it attach, then read, someone else's upload.
-- Only the HMAC of the address's token is stored.
CREATE TABLE agent_uploads (
  id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
  token_hash      TEXT NOT NULL UNIQUE,
  user_id         UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  agent_token_id  UUID NOT NULL REFERENCES agent_tokens(id) ON DELETE CASCADE,
  filename        TEXT NOT NULL,
  created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
  expires_at      TIMESTAMPTZ NOT NULL,
  used_at         TIMESTAMPTZ,
  file_id         UUID REFERENCES files(id) ON DELETE CASCADE
);

CREATE INDEX idx_agent_uploads_unused ON agent_uploads (expires_at) WHERE file_id IS NULL;
