-- polish-errors-lang — the interface language chosen by a person, so it
-- follows them from one device to the next. NULL until they choose: the
-- device's own choice (or its browser language) applies.
ALTER TABLE users
    ADD COLUMN language TEXT CHECK (language IN ('fr', 'en'));
