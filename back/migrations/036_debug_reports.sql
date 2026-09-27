-- platform/report-ui-feedback — reports sent from the in-app debug
-- picker: the elements someone pointed at on screen, what they wrote,
-- and the context (route, viewport, recent console errors).
--
-- Kept apart from `blocks` on purpose: a report is feedback about the
-- app, never part of anyone's pages, search or export.
--
-- `user_id` loses its link when the member is removed (their account
-- row is deleted); `user_email` keeps who sent it.
CREATE TABLE debug_reports (
    id             UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    created_at     TIMESTAMPTZ NOT NULL DEFAULT now(),
    user_id        UUID REFERENCES users(id) ON DELETE SET NULL,
    user_email     TEXT,
    prompt         TEXT NOT NULL,
    elements       JSONB NOT NULL,
    context        JSONB NOT NULL,
    server_version TEXT NOT NULL
);

CREATE INDEX idx_debug_reports_created_at ON debug_reports (created_at DESC);
