# A write keeps what it does not own

**State** : settled · 2026-09-10

**Rule** : A partial update leaves every other property of the block as it was, and is durable before it is visible.

**Diagram** :

```text
properties {title, schema, view}
write view -> {title, schema, view'}
```

**Why** : Dropping a key loses a title or a whole database schema without an error.

**Impacts** : Every partial write goes through a merge that names the keys it owns.

**Resolved by** : [Locked read-modify-write](../../platform/server/locked-read-modify-write.md), [Strip-then-merge on JSONB properties](../../platform/server/strip-then-merge.md), [SQL first, memory second](../../platform/server/single-write-source.md)
