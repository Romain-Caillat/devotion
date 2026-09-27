-- polish-errors-lang — the last failure of an external calendar, as a
-- stable code (and the values its text needs, such as an HTTP status)
-- that the screen translates. `last_error` keeps the English sentence
-- for logs and support. Failures stored before this have no code; the
-- next attempt fills it.
ALTER TABLE external_calendars
    ADD COLUMN last_error_code TEXT,
    ADD COLUMN last_error_params JSONB;
