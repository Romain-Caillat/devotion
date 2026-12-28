# Two write paths check every shape

**State** : settled · 2026-09-10

**Resolves** : [One place per business rule](../../rules/code/one-place-per-business-rule.md)

**Solution** : Each shape rule exists in the dedicated service and in the generic PATCH.

**Diagram** :

```text
PATCH /blocks/{id} -> validate_field_values
dedicated route    -> its service
```

**How** : Endpoints with a dedicated validated path (widgets, layout, views) are *also* reachable through the generic `PATCH /api/blocks/{id}`. Every shape rule therefore exists twice: once in the specialised service, once in `block_service::validate_field_values`.

This duplication is **deliberate** (two write paths, different concerns: DB lookups vs pure shape). It is also a real drift risk — a rule edited in one place and not the other is a live bug. The agreed fix is a pure shared shape-checker in `shared/`, with each layer adding its own concerns on top. Until then: edit both.

**Tickets** : none open
