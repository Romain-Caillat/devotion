# A device keeps only what it may

**State** : settled · 2026-09-28

**Rule** : What stays on a device is encrypted per account and limited to what that account or wall may see. A database can be set never to stay.

**Diagram** :

```text
always | when visited (default) | never
```

**Why** : A device is lent, shared or stolen.

**Impacts** : A right withdrawn while a device is offline takes effect at its next contact.

**Resolved by** : [Local vault](../../platform/offline/local-vault.md), [Catch-up and walls](../../platform/offline/catch-up.md)
