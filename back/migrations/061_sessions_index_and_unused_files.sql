-- Following one sign-in through its renewals joins on both columns: with
-- `user_id` alone, every step read all the person's rows.
CREATE INDEX sessions_user_created_idx ON sessions (user_id, created_at);
DROP INDEX sessions_user_id_idx;

-- When the daily upkeep first found nothing pointing at the file; NULL
-- while something does (`services/upkeep_service.rs`).
ALTER TABLE files ADD COLUMN unused_since TIMESTAMPTZ;
