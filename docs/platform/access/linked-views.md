# Linked views

**State** : settled · 2026-09-27

**Resolves** : [What a person cannot read looks missing](../../rules/access/unreadable-looks-missing.md)

**Solution** : A linked view is readable only by who reads both its page and its source database.

**Diagram** :

```text
read(page) AND read(source)
```

**How** : A `linked-view` block (databases/embed-linked-views) is a child of its host page, so the graph lets any page reader through. Every handler taking an arbitrary block id calls `Access::linked_view_gate` **before** its role check (404, never a 403 that confirms it exists); GraphQL uses `read_gate_single` / `retain_readable_linked_views`, the subscription re-checks `linked-view` events. A new route taking a block id must do the same. A linked view is never a grant or share-link target.

**Tickets** : none open
