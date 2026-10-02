-- capture/mark-mails-read — whether the person has read a mail.
--
-- `seen` is Devotion's own and never written to the real mailbox (no
-- STORE: the session cannot send one). `server_seen` is the `\Seen` flag
-- as last read from the mailbox. A mail turns read in Devotion only when
-- that flag changes from unread to read (read elsewhere: a phone, a
-- webmail); a person who marks a mail unread in Devotion keeps it so,
-- even if the mailbox has it read. A copy never makes a mail unread.
--
-- Mails copied before these columns read as unread until the next pass
-- reads their flags (`refresh_seen`): then those read elsewhere turn read.
ALTER TABLE mails
  ADD COLUMN seen BOOLEAN NOT NULL DEFAULT false,
  ADD COLUMN server_seen BOOLEAN NOT NULL DEFAULT false;

CREATE INDEX idx_mails_unread ON mails (mailbox_id, folder) WHERE NOT seen;
CREATE INDEX idx_mails_server_unread ON mails (mailbox_id, folder, uid) WHERE NOT server_seen;
UPDATE mailboxes SET next_sync_at = now();
