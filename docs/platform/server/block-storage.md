# Block storage

**State** : settled · 2026-09-10

**Resolves** : [Everything is a block](../../rules/data/one-block-model.md)

**Solution** : One table with JSONB properties and a type, fed by canonical wire strings.

**Diagram** :

```text
blocks (id, type, parent_id, properties, alive)
```

**How** : Everything is a block. One `blocks` table, JSONB `properties`, `BlockType` discriminating pages, text blocks, collections, entries, views, dashboards. Soft delete via `alive`. Realtime, sidebar, and trash plumbing are shared by all kinds — **never add parallel storage for a new kind**, widen the `type IN (...)` filter in `db::blocks::list_page_tree` instead.

*Wire strings vs enums*

The `db/` layer takes canonical wire strings (`"table"`, `"kanban"`, `"owner"`, `"user"`) so it stays kind-agnostic. The enum ↔ wire mapping lives in services (`view_service::view_type_wire_str`, `Relation::from_wire_str`). Unknown values **skip with a warning**, they never panic — a future version can add a role name without a schema migration.

`relation` and `subject_type` are TEXT columns for exactly this reason. Do not convert them to Postgres ENUMs.

*Serde posture*

- New optional fields: `skip_serializing_if = "Option::is_none"` so existing rows round-trip bit-identically.
- New required fields on stored structs: `#[serde(default = "...")]` so older rows still deserialise (`WidgetLayoutEntry.config`).
- Request bodies: `deny_unknown_fields`. A stray client field must 400, never be silently dropped.

**Tickets** : none open
