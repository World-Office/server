#!/usr/bin/env bash
# ocis-e2e.sh — run the LIVE legion OCIS→WOPI e2e (tests/parity/ocis-e2e.cjs).
#
# Prints one ^PASS / ^FAIL line per check (the gate greps output, never exit
# codes) and exits 0 only when every check passed. Every curl carries a hard
# --max-time: the public hostnames hang instead of refusing, and a hung probe
# must not eat the gate's timeout.
#
# Env:
#   WO_E2E_NODE_MODULES  Playwright install (default /tmp/wo-pw/node_modules)
#   OCIS_URL             OCIS API origin   (default http://192.168.42.42:9200)
#   DOCSERVER_URL        wo-docserver      (default http://192.168.42.42:8082)
#   OCIS_WEB_URL         web-UI origin     (default https://cloud.graphwiz.ai)
#   OCIS_USER/OCIS_PASS  OCIS credentials  (default admin / wo-od-2026)

set -u
cd "$(git rev-parse --show-toplevel 2>/dev/null || pwd)" || exit 1

SPEC="tests/parity/ocis-e2e.cjs"
[ -f "$SPEC" ] || { echo "FAIL ocis-e2e — $SPEC missing"; exit 1; }

OCIS_URL="${OCIS_URL:-http://192.168.42.42:9200}"
DOCSERVER_URL="${DOCSERVER_URL:-http://192.168.42.42:8082}"
export OCIS_URL DOCSERVER_URL

# ── preflight: the live endpoints must answer within --max-time ─────────────
code() { curl -s --max-time 10 -o /dev/null -w '%{http_code}' "$@" || echo 000; }

oc=$(code "$OCIS_URL/.well-known/openid-configuration")
[ "$oc" = "200" ] || { echo "FAIL ocis-e2e preflight — OCIS $OCIS_URL unreachable (HTTP $oc)"; exit 1; }

dh=$(curl -s --max-time 10 "$DOCSERVER_URL/health" || true)
case "$dh" in *ok*) ;; *) echo "FAIL ocis-e2e preflight — docserver $DOCSERVER_URL/health: ${dh:-no answer}"; exit 1 ;; esac

[ -f "${WO_E2E_NODE_MODULES:-/tmp/wo-pw/node_modules}/playwright/package.json" ] \
  || { echo "FAIL ocis-e2e preflight — no Playwright under ${WO_E2E_NODE_MODULES:-/tmp/wo-pw/node_modules}"; exit 1; }

# ── run: the spec prints the ^PASS/^FAIL lines and owns the exit code ───────
NODE_PATH="${WO_E2E_NODE_MODULES:-/tmp/wo-pw/node_modules}"
export NODE_PATH
LOG="$(mktemp /tmp/ocis-e2e.XXXXXX.log)"
node "$SPEC" | tee "$LOG"
rc=${PIPESTATUS[0]}

n=$(grep -cE '^PASS' "$LOG" || true)
f=$(grep -cE '^FAIL' "$LOG" || true)
rm -f "$LOG"
if [ "$rc" -eq 0 ] && [ "$f" -eq 0 ] && [ "$n" -ge 5 ]; then
  echo "ocis-e2e runner: $n checks PASS, rc=$rc"
  exit 0
fi
echo "ocis-e2e runner: $n PASS / $f FAIL, rc=$rc"
exit 1
