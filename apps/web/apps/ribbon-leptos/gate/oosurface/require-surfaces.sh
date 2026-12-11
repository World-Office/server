#!/usr/bin/env bash
# gate/oosurface/require-surfaces.sh <outdir> — surface gate: the WO capture must record
# a right-click context menu AND a sidebar panel (OO exposes both at the census width).
#   usage: bash gate/oosurface/require-surfaces.sh /tmp/cap
set -euo pipefail
OUT="${1:?usage: require-surfaces.sh <outdir>}"
PYTHON="${PYTHON:-/usr/bin/python3}"
[ -x "$PYTHON" ] || PYTHON=python3
"$PYTHON" - "$OUT" <<'EOF'
import json, sys
wo = json.load(open(f"{sys.argv[1]}/wo.json"))
surfaces = wo.get("surfaces", {}) or {}
ctx = surfaces.get("contextmenu") or []
side = surfaces.get("sidebar") or []
items = set()
for m in ctx:
    for i in m.get("items", []):
        if i.strip():
            items.add(i.strip().lower())
ok = bool(items) and bool(side)
print("contextmenu items:", len(items), "| sidebar panels:", len(side))
if not items:
    print("FAIL: no right-click context menu items in wo.json.surfaces")
    exit(1)
if not side:
    print("FAIL: no sidebar panels in wo.json.surfaces")
    exit(1)
print("SURFACES OK")
EOF
