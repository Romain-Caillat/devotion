# capture/turn-mail-into-entry · Turn a mail into an entry

**State** : to specify

**Implements** : [Reading a mail](../../platform/mail/mail-reading.md), [Model engine](../../platform/assistant/model-engine.md)

**Goal** : An invoice, a booking or a request received by mail becomes an entry without copying anything by hand.

**Scope** :

- "Make an entry" on a mail: choose the database, check the pre-filled values, confirm.
- Attachments follow and go through the document reading that exists.
- The entry links back to its mail, for the mailbox's owner only.
- To settle: whether a mail's text may go to a remote model, since mails stay apart from the assistant today.

**Done when** : An invoice received by mail becomes an entry with its PDF, amount and date in one confirmation, and the real mailbox is unchanged.

**Start** : Replaces `import-from-email`: mailboxes are copied since October, so no forwarding address is needed. Original text: [old backlog](../../archive/before-doc-kit/TICKETS.md).
