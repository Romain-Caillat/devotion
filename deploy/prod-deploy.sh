#!/bin/bash
# Devotion — deploy the latest green commit to production.
# Runs on the Proxmox host from cron, every 5 minutes, installed with
#   install -m 0755 deploy/prod-deploy.sh /usr/local/sbin/devotion-deploy
# and this crontab line:
#
#   */5 * * * * /usr/local/sbin/devotion-deploy >> /var/log/devotion-deploy.log 2>&1
#
# Follows the `prod` branch, which CI moves only when main is green
# (.github/workflows/ci.yml). The host holds the GitHub key and PCT 104
# does not, so the code travels as a git bundle. In PCT 104: backup
# first (no backup, no deploy), then `docker compose up -d --build`.
# Rolling back is manual: docs/install.md, "Roll back".
set -euo pipefail

CTID=104
PROD_DIR=/opt/devotion
REMOTE=git@github.com:Les-Best/devotion.git
BRANCH=prod
MIRROR=/var/lib/devotion-deploy/mirror.git

log() { echo "[$(date '+%Y-%m-%d %H:%M:%S')] $*"; }

exec 9> /run/devotion-deploy.lock
flock -n 9 || exit 0

[ -d "$MIRROR" ] || git init --quiet --bare "$MIRROR"
git -C "$MIRROR" fetch --quiet "$REMOTE" "+refs/heads/$BRANCH:refs/heads/$BRANCH"

CURRENT=$(/usr/sbin/pct exec $CTID -- git -C $PROD_DIR rev-parse HEAD)
REMOTE_SHA=$(git -C "$MIRROR" rev-parse "refs/heads/$BRANCH")
[ "$CURRENT" = "$REMOTE_SHA" ] && exit 0

log "New commit detected: $CURRENT -> $REMOTE_SHA"

git -C "$MIRROR" bundle create --quiet /tmp/devotion.bundle "refs/heads/$BRANCH"
/usr/sbin/pct push $CTID /tmp/devotion.bundle /root/devotion.bundle
rm -f /tmp/devotion.bundle

/usr/sbin/pct exec $CTID -- bash -euo pipefail -c "
  cd $PROD_DIR
  echo 'Backing up...'
  docker compose exec -T server devotion-server backup
  git fetch --quiet /root/devotion.bundle $BRANCH
  git checkout --quiet --detach $REMOTE_SHA
  echo 'Rebuilding and redeploying...'
  docker compose up -d --build --wait
  docker image prune -f > /dev/null
  docker builder prune -f --filter until=72h > /dev/null
"

log "Deploy done: $REMOTE_SHA"
