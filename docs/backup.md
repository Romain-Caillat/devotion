# Backup and restore

Devotion backs itself up automatically. Each backup is one encrypted
archive holding everything needed to rebuild the installation: the
database, every uploaded file, and the token signing key (so share
links and sessions keep working after a restore).

A backup is for rebuilding this installation. To take your data to
another tool, use **Export my data** instead ([export.md](export.md)):
open formats, not encrypted, not restorable.

## Turn it on

Set these on the server (compose reads them from `.env`):

| Variable | Default | Meaning |
| --- | --- | --- |
| `DEVOTION_BACKUP_PASSPHRASE` | — | Encrypts every archive. **Required**: without it nothing is backed up and the sidebar says "Backups off". |
| `DEVOTION_BACKUP_HOST_DIR` | `./backups` | Compose only: host folder the archives land in. |
| `DEVOTION_BACKUP_DIR` | `./backups` | Outside compose: folder the archives land in. |
| `DEVOTION_BACKUP_INTERVAL_HOURS` | `24` | Time between two backups. |
| `DEVOTION_BACKUP_KEEP` | `14` | Number of archives kept; older ones are deleted. |
| `DEVOTION_PG_BIN_DIR` | `$PATH` | Folder holding `pg_dump` / `pg_restore` (client 17 or newer). The Docker image ships them. |

⚠️ **Losing the passphrase makes every backup unreadable.** Keep it in
a password manager, not only on the machine being backed up.

⚠️ **Put the backup folder on another disk** (NAS mount, USB drive, a
folder synced to another machine). A backup on the disk that fails does
not help.

## What you see

The bottom of the sidebar shows when the last backup succeeded. It
turns amber when backups are off or have not succeeded for two
intervals, and red when the latest attempt failed. Hovering it gives
the reason.

A backup that lacks disk space is refused before anything is written,
and the failure shows in the sidebar. Archives are written under a
temporary name and renamed at the end, so a crash never leaves a
truncated archive that looks valid.

Every archive is read back before it counts: decrypted to the last byte,
and its database read in full by `pg_restore`. One that fails is thrown
away, the older ones are kept, and the sidebar turns red. This does not
replace a real restore on another machine, worth trying once a year.

## Back up now

```bash
devotion-server backup                              # in the container / release build
cargo run --manifest-path back/Cargo.toml -- backup # from a checkout
```

## Restore

1. **Stop the server.** It keeps permissions and live-editing state in
   memory; it must start fresh on the restored data.
2. Point the environment at the target installation (`DATABASE_URL`,
   `DEVOTION_FILE_STORAGE`) and set `DEVOTION_BACKUP_PASSPHRASE` to the
   passphrase the archive was made with.
3. Run:

   ```bash
   devotion-server restore /backups/devotion-20260925-125817.tar.age
   ```

   A blank installation (migrations applied, bootstrap user, no pages)
   is replaced without asking. An installation that already holds pages
   or files is refused unless you add `--force`; with `--force` the
   database content is replaced and the existing uploads are moved
   aside to `uploads.pre-restore-<date>`, never deleted.
4. If the command warns about `DEVOTION_TOKEN_HMAC_KEY`, set the value
   it prints before starting the server; otherwise share links from the
   backup stop working and everyone has to sign in again.
5. Start the server.

With compose:

```bash
docker compose stop server
docker compose run --rm server devotion-server restore /backups/<archive>
docker compose start server
```

## Opening an archive without Devotion

Archives are standard `age` files wrapping a tar stream:

```bash
age -d devotion-20260925-125817.tar.age | tar -x
```

This yields `manifest.json`, `db.dump` (a `pg_dump` custom-format dump,
readable with `pg_restore`), `uploads/` and `secrets/token_hmac_key`.

## Limits

- The disk-space checks cover backups and uploads. They do not stop
  PostgreSQL itself from running out of space when the database disk
  is shared with something else that fills it.
- Sending archives to another machine is up to the folder you choose
  (mount or sync); Devotion does not upload them anywhere itself.
