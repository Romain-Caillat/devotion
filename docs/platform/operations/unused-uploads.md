# Unused uploads

**State** : settled · 2026-12-25

**Resolves** : [A backup rebuilds everything](../../rules/data/a-backup-rebuilds-everything.md)

**Solution** : A daily sweep deletes a file that no table has named for 30 days.

**Diagram** :

```text
file id in no table for 30 days -> deleted
```

**How** : `upkeep_service` deletes an upload once no table has named its id for 30 days. It searches every table except `NOT_KEEPERS`: a new feature that stores a file id as text, JSON or UUID is covered; one that stores it in `BYTEA`, or inside ciphertext, is not, and would lose its files (File columns are not protectable).

**Tickets** : none open
