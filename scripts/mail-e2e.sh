#!/usr/bin/env bash
# capture/sync-mailboxes — end-to-end check against the development fake
# mailbox, through the real routes of a throwaway backend instance; and
# capture/send-mails — one mail sent from a mailbox that plays iCloud
# (the fake files nothing in Sent; the running server files its copy).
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
IMAGES_PORT=1994
SMTP_PORT=1995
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

for p in $APIPORT $FAKE_PORT $IMAGES_PORT $SMTP_PORT; do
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
"$S/fake_mailbox" --port "$FAKE_PORT" --images-port "$IMAGES_PORT" --smtp-port "$SMTP_PORT" \
  --smtp-keeps-sent false --dir "$S/fake" >"$S/fake.log" 2>&1 &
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
check "copy done: 9 mails (7 inbox + 2 sent, the 800-day-old one left out)" '.data | length == 1 and .[0].status == "ok" and .[0].message_count == 9 and .[0].last_error == null and .[0].last_synced_at != null' "$(js "$r")"
echo "$r" | grep -q "$PW" && ko "mailbox list carries the password" || ok "mailbox list has no password"

echo "== list"
r=$(call "$A" GET "/mails?mailbox_id=$MB&folder=inbox")
INBOX=$(js "$r")
check "inbox: 7 mails, last page" '.data.items | length == 7' "$INBOX"
check "no next page" '.data.next_before == null' "$INBOX"
check "old mail not copied" '[.data.items[].subject] | index("Trop ancien pour la copie") == null' "$INBOX"
check "MailSummary fields (snake_case)" '.data.items[0] | keys == (["date","folder","from_address","from_name","has_attachments","id","mailbox_id","seen","snippet","subject","to"])' "$INBOX"
check "newest first (sort key = what the server orders by)" '[.data.items[].date] | . == (sort | reverse)' "$INBOX"
r=$(call "$A" GET "/mails?folder=sent")
check "sent: 2 mails" '.data.items | length == 2 and all(.folder == "sent")' "$(js "$r")"
r=$(call "$A" GET "/mails")
check "no mailbox_id, no folder: all 9" '.data.items | length == 9' "$(js "$r")"
r=$(call "$A" GET "/mails?mailbox_id=&folder=&before=&limit=")
check "empty parameters count as absent" '.data.items | length == 9' "$(js "$r")"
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
[ "$(printf '%s\n' ${SEEN[@]+"${SEEN[@]}"})" = "$(echo "$INBOX" | jq -r '.data.items[].id')" ] && ok "4 pages of 2 = the unpaged inbox, same order, no repeat" || ko "paged ids differ: ${SEEN[*]-}"

