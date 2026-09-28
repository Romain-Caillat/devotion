# Continuous deployment

Every commit on `main` that passes CI reaches production on its own,
after a backup. Same shape as party-games: a cron script on the
Proxmox host.

```
push main ─► CI: backend tests + frontend build/tests
               │ green
               ▼
           `promote` job fast-forwards branch `prod`
               │
Proxmox host, cron */5: /usr/local/sbin/devotion-deploy (deploy/prod-deploy.sh)
               │ prod ≠ what PCT 104 runs
               ▼
   git bundle ─pct push─► PCT 104 /opt/devotion:
                           devotion-server backup   (fails → nothing deployed)
                           checkout + docker compose up -d --build --wait
```

- **Red main never deploys.** The `quality` job (fmt, clippy, lint,
  gitleaks) runs but does not gate; add it to `promote.needs` once green.
- **The host fetches, not PCT 104**: only the host has the GitHub key.
- **No automatic rollback.** A failed deploy is logged and retried every
  5 minutes; the backup taken just before is in `DEVOTION_BACKUP_HOST_DIR`.
  Rolling back by hand: [install.md](install.md), "Roll back".
- Updating the script: `install -m 0755 deploy/prod-deploy.sh /usr/local/sbin/devotion-deploy`
  on the host.

```bash
tail -f /var/log/devotion-deploy.log   # on the host
```

Pause: comment the `devotion-deploy` line out of the host's `crontab -e`.
