-- access/build-audit-log — an append-only record of security-relevant
-- events (sign-ins, permission and share-link changes, guest link
-- openings, exports, permanent deletes, backup restores), readable by
-- the instance administrators only.
--
-- Append-only is enforced here, not just by the absence of a route:
-- UPDATE and TRUNCATE always fail, and DELETE fails unless the
-- retention purge asked for it (transaction-local flag) AND the row is
-- older than both the configured retention and a hard 90-day floor.
-- A database superuser can still drop the triggers; that is outside
-- what an application can promise.
--
-- No foreign keys on purpose: a cascade (ON DELETE CASCADE / SET NULL)
-- from `users`, `blocks` or `share_tokens` would be a DELETE/UPDATE on
-- audit rows, which the trigger refuses, and the parent delete would
-- fail with it. Ids are kept as plain values, with a label snapshot
-- (an email) where the id alone would mean nothing later.
--
-- `event` and `actor_type` are TEXT, like `permissions.relation`: a
-- future version adds an event without a schema migration.

CREATE TABLE audit_events (
    id           BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    occurred_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    event        TEXT NOT NULL,
    -- 'user' | 'guest' | 'device' | 'system' | 'anonymous' (failed sign-in)
    actor_type   TEXT NOT NULL,
    actor_id     UUID,
    -- Email of the user at the time, or the email typed at a failed
    -- sign-in. Never a password, never a token.
    actor_label  TEXT,
    -- The block (or share link) the event is about, when there is one.
    object_id    UUID,
    details      JSONB NOT NULL DEFAULT '{}'::jsonb
);

CREATE INDEX idx_audit_events_time ON audit_events (occurred_at DESC, id DESC);
CREATE INDEX idx_audit_events_event ON audit_events (event, occurred_at DESC);
CREATE INDEX idx_audit_events_actor ON audit_events (actor_id, occurred_at DESC);
CREATE INDEX idx_audit_events_object ON audit_events (object_id, occurred_at DESC);

CREATE FUNCTION audit_events_guard() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
    days INT;
BEGIN
    IF TG_OP = 'DELETE' AND current_setting('devotion.audit_purge', true) = 'on' THEN
        BEGIN
            days := current_setting('devotion.audit_retention_days', true)::INT;
        EXCEPTION WHEN others THEN
            days := NULL;
        END;
        IF days IS NOT NULL AND days >= 90
           AND OLD.occurred_at < now() - make_interval(days => days) THEN
            RETURN OLD;
        END IF;
    END IF;
    RAISE EXCEPTION 'audit_events is append-only (% refused)', TG_OP
        USING ERRCODE = 'insufficient_privilege';
END;
$$;

CREATE TRIGGER audit_events_append_only
    BEFORE UPDATE OR DELETE ON audit_events
    FOR EACH ROW EXECUTE FUNCTION audit_events_guard();

CREATE FUNCTION audit_events_no_truncate() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'audit_events is append-only (TRUNCATE refused)'
        USING ERRCODE = 'insufficient_privilege';
END;
$$;

CREATE TRIGGER audit_events_no_truncate
    BEFORE TRUNCATE ON audit_events
    FOR EACH STATEMENT EXECUTE FUNCTION audit_events_no_truncate();

-- Who may read the log. There was no notion of an instance
-- administrator before; the first user (the bootstrap one) becomes it.
ALTER TABLE users ADD COLUMN is_admin BOOLEAN NOT NULL DEFAULT false;
UPDATE users SET is_admin = true
WHERE id = (SELECT id FROM users ORDER BY created_at, id LIMIT 1);
