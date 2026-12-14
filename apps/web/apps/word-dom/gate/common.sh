#!/usr/bin/env bash
# Gate helper for the Word editor: build word-dom with trunk, serve dist/ on a random local port,
# run one Playwright flow.
#   usage:  bash apps/web/apps/word-dom/gate/common.sh apps/web/apps/word-dom/gate/<flow>.cjs
# The flow receives the base URL as argv[1]; its exit code is the gate result. gate/flows.sh runs
# every flow. This IS the done gate for Word (server/AGENTS.md "DONE MEANS USER OUTCOMES"): the
# flows assert on the document and the DOM, never on #status.
# Playwright comes from server/tests/node_modules (npm ci there; a worktree has none — set
# WO_E2E_NODE_MODULES).
set -euo pipefail
ROOT="$(git rev-parse --show-toplevel)"
CRATE="$ROOT/apps/web/apps/word-dom"
PROBE="$ROOT/$1"
[ -f "$PROBE" ] || { echo "gate: flow not found: $1"; exit 2; }
E2E_NM="${WO_E2E_NODE_MODULES:-$ROOT/tests/node_modules}"
[ -d "$E2E_NM/@playwright/test" ] || { echo "gate: playwright not found at $E2E_NM (npm ci in server/tests, or set WO_E2E_NODE_MODULES)"; exit 2; }
# Playwright's browser cache: a campaign worktree's HOME is an isolated dir whose
# .cache/ms-playwright is empty, and then browserType.launch dies with "Executable doesn't exist"
# — a gate-start failure that must never read as a flow failure. When the local cache holds no
# chromium, fall back to the real user cache (legion's); PLAYWRIGHT_BROWSERS_PATH wins if set.
if [ -z "${PLAYWRIGHT_BROWSERS_PATH:-}" ] && ! ls "$HOME/.cache/ms-playwright" 2>/dev/null | grep -q chromium; then
  export PLAYWRIGHT_BROWSERS_PATH=/home/weiss/.cache/ms-playwright
fi

cd "$CRATE"
LOG="$(mktemp)"
if ! trunk build --release >"$LOG" 2>&1; then grep -E "^error|ERROR|error\[" -A6 "$LOG" | head -60; echo "gate: BUILD FAILED"; exit 1; fi
WASM=$(ls dist/*_bg.wasm | head -1); JS=$(ls dist/*.js | head -1)
printf 'gate: wasm %s B (%s B gzip)  js %s B\n' \
  "$(stat -c%s "$WASM")" "$(gzip -9c "$WASM" | wc -c)" "$(stat -c%s "$JS")"

# The flows edit REAL documents — the repo's own assets, no test-only binaries: the blank "new
# document" template (write a letter) and the product demo with its table, image and styles.
# They ride along in dist/, which is the served root, so a flow opens them by name.
cp "$ROOT/assets/templates/new/en-US/new.docx" dist/letter.docx
cp "$ROOT/assets/demo.docx" dist/demo.docx
cp "$ROOT/apps/web/apps/ribbon-leptos/tests/fixture/rich-fixture.docx" dist/rich-fixture.docx

# A port nobody listens on (parallel gates must never share a server — that serves another
# gate's dist). bash's /dev/tcp connect fails fast on a closed port.
PORT=""
for p in $(shuf -i 8700-8799); do
  if ! (exec 3<>"/dev/tcp/127.0.0.1/$p") 2>/dev/null; then PORT=$p; break; fi
done
[ -n "$PORT" ] || { echo "gate: no free port in 8700-8799"; exit 2; }
# House convention: the ABSOLUTE /usr/bin/python3 — bare `python3` on legion resolves to a broken
# shim (~/.pi/agent/bin/python3 execs a venv that no longer exists), the server never comes up and
# every flow reads as net::ERR_CONNECTION_REFUSED. 21 other gate scripts already do this.
SRVLOG="$(mktemp)"
/usr/bin/python3 -m http.server "$PORT" --bind 127.0.0.1 --directory dist >"$SRVLOG" 2>&1 &
SRV=$!
PROBE_PID=
trap 'kill "$SRV" "${PROBE_PID:-$SRV}" 2>/dev/null || true; rm -f "$SRVLOG"' EXIT
# A TERM/INT/HUP sent to THIS pid alone does not run the EXIT trap by default, and bash defers a
# trap while a FOREGROUND child runs — so exit explicitly on the signal and wait in the background.
trap 'exit 143' TERM INT HUP
# Readiness: confirm OUR server is the one listening on the port we chose before any flow runs. A
# gate that cannot start must fail loudly here — never as a flow-level connection-refused that
# reads like an app bug (this suite once sat dead for days behind a broken shim masquerading as
# python3). The double check matters: if the port was grabbed between the free-port probe and the launch, our
# http.server fails to bind and dies, so only a live SRV plus an answering port proves readiness.
READY=""
for _ in $(seq 1 50); do
  if (exec 3<>"/dev/tcp/127.0.0.1/$PORT") 2>/dev/null && kill -0 "$SRV" 2>/dev/null; then READY=1; break; fi
  kill -0 "$SRV" 2>/dev/null || break
  sleep 0.2
done
[ -n "$READY" ] || {
  echo "gate: SERVER DID NOT START — nothing is listening on 127.0.0.1:$PORT (gate-start failure, not a flow failure; server log follows)"
  cat "$SRVLOG"
  exit 2
}
# A flow that never exits must fail loudly, not hang the gate — and the human waiting on it.
NODE_PATH="$E2E_NM" timeout -k 5 300 node "$PROBE" "http://127.0.0.1:$PORT/" &
PROBE_PID=$!
wait "$PROBE_PID" && rc=0 || rc=$?
[ "$rc" -ne 124 ] || echo "gate: flow did not exit within 300s (browser.close() hang?) — killed"
exit "$rc"
