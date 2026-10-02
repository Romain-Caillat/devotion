#!/usr/bin/env bash
# capture/sync-mailboxes — end-to-end check against the development fake
# mailbox, through the real routes of a throwaway backend instance.
# Never touches port 5432, port 3333 or the dev database: its own
# database (devotion_e2e_mail on :5436), its own port (3343), its own
# HMAC key, every write under $S. Everything it starts is stopped and
# the database dropped on exit; the logs stay in $S.
#
#     scripts/mail-e2e.sh      # needs the dev PostgreSQL up (bun run db:start)
set -uo pipefail

ROOT=$(cd "$(dirname "$0")/.." && pwd)
S=${E2E_DIR:-${TMPDIR:-/tmp}}/devotion-mail-e2e
PSQL=${DEVOTION_PG_BIN_DIR:-/opt/homebrew/opt/libpq/bin}/psql
[ -x "$PSQL" ] || PSQL=psql
PGBASE=postgres://devotion:devotion_dev@localhost:5436
DB=devotion_e2e_mail
APIPORT=3343
API=http://127.0.0.1:$APIPORT/api
FAKE_PORT=1993
ADDR=demo@devotion.test
PW=devotion-demo-password # the fake's own test value (back/examples/fake_mailbox.rs)

FAIL=0
ok() { echo "  ok   $*"; }
ko() { echo "  FAIL $*"; FAIL=1; }
check() { # check <label> <jq filter that must be true> <json>
  if echo "$3" | jq -e "$2" >/dev/null 2>&1; then ok "$1"; else ko "$1 -> $(echo "$3" | head -c 400)"; fi
}

cleanup() {
  [ -f "$S/server.pid" ] && kill "$(cat "$S/server.pid")" 2>/dev/null
  [ -f "$S/fake.pid" ] && kill "$(cat "$S/fake.pid")" 2>/dev/null
  sleep 1
  "$PSQL" "$PGBASE/postgres" -qc "DROP DATABASE IF EXISTS $DB WITH (FORCE)" >/dev/null 2>&1
  rm -f "$S/server.pid" "$S/fake.pid"
}
trap cleanup EXIT

for p in $APIPORT $FAKE_PORT; do
  lsof -nP -iTCP:$p -sTCP:LISTEN >/dev/null && { echo "port $p is busy, stop what listens there first"; trap - EXIT; exit 1; }
done
rm -rf "$S" && mkdir -p "$S"/{fake,uploads,backups,debug}

echo "== build"
(cd "$ROOT" && cargo build -q -p devotion_back --bin devotion_back --example fake_mailbox) || exit 1
cp "$ROOT/target/debug/devotion_back" "$S/devotion_back"
cp "$ROOT/target/debug/examples/fake_mailbox" "$S/fake_mailbox"

echo "== database $DB on :5436"
"$PSQL" "$PGBASE/postgres" -v ON_ERROR_STOP=1 -qc "DROP DATABASE IF EXISTS $DB WITH (FORCE)" -c "CREATE DATABASE $DB" || exit 1

echo "== fake mailbox on 127.0.0.1:$FAKE_PORT"
"$S/fake_mailbox" --port "$FAKE_PORT" --dir "$S/fake" >"$S/fake.log" 2>&1 &
echo $! >"$S/fake.pid"
for _ in $(seq 1 50); do grep -q "listening" "$S/fake.log" && break; sleep 0.2; done
grep -q "listening" "$S/fake.log" || { cat "$S/fake.log"; exit 1; }

echo "== backend on :$APIPORT"
KEY=$(openssl rand -base64 32)
(cd "$S"; env -i PATH="$PATH" HOME="$HOME" \
  DATABASE_URL="$PGBASE/$DB" PORT=$APIPORT \
  DEVOTION_TOKEN_HMAC_KEY="$KEY" \
  DEVOTION_MAILBOXES_ALLOW_PRIVATE=true \
  DEVOTION_MAILBOXES_DEV_CA_FILE="$S/fake/fake-mailbox-ca.pem" \
  DEVOTION_FILE_STORAGE="$S/uploads" DEVOTION_BACKUP_DIR="$S/backups" \
  DEVOTION_DEBUG_REPORTS_DIR="$S/debug" \
  RUST_LOG=debug \
  ./devotion_back >"$S/server.log" 2>&1 & echo $! >"$S/server.pid")
