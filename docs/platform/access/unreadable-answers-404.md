# Unreadable answers 404

**State** : settled · 2026-09-10

**Resolves** : [What a person cannot read looks missing](../../rules/access/unreadable-looks-missing.md)

**Solution** : Reads never answer 403, which is kept for a visible object and too small a role.

**Diagram** :

```text
read denied -> 404
mutation, role too small -> 403
```

**How** : An object the caller cannot read returns **404**, identical to a non-existent object. No existence leak. A guest out of scope sees exactly what a stranger sees.

`403` is reserved for *authenticated and visible but insufficient role* on a mutation (grant/revoke/share).

**Tickets** : none open
