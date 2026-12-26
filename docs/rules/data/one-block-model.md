# Everything is a block

**State** : settled · 2026-09-10

**Rule** : Pages, databases, entries, views and dashboards share one storage, one trash, one permission model and one realtime feed.

**Diagram** :

```text
blocks: page | collection | entry | view | dashboard
```

**Why** : A new kind of content gets sharing, trash and realtime without new code.

**Impacts** : A new kind widens the existing lists. It never brings its own table. Mailboxes are the deliberate exception.

**Resolved by** : [Block storage](../../platform/server/block-storage.md), [Re-targeting is destroy and recreate](../../platform/server/re-targeting.md), [Semantic index lock order](../../platform/server/semantic-index.md)
