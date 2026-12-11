#!/usr/bin/env bash
# coedit-e2e.sh — run the LIVE two-browser co-edit e2e (tests/parity/coedit-e2e.cjs)
# against the legion deployment: two Playwright contexts (Alice + Bob) co-edit one
# WOPI-backed document through the live coauthoring-service (:8004) and docserver
# (:8082) — ops, cursors, degrade/reconnect and the persisted PUT path.
#
# Prints one ^PASS / ^FAIL line per check (the gate greps output, never exit codes)
# and exits 0 only when every check passed. Every curl carries a hard --max-time:
# the public hostnames hang instead of refusing, and a hung probe must not eat the
# gate's timeout.
#
# The editor UI the e2e drives is built FRESH from this tree
# (scripts/build-editor-wasm.sh ribbon-leptos → $WO_COEDIT_UI, default /tmp/ui-CE-E2E)
# and reused when its marker matches the current HEAD (the deployed :8082 UI predates
# the co-edit client, so the live UI cannot join a session at all).
#
# Env:
#   WO_E2E_NODE_MODULES  Playwright install (default /tmp/wo-pw/node_modules)
#   OCIS_URL             OCIS API origin          (default http://192.168.42.42:9200)
#   DOCSERVER_URL        wo-docserver             (default http://192.168.42.42:8082)
#   COAUTH_URL           coauthoring-service      (default http://192.168.42.42:8004)
#   WO_COEDIT_UI         editor UI dir            (default /tmp/ui-CE-E2E)
#   OCIS_USER/OCIS_PASS  OCIS credentials         (default admin / wo-od-2026)

set -u
cd "$(git rev-parse --show-toplevel 2>/dev/null || pwd)" || exit 1

SPEC="tests/parity/coedit-e2e.cjs"
[ -f "$SPEC" ] || { echo "FAIL coedit-e2e — $SPEC missing"; exit 1; }

OCIS_URL="${OCIS_URL:-http://192.168.42.42:9200}"
DOCSERVER_URL="${DOCSERVER_URL:-http://192.168.42.42:8082}"
COAUTH_URL="${COAUTH_URL:-http://192.168.42.42:8004}"
UI_DIR="${WO_COEDIT_UI:-/tmp/ui-CE-E2E}"
export OCIS_URL DOCSERVER_URL COAUTH_URL WO_COEDIT_UI="$UI_DIR"

# ── preflight: the live endpoints must answer within --max-time ─────────────
code() { curl -s --max-time 10 -o /dev/null -w '%{http_code}' "$@" || echo 000; }

dh=$(curl -s --max-time 10 "$DOCSERVER_URL/health" || true)
case "$dh" in *ok*) ;; *) echo "FAIL coedit-e2e preflight — docserver $DOCSERVER_URL/health: ${dh:-no answer}"; exit 1 ;; esac

ch=$(curl -s --max-time 10 "$COAUTH_URL/health" || true)
case "$ch" in *coauthoring*) ;; *) echo "FAIL coedit-e2e preflight — coauthoring $COAUTH_URL/health: ${ch:-no answer}"; exit 1 ;; esac

oc=$(code "$OCIS_URL/.well-known/openid-configuration")
[ "$oc" = "200" ] || { echo "FAIL coedit-e2e preflight — OCIS $OCIS_URL unreachable (HTTP $oc)"; exit 1; }

[ -f "${WO_E2E_NODE_MODULES:-/tmp/wo-pw/node_modules}/playwright/package.json" ] \
  || { echo "FAIL coedit-e2e preflight — no Playwright under ${WO_E2E_NODE_MODULES:-/tmp/wo-pw/node_modules}"; exit 1; }

# ── the editor UI: fresh from this tree, reused when its HEAD marker matches ─
SHA=$(git rev-parse --short HEAD 2>/dev/null || echo unknown)
if [ -f "$UI_DIR/index.html" ] && [ "$(cat "$UI_DIR/.coedit-built-at" 2>/dev/null)" = "$SHA" ]; then
  echo "coedit-e2e runner: reusing $UI_DIR (built at $SHA)"
else
  echo "coedit-e2e runner: building the editor UI → $UI_DIR (HEAD $SHA)"
  if ! bash scripts/build-editor-wasm.sh ribbon-leptos "$UI_DIR"; then
    echo "FAIL coedit-e2e preflight — editor UI build failed"
    exit 1
  fi
  echo "$SHA" > "$UI_DIR/.coedit-built-at"
fi

# ── run: the spec prints the ^PASS/^FAIL lines and owns the exit code ───────
NODE_PATH="${WO_E2E_NODE_MODULES:-/tmp/wo-pw/node_modules}"
export NODE_PATH
LOG="$(mktemp /tmp/coedit-e2e.XXXXXX.log)"
node "$SPEC" | tee "$LOG"
rc=${PIPESTATUS[0]}

n=$(grep -cE '^PASS' "$LOG" || true)
f=$(grep -cE '^FAIL' "$LOG" || true)
rm -f "$LOG"
if [ "$rc" -eq 0 ] && [ "$f" -eq 0 ] && [ "$n" -ge 6 ]; then
  echo "coedit-e2e runner: $n checks PASS, rc=$rc"
  exit 0
fi
echo "coedit-e2e runner: $n PASS / $f FAIL, rc=$rc"
exit 1
