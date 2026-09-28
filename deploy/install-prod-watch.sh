#!/usr/bin/env bash
# Install (or update) the continuous-deployment timer on the Proxmox
# host: deploy/prod-watch.sh every 5 minutes. Re-run after changing
# prod-watch.sh. Remove: systemctl disable --now devotion-prod-watch.timer
set -euo pipefail
cd "$(dirname "$0")"

install -m 0755 prod-watch.sh /usr/local/sbin/devotion-prod-watch

cat > /etc/systemd/system/devotion-prod-watch.service <<'EOF'
[Unit]
Description=Devotion: deploy the latest green commit to production
After=network-online.target pve-guests.service
Wants=network-online.target

[Service]
Type=oneshot
ExecStart=/usr/local/sbin/devotion-prod-watch
# A release build of the server takes several minutes.
TimeoutStartSec=1h
EOF

cat > /etc/systemd/system/devotion-prod-watch.timer <<'EOF'
[Unit]
Description=Devotion: check for a new green commit every 5 minutes

[Timer]
OnBootSec=5min
OnUnitInactiveSec=5min

[Install]
WantedBy=timers.target
EOF

systemctl daemon-reload
systemctl enable --now devotion-prod-watch.timer
echo "Installed. Logs: journalctl -u devotion-prod-watch -f"
