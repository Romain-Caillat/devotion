#!/usr/bin/env bash
# Devotion — update an installation to a given commit, with a backup
# first and an automatic rollback if the new version does not come up.
# The scripted form of docs/install.md, "Update" and "Roll back".
#
#   deploy/update.sh <git-source> <commit>
#
# <git-source> is anything `git fetch` accepts (a bundle file, a remote).
# Run as root, from anywhere: DEVOTION_DIR (default /opt/devotion) is the
# checkout that holds .env.
#
# Steps, and what a failure at each one leaves behind:
#   1. backup            fails -> nothing touched, the old version runs
#   2. checkout + build  fails -> checkout restored, the old version runs
#   3. start new version fails -> rollback: old images, pre-update backup
#                                 restored, old version started again
#
# Images are tagged git-<short sha> (DEVOTION_VERSION in .env), so the
# previous version's images are still there for step 3. Older ones are
# pruned after a successful update.
#
# Exit codes: 0 updated (or already there), 1 failed with the old version
# still running, 2 failed AND the rollback failed (needs a human).
set -euo pipefail

SOURCE="${1:?usage: update.sh <git-source> <commit>}"
TARGET="${2:?usage: update.sh <git-source> <commit>}"
DIR="${DEVOTION_DIR:-/opt/devotion}"
WAIT_TIMEOUT="${DEVOTION_UPDATE_WAIT_TIMEOUT:-300}"
MIN_FREE_GB="${DEVOTION_UPDATE_MIN_FREE_GB:-4}"

cd "$DIR"
exec 9> /run/devotion-update.lock
flock -n 9 || { echo "Another update is running." >&2; exit 1; }

log() { echo "[$(date '+%F %T')] $*"; }

get_var() {
  awk -v k="$1" 'index($0, k "=") == 1 { print substr($0, length(k) + 2) }' .env | tail -n 1
}
# Same as deploy/install.sh: replace KEY=... whatever the value holds.
set_var() {
  local key="$1" value="$2" tmp
  tmp="$(mktemp)"
  awk -v k="$key" -v v="$value" 'BEGIN { done = 0 }
    index($0, k "=") == 1 { print k "=" v; done = 1; next }
    { print }
    END { if (!done) print k "=" v }' .env > "$tmp"
  cat "$tmp" > .env
  rm -f "$tmp"
}

git fetch --quiet "$SOURCE" "$TARGET"
TARGET="$(git rev-parse --verify "$TARGET^{commit}")"
PREV_SHA="$(git rev-parse HEAD)"
PREV_VERSION="$(get_var DEVOTION_VERSION)"
PREV_VERSION="${PREV_VERSION:-local}"
NEW_VERSION="git-$(git rev-parse --short=12 "$TARGET")"

if [ "$TARGET" = "$PREV_SHA" ] && [ "$PREV_VERSION" = "$NEW_VERSION" ]; then
  log "Already at $NEW_VERSION."
  exit 0
fi
# Tracked files edited in place would be silently lost by the checkout.
if ! git diff --quiet HEAD; then
  log "Local changes to tracked files in $DIR; refusing to update:" >&2
  git status --short --untracked-files=no >&2
  exit 1
fi

log "Updating $PREV_VERSION ($PREV_SHA) -> $NEW_VERSION ($TARGET)"

# ------------------------------------------------------------ 1. backup
log "Backing up…"
backup_out="$(docker compose exec -T server devotion-server backup)" || {
  log "Backup failed; nothing changed." >&2
  exit 1
}
echo "$backup_out"
# "Backup written: /backups/devotion-….tar.age (123 bytes)"
ARCHIVE="$(sed -n 's/^Backup written: \(.*\) ([0-9]* bytes)$/\1/p' <<< "$backup_out")"
[ -n "$ARCHIVE" ] || { log "Could not read the archive name; nothing changed." >&2; exit 1; }
log "Backup: $ARCHIVE"

# ---------------------------------------------------- 2. checkout + build
free_gb() { df -P --block-size=1G / | awk 'NR == 2 { print $4 }'; }
if [ "$(free_gb)" -lt "$MIN_FREE_GB" ]; then
  log "Low disk space ($(free_gb) GB free); clearing the build cache."
  docker builder prune -af > /dev/null
fi

git checkout --quiet --detach "$TARGET"
log "Building $NEW_VERSION…"
if ! DEVOTION_VERSION="$NEW_VERSION" docker compose build --quiet; then
  log "Build failed; back to $PREV_SHA, the old version keeps running." >&2
  git checkout --quiet --detach "$PREV_SHA"
  exit 1
fi

# ------------------------------------------------------- 3. start it up
set_var DEVOTION_VERSION "$NEW_VERSION"
log "Starting $NEW_VERSION…"
if docker compose up -d --wait --wait-timeout "$WAIT_TIMEOUT"; then
  log "Updated to $NEW_VERSION."
  # Keep the running version and the one before it; drop the rest.
  docker images --format '{{.Repository}}:{{.Tag}}' \
    | grep -E '^devotion-(server|web):' \
    | grep -vE ":($NEW_VERSION|$PREV_VERSION)\$" \
    | xargs -r docker rmi > /dev/null || true
  docker builder prune -f --filter until=72h > /dev/null || true
  exit 0
fi

log "$NEW_VERSION did not come up healthy. Rolling back to $PREV_VERSION." >&2
docker compose logs --tail 80 server >&2 || true

rollback() {
  git checkout --quiet --detach "$PREV_SHA"
  set_var DEVOTION_VERSION "$PREV_VERSION"
  docker compose stop server
  # The new version may already have migrated the database, which the
  # old one refuses to start on: go back to the pre-update backup.
  docker compose run --rm -T server devotion-server restore "$ARCHIVE" --force
  docker compose up -d --wait --wait-timeout "$WAIT_TIMEOUT"
}
if rollback; then
  log "Rolled back to $PREV_VERSION from $ARCHIVE." >&2
  exit 1
fi
log "ROLLBACK FAILED. Pre-update backup: $ARCHIVE (docs/install.md, \"Roll back\")." >&2
exit 2
