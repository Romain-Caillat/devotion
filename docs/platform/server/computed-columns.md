# Computed columns

**State** : settled · 2026-09-25

**Resolves** : [Figures count only what the reader sees](../../rules/data/figures-count-only-what-the-reader-sees.md)

**Solution** : Formulas and rollups are recomputed on each read, after hidden relations are removed for that reader.

**Diagram** :

```text
entries -> hide unreadable -> compute -> answer
```

**How** : Formula and rollup values are recomputed on every read and never written to `blocks.properties`. Every path that returns entries goes through `view_service::list_filtered_entries(pool, viewer, …)` or `compute_service::with_computed_values`, **after** hidden relations are stripped for that reader: a path that skips it drops the cells, a path that computes before stripping leaks rollup counts of entries the reader cannot see. Page history stores raw values only; the export's CSV carries the values computed for the exporting reader, its `devotion-blocks.json` stays raw.

*IEEE-754 sums in a finance product*

Client-side aggregation reduces over JS doubles. Sums approaching 2^53 lose precision silently. The fix is SQL-side aggregation with `NUMERIC`, not more JS.

Reference: [computed-columns.md](../../computed-columns.md).

**Tickets** : none open
