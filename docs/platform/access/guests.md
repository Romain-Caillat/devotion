# Guests

**State** : settled · 2026-09-10

**Resolves** : [Everything is closed unless opened](../../rules/access/closed-by-default.md)

**Solution** : A share link's token carries its own scope, read-only.

**Diagram** :

```text
token -> scoped blocks -> descendants
```

**How** : A guest has no `users` row and no tuple. Authorization is the share token's `scoped_blocks` list, resolved by `can_guest_access` — same parents walk as `can_access`, but checking scope membership instead of tuples. True iff the target is a scoped block or a descendant of one. Guests are read-only; `ensure_can_write` returns 404 for any guest.

**Tickets** : none open
