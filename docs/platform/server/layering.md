# Backend layers

**State** : settled · 2026-09-10

**Resolves** : [One place per business rule](../../rules/code/one-place-per-business-rule.md)

**Solution** : Three layers, each calling the next, with one documented exception in the database layer.

**Diagram** :

```text
api/      HTTP shape
services/ rules
db/       SQL
```

**How** : Backend layers: `api/` → `services/` → `db/`.

- `api/` — HTTP shape only: body structs (`deny_unknown_fields`), extraction, status codes. No business rules.
- `services/` — all business rules: type checks, validation, permission checks, cross-record constraints. Kind-aware code lives here.
- `db/` — thin SQL adapter. Takes primitives (`&str`, `Uuid`, `&[Uuid]`). Knows nothing about block kinds.

*The one documented exception*

`db::blocks::with_schema_locked` performs a `block_type == BlockType::Collection` check inside `db/`, after a `SELECT ... FOR UPDATE` row lock. It has to live there:

1. Collection schema mutations need a transactional read-modify-write under `FOR UPDATE` to close the lost-update race.
2. Hoisting the type check to `services/` requires a separate read before the transaction, re-introducing a TOCTOU window where a concurrent block-type change could let a non-collection slip past.
3. Reviewed by 3 reviewers, unanimous: keep the check inside the locked transaction.

**Do not "clean up" this exception.** Read the rationale inline in `back/src/db/blocks.rs::with_schema_locked` first. It is the only sanctioned `db/` ↔ `services/` violation; every attempt to add a second one has been rejected.

**Tickets** : none open
