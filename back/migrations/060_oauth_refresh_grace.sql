-- intelligence/connect-claude-everywhere — refresh tokens survive a lost
-- answer, and a stolen one is caught.
--
-- Each refresh rotates the refresh token. When the answer never reaches
-- the client (a phone losing the network mid-request), the client
-- retries with the token it still holds, which used to be refused: the
-- connector died silently. The previous token is now kept for a short
-- grace (`prev_refresh_until`) and honoured once more within it. Past
-- the grace, presenting it again means two parties hold the grant
-- (RFC 9700 §4.14.2): the grant is revoked.
ALTER TABLE agent_tokens
  ADD COLUMN prev_refresh_hash  TEXT,
  ADD COLUMN prev_refresh_until TIMESTAMPTZ;

CREATE INDEX idx_agent_tokens_prev_refresh ON agent_tokens (prev_refresh_hash)
  WHERE prev_refresh_hash IS NOT NULL;
