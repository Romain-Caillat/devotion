# Text search and case

**State** : settled · 2026-09-10

**Resolves** : no product rule, a build constraint

**Solution** : One escaping rule for LIKE and one case rule for names, shared by every caller.

**Diagram** :

```text
100% -> 100\% ESCAPE '\'
```

**How** : Search resolvers escape `\`, `%`, `_` with `ESCAPE '\'`. A user query of `100%` must match a literal-`%` row, not widen the match. `db::blocks::search_pages` is the reference; any new search path copies it verbatim.

*Case folding is not Unicode-aware*

Property lookups use `to_lowercase()`, which is wrong for Turkish-i and friends. Known and accepted; do not "fix" one call site in isolation — the whole family moves together or not at all.

**Tickets** : [`platform/search-page-text`](../../tickets/platform/search-page-text.md)
