-- capture/send-mails — sending from a mailbox, never deleting in it.
--
-- Sending goes through the mailbox's provider over SMTP; nothing is ever
-- written through IMAP (no APPEND to Sent: the provider files the mail
-- or not, the owner's decision of 2 Oct 2026).
--
-- `mailboxes.smtp_*`: where to send. Guessed for the known providers
-- (Gmail 465 TLS, iCloud 587 STARTTLS, Fastmail 465, OVH 465); otherwise
-- set in Settings › Mails. `smtp_password_sealed` (own sealing purpose):
-- only when sending needs another password than reading.
ALTER TABLE mailboxes
  ADD COLUMN smtp_host TEXT,
  ADD COLUMN smtp_port INTEGER CHECK (smtp_port BETWEEN 1 AND 65535),
  ADD COLUMN smtp_security TEXT CHECK (smtp_security IN ('tls', 'starttls')),
  ADD COLUMN smtp_password_sealed TEXT;

UPDATE mailboxes SET smtp_host = 'smtp.gmail.com', smtp_port = 465, smtp_security = 'tls'
  WHERE host = 'imap.gmail.com';
UPDATE mailboxes SET smtp_host = 'smtp.mail.me.com', smtp_port = 587, smtp_security = 'starttls'
  WHERE host = 'imap.mail.me.com';
UPDATE mailboxes SET smtp_host = 'smtp.fastmail.com', smtp_port = 465, smtp_security = 'tls'
  WHERE host = 'imap.fastmail.com';
UPDATE mailboxes SET smtp_host = 'ssl0.ovh.net', smtp_port = 465, smtp_security = 'tls'
  WHERE host IN ('imap.mail.ovh.net', 'ssl0.ovh.net');

-- Devotion's own copy of what it sent, in the Sent folder: kept until the
-- provider's copy comes in with the same Message-ID (then this one goes),
-- never erased by a folder starting over. uidvalidity 0, uid from a
-- sequence: no clash with copied mails.
ALTER TABLE mails ADD COLUMN sent_by_devotion BOOLEAN NOT NULL DEFAULT false;
CREATE SEQUENCE mail_local_uid;
CREATE INDEX idx_mails_local_sent ON mails (mailbox_id, message_id) WHERE sent_by_devotion;

-- A mail being written, then waiting its ten seconds, then sending.
-- draft -> queued (send_after) -> sending -> (gone: sent) | failed | unknown.
-- `unknown`: the connection dropped after the message was handed over;
-- it may have left, so it is never sent again on its own.
CREATE TABLE mail_drafts (
  id                UUID PRIMARY KEY,
  user_id           UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  mailbox_id        UUID NOT NULL REFERENCES mailboxes(id) ON DELETE CASCADE,
  kind              TEXT NOT NULL CHECK (kind IN ('new', 'reply', 'reply_all', 'forward')),
  source_mail_id    UUID REFERENCES mails(id) ON DELETE SET NULL,
  -- [{name, address}]
  to_addrs          JSONB NOT NULL DEFAULT '[]',
  cc_addrs          JSONB NOT NULL DEFAULT '[]',
  bcc_addrs         JSONB NOT NULL DEFAULT '[]',
  subject           TEXT NOT NULL DEFAULT '',
  body              TEXT NOT NULL DEFAULT '',
  in_reply_to       TEXT,
  thread_references TEXT,
  -- Attachments of the source mail to forward: [{index, name, size, mime}].
  forward_parts     JSONB NOT NULL DEFAULT '[]',
  status            TEXT NOT NULL DEFAULT 'draft'
                    CHECK (status IN ('draft', 'queued', 'sending', 'failed', 'unknown')),
  send_after        TIMESTAMPTZ,
  claimed_at        TIMESTAMPTZ,
  last_error        TEXT,
  created_at        TIMESTAMPTZ NOT NULL DEFAULT now(),
  updated_at        TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX idx_mail_drafts_user ON mail_drafts (user_id, updated_at DESC);
CREATE INDEX idx_mail_drafts_due ON mail_drafts (send_after) WHERE status = 'queued';

-- Files added to a draft from the device. Deleted with the draft.
CREATE TABLE mail_draft_files (
  id         UUID PRIMARY KEY,
  draft_id   UUID NOT NULL REFERENCES mail_drafts(id) ON DELETE CASCADE,
  name       TEXT NOT NULL,
  mime       TEXT NOT NULL,
  size       BIGINT NOT NULL,
  content    BYTEA NOT NULL,
  created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX idx_mail_draft_files ON mail_draft_files (draft_id);

-- One row per mail handed to a provider: the daily cap counts these.
CREATE TABLE mail_sends (
  id         BIGSERIAL PRIMARY KEY,
  user_id    UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  mailbox_id UUID REFERENCES mailboxes(id) ON DELETE SET NULL,
  sent_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX idx_mail_sends_user ON mail_sends (user_id, sent_at DESC);
