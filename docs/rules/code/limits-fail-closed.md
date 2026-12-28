# Limits stop a bug, they are not tuning

**State** : settled · 2026-09-10

**Rule** : Walks and batches have hard caps that deny when hit.

**Diagram** :

```text
depth 65 -> warn, deny
```

**Why** : A future cycle in the page tree must not freeze the server.

**Impacts** : Never raise a cap to hide a symptom.

**Resolved by** : [Depth and volume caps](../../platform/server/safety-caps.md)
