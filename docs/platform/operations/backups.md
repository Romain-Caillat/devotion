# Backups

**State** : settled · 2026-09-25

**Resolves** : [A backup rebuilds everything](../../rules/data/a-backup-rebuilds-everything.md)

**Solution** : An encrypted archive with the signing key, and a status file beside it.

**Diagram** :

```text
*.partial -> renamed when complete
```

**How** : `services/backup_service.rs` (see `docs/backup.md`):

- Run status lives in `status.json` **next to the archives**, never in a table: the sidebar must still tell the truth when the database is what broke. Do not "move it into Postgres".
- Every archive carries `DEVOTION_TOKEN_HMAC_KEY`. Tokens are stored as HMACs, so a restore under a different key silently kills every share link. Restore prints the key to install on mismatch.
- Archives are written as `*.partial` and renamed last; anything that lists backups must ignore `.partial` and `.staging-*`.
- Restore replaces a blank install (no blocks, no uploads) freely and needs `--force` otherwise; old uploads are moved aside, not deleted.

An archive counts only once read back: decrypted to the end, its database read in full by `pg_restore`. A failure keeps the older archives and shows as `BACKUP_CHECK_FAILED`.

Reference: [backup.md](../../backup.md), [continuous-deployment.md](../../continuous-deployment.md), [install.md](../../install.md).

**Tickets** : none open
