# Devotion works without the network

**State** : settled · 2026-09-28

**Rule** : The app starts, reads what the device keeps, and accepts edits with no server. Edits are sent in order afterwards, never twice.

**Diagram** :

```text
offline edit -> queue -> server, once, in order
```

**Why** : A tool for daily life must work on a train and in a cellar.

**Impacts** : The shape of a database, sharing and settings stay online only.

**Resolved by** : [Replays seen by the server](../../platform/offline/server-replays.md), [Local vault](../../platform/offline/local-vault.md)
