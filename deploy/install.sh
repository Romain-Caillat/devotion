#!/usr/bin/env bash
# Devotion — first install, in one command (docs/install.md).
#
#   ./deploy/install.sh              ask the address, write .env, start
#   ./deploy/install.sh --no-start   only write .env
#
# Non-interactive: set DEVOTION_DOMAIN (and DEVOTION_ACME_EMAIL for a
# public Let's Encrypt certificate) in the environment beforehand.
#
# An existing .env is never overwritten: re-running the script only
# starts (or updates) the stack.
set -euo pipefail

cd "$(dirname "$0")/.."
ENV_FILE=.env
TEMPLATE=.env.production.example
START=1
[ "${1:-}" = "--no-start" ] && START=0

need() {
  command -v "$1" > /dev/null 2>&1 || { echo "Missing: $1. $2" >&2; exit 1; }
}
need openssl "Install OpenSSL, then run this script again."
if [ "$START" = 1 ]; then
  need docker "Install Docker (https://docs.docker.com/engine/install/), then run this script again."
  docker compose version > /dev/null 2>&1 || {
    echo "Missing: the Docker Compose plugin (docker compose)." >&2
    exit 1
  }
fi

# Replace KEY=... in the env file, whatever the value contains.
set_var() {
  local key="$1" value="$2" tmp
  tmp="$(mktemp)"
  awk -v k="$key" -v v="$value" 'BEGIN { done = 0 }
    index($0, k "=") == 1 { print k "=" v; done = 1; next }
    { print }
    END { if (!done) print k "=" v }' "$ENV_FILE" > "$tmp"
  cat "$tmp" > "$ENV_FILE"
  rm -f "$tmp"
}

get_var() {
  awk -v k="$1" 'index($0, k "=") == 1 { print substr($0, length(k) + 2) }' "$ENV_FILE" | tail -n 1
}

if [ -f "$ENV_FILE" ]; then
  echo "Keeping the existing $ENV_FILE."
else
  domain="${DEVOTION_DOMAIN:-}"
  email="${DEVOTION_ACME_EMAIL:-}"
  if [ -z "$domain" ]; then
    echo "Address people will type to reach Devotion, without https://"
    echo "  a domain name (devotion.example.org), or on a home network"
    echo "  a local name or IP address (devotion.home, 192.168.1.20)."
    read -r -p "Address: " domain
    echo
    echo "Email address for a free public certificate (Let's Encrypt)."
    echo "  Leave empty on a home network: a local certificate is made"
    echo "  instead, which each device trusts once (docs/install.md)."
    read -r -p "Email (optional): " email
  fi
  domain="${domain#https://}"
  domain="${domain#http://}"
  domain="${domain%/}"
  if [ -z "$domain" ]; then
    echo "An address is required." >&2
    exit 1
  fi

  umask 077
  cp "$TEMPLATE" "$ENV_FILE"
  chmod 600 "$ENV_FILE"
  set_var DEVOTION_DOMAIN "$domain"
  set_var DEVOTION_TLS "${email:-internal}"
  set_var POSTGRES_PASSWORD "$(openssl rand -hex 24)"
  set_var DEVOTION_TOKEN_HMAC_KEY "$(openssl rand -base64 32)"
  set_var DEVOTION_SETUP_TOKEN "$(openssl rand -hex 16)"
  set_var DEVOTION_BACKUP_PASSPHRASE "$(openssl rand -base64 24)"
  echo "Wrote $ENV_FILE with fresh secrets."
  echo
  echo "IMPORTANT: copy this backup passphrase somewhere other than this"
  echo "machine (password manager, paper). Without it no backup can be"
  echo "restored:"
  echo
  echo "    $(get_var DEVOTION_BACKUP_PASSPHRASE)"
  echo
fi

backup_dir="$(get_var DEVOTION_BACKUP_HOST_DIR)"
mkdir -p "${backup_dir:-./backups}"

[ "$START" = 0 ] && exit 0

echo "Building Devotion (the first build takes several minutes)…"
docker compose build

# The server runs as an unprivileged user (uid 10001): hand it the
# upload volume and the backup folder. Harmless when already done. The
# service runs without any capability: chown gets the two it needs.
echo "Giving the server its upload and backup folders…"
if ! docker compose run --rm --no-deps --user root --cap-add CHOWN \
    --cap-add DAC_OVERRIDE --entrypoint chown server \
    -R 10001:10001 /data/uploads /backups; then
  echo "Could not hand the backup folder to the server (a network share" >&2
  echo "may refuse it). Make it writable by uid 10001, see docs/install.md," >&2
  echo "\"Folders the server writes to\"." >&2
fi

echo "Starting Devotion…"
docker compose up -d --wait

domain="$(get_var DEVOTION_DOMAIN)"
token="$(get_var DEVOTION_SETUP_TOKEN)"
echo
echo "Devotion is running at https://$domain"
if [ -n "$token" ]; then
  echo "Create the owner account (first start only):"
  echo
  echo "    https://$domain/setup?token=$token"
  echo
else
  echo "First start: the setup code is in the server log:"
  echo "    docker compose logs server | grep setup"
fi
if [ "$(get_var DEVOTION_TLS)" = "internal" ]; then
  echo "The certificate is local: trust it once on each device"
  echo "(docs/install.md, \"Trust the local certificate\")."
fi
