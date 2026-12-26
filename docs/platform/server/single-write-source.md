# SQL first, memory second

**State** : settled · 2026-09-10

**Resolves** : [A write keeps what it does not own](../../rules/data/writers-keep-what-they-do-not-own.md)

**Solution** : The database is written and committed before any in-memory cache changes.

**Diagram** :

```text
SQL commit -> PermissionGraph
```

**How** : **SQL writes happen FIRST (durability). In-memory mutations SECOND (perf cache).**

Applies to every `PermissionGraph` mutation. Consequences, by design:

- SQL fails → the graph is untouched. Correct.
- In-memory fails → the SQL row stays; operational drift is detected at the next `build_from_db`. Acceptable.
- For cascades: the SQL transaction **commits**, then the in-memory removals fire. Never interleave.

**Tickets** : none open
