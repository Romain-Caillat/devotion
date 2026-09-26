-- calendar-server/ingest-external-calendars — read-only subscriptions
-- to external calendars (ICS / webcal addresses), fetched by the server.
--
-- Dedicated tables, not blocks: the events are copies of someone
-- else's calendar, replaced wholesale at every fetch and never edited
-- here. As blocks they would have to be made read-only on every write
-- path, fed through the semantic index lock order at each sync, and
-- they would carry the subscription address into share links, export,
-- history and GraphQL. Here a subscription belongs to one user and is
-- read only by that user.
--
-- `url` is a secret (a Google or iCloud "secret address" is a bearer
-- credential): the API never returns it, and it is never logged.

CREATE TABLE external_calendars (
  id               UUID PRIMARY KEY DEFAULT gen_random_uuid(),
  user_id          UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  name             TEXT NOT NULL,
  url              TEXT NOT NULL,
  created_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
  -- Last fetch attempt, successful or not (drives the schedule).
  last_attempt_at  TIMESTAMPTZ,
  -- Last fetch whose events were stored.
  last_synced_at   TIMESTAMPTZ,
  -- Why the last attempt failed; NULL after a success. Never the URL.
  last_error       TEXT,
  event_count      INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX idx_external_calendars_user ON external_calendars (user_id);

-- Occurrences, recurring events already expanded within the fetch
-- window.
CREATE TABLE external_events (
  calendar_id  UUID NOT NULL REFERENCES external_calendars(id) ON DELETE CASCADE,
  uid          TEXT NOT NULL,
  title        TEXT NOT NULL,
  location     TEXT,
  starts_at    TIMESTAMPTZ NOT NULL,
  ends_at      TIMESTAMPTZ NOT NULL,
  all_day      BOOLEAN NOT NULL
);

CREATE INDEX idx_external_events_calendar_start ON external_events (calendar_id, starts_at);
