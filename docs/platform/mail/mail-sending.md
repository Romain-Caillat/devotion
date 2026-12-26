# Sending a mail

**State** : settled · 2026-10-01

**Resolves** : [The real mailbox is never altered](../../rules/mail/the-real-mailbox-is-never-altered.md)

**Solution** : An outbox claims each draft before a byte leaves, and an unclear outcome is never retried alone.

**Diagram** :

```text
queued -> sending -> sent
                  -> unknown (the person decides)
```

**How** : 

- **Never delete in the real mailbox, even once sending exists.** The owner's rule (2 Oct 2026): no delete, move, trash or expunge, ever. Sending (`capture/send-mails`, SMTP) is the only write admitted, plus one IMAP exception: for mailboxes marked `files_sent` (iCloud, which files nothing), APPEND of the sent message to Sent, by `SentFiler` only (EXAMINE, search, APPEND), searched by Message-ID first so a lost answer never doubles it. Never STORE, never a delete. Devotion keeps its own copy of what it sends, merged with the provider's by Message-ID.
- **A mail leaves at most once by Devotion's own doing.** The outbox claims a draft (`queued` → `sending`, `FOR UPDATE SKIP LOCKED`) before any byte goes out; a lost answer after DATA, or a `sending` older than the lease (a restart), becomes `unknown`, never `queued` again. Only the person's "Envoyer quand même" sends it anew. Devotion's Sent copies (`sent_by_devotion`) are excluded from `reset_folder`, else a re-copy loses the mails the provider never filed (iCloud).

**Tickets** : [`trials/try-the-mailbox`](../../tickets/trials/try-the-mailbox.md)
