# Rights follow the page tree

**State** : settled · 2026-09-10

**Rule** : A right on a page covers everything under it, now and later.

**Diagram** :

```text
Household page (Editor)
  +- Projects        Editor
     +- entry        Editor
```

**Why** : One share is easier to reason about than one share per page.

**Impacts** : Whoever chooses a block's parent chooses its owner, so moving a block takes its owner.

**Resolved by** : [Permission model](../../platform/access/permission-model.md), [Permission graph upkeep](../../platform/access/permission-upkeep.md), [Doors: identity, then role](../../platform/access/doors.md)
