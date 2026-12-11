#!/usr/bin/env bash
# pdf-leptos parity sweep: build the app, serve it, drive every command-bar control
# through the bus, classify each (ok/err/DEAD/other/NO-DISPATCH) against
# gate/register.json, and print the PARITY summary line the parity-report
# done-gate reads. Exit 0 = a clean measurement (gaps may exist - that is the
# parity state, not a probe crash); exit 1 = register-inconsistent / probe
# broke; exit 2 = build or infra failure.
set -euo pipefail
ROOT="$(git rev-parse --show-toplevel)"
CRATE="$ROOT/apps/web/apps/pdf-leptos"
E2E_NM="${WO_E2E_NODE_MODULES:-/tmp/wo-pw/node_modules}"
[ -d "$E2E_NM/@playwright/test" ] || { echo "sweep: playwright not found at $E2E_NM"; exit 2; }
cd "$CRATE"
# When BASE_URL is given (the shared parity-report docserver), skip the local
# build+serve and just drive the app that docserver serves at /editors/<type>/.
if [ -n "${BASE_URL:-}" ]; then
  NODE_PATH="$E2E_NM" timeout -k 5 400 node gate/sweep.cjs "$BASE_URL" || exit $?
  exit 0
fi
LOG="$(mktemp)"
if ! trunk build --release >"$LOG" 2>&1; then grep -E "^error|error\[" -A4 "$LOG" | head -40; echo "sweep: build failed"; exit 2; fi
([ -f tests/fixture/sample.pdf ] || /usr/bin/python3 tests/fixture/make_sample.py tests/fixture/ 2>/dev/null); cp tests/fixture/sample.pdf dist/ 2>/dev/null || true
PORT=""
for p in $(shuf -i 8700-8799); do
  if ! (exec 3<>"/dev/tcp/127.0.0.1/$p") 2>/dev/null; then PORT=$p; break; fi
done
[ -n "$PORT" ] || { echo "sweep: no free port"; exit 2; }
/usr/bin/python3 -m http.server "$PORT" --bind 127.0.0.1 --directory dist >/dev/null 2>&1 &
SRV=$!
trap 'kill "$SRV" 2>/dev/null || true' EXIT
sleep 0.7
NODE_PATH="$E2E_NM" timeout -k 5 400 node gate/sweep.cjs "http://127.0.0.1:$PORT/" || exit $?
