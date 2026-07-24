#!/usr/bin/env bash
#
# End-to-end verification that the adminx feature stack (auth, RBAC, audit, file
# attachments) runs identically across every framework/backend combination:
#
#     {axum | actix} x {seaorm/SQLite | mongo}
#
# For each combo it builds the demo with the matching features, boots it, and
# runs scripts/smoke.sh against it (login -> create -> multipart upload ->
# byte-identical serve -> audit recorded -> detach -> delete purges).
#
# Prerequisites:
#   - the SeaORM combos need nothing (SQLite is embedded)
#   - the Mongo combos need a MongoDB reachable at $MONGODB_URI
#     (default mongodb://127.0.0.1:27017). If none is reachable they are skipped
#     with a notice, so this script is safe to run without Mongo installed.
#
# Usage (from the adminx-suite workspace root):
#   ./scripts/matrix.sh
#
set -u
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"; pkill -f "$WORK/demo-" 2>/dev/null' EXIT

MONGODB_URI="${MONGODB_URI:-mongodb://127.0.0.1:27017}"
BIN="target/debug/adminx-demo"
SECRET="ci-insecure-jwt-secret-at-least-32-bytes-long"
PASS=0; FAIL=0; SKIP=0

# A tiny valid 1x1 PNG the smoke test uploads.
python3 - "$WORK/px.png" <<'PY'
import base64, sys
open(sys.argv[1], "wb").write(base64.b64decode(
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=="))
PY
cp scripts/smoke.sh "$WORK/smoke.sh"

mongo_up() {
  command -v mongosh >/dev/null 2>&1 || return 1
  mongosh --quiet --eval 'db.runCommand({ping:1}).ok' "$MONGODB_URI/admin" 2>/dev/null | grep -q 1
}

run_combo() {
  local label="$1" feats="$2" port="$3"; shift 3   # remaining args: env for the binary
  echo "════════════════════ $label ════════════════════"
  if ! cargo build -q -p adminx-demo --no-default-features -F "$feats" 2>&1; then
    echo "  BUILD FAILED"; FAIL=$((FAIL+1)); return
  fi
  cp "$BIN" "$WORK/demo-$label"
  # Free the port first: a leftover server (e.g. from an interrupted prior run)
  # would answer the readiness check with a different secret and poison the test.
  lsof -ti "tcp:$port" 2>/dev/null | xargs -r kill -9 2>/dev/null
  sleep 0.5
  ( cd "$WORK" && PORT="$port" JWT_SECRET="$SECRET" "$@" "./demo-$label" > "$WORK/demo-$label.log" 2>&1 & )
  # wait for THIS server to answer (login page, not just health, so we know the
  # full router is mounted)
  for _ in $(seq 1 40); do
    [ "$(curl -s -o /dev/null -w '%{http_code}' "http://127.0.0.1:$port/adminx/login" 2>/dev/null)" = 200 ] && break
    sleep 0.5
  done
  ( cd "$WORK" && bash smoke.sh "http://127.0.0.1:$port/adminx" "jar-$label.txt" )
  local rc=$?
  pkill -f "$WORK/demo-$label" 2>/dev/null; sleep 1
  if [ "$rc" = 0 ]; then PASS=$((PASS+1)); else FAIL=$((FAIL+1)); fi
}

# ---- SeaORM / SQLite: no external services ----
run_combo "axum-seaorm" "axum,seaorm" 8091 \
  env DATABASE_URL="sqlite://$WORK/axum_seaorm.db?mode=rwc" ADMINX_UPLOAD_DIR="$WORK/up_axum_seaorm"
run_combo "actix-seaorm" "actix,seaorm" 8092 \
  env DATABASE_URL="sqlite://$WORK/actix_seaorm.db?mode=rwc" ADMINX_UPLOAD_DIR="$WORK/up_actix_seaorm"

# ---- MongoDB: only if a server is reachable ----
if mongo_up; then
  mongosh --quiet "$MONGODB_URI" --eval \
    "db.getSiblingDB('adminx_ci_axum').dropDatabase(); db.getSiblingDB('adminx_ci_actix').dropDatabase();" >/dev/null 2>&1
  run_combo "axum-mongo" "axum,mongo" 8093 \
    env MONGODB_URI="$MONGODB_URI" MONGODB_DB="adminx_ci_axum" ADMINX_UPLOAD_DIR="$WORK/up_axum_mongo"
  run_combo "actix-mongo" "actix,mongo" 8094 \
    env MONGODB_URI="$MONGODB_URI" MONGODB_DB="adminx_ci_actix" ADMINX_UPLOAD_DIR="$WORK/up_actix_mongo"
else
  echo "──────── Mongo combos SKIPPED (no MongoDB at $MONGODB_URI) ────────"
  SKIP=2
fi

echo
echo "════════════════════ matrix result ════════════════════"
echo "  combos passed: $PASS   failed: $FAIL   skipped: $SKIP"
[ "$FAIL" = 0 ]
