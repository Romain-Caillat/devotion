#!/usr/bin/env bash
# intelligence/work-in-my-space — the assistant's trial set, against a
# real model, to choose one on facts. Three requests, through the real
# routes of a throwaway backend:
#   1. notebook — photos of a spending notebook → a database and a batch
#      to review (what the model read, which cells it flagged);
#   2. recategorise — entries without a category → the changes it asks
#      to approve;
#   3. page — a page to write → its title and length.
# Nothing is approved or created from the review: the script reports
# what the model proposed, then declines. Its own database
# (devotion_trial_assistant), its own port (3353), its own HMAC key;
# everything is stopped and dropped on exit, the logs stay in $S.
#
#   TRIAL_BASE_URL=https://openrouter.ai/api/v1 TRIAL_KIND=openai_compatible \
#   TRIAL_MODEL=qwen/qwen2.5-vl-72b-instruct TRIAL_API_KEY=sk-… \
#   TRIAL_PRICE_IN=0.25 TRIAL_PRICE_OUT=0.75 \
#   TRIAL_PHOTOS=~/carnet scripts/assistant-trial.sh
#
# TRIAL_KIND: openai_compatible (default) or anthropic. TRIAL_PHOTOS: a
# folder of JPEG/PNG notebook pages (scenario 1 is skipped without it).
# Prices (euros per million tokens) are needed for a remote model.
# Needs the dev PostgreSQL (bun run db:start), curl and jq.
set -uo pipefail