echo "== open a mail"
EDF=$(echo "$INBOX" | jq -r '.data.items[] | select(.subject == "Votre facture de septembre") | .id')
r=$(call "$A" GET "/mails/$EDF")
check "Mail: text, cc, attachments, text_truncated" '.data | (.text | contains("84,20 EUR")) and .text_truncated == false and .cc == [] and .has_attachments == true and .attachments[0].name == "facture-septembre.pdf" and .attachments[0].mime == "application/pdf"' "$(js "$r")"
NEWS=$(echo "$INBOX" | jq -r '.data.items[] | select(.subject == "Les nouvelles de la semaine") | .id')
r=$(call "$A" GET "/mails/$NEWS")
check "HTML newsletter read as plain text, no tracker" '.data.text | (contains("Cette semaine") and (contains("<") | not) and (contains("tracker") | not))' "$(js "$r")"
check "newsletter: no CSS, no invisible padding, no blank run" '.data | (.text | (contains("@media") | not) and (contains("‌") | not) and (contains("\n\n\n") | not)) and (.snippet // "" | startswith("Le marché de Noël"))' "$(js "$r")"
check "newsletter: layout kept, no image address, remote images held back" '.data | (.html | contains("<h1>Cette semaine</h1>") and contains("cid:devotion-remote-0") and (contains("127.0.0.1") | not) and (contains("<script") | not)) and .remote_images == 3 and .images_allowed == false' "$(js "$r")"
grep -q "remote image requested" "$S/fake.log" && ko "a remote image was fetched before anyone asked" || ok "no remote image fetched by copying or opening"
code=$(curl -s -o "$S/banner.png" -w '%{http_code}' -H "Authorization: Bearer $A" "$API/mails/$NEWS/remote-images/0")
[ "$code" = 200 ] && head -c 8 "$S/banner.png" | od -An -c | grep -q "P   N   G" && ok "remote image 0, on request: a PNG fetched by the server" || ko "remote image -> $code"
grep -q "remote image requested: /banner.png" "$S/fake.log" && ok "the fake saw the server's request" || ko "the fake saw no request"
code=$(curl -s -o /dev/null -w '%{http_code}' -H "Authorization: Bearer $A" "$API/mails/$NEWS/remote-images/99")
[ "$code" = 404 ] && ok "a number beyond the mail's images -> 404" || ko "remote 99 -> $code"
SIG=$(echo "$INBOX" | jq -r '.data.items[] | select(.subject == "RE: Compromis de vente") | .id')
r=$(call "$A" GET "/mails/$SIG")
check "Outlook reply: the logo is embedded, not an attachment; the PDF is one" '.data | .inline_images == 1 and (.attachments | length == 1 and .[0].name == "compromis.pdf" and .[0].previewable == true)' "$(js "$r")"
IDX=$(js "$r" | jq -r '.data.attachments[0].index')
r=$(call "$A" GET "/mails/$SIG/inline-images")
check "the logo, read from the mailbox: a PNG" '.data | length == 1 and .[0].mime == "image/png" and .[0].cid == "image001.png@01db1234"' "$(js "$r")"
code=$(curl -s -D "$S/pdf.headers" -o "$S/compromis.pdf" -w '%{http_code}' -H "Authorization: Bearer $A" "$API/mails/$SIG/attachments/$IDX")
[ "$code" = 200 ] && head -c 5 "$S/compromis.pdf" | grep -q "%PDF-" && grep -qi "content-disposition: attachment" "$S/pdf.headers" && grep -qi "x-content-type-options: nosniff" "$S/pdf.headers" && ok "the PDF, read from the mailbox, served as attachment" || ko "pdf -> $code"
EVIL=$(echo "$INBOX" | jq -r '.data.items[] | select(.subject == "Action requise sur votre compte") | .id')
r=$(call "$A" GET "/mails/$EVIL")
check "hostile mail: nothing that runs or fetches" '.data.html | (contains("<script") or contains("onerror") or contains("javascript:") or contains("<form") or contains("<iframe") or contains("<meta") or contains("<base") or contains("url(")) | not' "$(js "$r")"
LATIN=$(echo "$INBOX" | jq -r '.data.items[] | select(.subject | startswith("Ça marche")) | .id')
r=$(call "$A" GET "/mails/$LATIN")
check "ISO-8859-1 mail decoded" '.data.text | contains("gâteau")' "$(js "$r")"