for _ in $(seq 1 120); do curl -sf "$API/health" >/dev/null && break; sleep 0.5; done
curl -sf "$API/health" >/dev/null || { tail -30 "$S/server.log"; exit 1; }

echo "== two people, one session each (hash = HMAC-SHA256 under the instance key)"
hash() { python3 -c 'import sys,hmac,hashlib,base64;k=base64.b64decode(sys.argv[1]);print(base64.urlsafe_b64encode(hmac.new(k,sys.argv[2].encode(),hashlib.sha256).digest()).decode().rstrip("="))' "$KEY" "$1"; }
rnd() { openssl rand -base64 32 | tr '+/' '-_' | tr -d '=\n'; }
session() { # session <email> -> access token
  local uid tok
  uid=$("$PSQL" "$PGBASE/$DB" -qtAc "INSERT INTO users (email) VALUES ('$1') RETURNING id")
  tok=$(rnd)
  "$PSQL" "$PGBASE/$DB" -qc "INSERT INTO sessions (user_id, refresh_token_hash, access_token_hash, refresh_expires_at, access_expires_at) VALUES ('$uid', '$(hash "$(rnd)")', '$(hash "$tok")', now() + interval '1 day', now() + interval '2 hours')"
  echo "$tok"
}
A=$(session e2e-owner@devotion.test)
B=$(session e2e-other@devotion.test)

# call <token|-> <METHOD> <path> [json body] -> prints "<status> <body>"
call() {
  local auth=() body=()
  [ "$1" != "-" ] && auth=(-H "Authorization: Bearer $1")
  [ -n "${4:-}" ] && body=(-H 'content-type: application/json' --data "$4")
  curl -s -o "$S/out.json" -w '%{http_code}' -X "$2" ${auth[@]+"${auth[@]}"} ${body[@]+"${body[@]}"} "$API$3"
  printf ' '
  cat "$S/out.json"
}
st() { echo "${1%% *}"; }
js() { echo "${1#* }"; }

CONNECT="{\"address\":\"$ADDR\",\"username\":\"$ADDR\",\"password\":\"$PW\",\"host\":\"127.0.0.1\",\"port\":$FAKE_PORT}"
WRONG="{\"address\":\"$ADDR\",\"username\":\"$ADDR\",\"password\":\"not-the-password\",\"host\":\"127.0.0.1\",\"port\":$FAKE_PORT}"

echo "== access"
r=$(call - GET /mailboxes); [ "$(st "$r")" = 401 ] && ok "no session -> 401" || ko "no session -> $r"

echo "== guess"
r=$(call "$A" POST /mailboxes/guess "{\"address\":\"$ADDR\"}")
check "unknown server: host null, port 993" '.data.host == null and .data.port == 993 and .data.provider == null' "$(js "$r")"
r=$(call "$A" POST /mailboxes/guess '{"address":"someone@free.fr"}')
check "Free is not guessed" '.data.host == null and .data.provider == null' "$(js "$r")"
r=$(call "$A" POST /mailboxes/guess '{"address":"someone@gmail.com"}')
check "Gmail guessed" '.data.host == "imap.gmail.com" and .data.port == 993 and .data.provider == "gmail"' "$(js "$r")"
r=$(call "$A" POST /mailboxes/guess '{"address":"not-an-address"}')
[ "$(st "$r")" = 400 ] && check "invalid address -> MAILBOX_INVALID_ADDRESS" '.error.code == "MAILBOX_INVALID_ADDRESS"' "$(js "$r")" || ko "invalid guess -> $r"

echo "== test (nothing stored)"
r=$(call "$A" POST /mailboxes/test "{\"address\":\"$ADDR\",\"password\":\"$PW\",\"host\":\"127.0.0.1\",\"port\":$FAKE_PORT,\"extra\":1}")
[ "$(st "$r")" = 400 ] && ok "unknown field -> 400" || ko "unknown field -> $r"
echo "$r" | grep -q "$PW" && ko "400 body quotes the password" || ok "400 body does not quote the password"
r=$(call "$A" POST /mailboxes/test "$WRONG")
check "wrong password -> {ok:false, error:auth_failed}" '.data.ok == false and .data.error == "auth_failed"' "$(js "$r")"
r=$(call "$A" POST /mailboxes/test "$CONNECT")
check "right password -> {ok:true, error:null}" '.data.ok == true and .data.error == null' "$(js "$r")"
r=$(call "$A" GET /mailboxes)
check "test stored nothing" '.data == []' "$(js "$r")"

