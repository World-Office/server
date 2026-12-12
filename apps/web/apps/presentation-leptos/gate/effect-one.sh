#!/usr/bin/env bash
# PRESENTATION-LEPTOS single-control effect probe: build + serve once, then run ONE standalone
# gate/<name>.cjs against it. The full cohort (and the results file) lives in gate/effect.sh.
#   bash gate/effect-one.sh <basename-without-.cjs>
set -euo pipefail
ROOT="$(git rev-parse --show-toplevel)"
CRATE="$ROOT/apps/web/apps/presentation-leptos"
NAME="${1:?usage: effect-one.sh <basename-without-.cjs>}"
E2E_NM="${WO_E2E_NODE_MODULES:-/tmp/wo-pw/node_modules}"
[ -f "$CRATE/gate/$NAME.cjs" ] || { echo "effect-one: no gate/$NAME.cjs"; exit 2; }
[ -d "$E2E_NM/@playwright/test" ] || { echo "effect-one: playwright not found at $E2E_NM"; exit 2; }
# X-DOCSERVER plumbing: WO_DOCSERVER_URL (or DOCSERVER_URL) names the live docserver the
# file-path controls drive when the FULL cohort runs (gate/effect.sh preflights /health).
# The standalone controls are local-effect probes and never touch the docserver.
WO_DOCSERVER_URL="${WO_DOCSERVER_URL:-${DOCSERVER_URL:-}}"
export WO_DOCSERVER_URL

cd "$CRATE"
LOG="$(mktemp)"
if ! trunk build --release >"$LOG" 2>&1; then grep -E "^error|error\[" -A6 "$LOG" | head -40; echo "effect-one: BUILD FAILED"; exit 1; fi
cp tests/fixture/sample.pptx dist/sample.pptx 2>/dev/null || true
PORT=""
for p in $(shuf -i 8700-8799); do
  if ! (exec 3<>"/dev/tcp/127.0.0.1/$p") 2>/dev/null; then PORT=$p; break; fi
done
[ -n "$PORT" ] || { echo "effect-one: no free port"; exit 2; }
/usr/bin/python3 -m http.server "$PORT" --bind 127.0.0.1 --directory dist >/dev/null 2>&1 &
SRV=$!
trap 'kill "$SRV" 2>/dev/null || true' EXIT
sleep 0.7
NODE_PATH="$E2E_NM" timeout -k 5 300 node "gate/$NAME.cjs" "http://127.0.0.1:$PORT/"
