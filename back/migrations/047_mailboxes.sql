-- capture/sync-mailboxes — read-only copies of a person's mailboxes,
-- fetched by the server over IMAP with an app password.
--
-- Dedicated tables, not blocks: a database is shared, a mailbox never
-- is. A mailbox belongs to the person who connected it and is read by
-- that person only (not the household, not restricted devices, not
-- share links). Nothing here is ever written back to the real mailbox.
--
-- `password_sealed` is the app password sealed with AES-256-GCM under a
-- key derived from DEVOTION_TOKEN_HMAC_KEY (`services::sealing`, its own
-- HKDF info, the mailbox id as associated data). The API never returns
-- it and it is never logged. Mails themselves are ordinary data.

CREATE TABLE mailboxes (
  id               UUID PRIMARY KEY,
  user_id          UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  address          TEXT NOT NULL,
  username         TEXT NOT NULL,
  host             TEXT NOT NULL,
  port             INTEGER NOT NULL CHECK (port BETWEEN 1 AND 65535),
  password_sealed  TEXT NOT NULL,
  -- pending (never copied) | syncing (a copy runs) | ok | error.
  status           TEXT NOT NULL DEFAULT 'pending'
                   CHECK (status IN ('pending', 'syncing', 'ok', 'error')),
  -- Why the last copy failed, as a stable code (`auth_failed`,
  -- `unreachable`…); NULL after a success. Never the server's text.
  last_error       TEXT,
  -- When the running copy claimed the mailbox: one copy at a time, and
  -- a claim older than the lease is taken over (a crashed copy).
  sync_started_at  TIMESTAMPTZ,
  last_attempt_at  TIMESTAMPTZ,
  last_synced_at   TIMESTAMPTZ,
  -- When the scheduler copies it next (now: as soon as possible).
  next_sync_at     TIMESTAMPTZ NOT NULL DEFAULT now(),
  created_at       TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX idx_mailboxes_user ON mailboxes (user_id, created_at);
-- One connection per address and person.
CREATE UNIQUE INDEX uq_mailboxes_user_address ON mailboxes (user_id, lower(address));
CREATE INDEX idx_mailboxes_due ON mailboxes (next_sync_at);

-- Where the copy of each folder stands. A copy goes up the UIDs in
-- order and records the last one stored, so an interrupted first copy
-- resumes there. A new UIDVALIDITY (or another remote folder) means the
-- UIDs no longer name the same messages: the folder is copied again
-- from scratch.
CREATE TABLE mailbox_folders (
  mailbox_id   UUID NOT NULL REFERENCES mailboxes(id) ON DELETE CASCADE,
  folder       TEXT NOT NULL CHECK (folder IN ('inbox', 'sent')),
  -- The server's name for it, as sent on the wire (modified UTF-7).
  remote_name  TEXT NOT NULL,
  uidvalidity  BIGINT NOT NULL,
  last_uid     BIGINT NOT NULL DEFAULT 0,
  -- The first copy reaches back to this day (twelve months).
  copy_since   DATE NOT NULL,
  PRIMARY KEY (mailbox_id, folder)
);

CREATE TABLE mails (
  id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
  mailbox_id      UUID NOT NULL REFERENCES mailboxes(id) ON DELETE CASCADE,
  folder          TEXT NOT NULL CHECK (folder IN ('inbox', 'sent')),
  uidvalidity     BIGINT NOT NULL,
  uid             BIGINT NOT NULL,
  message_id      TEXT,
  from_name       TEXT,
  from_address    TEXT,
  -- [{name, address}]
  to_addrs        JSONB NOT NULL DEFAULT '[]',
  cc_addrs        JSONB NOT NULL DEFAULT '[]',
  subject         TEXT,
  -- The Date header, or the server's arrival date without one.
  sent_at         TIMESTAMPTZ,
  -- Newest-first order and paging key (arrival date, with the UID in
  -- the microseconds so two mails of one second keep distinct keys).
  sort_at         TIMESTAMPTZ NOT NULL,
  snippet         TEXT NOT NULL DEFAULT '',
  -- Plain text only (HTML is reduced to text), capped.
  body_text       TEXT NOT NULL DEFAULT '',
  text_truncated  BOOLEAN NOT NULL DEFAULT false,
  -- [{name, size, mime}]: attachments are never downloaded.
  attachments     JSONB NOT NULL DEFAULT '[]',
  copied_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
  -- No copy ever stores one message twice.
  UNIQUE (mailbox_id, folder, uidvalidity, uid)
);

CREATE INDEX idx_mails_list ON mails (mailbox_id, folder, sort_at DESC);
CREATE INDEX idx_mails_sort ON mails (mailbox_id, sort_at DESC);
