# Permission model

**State** : settled · 2026-09-10

**Resolves** : [Rights follow the page tree](../../rules/access/rights-follow-the-page-tree.md)

**Solution** : Relation tuples resolved by walking the parents, from an in-memory graph loaded at boot.

**Diagram** :

```text
block -> parent -> parent : first matching tuple
```

**How** : Zanzibar-style tuples: `(object_type, object_id, relation, subject_type, subject_id)`, unique on `(object_id, relation, subject_type, subject_id)` so re-grants are idempotent. Roles are ordered by numeric `Ord`: `Owner > Admin > Editor > Commenter > Viewer`.

Resolution walks the block's **parent chain upward**, checking direct user tuples and group tuples. Sub-blocks and entries inherit; they get no tuple of their own.

`PermissionGraph` is an in-memory cache (`RwLock` over three maps: parents, tuples, groups), rebuilt from 3 SQL reads at boot via `build_from_db`, which is idempotent.

Reference: [permission-gaps.md](../../permission-gaps.md).

**Tickets** : none open
