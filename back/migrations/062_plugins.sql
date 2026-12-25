-- plugins/declare-capabilities — services outside Devotion whose panels
-- it shows. No code of theirs runs here: see docs/plugins.md.
--
-- `token_sealed` is what Devotion shows the service, sealed like a
-- provider key (`services::sealing`), the plugin id as associated data.
-- `certificate` (PEM) is the only one accepted when set.
-- `manifest` is the one an administrator approved, NULL before that:
-- what the service offers now is compared with it, never trusted alone.
CREATE TABLE plugins (
    id           UUID PRIMARY KEY,
    url          TEXT NOT NULL,
    token_sealed TEXT NOT NULL,
    certificate  TEXT,
    manifest     JSONB,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now()
);
