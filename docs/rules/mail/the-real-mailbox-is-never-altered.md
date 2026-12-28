# The real mailbox is never altered

**State** : settled · 2026-10-01

**Rule** : Devotion never deletes, moves, trashes or marks anything in the real mailbox. Sending is the only write, plus filing the sent copy on iCloud.

**Diagram** :

```text
read  -> copy in Devotion
send  -> SMTP, once
delete, move, mark -> do not exist
```

**Why** : The owner's rule of 2 October 2026.

**Impacts** : Read state in Devotion lives apart from the mailbox's. A mail that may have left is never sent again on its own.

**Resolved by** : [Copying a mailbox](../../platform/mail/mailbox-copy.md), [Sending a mail](../../platform/mail/mail-sending.md)
