# What a person cannot read looks missing

**State** : settled · 2026-09-10

**Rule** : An object the caller may not read answers exactly like one that does not exist.

**Diagram** :

```text
unreadable -+
            +-> 404, same bytes
missing ----+
```

**Why** : A different answer would confirm that the object exists.

**Impacts** : Rights are checked before validation on every route. A deleted entry and a withdrawn right cannot be told apart.

**Resolved by** : [Unreadable answers 404](../../platform/access/unreadable-answers-404.md), [Linked views](../../platform/access/linked-views.md)
