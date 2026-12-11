#!/usr/bin/env bash
# gate/oosurface/fullframe.sh [--min N] — fullscreen WO-vs-OO surface gate.
#
# Builds THIS worktree's app, captures the WO editor fullscreen at the OO census
# viewport (827x1064), and scores it against the committed OnlyOffice golden
# (gate/oosurface/oo-fullscreen-golden.png) with a top-left LOGO MASK. The two
# screenshots should ideally match except the logo — exit 0 iff match >= N%.
#
#   usage: bash gate/oosurface/fullframe.sh --min 90
#   env:   WO_E2E_NODE_MODULES (playwright), PYTHON (default /usr/bin/python3)
set -euo pipefail
ROOT="$(git rev-parse --show-toplevel)"
HERE="$ROOT/apps/web/apps/ribbon-leptos/gate/oosurface"
MIN=90
[ "${1:-}" = "--min" ] && MIN="${2:?--min needs a number}"
PYTHON="${PYTHON:-/usr/bin/python3}"
[ -x "$PYTHON" ] || PYTHON=python3
export WO_E2E_NODE_MODULES="${WO_E2E_NODE_MODULES:-/tmp/wo-pw/node_modules}"
[ -d "$WO_E2E_NODE_MODULES/@playwright/test" ] || { echo "fullframe: playwright missing at $WO_E2E_NODE_MODULES" >&2; exit 2; }
CRATE="$ROOT/apps/web/apps/ribbon-leptos"
cd "$CRATE"

LOG="$(mktemp)"
if ! trunk build --release >"$LOG" 2>&1; then grep -E "^error|error\[" -A6 "$LOG" | head -20; echo "fullframe: BUILD FAILED"; exit 1; fi

PORT=""
for p in $(shuf -i 8800-8899); do
  if ! (exec 3<>"/dev/tcp/127.0.0.1/$p") 2>/dev/null; then PORT=$p; break; fi
done
[ -n "$PORT" ] || { echo "fullframe: no free port" >&2; exit 2; }
/usr/bin/python3 -m http.server "$PORT" --bind 127.0.0.1 --directory dist >/dev/null 2>&1 &
SRV=$!
trap 'kill "$SRV" 2>/dev/null || true' EXIT
sleep 0.7

OUT="$(mktemp -d)"
trap 'kill "$SRV" 2>/dev/null || true; rm -rf "$OUT"' EXIT
NODE_PATH="$WO_E2E_NODE_MODULES" timeout -k 5 300 node "$HERE/fullframe-capture.cjs" --url "http://127.0.0.1:$PORT/" --out "$OUT/wo-fullscreen.png" >/dev/null 2>&1 \
  || { echo "fullframe: WO capture failed" >&2; exit 1; }

"$PYTHON" "$HERE/fullframe-diff.py" --oo "$HERE/oo-fullscreen-golden.png" --wo "$OUT/wo-fullscreen.png" --min "$MIN" --masks "0,0,140,36;0,36,40,110" \
  || { RO=$?; echo "fullframe: golden" >&2; exit $RO; }