ROOT=$(cd "$(dirname "$0")/.." && pwd)
S=${TRIAL_DIR:-${TMPDIR:-/tmp}}/devotion-assistant-trial
PSQL=${DEVOTION_PG_BIN_DIR:-/opt/homebrew/opt/libpq/bin}/psql
[ -x "$PSQL" ] || PSQL=psql
PGBASE=${TRIAL_PG:-postgres://devotion:devotion_dev@localhost:${POSTGRES_PORT:-5432}}
DB=devotion_trial_assistant
PORT=3353
API=http://127.0.0.1:$PORT/api
: "${TRIAL_BASE_URL:?set TRIAL_BASE_URL}" "${TRIAL_MODEL:?set TRIAL_MODEL}"
KIND=${TRIAL_KIND:-openai_compatible}

cleanup() {
  [ -f "$S/server.pid" ] && kill "$(cat "$S/server.pid")" 2>/dev/null
  sleep 1
  "$PSQL" "$PGBASE/postgres" -qc "DROP DATABASE IF EXISTS $DB WITH (FORCE)" >/dev/null 2>&1
  rm -f "$S/server.pid"
}
trap cleanup EXIT
rm -rf "$S" && mkdir -p "$S"/uploads

echo "== build"
(cd "$ROOT" && cargo build -q -p devotion_back --bin devotion_back) || exit 1
"$PSQL" "$PGBASE/postgres" -v ON_ERROR_STOP=1 -qc "DROP DATABASE IF EXISTS $DB WITH (FORCE)" -c "CREATE DATABASE $DB" || exit 1

echo "== backend on :$PORT"
KEY=$(openssl rand -base64 32)
(cd "$S"; env -i PATH="$PATH" HOME="$HOME" DATABASE_URL="$PGBASE/$DB" PORT=$PORT \
  DEVOTION_TOKEN_HMAC_KEY="$KEY" DEVOTION_FILE_STORAGE="$S/uploads" RUST_LOG=info \
  "$ROOT/target/debug/devotion_back" >"$S/server.log" 2>&1 & echo $! >"$S/server.pid")
for _ in $(seq 1 120); do curl -sf "$API/health" >/dev/null && break; sleep 0.5; done
curl -sf "$API/health" >/dev/null || { tail -30 "$S/server.log"; exit 1; }

hash() { python3 -c 'import sys,hmac,hashlib,base64;k=base64.b64decode(sys.argv[1]);print(base64.urlsafe_b64encode(hmac.new(k,sys.argv[2].encode(),hashlib.sha256).digest()).decode().rstrip("="))' "$KEY" "$1"; }
rnd() { openssl rand -base64 32 | tr '+/' '-_' | tr -d '=\n'; }
UID_=$("$PSQL" "$PGBASE/$DB" -qtAc "INSERT INTO users (email, name, is_admin) VALUES ('trial@devotion.test', 'Essai', true) RETURNING id")
TOKEN=$(rnd)
"$PSQL" "$PGBASE/$DB" -qc "INSERT INTO sessions (user_id, refresh_token_hash, access_token_hash, refresh_expires_at, access_expires_at) VALUES ('$UID_', '$(hash "$(rnd)")', '$(hash "$TOKEN")', now() + interval '1 day', now() + interval '4 hours')" || exit 1
newid() { python3 -c "import uuid; print(uuid.uuid4())"; }
call() { curl -s -H "Authorization: Bearer $TOKEN" -H 'Content-Type: application/json' "$@"; }

echo "== provider and model"
PRICE=null
[ -n "${TRIAL_PRICE_IN:-}" ] && PRICE="{\"input\": $TRIAL_PRICE_IN, \"output\": ${TRIAL_PRICE_OUT:-0}}"
PROVIDER=$(jq -n --arg url "$TRIAL_BASE_URL" --arg kind "$KIND" --arg model "$TRIAL_MODEL" --arg key "${TRIAL_API_KEY:-}" --argjson price "$PRICE" \
  '{name: "Trial", kind: $kind, baseUrl: $url, models: [{id: $model, capabilities: ["text", "vision"]} + (if $price then {price: $price} else {} end)]} + (if $key != "" then {apiKey: $key} else {} end)')
PID=$(call "$API/llm/providers" -d "$PROVIDER" | jq -r .data.id)
[ "$PID" != null ] || { echo "provider refused"; exit 1; }
call -X PUT "$API/me/models" -d "{\"questionsModel\":{\"providerId\":\"$PID\",\"modelId\":\"$TRIAL_MODEL\"}}" | jq -c .data
call -X PUT "$API/llm/spending" -d '{"monthlyCapEuros": 5}' >/dev/null

# start <request> [files…] → task id
start() {
  local request=$1; shift
  local args=(-F "request=$request")
  for f in "$@"; do args+=(-F "file=@$f"); done
  curl -s -H "Authorization: Bearer $TOKEN" "${args[@]}" "$API/assistant/tasks" | tee "$S/start.json" | jq -r '.data.id // empty'
}
# settle <id> → the task once it leaves "running" (10 minutes at most)
settle() {
  local t
  for _ in $(seq 1 600); do
    t=$(call "$API/assistant/tasks/$1")
    [ "$(echo "$t" | jq -r .data.status)" != running ] && { echo "$t"; return; }
    sleep 1
  done
  echo "$t"
}
report() { # report <name> <task json> <seconds>
  echo "-- $1 ($3 s): $(echo "$2" | jq -r '.data.status + (if .data.errorCode then " " + .data.errorCode else "" end)')"
  echo "$2" | jq -r '.data.plan[]? | "   plan: " + .'
  echo "$2" | jq -r '.data.steps[]? | if .kind == "text" then "   says: " + (.text | gsub("\n"; " ") | .[0:200]) else "   step: " + .tool + " (" + .status + ")" end'
  echo "$2" > "$S/$1.json"
}
decline() { # decline <id> <task json>
  local call_id
  call_id=$(echo "$2" | jq -r '.data.pending.callId // empty')
  [ -n "$call_id" ] && call "$API/assistant/tasks/$1/decide" -d "{\"callId\":\"$call_id\",\"answer\":\"decline\"}" >/dev/null
  settle "$1" >/dev/null
}

echo "== 1. notebook"
PHOTOS=()
[ -n "${TRIAL_PHOTOS:-}" ] && mapfile -t PHOTOS < <(find "$TRIAL_PHOTOS" -maxdepth 1 -type f \( -iname '*.jpg' -o -iname '*.jpeg' -o -iname '*.png' \) | sort | head -5)
if [ ${#PHOTOS[@]} -gt 0 ]; then
  SECONDS=0
  ID=$(start "Voici ${#PHOTOS[@]} photos de mon carnet de dépenses : crée une base Dépenses, range par date et fais des catégories" "${PHOTOS[@]}")
  if [ -n "$ID" ]; then
    T=$(settle "$ID"); report notebook "$T" "$SECONDS"
    echo "$T" | jq -r '.data.pending | select(.kind == "review") | .rows[] | "   row: " + .title + " " + (.values | tojson) + (if (.flags | length) > 0 then "  flagged " + (.flags | tojson) + " read " + (.written | tojson) else "" end)'
    decline "$ID" "$T"
  else
    echo "   refused: $(jq -c .error "$S/start.json")"
  fi
else
  echo "   skipped (TRIAL_PHOTOS: a folder of notebook photos)"
fi

echo "== 2. recategorise"
DBID=$(call "$API/blocks/collections" -d '{}' | jq -r .data.id)
call -X PATCH "$API/blocks/$DBID" -d '{"properties":{"title":"Dépenses"}}' >/dev/null
call "$API/blocks/$DBID/properties" -d '{"name":"Montant","type":"number"}' >/dev/null
call "$API/blocks/$DBID/properties" -d "{\"name\":\"Catégorie\",\"type\":\"select\",\"options\":[{\"id\":\"$(newid)\",\"name\":\"Courses\"},{\"id\":\"$(newid)\",\"name\":\"Transport\"},{\"id\":\"$(newid)\",\"name\":\"Loisirs\"}]}" >/dev/null
for row in "Carrefour|54.2|Courses" "Navigo|86.4|" "Cinéma Pathé|11.5|" "Boulangerie|3.1|" "Essence|62|" "Concert|35|Loisirs"; do
  IFS='|' read -r title amount cat <<<"$row"
  values="{\"Montant\": $amount$( [ -n "$cat" ] && echo ", \"Catégorie\": \"$cat\"")}"
  call "$API/blocks/$DBID/entries" -d "{\"title\":\"$title\",\"values\":$values}" >/dev/null
done
SECONDS=0
ID=$(start "Dans la base Dépenses, donne une catégorie aux dépenses qui n'en ont pas, parmi celles qui existent")
T=$(settle "$ID"); report recategorise "$T" "$SECONDS"
echo "$T" | jq -r '.data.pending | select(.kind == "validation") | .items[] | "   change: " + .title + " " + ([.changes[] | .column + ": " + (.before | tostring) + " → " + (.after | tostring)] | join(", "))'
decline "$ID" "$T"

echo "== 3. page"
SECONDS=0
ID=$(start "Écris une page « Menu de la semaine » : sept dîners simples, de saison, avec la liste de courses")
T=$(settle "$ID"); report page "$T" "$SECONDS"
PAGE=$(echo "$T" | jq -r '[.data.steps[]? | .links[]? | select(.kind == "page" and .change == "created")][0].id // empty')
[ -n "$PAGE" ] && call "$API/blocks/$PAGE" | jq -r '"   page: " + .data.properties.title + " (" + (.data.properties.content | tostring | length | tostring) + " characters of body)"'

echo "== spending"
call "$API/llm/spending" | jq -r '"   " + ((.data.monthTotalMicros / 1000000) | tostring) + " € for the trial, " + (.data.unreportedCalls | tostring) + " call(s) without reported usage"'
echo "Details: $S/*.json"
