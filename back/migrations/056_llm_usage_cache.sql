-- intelligence/cache-model-calls — the part of a call's input the
-- provider read from or wrote to its prompt cache. Both are included in
-- `input_tokens`; they are priced apart (`ModelPrice::cache_read`,
-- `cache_write`). Calls counted before this migration have 0.
ALTER TABLE llm_usage
    ADD COLUMN cache_read_tokens BIGINT NOT NULL DEFAULT 0,
    ADD COLUMN cache_write_tokens BIGINT NOT NULL DEFAULT 0;
