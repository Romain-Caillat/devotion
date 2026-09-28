# Continuous deployment

Every commit on `main` that passes CI reaches production on its own,
after a backup, with an automatic rollback if it does not come up.

```
push main ─► CI (backend tests, frontend build + tests)
               │ green
               ▼
           promote job: fast-forwards branch `prod` to that commit
               │
Proxmox host, every 5 min: devotion-prod-watch (systemd timer)
               │ prod ≠ what PCT 104 runs
               ▼
   git bundle ─pct push─► PCT 104: /usr/local/sbin/devotion-update
                           1. devotion-server backup    (fails → stop)
                           2. checkout + docker build   (fails → stop)
                           3. up --wait (healthcheck)   (fails → rollback)
```

## Pieces

| Piece | Where | Role |
| --- | --- | --- |
| `.github/workflows/ci.yml` | GitHub | `backend` + `frontend` gate; `promote` moves `prod`. `quality` (fmt, clippy, lint, knip, gitleaks) runs but does not block. |
| `deploy/prod-watch.sh` | Proxmox host, `/usr/local/sbin/devotion-prod-watch` | Polls `prod`, ships the commit to PCT 104. The host holds the GitHub key; PCT 104 has none. |
| `deploy/update.sh` | PCT 104, `/usr/local/sbin/devotion-update` | Backup, build, start, rollback. Taken from the commit being deployed. |
| `deploy/install-prod-watch.sh` | run once on the host | Installs the script and the timer. |

## Behaviour worth knowing

- **Red main never deploys.** `prod` only moves when both gating jobs
  pass, and only fast-forward: a late CI run cannot move production back.
- **Images are tagged `git-<sha>`** (`DEVOTION_VERSION` in `.env`). The
  running version and the one before it are kept; older ones are removed.
- **Rollback restores the pre-update backup**, because the new version
  may already have migrated the database. Writes made during the few
  minutes of a failed update are lost. The restore moves the uploads
  aside to `uploads.pre-restore-<date>`; clean those up now and then.
- **A failed commit is not retried** (each try costs a backup and a
  restore). The next green commit is. To retry the same commit:
  `rm /var/lib/devotion-prod-watch/failed` on the host.
- **Local edits to tracked files in `/opt/devotion` block the update**
  (they would be lost). `.env` and `docker-compose.override.yml` are
  untracked and survive.

## Everyday commands (on the Proxmox host)

```bash
journalctl -u devotion-prod-watch -f              # follow deployments
systemctl start devotion-prod-watch               # check right now
systemctl disable --now devotion-prod-watch.timer # pause deployments
systemctl enable --now devotion-prod-watch.timer  # resume
```

Deploying a specific commit by hand is the same thing the timer does:
`pct exec 104 -- devotion-update <git-source> <commit>`.
