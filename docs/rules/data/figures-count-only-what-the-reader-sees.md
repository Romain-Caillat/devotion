# Figures count only what the reader sees

**State** : settled · 2026-09-25

**Rule** : A formula, a rollup or a total is computed for the person reading, from entries they may read.

**Diagram** :

```text
rollup = 12 for the owner
rollup =  9 for a reader of 9 entries
```

**Why** : A total over hidden entries reveals them.

**Impacts** : Computed values are never stored, so the same cell can differ between two people.

**Resolved by** : [Computed columns](../../platform/server/computed-columns.md)
