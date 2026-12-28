# Semantic index lock order

**State** : settled · 2026-09-25

**Resolves** : [Everything is a block](../../rules/data/one-block-model.md)

**Solution** : The index is derived data, written only by the holder of the entry's row lock.

**Diagram** :

```text
collection row -> entry rows -> advisory lock -> index rows
```

**How** : Collection row → entry rows (id order) → collection advisory lock → the entry's index rows; only the holder of an entry's row lock writes its `semantic_index` rows, and `semantic_index` has no FK to `blocks` (an FK's hidden `FOR KEY SHARE` deadlocked cell saves). Migration 016, "Concurrency", has the why; never break it from a new write path.

Reference: [semantic-index.md](../../semantic-index.md), [global-views.md](../../global-views.md).

**Tickets** : [`intelligence/answer-questions`](../../tickets/intelligence/answer-questions.md)
