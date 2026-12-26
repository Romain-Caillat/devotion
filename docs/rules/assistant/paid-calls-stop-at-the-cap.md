# Paid calls stop at the household's cap

**State** : settled · 2026-10-01

**Rule** : No paid model call leaves once the month's cap is reached, and a remote model without a price cannot be used.

**Diagram** :

```text
cap reached -> question refused, task paused
```

**Why** : A task that runs while its owner sleeps must not empty their key.

**Impacts** : The count rests on what providers report. Calls in flight may pass the cap by their own cost.

**Resolved by** : [Model spending](../../platform/assistant/model-spending.md)
