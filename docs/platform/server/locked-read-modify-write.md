# Locked read-modify-write

**State** : settled · 2026-09-10

**Resolves** : [One place per business rule](../../rules/code/one-place-per-business-rule.md), [A write keeps what it does not own](../../rules/data/writers-keep-what-they-do-not-own.md)

**Solution** : The caller owns an explicit transaction and passes it to primitives that lock the row.

**Diagram** :

```text
begin -> lock row -> read -> change -> write -> commit
```

**How** : For any new locked read-modify-write that is *not* a schema mutation, use the explicit-transaction primitives, each taking `&mut Transaction<'_, Postgres>`, with the caller owning the commit:

- `lock_block_in_tx` — locks a block row, checks its expected type
- `create_block_in_tx`
- `list_collection_views_in_tx`
- `set_sort_orders_in_tx`
- `merge_block_properties_in_tx`

The closure form `with_block_locked(pool, id, expected_type, mutate)` was attempted and **abandoned**: binding the mutate closure to `sqlx::Transaction<'_, Postgres>` required `unsafe { mem::transmute }` on the tx lifetime. Do not retry it without a new sqlx capability.

**Tickets** : none open
