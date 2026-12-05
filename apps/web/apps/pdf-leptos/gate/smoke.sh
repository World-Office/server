#!/usr/bin/env bash
# PDF-LEPTOS smoke gate: build the app with trunk, serve dist/ on a private port, run the
# Playwright probe (gate/smoke.cjs) against the ?doc= sample pdf. Exit code is the result.
# Playwright comes from $WO_E2E_NODE_MODULES (the ribbon gates' shared browser install).
set -euo pipefail
ROOT="$(git rev-parse --show-toplevel)"
CRATE="$ROOT/apps/web/apps/pdf-leptos"
E2E_NM="${WO_E2E_NODE_MODULES:-/tmp/wo-pw/node_modules}"
[ -d "$E2E_NM/@playwright/test" ] || { echo "smoke: playwright not found at $E2E_NM (set WO_E2E_NODE_MODULES)"; exit 2; }

cd "$CRATE"
LOG="$(mktemp)"
if ! trunk build --release >"$LOG" 2>&1; then grep -E "^error|ERROR|error\[" -A6 "$LOG" | head -60; echo "smoke: BUILD FAILED"; exit 1; fi
WASM=$(ls dist/*_bg.wasm | head -1)
printf 'smoke: wasm %s B (%s B gzip)\n' "$(stat -c%s "$WASM")" "$(gzip -9c "$WASM" | wc -c)"

# The fixture the probe boots (?doc=sample.pdf) is served next to the bundle, along with the
# vendored pdf.js tree (trunk already copies pdfjs/ — the fonts the fixture's Helvetica needs).
cp tests/fixture/sample.pdf dist/sample.pdf

# A port nobody listens on (parallel gates must never share a server — that serves another
# task's dist). bash's /dev/tcp connect fails fast on a closed port.
PORT=""
for p in $(shuf -i 8700-8799); do
  if ! (exec 3<>"/dev/tcp/127.0.0.1/$p") 2>/dev/null; then PORT=$p; break; fi
done
[ -n "$PORT" ] || { echo "smoke: no free port in 8700-8799"; exit 2; }
/usr/bin/python3 -m http.server "$PORT" --bind 127.0.0.1 --directory dist >/dev/null 2>&1 &
SRV=$!
PROBE_PID=
trap 'kill "$SRV" "${PROBE_PID:-$SRV}" 2>/dev/null || true' EXIT
trap 'exit 143' TERM INT HUP
sleep 0.7
# A probe that never exits must fail loudly, not hang the gate forever.
NODE_PATH="$E2E_NM" timeout -k 5 300 node gate/smoke.cjs "http://127.0.0.1:$PORT/" &
PROBE_PID=$!
wait "$PROBE_PID" && rc=0 || rc=$?
[ "$rc" -ne 124 ] || echo "smoke: probe did not exit within 300s (browser.close() hang?) — killed"
exit "$rc"
