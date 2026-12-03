#!/usr/bin/env bash
# gate/oosurface/capture.sh — build + serve + capture the CURRENT checkout's ribbon at the
# OO census width (827px) into a shared capture dir, merged with the committed OO golden.
#
#   usage: bash gate/oosurface/capture.sh <outdir>      (outdir must be empty/mktemp)
#   env:   WO_E2E_NODE_MODULES (playwright), PYTHON (default /usr/bin/python3)
# Writes: <outdir>/oo.json, <outdir>/wo.json, <outdir>/groups.json, <outdir>/styles.json
# (the full capture dir the diff scorer expects — one build+serve+capture for many tabs)
set -euo pipefail
ROOT="$(git rev-parse --show-toplevel)"
HERE="$ROOT/apps/web/apps/ribbon-leptos/gate/oosurface"
OUT="${1:?usage: capture.sh <outdir>}"
PYTHON="${PYTHON:-/usr/bin/python3}"
[ -x "$PYTHON" ] || PYTHON=python3
export WO_E2E_NODE_MODULES="${WO_E2E_NODE_MODULES:-/tmp/wo-pw/node_modules}"
[ -d "$WO_E2E_NODE_MODULES/@playwright/test" ] || { echo "capture: playwright missing at $WO_E2E_NODE_MODULES" >&2; exit 2; }
CRATE="$ROOT/apps/web/apps/ribbon-leptos"
cd "$CRATE"

LOG="$(mktemp)"
if ! trunk build --release >"$LOG" 2>&1; then grep -E "^error|error\[" -A6 "$LOG" | head -30; echo "capture: BUILD FAILED"; exit 1; fi

PORT=""
for p in $(shuf -i 8800-8899); do
  if ! (exec 3<>"/dev/tcp/127.0.0.1/$p") 2>/dev/null; then PORT=$p; break; fi
done
[ -n "$PORT" ] || { echo "capture: no free port" >&2; exit 2; }
/usr/bin/python3 -m http.server "$PORT" --bind 127.0.0.1 --directory dist >/dev/null 2>&1 &
SRV=$!
trap 'kill "$SRV" 2>/dev/null || true' EXIT
sleep 0.7
NODE_PATH="$WO_E2E_NODE_MODULES" timeout -k 5 300 node "$HERE/wo-local-capture.cjs" \
  --url "http://127.0.0.1:$PORT/" --out "$OUT" --tag demo827-de-DE >/dev/null 2>&1 \
  || { echo "capture: WO capture failed (app crashed during capture?)" >&2; exit 1; }

"$PYTHON" - "$OUT" "$HERE" <<'EOF'
import json, shutil, sys
work, here = sys.argv[1], sys.argv[2]
shutil.copy(f"{here}/oo.json", f"{work}/oo.json")
g = json.load(open(f"{work}/groups.json"))
gold = json.load(open(f"{here}/groups-oo-golden.json"))
for key in g.get("groups", {}):
    if key in gold["groups"]:
        g["groups"][key]["oo"] = gold["groups"][key]["oo"]
json.dump(g, open(f"{work}/groups.json", "w"), indent=1)
s = json.load(open(f"{work}/styles.json"))
s["oo"] = json.load(open(f"{here}/styles-oo-golden.json"))["oo"]
json.dump(s, open(f"{work}/styles.json", "w"), indent=1)
EOF
echo "capture: OK $OUT"
