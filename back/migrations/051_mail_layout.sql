-- capture/read-mails-as-sent — a mail keeps its layout.
--
-- `body_html` is the HTML part cleaned at copy time
-- (`services::mail::html`): no script, no form, no address of any image
-- (an embedded image is `cid:<content-id>`, a remote one
-- `cid:devotion-remote-<n>` with its address in `remote_images`). The
-- text stays, for search and the "Texte seul" view.
--
-- `attachments` entries gain where the part lives in the message (`part`,
-- `enc`), its Content-ID and `inline` (an image the layout shows, not an
-- attachment). The content of a part is never stored: it is read from
-- the mailbox when the person opens it.
--
-- `mail_image_senders`: the addresses whose remote images a person shows
-- without asking each time. Theirs only.
--
-- Every folder is copied again once (as in 050): `store_batch` fills the
-- new columns in place.
ALTER TABLE mails
  ADD COLUMN body_html TEXT,
  ADD COLUMN html_truncated BOOLEAN NOT NULL DEFAULT false,
  ADD COLUMN remote_images JSONB NOT NULL DEFAULT '[]';

CREATE TABLE mail_image_senders (
  user_id    UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  -- Lowercase.
  address    TEXT NOT NULL,
  created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  PRIMARY KEY (user_id, address)
);

UPDATE mailbox_folders SET last_uid = 0;
UPDATE mailboxes SET next_sync_at = now();
