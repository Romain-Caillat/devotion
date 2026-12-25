#!/bin/bash
# Devotion — deploy the latest commit on main to production.
# Runs on the Proxmox host from cron, every 5 minutes, installed with
#   install -m 0755 deploy/prod-deploy.sh /usr/local/sbin/devotion-deploy
# and this crontab line:
#
#   */5 * * * * /usr/local/sbin/devotion-deploy >> /var/log/devotion-deploy.log 2>&1
#
# Follows main directly, like party-games: CI is not waited for. The host holds the GitHub key and PCT 104
# does not, so the code travels as a git bundle. In PCT 104: backup
# first (no backup, no deploy), then `docker compose up -d --build`.
# The backup runs in its own container, so a server that crashes at start
# cannot block the commit that fixes it.
# Rolling back is manual: docs/install.md, "Roll back".
set -euo pipefail

CTID=104
PROD_DIR=/opt/devotion
REMOTE=git@github.com:Romain-Caillat/devotion.git
BRANCH=main
MIRROR=/var/lib/devotion-deploy/mirror.git
# A commit that failed to deploy is not retried: each try takes a backup,
# and a loop of them would rotate the good ones out (DEVOTION_BACKUP_KEEP).
# The next commit on main is tried. Retry the same one: rm this file.
FAILED=/var/lib/devotion-deploy/failed
# What prod really runs, written only after a success. The checkout in
# PCT 104 moves before the build: after a failure it names a commit that
# is not running.
DEPLOYED=/var/lib/devotion-deploy/deployed

log() { echo "[$(date '+%Y-%m-%d %H:%M:%S')] $*"; }

exec 9> /run/devotion-deploy.lock
flock -n 9 || exit 0

[ -d "$MIRROR" ] || git init --quiet --bare "$MIRROR"
git -C "$MIRROR" fetch --quiet "$REMOTE" "+refs/heads/$BRANCH:refs/heads/$BRANCH"

[ -s $DEPLOYED ] || /usr/sbin/pct exec $CTID -- git -C $PROD_DIR rev-parse HEAD > $DEPLOYED
CURRENT=$(cat $DEPLOYED)
REMOTE_SHA=$(git -C "$MIRROR" rev-parse "refs/heads/$BRANCH")
[ "$CURRENT" = "$REMOTE_SHA" ] && exit 0
[ "$REMOTE_SHA" = "$(cat $FAILED 2>/dev/null)" ] && exit 0

log "New commit detected: $CURRENT -> $REMOTE_SHA"

git -C "$MIRROR" bundle create --quiet /tmp/devotion.bundle "refs/heads/$BRANCH"
/usr/sbin/pct push $CTID /tmp/devotion.bundle /root/devotion.bundle
rm -f /tmp/devotion.bundle

echo "$REMOTE_SHA" > $FAILED
if ! /usr/sbin/pct exec $CTID -- bash -euo pipefail -c "
  cd $PROD_DIR
  echo 'Backing up...'
  docker compose run --rm -T server devotion-server backup
  git fetch --quiet /root/devotion.bundle $BRANCH
  git checkout --quiet --detach $REMOTE_SHA
  echo 'Rebuilding and redeploying...'
  DEVOTION_COMMIT=$REMOTE_SHA docker compose up -d --build --wait
  docker image prune -f > /dev/null
  docker builder prune -f --filter until=72h > /dev/null
"; then
  # A build that filled the disk must not leave it full for the next one.
  /usr/sbin/pct exec $CTID -- docker builder prune -af > /dev/null || true
  log "Deploy FAILED: $REMOTE_SHA (not retried; see above)"
  exit 1
fi

echo "$REMOTE_SHA" > $DEPLOYED
rm -f $FAILED
log "Deploy done: $REMOTE_SHA"