echo "== add"
r=$(call "$A" POST /mailboxes "$WRONG")
[ "$(st "$r")" = 400 ] && check "wrong password refused readably" '.error.code == "MAILBOX_AUTH_FAILED" and .error.details.params.error == "auth_failed"' "$(js "$r")" || ko "wrong add -> $r"
r=$(call "$A" POST /mailboxes "$CONNECT")
[ "$(st "$r")" = 201 ] && ok "add -> 201" || ko "add -> $r"
MB=$(js "$r" | jq -r .data.id)
check "Mailbox shape, status pending" '.data | .status == "pending" and .address == "'$ADDR'" and .username == "'$ADDR'" and .host == "127.0.0.1" and .port == '$FAKE_PORT' and (has("message_count") and has("last_synced_at") and has("last_error") and has("created_at"))' "$(js "$r")"
echo "$r" | grep -q "$PW" && ko "add response carries the password" || ok "add response has no password"
r=$(call "$A" POST /mailboxes "$CONNECT")
[ "$(st "$r")" = 400 ] && check "same address twice -> already_added" '.error.code == "MAILBOX_INVALID_ADDRESS" and .error.details.params.error == "invalid_address" and .error.details.params.reason == "already_added"' "$(js "$r")" || ko "duplicate -> $r"

echo "== copy"
r=$(call "$A" POST "/mailboxes/$MB/sync")
check "sync now -> Mailbox" '.data.id == "'$MB'" and (.data.status | IN("syncing","ok"))' "$(js "$r")"
for _ in $(seq 1 60); do
  r=$(call "$A" GET /mailboxes)
  [ "$(js "$r" | jq -r '.data[0].status')" = ok ] && break
  sleep 1
done
check "copy done: 7 mails (5 inbox + 2 sent, the 800-day-old one left out)" '.data | length == 1 and .[0].status == "ok" and .[0].message_count == 7 and .[0].last_error == null and .[0].last_synced_at != null' "$(js "$r")"
echo "$r" | grep -q "$PW" && ko "mailbox list carries the password" || ok "mailbox list has no password"

echo "== list"
r=$(call "$A" GET "/mails?mailbox_id=$MB&folder=inbox")
INBOX=$(js "$r")
check "inbox: 5 mails, last page" '.data.items | length == 5' "$INBOX"
check "no next page" '.data.next_before == null' "$INBOX"
check "old mail not copied" '[.data.items[].subject] | index("Trop ancien pour la copie") == null' "$INBOX"
check "MailSummary fields (snake_case)" '.data.items[0] | keys == (["date","folder","from_address","from_name","has_attachments","id","mailbox_id","snippet","subject","to"])' "$INBOX"
check "newest first (sort key = what the server orders by)" '[.data.items[].date] | . == (sort | reverse)' "$INBOX"
r=$(call "$A" GET "/mails?folder=sent")
check "sent: 2 mails" '.data.items | length == 2 and all(.folder == "sent")' "$(js "$r")"
r=$(call "$A" GET "/mails")
check "no mailbox_id, no folder: all 7" '.data.items | length == 7' "$(js "$r")"
r=$(call "$A" GET "/mails?mailbox_id=&folder=&before=&limit=")
check "empty parameters count as absent" '.data.items | length == 7' "$(js "$r")"
r=$(call "$A" GET "/mails?limit=101"); [ "$(st "$r")" = 400 ] && ok "limit=101 -> 400" || ko "limit=101 -> $r"

echo "== pages of 2, cursor passed back untouched"
SEEN=()
before=""
for _ in $(seq 1 10); do
  if [ -z "$before" ]; then
    page=$(curl -s -G -H "Authorization: Bearer $A" --data-urlencode "mailbox_id=$MB" --data-urlencode folder=inbox --data-urlencode limit=2 "$API/mails")
  else
    page=$(curl -s -G -H "Authorization: Bearer $A" --data-urlencode "mailbox_id=$MB" --data-urlencode folder=inbox --data-urlencode limit=2 --data-urlencode "before=$before" "$API/mails")
  fi
  while read -r id; do SEEN+=("$id"); done < <(echo "$page" | jq -r '.data.items[].id')
  before=$(echo "$page" | jq -r '.data.next_before // empty')
  [ -z "$before" ] && break
