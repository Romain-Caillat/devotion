# trials/try-the-mailbox · Try mails on the owner's mailboxes

**State** : to do

**Implements** : [Copying a mailbox](../../platform/mail/mailbox-copy.md), [Reading a mail](../../platform/mail/mail-reading.md), [Sending a mail](../../platform/mail/mail-sending.md)

**Goal** : Real mails read well, and a sent mail is filed once.

**Scope** :

- Read a week of real mails: layout, pictures, attachments, search, unread count.
- Reply from Gmail and from iCloud: same thread, one copy in Sent, also on the iPhone.
- Open a mail and a PDF in the Mac app.
- Check that the reading password also sends, that ports 465 and 587 open from the server, and the disk space taken.

**Done when** : No mail is badly shown, and Sent holds one copy of each reply.

**Start** : Covers `capture/sync-mailboxes`, `read-mails-as-sent`, `search-mails`, `mark-mails-read` and `send-mails`.
