#!/usr/bin/env bash
# Gate: the AI value path round-trip (WIRING-AI-ROUNDTRIP). Builds the app with trunk, then one
# Playwright probe serves TWO local servers from dist/: one that ANSWERS POST /ai/generate with
# a deterministic markdown body (AI_BASE_URL unset → same origin → this server is the backend)
# and one that 404s the route (an origin that does not wire AI). Leg A clicks Run and asserts
# the returned markdown lands in the document with #status answering; leg B asserts the panel
# keeps the honest "AI not wired" answer and the document is NOT mutated.
#   usage:  bash apps/web/apps/ribbon-leptos/gate/ai-roundtrip.sh
# Exit code is the gate result. Playwright comes from the MAIN checkout's e2e node_modules
# (pnpm; worktrees have no node_modules) — same contract as common.sh.
set -euo pipefail
ROOT="$(git rev-parse --show-toplevel)"
CRATE="$ROOT/apps/web/apps/ribbon-leptos"
E2E_NM="${WO_E2E_NODE_MODULES:-/home/weiss/git/World-Office/server/tests/node_modules}"
[ -d "$E2E_NM/@playwright/test" ] || { echo "gate: playwright not found at $E2E_NM (set WO_E2E_NODE_MODULES)"; exit 2; }

cd "$CRATE"
LOG="$(mktemp)"
if ! trunk build --release >"$LOG" 2>&1; then grep -E "^error|ERROR|error\[" -A6 "$LOG" | head -60; echo "gate: BUILD FAILED"; exit 1; fi
grep -E "wasm-bindgen version|success" "$LOG" | tail -2 || true
WASM=$(ls dist/*_bg.wasm | head -1)
printf 'gate: wasm %s B (%s B gzip)\n' "$(stat -c%s "$WASM")" "$(gzip -9c "$WASM" | wc -c)"

# A probe that never exits (browser.close() hanging after a crash) must fail loudly, not hang
# the gate — and the agent waiting on it — forever.
NODE_PATH="$E2E_NM" timeout -k 5 300 node gate/ai-roundtrip.cjs "$CRATE/dist"
