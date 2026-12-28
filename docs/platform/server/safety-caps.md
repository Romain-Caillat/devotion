# Depth and volume caps

**State** : settled · 2026-09-10

**Resolves** : [Limits stop a bug, they are not tuning](../../rules/code/limits-fail-closed.md)

**Solution** : Fixed caps on graph walks, cascades and batches.

**Diagram** :

```text
walk -> depth > 64 -> warn and deny
```

**How** : 

- `MAX_DEPTH = 64` on every graph walk (`can_access`, `can_guest_access`, `descendants`) — warn-and-deny on cap hit.
- `MAX_CASCADE_VISITS = 256` on revoke cascades.
- 200 ids per `blocksByIds` request.
- 1 000 entries client-side aggregation soft cap.

They exist to make a future parent-cycle bug non-fatal. Do not raise them to "fix" a symptom.

**Tickets** : none open
