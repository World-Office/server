#!/usr/bin/env bash
# gate/oosurface/parity.sh <tabkey> [--min-coverage N] — per-tab OO-surface parity gate.
#
# Scores the CURRENT checkout's ribbon against the committed OnlyOffice golden
# (gate/oosurface/oo.json — captured from the live OO 9.4 demo at 827×874, lang de).
# The WO side is captured fresh by running THIS worktree's app (trunk build + local
# capture at the same 827px width, via gate/oosurface/wo-local-capture.cjs).
#
# Exit 0 iff the requested tab has no layout finding AND (optionally) coverage >= N.
# Everything is path-safe from any worktree (git toplevel + repo-relative paths only).
#
#   usage: bash gate/oosurface/parity.sh home --min-coverage 90
#   env:   WO_E2E_NODE_MODULES (playwright), PYTHON (default /usr/bin/python3)
set -euo pipefail
ROOT="$(git rev-parse --show-toplevel)"
HERE="$ROOT/apps/web/apps/ribbon-leptos/gate/oosurface"
TAB="${1:?usage: parity.sh <tabkey> [--min-coverage N]}"
shift || true
MIN=""
if [ "${1:-}" = "--min-coverage" ]; then MIN="${2:?--min-coverage needs a number}"; fi
PYTHON="${PYTHON:-/usr/bin/python3}"
[ -x "$PYTHON" ] || PYTHON=python3
export WO_E2E_NODE_MODULES="${WO_E2E_NODE_MODULES:-/tmp/wo-pw/node_modules}"
[ -d "$WO_E2E_NODE_MODULES/@playwright/test" ] || { echo "parity: playwright missing at $WO_E2E_NODE_MODULES" >&2; exit 2; }
CRATE="$ROOT/apps/web/apps/ribbon-leptos"
cd "$CRATE"

LOG="$(mktemp)"
if ! trunk build --release >"$LOG" 2>&1; then grep -E "^error|error\[" -A6 "$LOG" | head -30; echo "parity: BUILD FAILED"; exit 1; fi

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
PORT=""
for p in $(shuf -i 8800-8899); do
  if ! (exec 3<>"/dev/tcp/127.0.0.1/$p") 2>/dev/null; then PORT=$p; break; fi
done
[ -n "$PORT" ] || { echo "parity: no free port" >&2; exit 2; }
/usr/bin/python3 -m http.server "$PORT" --bind 127.0.0.1 --directory dist >/dev/null 2>&1 &
SRV=$!
trap 'kill "$SRV" 2>/dev/null || true; rm -rf "$WORK"' EXIT
sleep 0.7
NODE_PATH="$WO_E2E_NODE_MODULES" timeout -k 5 300 node "$HERE/wo-local-capture.cjs" \
  --url "http://127.0.0.1:$PORT/" --out "$WORK" --tag demo827-de-DE >/dev/null 2>&1 \
  || { echo "parity: WO capture failed (app crashed during capture? pageerrors?)" >&2; exit 1; }

# 2) merge OO golden into the capture (oo.json full golden; groups/styles oo side from goldens)
"$PYTHON" - "$WORK" "$HERE" <<'EOF'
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
print("merged golden into", work)
EOF

# 3) score via the vendored diff scorer (imports layout-diff.py from its own dir)
VERDICT="$WORK/verdict.json"
set +e
"$PYTHON" - "$WORK" "$HERE" "$TAB" "$MIN" "$VERDICT" <<'EOF'
import importlib.util, json, pathlib, sys
work, here, tab, mincov, out = sys.argv[1], sys.argv[2], sys.argv[3], sys.argv[4], sys.argv[5]
spec = importlib.util.spec_from_file_location("sbsd", f"{here}/diff.py")
d = importlib.util.module_from_spec(spec); spec.loader.exec_module(d)
res = d.analyse(pathlib.Path(work))
t = res["tabs"].get(tab)
cov = t["coverage"] if t else 0.0
ok = bool(t and t.get("ok"))
if mincov:
    ok = ok and cov >= float(mincov)
json.dump({"tab": tab, "ok": ok, "coverage": cov, "missing": (t or {}).get("missing", []),
           "extra": (t or {}).get("extra", []), "findings": (t or {}).get("findings", []),
           "height": (t or {}).get("height"), "rows": (t or {}).get("rows"),
           "groups": (t or {}).get("groups"), "buttons": (t or {}).get("buttons")}, open(out, "w"))
sys.exit(0 if ok else 1)
EOF
RC=$?
set -e
"$PYTHON" - "$VERDICT" <<'EOF'
import json, sys
v = json.load(open(sys.argv[1]))
print("PASS" if v["ok"] else "FAIL", f"{v['tab']} coverage {v['coverage']:.0f}%",
      f"missing {len(v['missing'])}", f"extra {len(v['extra'])}", f"height {v['height']}")
EOF
exit $RC
