#!/bin/sh
# Devotion — start of the web container (Caddy). See docs/install.md.
#
# Picks where the HTTPS certificate comes from (DEVOTION_TLS), writes it
# into /etc/caddy/tls.caddy (imported by the Caddyfile), then runs Caddy.
#
#   internal         Caddy's own local authority (the default);
#   an email         a Let's Encrypt certificate Caddy obtains itself;
#   files            certificate files placed by someone else in
#                    /etc/devotion/tls (cert.pem = full chain, key.pem).
#                    They are checked every DEVOTION_TLS_RELOAD_SECONDS
#                    (default 300) and Caddy reloads when they change.
#                    For an immediate reload after copying new files:
#                    docker compose exec web caddy reload --force \
#                      --config /etc/caddy/Caddyfile --adapter caddyfile
set -eu

CERT=/etc/devotion/tls/cert.pem
KEY=/etc/devotion/tls/key.pem
SNIPPET=/etc/caddy/tls.caddy
CONFIG=/etc/caddy/Caddyfile

mode="${DEVOTION_TLS:-internal}"
case "$mode" in
  *[[:space:]\{\}\"\'\\]*)
    echo "DEVOTION_TLS must be internal, files or an email address, got: $mode" >&2
    exit 1
    ;;
esac

fingerprint() {
  cat "$CERT" "$KEY" 2>/dev/null | md5sum
}

if [ "$mode" = files ]; then
  # Wait rather than crash-loop: the first copy may not be there yet.
  while [ ! -s "$CERT" ] || [ ! -s "$KEY" ]; do
    echo "DEVOTION_TLS=files: waiting for $CERT and $KEY" >&2
    sleep 30
  done
  printf 'tls %s %s\n' "$CERT" "$KEY" > "$SNIPPET"

  interval="${DEVOTION_TLS_RELOAD_SECONDS:-300}"
  (
    last=$(fingerprint)
    while sleep "$interval"; do
      now=$(fingerprint)
      [ "$now" = "$last" ] && continue
      [ -s "$CERT" ] && [ -s "$KEY" ] || continue
      # A half-copied pair (new certificate, old key) fails to load:
      # Caddy keeps serving the previous one and the next pass retries.
      if caddy reload --force --config "$CONFIG" --adapter caddyfile; then
        last=$now
        echo "certificate files changed: Caddy reloaded"
      else
        echo "certificate files changed but did not load; still serving the previous ones" >&2
      fi
    done
  ) &
else
  printf 'tls %s\n' "$mode" > "$SNIPPET"
fi

exec caddy run --config "$CONFIG" --adapter caddyfile
