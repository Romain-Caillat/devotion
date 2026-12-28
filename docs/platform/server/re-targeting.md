# Re-targeting is destroy and recreate

**State** : settled · 2026-09-10

**Resolves** : [Everything is a block](../../rules/data/one-block-model.md)

**Solution** : A relation's target and a widget's type cannot change after creation: the field is refused.

**Diagram** :

```text
change target -> 400
```

**How** : Changing a Relation property's target collection, or a widget's type, would orphan existing cell values. Both are **destroy-and-recreate** by design, and the request bodies reject the field outright (hard 400) rather than offering a half-working path. Revisit only with a real UX for the orphan flow.

**Tickets** : none open