done
[ "$(printf '%s\n' ${SEEN[@]+"${SEEN[@]}"})" = "$(echo "$INBOX" | jq -r '.data.items[].id')" ] && ok "3 pages of 2 = the unpaged inbox, same order, no repeat" || ko "paged ids differ: ${SEEN[*]-}"

echo "== open a mail"
EDF=$(echo "$INBOX" | jq -r '.data.items[] | select(.subject == "Votre facture de septembre") | .id')
r=$(call "$A" GET "/mails/$EDF")
check "Mail: text, cc, attachments, text_truncated" '.data | (.text | contains("84,20 EUR")) and .text_truncated == false and .cc == [] and .has_attachments == true and .attachments[0].name == "facture-septembre.pdf" and .attachments[0].mime == "application/pdf"' "$(js "$r")"
NEWS=$(echo "$INBOX" | jq -r '.data.items[] | select(.subject == "Les nouvelles de la semaine") | .id')
r=$(call "$A" GET "/mails/$NEWS")
check "HTML newsletter read as plain text, no tracker" '.data.text | (contains("Cette semaine") and (contains("<") | not) and (contains("tracker") | not))' "$(js "$r")"
check "newsletter: no CSS, no invisible padding, no blank run" '.data | (.text | (contains("@media") | not) and (contains("‌") | not) and (contains("\n\n\n") | not)) and (.snippet // "" | startswith("Le marché de Noël"))' "$(js "$r")"
LATIN=$(echo "$INBOX" | jq -r '.data.items[] | select(.subject | startswith("Ça marche")) | .id')
r=$(call "$A" GET "/mails/$LATIN")
check "ISO-8859-1 mail decoded" '.data.text | contains("gâteau")' "$(js "$r")"

echo "== another person sees nothing"
r=$(call "$B" GET /mailboxes); check "B's mailbox list is empty" '.data == []' "$(js "$r")"
r=$(call "$B" GET "/mails?mailbox_id=$MB"); [ "$(st "$r")" = 404 ] && ok "B lists A's mailbox -> 404" || ko "B list -> $r"
r=$(call "$B" GET "/mails"); check "B's own mail list is empty" '.data.items == []' "$(js "$r")"
r=$(call "$B" GET "/mails/$EDF"); [ "$(st "$r")" = 404 ] && ok "B opens A's mail -> 404" || ko "B open -> $r"
r=$(call "$B" POST "/mailboxes/$MB/sync"); [ "$(st "$r")" = 404 ] && ok "B syncs A's mailbox -> 404" || ko "B sync -> $r"
r=$(call "$B" DELETE "/mailboxes/$MB"); [ "$(st "$r")" = 404 ] && ok "B removes A's mailbox -> 404" || ko "B delete -> $r"

echo "== the password"
"$PSQL" "$PGBASE/$DB" -qtAc "SELECT row_to_json(m)::text FROM mailboxes m" | grep -q "$PW" && ko "password in clear in the database" || ok "password not in clear in the database"
grep -q "$PW" "$S/server.log" && ko "password in the server log" || ok "password absent from the server log (RUST_LOG=debug, $(wc -l <"$S/server.log" | tr -d ' ') lines)"

echo "== remove"
r=$(call "$A" DELETE "/mailboxes/$MB"); [ "$(st "$r")" = 204 ] && ok "remove -> 204" || ko "remove -> $r"
r=$(call "$A" GET /mails); check "its mails are gone" '.data.items == []' "$(js "$r")"
r=$(call "$A" GET /mailboxes); check "no mailbox left" '.data == []' "$(js "$r")"
EV=$("$PSQL" "$PGBASE/$DB" -qtAc "SELECT string_agg(event, ',' ORDER BY occurred_at) FROM audit_events WHERE event LIKE 'mailbox_%'")
[ "$EV" = "mailbox_added,mailbox_removed" ] && ok "journal: $EV" || ko "journal: $EV"

echo
[ $FAIL = 0 ] && echo "E2E PASSED" || echo "E2E FAILED (logs in $S)"
exit $FAIL
