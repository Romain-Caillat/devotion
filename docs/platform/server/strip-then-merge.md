# Strip-then-merge on JSONB properties

**State** : settled · 2026-09-10

**Resolves** : [A write keeps what it does not own](../../rules/data/writers-keep-what-they-do-not-own.md)

**Solution** : A partial update strips the keys it owns and merges the rest back.

**Diagram** :

```text
properties - owned keys || new values
```

**How** : Any partial update of `blocks.properties` must strip the keys it owns and merge the rest back **preserving every other key**. Getting this wrong causes silent data loss on `title` or `schema`.

Canonical implementations: `set_view_config` (also strips `hiddenProperties` and `hiddenOptions`; a new view key goes in its strip list, in `set_view_config_any_state_in_tx`'s and in `view_service::CONFIG_KEYS`), `set_collection_active_view_raw`, `write_layout_in_tx`.

**Tickets** : none open
