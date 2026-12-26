# Editor

**State** : settled · 2026-09-10

**Resolves** : [No edit is lost in silence](../../rules/data/no-edit-lost-in-silence.md)

**Solution** : Plate is used as published, customised through plugins and components we own.

**Diagram** :

```text
platejs (upstream) + plugins/ + ui/
```

**How** : The runtime is 100% upstream `platejs` + `@platejs/*`. The customisation surface is `front/src/components/editor/plugins/` (kit glue) and `front/src/components/ui/` (scaffolded from Plate's shadcn registry, then owned). Expect churn there on upgrade, none in business logic.

- **Plate releases the whole package graph as one major.** Never bump piecemeal — a partial bump leaves stale peer ranges and breaks at runtime.
- **Plugins cannot be lazy-loaded.** `usePlateEditor({ plugins })` builds the schema once at mount; runtime registration would need an editor remount (losing focus and undo history) or upstream support that does not exist. Route-level splitting is the only lever.
- `@platejs/autoformat` is deprecated upstream: markdown shortcuts move to per-plugin `inputRules`. That rewrite is the single biggest cost of the version bump.

**Tickets** : [`trials/try-screens-on-a-computer`](../../tickets/trials/try-screens-on-a-computer.md)
