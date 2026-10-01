-- intelligence/work-in-my-space — the assistant's tasks: a request a
-- person makes in "Ask Devotion" that creates or changes things in
-- their space, run on the server (it goes on with the tab closed).
--
-- A task is its owner's only: every read takes the owner's id; anyone
-- else gets 404. History is kept until its owner erases it.
--
-- `messages` is the model conversation after the request (the request
-- and its attachments are rebuilt from `request` and
-- `assistant_task_files`), so a task cut by a restart resumes where it
-- stopped. It holds what the tools read, redacted like any prompt
-- (`llm::redact`), for the owner only.
--
-- `status`: running · waiting (a validation or a review is pending in
-- `pending`) · paused (spending cap) · interrupted (server restart) ·
-- stopped · failed (`error_code`) · done · undone.
CREATE TABLE assistant_tasks (
    id          UUID PRIMARY KEY,
    user_id     UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    request     TEXT NOT NULL,
    status      TEXT NOT NULL,
    model       JSONB,
    plan        JSONB NOT NULL DEFAULT '[]'::jsonb,
    messages    JSONB NOT NULL DEFAULT '[]'::jsonb,
    steps       JSONB NOT NULL DEFAULT '[]'::jsonb,
    pending     JSONB,
    error_code  TEXT,
    undo_report JSONB,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX assistant_tasks_user_created ON assistant_tasks (user_id, created_at DESC);

-- Photos and files joined to a request. Kept with the task so a resumed
-- task reads them again; erased with it.
CREATE TABLE assistant_task_files (
    task_id    UUID NOT NULL REFERENCES assistant_tasks(id) ON DELETE CASCADE,
    position   INT NOT NULL,
    name       TEXT NOT NULL,
    media_type TEXT NOT NULL,
    kind       TEXT NOT NULL,
    data       BYTEA NOT NULL,
    PRIMARY KEY (task_id, position)
);

-- What a task wrote, for "Undo everything". One row per write, keyed by
-- the write's own key (`op_key`, derived from the model's call) and
-- inserted BEFORE the write: a write replayed after a restart finds its
-- row and keeps the `before` it recorded the first time.
--
-- `kind`: created_database · created_entry · created_page ·
-- modified_entry · added_columns. `before`/`after`: the touched values
-- (modified_entry), the added column names (added_columns).
-- No FK on `block_id`: a block erased for good leaves the row behind,
-- and undo skips it.
CREATE TABLE assistant_task_changes (
    task_id    UUID NOT NULL REFERENCES assistant_tasks(id) ON DELETE CASCADE,
    op_key     TEXT NOT NULL,
    seq        BIGSERIAL,
    block_id   UUID NOT NULL,
    kind       TEXT NOT NULL,
    before     JSONB,
    after      JSONB,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (task_id, op_key)
);
