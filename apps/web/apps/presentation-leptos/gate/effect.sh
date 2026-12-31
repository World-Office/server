#!/usr/bin/env bash
# PRESENTATION-LEPTOS EFFECT gate: build the app once, serve dist/ on a private port, run the
# effect cohort (gate/effects.cjs — one probe per command-bar control, the FULL reshaped-bar
# command set: 128) against it, and write gate/effect-results.json on a FULL run. Exit code
# is the result.
#   bash gate/effect.sh                                  # all 128 controls + the results file
#   bash gate/effect.sh Home:cmd-bold ...                # just these controls (no results write)
# Playwright comes from $WO_E2E_NODE_MODULES (the ribbon gates' shared browser install).
set -euo pipefail
ROOT="$(git rev-parse --show-toplevel)"
CRATE="$ROOT/apps/web/apps/presentation-leptos"
E2E_NM="${WO_E2E_NODE_MODULES:-/tmp/wo-pw/node_modules}"
[ -d "$E2E_NM/@playwright/test" ] || { echo "effect: playwright not found at $E2E_NM (set WO_E2E_NODE_MODULES)"; exit 2; }

cd "$CRATE"
LOG="$(mktemp)"
if ! trunk build --release >"$LOG" 2>&1; then grep -E "^error|ERROR|error\[" -A6 "$LOG" | head -60; echo "effect: BUILD FAILED"; exit 1; fi
WASM=$(ls dist/*_bg.wasm | head -1)
printf 'effect: wasm %s B\n' "$(stat -c%s "$WASM")"

cp tests/fixture/sample.pptx dist/sample.pptx 2>/dev/null || true

# ── the docserver leg (X-DOCSERVER) ─────────────────────────────────────────────────────────
# WO_DOCSERVER_URL (or the coedit stack's DOCSERVER_URL) names the LIVE wo-docserver the
# file-path controls drive save/export through. Set → it is preflighted and used as-is.
# Unset → the cohort boots the TREE'S OWN wo-docserver (cargo build -p wo-docserver, empty
# data dir, private port — the campaign export gate's local-server pattern) and points
# WO_DOCSERVER_URL at it: the file-path controls are proved through the REAL round-trip
# either way, never silently degraded.
# Set-but-unreachable → FAIL here, loudly, with the URL in the message: PREFLIGHT, not a
# skip (a gate that silently degrades measures nothing — the bundle-checker lesson).
WO_DOCSERVER_URL="${WO_DOCSERVER_URL:-${DOCSERVER_URL:-}}"
DS_LOG="$(mktemp)"
DS_PID=""
DS_DATA=""
if [ -n "$WO_DOCSERVER_URL" ]; then
  dh=$(curl -s --max-time 10 "$WO_DOCSERVER_URL/health" || true)
  case "$dh" in
    *ok*) echo "effect: docserver $WO_DOCSERVER_URL health ok — the file-path controls drive the live server" ;;
    *) echo "FAIL effect preflight — WO_DOCSERVER_URL $WO_DOCSERVER_URL/health: ${dh:-no answer}"; exit 1 ;;
  esac
else
  echo "effect: no WO_DOCSERVER_URL — booting the tree's own wo-docserver for the file-path controls"
  if ! (cd "$ROOT" && cargo build --release -p wo-docserver) >"$DS_LOG" 2>&1; then
    grep -E "^error|ERROR|error\[" -A6 "$DS_LOG" | head -60
    echo "effect: WO-DOCSERVER BUILD FAILED"
    exit 1
  fi
  DS_PORT=""
  for p in $(shuf -i 8950-8980); do
    if ! (exec 3<>"/dev/tcp/127.0.0.1/$p") 2>/dev/null; then DS_PORT=$p; break; fi
  done
  [ -n "$DS_PORT" ] || { echo "effect: no free docserver port in 8950-8980"; exit 2; }
  DS_DATA="$(mktemp -d /tmp/wo-effect-ds.XXXXXX)"
  JWT_SECRET=effect-gate DOCSERVER_AUTH_ENABLED=false \
    DOCSERVER_DATA_DIR="$DS_DATA" DOCSERVER_HOST=127.0.0.1 DOCSERVER_PORT="$DS_PORT" \
    "$ROOT/target/release/wo-docserver" >"$DS_DATA/docserver.log" 2>&1 &
  DS_PID=$!
  DS_UP=""
  for _ in $(seq 1 120); do
    if curl -s --max-time 2 "http://127.0.0.1:$DS_PORT/health" | grep -q ok; then DS_UP=1; break; fi
    kill -0 "$DS_PID" 2>/dev/null || { echo "effect: local docserver died during boot:"; tail -20 "$DS_DATA/docserver.log"; exit 1; }
    sleep 0.5
  done
  [ -n "$DS_UP" ] || { echo "effect: local docserver never became ready:"; tail -20 "$DS_DATA/docserver.log"; exit 1; }
  WO_DOCSERVER_URL="http://127.0.0.1:$DS_PORT"
  echo "effect: local docserver up on $WO_DOCSERVER_URL (pid $DS_PID)"
fi
export WO_DOCSERVER_URL

# A port nobody listens on (parallel gates must never share a server).
PORT=""
for p in $(shuf -i 8700-8799); do
  if ! (exec 3<>"/dev/tcp/127.0.0.1/$p") 2>/dev/null; then PORT=$p; break; fi
done
[ -n "$PORT" ] || { echo "effect: no free port in 8700-8799"; exit 2; }
/usr/bin/python3 -m http.server "$PORT" --bind 127.0.0.1 --directory dist >/dev/null 2>&1 &
SRV=$!
trap '[ -n "${SRV:-}" ] && kill "$SRV" 2>/dev/null; [ -n "$DS_PID" ] && kill "$DS_PID" 2>/dev/null; [ -n "$DS_DATA" ] && rm -rf "$DS_DATA"; true' EXIT
trap 'exit 143' TERM INT HUP
sleep 0.7
NODE_PATH="$E2E_NM" timeout -k 5 900 node gate/effects.cjs "http://127.0.0.1:$PORT/" "$@"
