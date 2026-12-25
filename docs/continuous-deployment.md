# Continuous deployment

Every commit on `main` reaches production on its own, after a backup.
Same shape as party-games: a cron script on the Proxmox host. CI runs on
GitHub alongside but is **not** waited for.

```
Proxmox host, cron */5: /usr/local/sbin/devotion-deploy (deploy/prod-deploy.sh)
   git fetch main (the host holds the GitHub key; PCT 104 has none)
               │ main ≠ /var/lib/devotion-deploy/deployed (the last success)
               ▼
   git bundle ─pct push─► PCT 104 /opt/devotion:
                           devotion-server backup, in its own container   (fails → nothing deployed)
                           checkout + DEVOTION_COMMIT=<sha> docker compose up -d --build --wait
```

- **No automatic rollback.** A failed deploy is logged and **not retried**
  (each try takes a backup; a loop would rotate the good ones out): the
  next commit on main is. Retry the same one: `rm /var/lib/devotion-deploy/failed`.
  The backup taken just before is in `DEVOTION_BACKUP_HOST_DIR`.
  Rolling back by hand: [install.md](install.md), "Roll back".
- A build that fails leaves the previous version running (compose only
  replaces containers once the images are built).
- Updating the script on the host:
  `install -m 0755 deploy/prod-deploy.sh /usr/local/sbin/devotion-deploy`.
  The cron runs that copy, not the repository's: a change to the script
  only takes effect once it is installed again.

```bash
tail -f /var/log/devotion-deploy.log   # on the host
```

Pause: comment the `devotion-deploy` line out of the host's `crontab -e`.
