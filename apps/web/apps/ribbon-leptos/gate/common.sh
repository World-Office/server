#!/usr/bin/env bash
# Gate helper: build the PoC with trunk, serve dist/ on a random local port, run a Playwright probe.
#   usage:  bash apps/web/apps/ribbon-leptos/gate/common.sh apps/web/apps/ribbon-leptos/gate/<probe>.cjs
# The probe receives the base URL as argv[1]; its exit code is the gate result.
# Playwright comes from the MAIN checkout's server/tests/node_modules (pnpm; worktrees have no node_modules).
set -euo pipefail
ROOT="$(git rev-parse --show-toplevel)"
CRATE="$ROOT/apps/web/apps/ribbon-leptos"
PROBE="$ROOT/$1"
[ -f "$PROBE" ] || { echo "gate: probe not found: $1"; exit 2; }
E2E_NM="${WO_E2E_NODE_MODULES:-/home/weiss/git/World-Office/server/tests/node_modules}"
[ -d "$E2E_NM/@playwright/test" ] || { echo "gate: playwright not found at $E2E_NM (set WO_E2E_NODE_MODULES)"; exit 2; }

cd "$CRATE"
LOG="$(mktemp)"
if ! trunk build --release >"$LOG" 2>&1; then grep -E "^error|ERROR|error\[" -A6 "$LOG" | head -60; echo "gate: BUILD FAILED"; exit 1; fi
grep -E "wasm-bindgen version|success" "$LOG" | tail -2 || true
WASM=$(ls dist/*_bg.wasm | head -1); JS=$(ls dist/*.js | head -1)
printf 'gate: wasm %s B (%s B gzip)  js %s B (%s B gzip)\n' \
  "$(stat -c%s "$WASM")" "$(gzip -9c "$WASM" | wc -c)" "$(stat -c%s "$JS")" "$(gzip -9c "$JS" | wc -c)"
# The sweep's fixture doc rides along in dist/: sweep.cjs boots the app with `?doc=` over it
# (the app's raw-bytes fetch), and tests/fixture/ is the same source the parity-report's
# shared static serve copies (tests/parity/parity-report.sh copies tests/fixture into word/).
cp "$CRATE"/tests/fixture/*.docx dist/ 2>/dev/null || true

# A port nobody listens on (parallel gates must never share a server — that serves another
# task's dist). bash's /dev/tcp connect fails fast on a closed port.
PORT=""
for p in $(shuf -i 8700-8799); do
  if ! (exec 3<>"/dev/tcp/127.0.0.1/$p") 2>/dev/null; then PORT=$p; break; fi
done
[ -n "$PORT" ] || { echo "gate: no free port in 8700-8799"; exit 2; }
/usr/bin/python3 -m http.server "$PORT" --bind 127.0.0.1 --directory dist >/dev/null 2>&1 &
SRV=$!
PROBE_PID=
trap 'kill "$SRV" "${PROBE_PID:-$SRV}" 2>/dev/null || true' EXIT
# A TERM/INT/HUP sent to THIS pid alone (an operator's `kill <pid>`, a stuck-attempt kill) does not run
# the EXIT trap by default — and bash defers a trap while a FOREGROUND child runs. So exit explicitly on
# the signal and wait for the probe in the background: `wait` IS interruptible.
trap 'exit 143' TERM INT HUP
sleep 0.7
# A probe that never exits (browser.close() hanging after a crash) must fail loudly, not hang the
# gate — and the agent waiting on it — forever.
NODE_PATH="$E2E_NM" timeout -k 5 300 node "$PROBE" "http://127.0.0.1:$PORT/" &
PROBE_PID=$!
wait "$PROBE_PID" && rc=0 || rc=$?
[ "$rc" -ne 124 ] || echo "gate: probe did not exit within 300s (browser.close() hang?) — killed"
exit "$rc"
