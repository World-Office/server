#!/usr/bin/env bash
# gate/oosurface/score-tab.sh <outdir> <tabkey> [--min-coverage N] — score ONE tab of an
# already-captured dir (see capture.sh). Exit 0 iff the tab has no finding and coverage >= N.
#   usage: bash gate/oosurface/score-tab.sh /tmp/cap home --min-coverage 90
set -euo pipefail
ROOT="$(git rev-parse --show-toplevel)"
HERE="$ROOT/apps/web/apps/ribbon-leptos/gate/oosurface"
OUT="${1:?usage: score-tab.sh <outdir> <tabkey> [--min-coverage N]}"
TAB="${2:?tabkey required}"
MIN=""
REQ_TABBAR=0
if [ "${3:-}" = "--min-coverage" ]; then MIN="${4:?--min-coverage needs a number}"; fi
if [ "${3:-}" = "--tabbar" ]; then REQ_TABBAR=1; MIN="${4:?--tabbar needs --min-coverage N}"; fi
PYTHON="${PYTHON:-/usr/bin/python3}"
[ -x "$PYTHON" ] || PYTHON=python3
VERDICT="$OUT/verdict-$TAB.json"
set +e
"$PYTHON" - "$OUT" "$HERE" "$TAB" "$MIN" "$REQ_TABBAR" "$VERDICT" <<'EOF'
import importlib.util, json, pathlib, sys
work, here, tab, mincov, req_tabbar, out = sys.argv[1], sys.argv[2], sys.argv[3], sys.argv[4], sys.argv[5], sys.argv[6]
spec = importlib.util.spec_from_file_location("sbsd", f"{here}/diff.py")
d = importlib.util.module_from_spec(spec); spec.loader.exec_module(d)
res = d.analyse(pathlib.Path(work))
t = res["tabs"].get(tab)
cov = t["coverage"] if t else 0.0
ok = bool(t and t.get("ok"))
if mincov:
    ok = ok and cov >= float(mincov)
tabbar = res.get("tabbar_findings", [])
if req_tabbar == "1" and tabbar:
    ok = False
json.dump({"tab": tab, "ok": ok, "coverage": cov, "missing": (t or {}).get("missing", []),
           "extra": (t or {}).get("extra", []), "findings": (t or {}).get("findings", []),
           "height": (t or {}).get("height"), "rows": (t or {}).get("rows"),
           "tabbar_findings": tabbar, "surfaces": res.get("surfaces", {})}, open(out, "w"))
sys.exit(0 if ok else 1)
EOF
RC=$?
set -e
"$PYTHON" - "$VERDICT" <<'EOF'
import json, sys
v = json.load(open(sys.argv[1]))
print("PASS" if v["ok"] else "FAIL", f"{v['tab']} coverage {v['coverage']:.0f}%",
      f"missing {len(v['missing'])} extra {len(v['extra'])} findings {len(v['findings'])} height {v['height']}")
if v.get("tabbar_findings"):
    print("  tabbar:", "; ".join(v["tabbar_findings"]))
surf = v.get("surfaces")
if surf:
    print("  surfaces:", "ok" if surf.get("ok") else "gap — " + "; ".join(surf.get("findings", [])))
EOF
exit $RC
