# A backup rebuilds everything

**State** : settled · 2026-09-25

**Rule** : One archive is enough to rebuild the installation, share links included, and a file still in use is never cleaned up.

**Diagram** :

```text
archive = database + files + signing key
```

**Why** : A backup missing one piece is discovered on the day it is needed.

**Impacts** : The state of the backups must be readable when the database is broken.

**Resolved by** : [Backups](../../platform/operations/backups.md), [Unused uploads](../../platform/operations/unused-uploads.md)
