# Permission graph upkeep

**State** : settled · 2026-09-10

**Resolves** : [Rights follow the page tree](../../rules/access/rights-follow-the-page-tree.md)

**Solution** : What the graph does not do on its own: boot order, last owner, deletion.

**Diagram** :

```text
boot: build graph -> backfill owners
delete block -> delete tuples and links
```

**How** : `PermissionGraph::build_from_db` must run **before** the orphan-owner backfill, so the graph reflects the post-backfill state on the same boot.

The backfill targets root blocks only (`parent_id IS NULL`) — descendants inherit. It refuses to guess with more than one user in the table (warn + skip); a multi-user install runs the equivalent SQL manually with a chosen owner.

*Last-owner protection is direct-level only*

Revoking the only *direct* user-owner tuple on an object is refused. Inheritance from a parent does **not** count as protection. Conscious v1 narrowing; the parent-chain-aware variant is a future enhancement.

*No foreign keys on `object_id`*

Neither `permissions` nor `share_tokens` has an FK to `blocks(id)`, because the model allows future non-block object types (`view`, ...) which an FK would forbid. **Consequence:** deleting a block must explicitly delete its tuples and share tokens. There is no CASCADE to save you.

**Tickets** : none open
