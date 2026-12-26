# One place per business rule

**State** : settled · 2026-09-10

**Rule** : Business rules live in services. The API only shapes HTTP and the database layer knows nothing about block kinds.

**Diagram** :

```text
api/ -> services/ -> db/
```

**Why** : A rule written twice drifts, and the copy that is forgotten is the hole.

**Impacts** : Two exceptions are documented, and a third needs an argument.

**Resolved by** : [Backend layers](../../platform/server/layering.md), [Locked read-modify-write](../../platform/server/locked-read-modify-write.md), [Two write paths check every shape](../../platform/server/generic-patch.md)
