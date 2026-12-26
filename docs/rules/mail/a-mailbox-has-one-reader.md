# A mailbox has one reader

**State** : settled · 2026-10-02

**Rule** : Only the person who connected a mailbox sees it: not the household, a wall, a guest or an agent.

**Diagram** :

```text
mailbox -> its owner
        -X-> everyone else (404)
```

**Why** : A database is shared. A mailbox never is.

**Impacts** : Mails live outside blocks, search and exports.

**Resolved by** : [Reading a mail](../../platform/mail/mail-reading.md)
