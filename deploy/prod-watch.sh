#!/usr/bin/env bash
# Devotion — continuous deployment, the Proxmox host side.
#
# Polls the `prod` branch on GitHub (moved by CI only when main is green,
# see .github/workflows/ci.yml) and, when it points at a new commit,
# hands that commit to the production container, which backs up,
# builds, starts and rolls back on its own (deploy/update.sh).
#
# Runs on the host because the host holds the GitHub SSH key; the
# production container has no access to GitHub. The code travels as a
# git bundle pushed with `pct push`. Installed by deploy/install-prod-watch.sh
# as a systemd timer; logs: journalctl -u devotion-prod-watch.
#
# A commit whose deployment failed is not retried (every attempt costs a
# backup and a restore); the next green commit on main is. To retry the
# same one: rm "$STATE_DIR/failed".
set -euo pipefail

CTID="${DEVOTION_CTID:-104}"
REMOTE="${DEVOTION_REMOTE:-git@github.com:Les-Best/devotion.git}"
BRANCH="${DEVOTION_BRANCH:-prod}"
PROD_DIR="${DEVOTION_PROD_DIR:-/opt/devotion}"
STATE_DIR="${DEVOTION_STATE_DIR:-/var/lib/devotion-prod-watch}"
MIRROR="$STATE_DIR/mirror.git"

mkdir -p "$STATE_DIR"
exec 9> "$STATE_DIR/lock"
flock -n 9 || exit 0

target="$(git ls-remote "$REMOTE" "refs/heads/$BRANCH" | cut -f1)"
[ -n "$target" ] || { echo "No $BRANCH branch on $REMOTE yet."; exit 0; }

current="$(pct exec "$CTID" -- git -C "$PROD_DIR" rev-parse HEAD)"
[ "$target" = "$current" ] && exit 0
if [ "$target" = "$(cat "$STATE_DIR/failed" 2>/dev/null)" ]; then
  exit 0
fi

echo "prod: $current -> $target"
[ -d "$MIRROR" ] || git init --quiet --bare "$MIRROR"
git -C "$MIRROR" fetch --quiet "$REMOTE" "+refs/heads/$BRANCH:refs/heads/$BRANCH"

bundle="$STATE_DIR/devotion.bundle"
git -C "$MIRROR" bundle create --quiet "$bundle" "refs/heads/$BRANCH"
pct push "$CTID" "$bundle" /root/devotion-deploy.bundle
# The update script comes from the commit being deployed, so a fix to
# it takes effect on its own first deployment.
git -C "$MIRROR" show "$target:deploy/update.sh" > "$STATE_DIR/update.sh"
pct push "$CTID" "$STATE_DIR/update.sh" /usr/local/sbin/devotion-update --perms 0755

set +e
pct exec "$CTID" -- env DEVOTION_DIR="$PROD_DIR" \
  /usr/local/sbin/devotion-update /root/devotion-deploy.bundle "$target"
status=$?
set -e

case "$status" in
  0) rm -f "$STATE_DIR/failed"; echo "Deployed $target." ;;
  2) echo "$target" > "$STATE_DIR/failed"
     echo "DEPLOY FAILED AND ROLLBACK FAILED for $target: production needs a look." >&2 ;;
  *) echo "$target" > "$STATE_DIR/failed"
     echo "Deploy of $target failed; the previous version is running." >&2 ;;
esac
exit "$status"