echo "== send, like iCloud: the provider files nothing, Devotion files its copy"
r=$(call "$A" PUT "/mailboxes/$MB/smtp" "{\"host\":\"127.0.0.1\",\"port\":$SMTP_PORT,\"security\":\"starttls\"}")
check "sending server tested then set (STARTTLS)" '.data.smtp.host == "127.0.0.1" and .data.smtp.security == "starttls"' "$(js "$r")"
"$PSQL" "$PGBASE/$DB" -qc "UPDATE mailboxes SET files_sent = true WHERE id = '$MB'" # what an iCloud mailbox gets on adding
r=$(call "$A" POST /mail-drafts "{\"kind\":\"new\",\"mailbox_id\":\"$MB\"}")
DRAFT=$(js "$r" | jq -r .data.id)
r=$(call "$A" PUT "/mail-drafts/$DRAFT" "{\"mailbox_id\":\"$MB\",\"to\":[{\"address\":\"marie@notaire.example\"}],\"cc\":[],\"bcc\":[{\"address\":\"archive@example.org\"}],\"subject\":\"Compromis signé\",\"body\":\"Ci-joint.\",\"forward\":[]}")
check "draft saved" '.data.subject == "Compromis signé"' "$(js "$r")"
r=$(call "$A" POST "/mail-drafts/$DRAFT/send")
check "queued for its ten seconds" '.data.status == "queued"' "$(js "$r")"
for _ in $(seq 1 45); do grep -q "filed by Devotion in Sent" "$S/fake.log" && break; sleep 1; done
[ "$(grep -c "mail sent by $ADDR to marie@notaire.example, archive@example.org" "$S/fake.log")" = 1 ] && ok "the mail left once, Bcc in the envelope" || ko "sent: $(grep 'mail sent' "$S/fake.log")"
[ "$(grep -cF 'filed by Devotion in Sent' "$S/fake.log")" = 1 ] && grep -qF 'APPEND "Sent" (\Seen)' "$S/fake.log" && ok "filed once in the mailbox's Sent, marked read, by the running server" || ko "filed: $(grep -F 'filed by' "$S/fake.log")"
LEFT=$("$PSQL" "$PGBASE/$DB" -qtAc "SELECT count(*) FROM mail_sent_filings")
[ "$LEFT" = 0 ] && ok "nothing left to file" || ko "$LEFT filing(s) left"
LAST=$(js "$(call "$A" GET /mailboxes)" | jq -r '.data[0].last_synced_at')
call "$A" POST "/mailboxes/$MB/sync" >/dev/null
for _ in $(seq 1 60); do
  r=$(call "$A" GET /mailboxes)
  [ "$(js "$r" | jq -r '.data[0].status')" = ok ] && [ "$(js "$r" | jq -r '.data[0].last_synced_at')" != "$LAST" ] && break
  sleep 1
done
r=$(call "$A" GET "/mails?mailbox_id=$MB&folder=sent")
check "Sent: the 2 copied and the one sent, once, read" '.data.items | length == 3 and (map(select(.subject == "Compromis signé")) | length == 1 and .[0].seen == true)' "$(js "$r")"
LOCAL=$("$PSQL" "$PGBASE/$DB" -qtAc "SELECT count(*) FROM mails WHERE sent_by_devotion")
[ "$LOCAL" = 0 ] && ok "the filed copy replaced Devotion's own" || ko "$LOCAL own copies left"
SENT_EV=$("$PSQL" "$PGBASE/$DB" -qtAc "SELECT count(*) FROM audit_events WHERE event = 'mail_sent'")
[ "$SENT_EV" = 1 ] && ok "journal: mail_sent once" || ko "journal: $SENT_EV mail_sent"

echo "== another person sees nothing"
r=$(call "$B" GET /mailboxes); check "B's mailbox list is empty" '.data == []' "$(js "$r")"
r=$(call "$B" GET "/mails?mailbox_id=$MB"); [ "$(st "$r")" = 404 ] && ok "B lists A's mailbox -> 404" || ko "B list -> $r"
r=$(call "$B" GET "/mails"); check "B's own mail list is empty" '.data.items == []' "$(js "$r")"
r=$(call "$B" GET "/mails/$EDF"); [ "$(st "$r")" = 404 ] && ok "B opens A's mail -> 404" || ko "B open -> $r"
for path in "/mails/$SIG/inline-images" "/mails/$SIG/attachments/$IDX" "/mails/$NEWS/remote-images/0"; do
  code=$(curl -s -o /dev/null -w '%{http_code}' -H "Authorization: Bearer $B" "$API$path")
  [ "$code" = 404 ] && ok "B reads $path -> 404" || ko "B $path -> $code"
done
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
