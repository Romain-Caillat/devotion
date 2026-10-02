-- capture/send-mails — iCloud files nothing in Sent for a mail sent over
-- its SMTP (measured by the owner, 2 Oct 2026). For those mailboxes only,
-- Devotion appends the exact message it sent to the mailbox's Sent
-- folder: an IMAP APPEND, never a delete nor a change to an existing
-- mail (owner's decision, same day).
--
-- `files_sent`: Devotion files its sent mails itself. Guessed from the
-- server (iCloud); Gmail, Fastmail and OVH stay false.
ALTER TABLE mailboxes ADD COLUMN files_sent BOOLEAN NOT NULL DEFAULT false;
UPDATE mailboxes SET files_sent = true WHERE host = 'imap.mail.me.com';

-- The message as it left, Bcc kept (the sender's own record, as a phone
-- files it), until it is filed. Before each attempt the folder is
-- searched for its Message-ID, so an answer lost after the append never
-- gives a second copy. Gone once filed, or after seven days.
CREATE TABLE mail_sent_filings (
  id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
  mailbox_id      UUID NOT NULL REFERENCES mailboxes(id) ON DELETE CASCADE,
  message_id      TEXT NOT NULL,
  message         BYTEA NOT NULL,
  sent_at         TIMESTAMPTZ NOT NULL,
  attempts        INTEGER NOT NULL DEFAULT 0,
  next_attempt_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  last_error      TEXT,
  created_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX mail_sent_filings_due ON mail_sent_filings (next_attempt_at);
