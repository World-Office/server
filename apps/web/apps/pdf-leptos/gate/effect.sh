#!/usr/bin/env bash
# PDF-LEPTOS EFFECT gate: build the app once, serve dist/ on a private port, run the
# effect cohort (gate/effects.cjs — one probe per command-bar control, 20) against it, and
# write gate/effect-results.json on a FULL run. Exit code is the result.
#   bash gate/effect.sh                                  # all 20 controls + the results file
#   bash gate/effect.sh Annotate:cmd-toggle-stamp ...             # just these controls (no results write)
# Playwright comes from $WO_E2E_NODE_MODULES (the ribbon gates' shared browser install).
set -euo pipefail
ROOT="$(git rev-parse --show-toplevel)"
CRATE="$ROOT/apps/web/apps/pdf-leptos"
E2E_NM="${WO_E2E_NODE_MODULES:-/tmp/wo-pw/node_modules}"
[ -d "$E2E_NM/@playwright/test" ] || { echo "effect: playwright not found at $E2E_NM (set WO_E2E_NODE_MODULES)"; exit 2; }

cd "$CRATE"
LOG="$(mktemp)"
if ! trunk build --release >"$LOG" 2>&1; then grep -E "^error|ERROR|error\[" -A6 "$LOG" | head -60; echo "effect: BUILD FAILED"; exit 1; fi
WASM=$(ls dist/*_bg.wasm | head -1)
printf 'effect: wasm %s B\n' "$(stat -c%s "$WASM")"

cp tests/fixture/sample.pdf dist/sample.pdf 2>/dev/null || true
# The cohort boots ON the fixture: pdf.js holds the same document the model parses, so
# the reset verb's reopen never desyncs the rendered pixels from the engine state.

# A port nobody listens on (parallel gates must never share a server).
PORT=""
for p in $(shuf -i 8700-8799); do
  if ! (exec 3<>"/dev/tcp/127.0.0.1/$p") 2>/dev/null; then PORT=$p; break; fi
done
[ -n "$PORT" ] || { echo "effect: no free port in 8700-8799"; exit 2; }
/usr/bin/python3 -m http.server "$PORT" --bind 127.0.0.1 --directory dist >/dev/null 2>&1 &
SRV=$!
trap 'kill "$SRV" 2>/dev/null || true' EXIT
trap 'exit 143' TERM INT HUP
sleep 0.7
NODE_PATH="$E2E_NM" timeout -k 5 900 node gate/effects.cjs "http://127.0.0.1:$PORT/?doc=sample.pdf" "$@"
