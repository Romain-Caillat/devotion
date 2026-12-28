# A plugin learns nothing about Devotion

**State** : settled · 2026-12-25

**Rule** : Devotion calls a plugin and draws what it answers. The plugin gets no address, token, user or data, and nothing runs before an administrator approves it.

**Diagram** :

```text
Devotion -> plugin
Devotion <-X- plugin
```

**Why** : A plugin is someone else's program.

**Impacts** : A plugin only has the parts Devotion knows how to draw. Anything new it declares closes it until approved again.

**Resolved by** : [Plugin calls](../../platform/plugins/plugin-calls.md)
