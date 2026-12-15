#!/usr/bin/env bash
# smoke.sh — probe the demo sandbox THROUGH the nginx edge (gw), the way a
# browser does. Nothing here talks to a container port: what this proves is
# that the edge routes land on the right backend, including the co-editing
# routes `gw` carries straight to the coauthoring container
# (/coauthoring/health, /sessions, /ws upgrade).
#
# Usage:
#   deploy/demo/smoke.sh [HOST_IP]       # default HOST_IP / 192.168.42.7
#
# Env:
#   HOST_IP        where gw listens (same default as the compose file)
#   SMOKE_SCHEME   https (default — gw terminates the self-signed cert)
#   SMOKE_TIMEOUT  per-request curl timeout in seconds (default 15)
#
# Exits 1 on the first run with any failed probe (all probes run, so one run
# shows everything that is broken). Needs only curl.
set -uo pipefail

HOST="${1:-${HOST_IP:-192.168.42.7}}"
SCHEME="${SMOKE_SCHEME:-https}"
OC_URL="$SCHEME://$HOST:9200"          # OpenCloud (WOPI host)
ED_URL="$SCHEME://$HOST:8082"          # editor host: docserver + co-editing routes
# gw terminates a SELF-SIGNED cert (setup-certs.sh) → -k is the sandbox norm.
CURL=(curl -sS -k --max-time "${SMOKE_TIMEOUT:-15}")

BODY="$(mktemp)"; ERR="$(mktemp)"
trap 'rm -f "$BODY" "$ERR"' EXIT
PASS=0; FAIL=0

# probe NAME URL [PATTERN] — expects HTTP 200; with PATTERN also a body match.
probe() {
  local name="$1" url="$2" want="${3:-}" code body err
  : > "$BODY"   # fresh file: a no-response must not show the previous probe's body
  code="$("${CURL[@]}" -o "$BODY" -w '%{http_code}' "$url" 2>"$ERR")" || code="000"
  body="$(head -c 240 "$BODY" 2>/dev/null | tr '\n' ' ')"
  err="$(head -c 200 "$ERR" 2>/dev/null | tr '\n' ' ')"
  if [ "$code" = "200" ] && { [ -z "$want" ] || grep -q -- "$want" "$BODY"; }; then
    printf 'ok    %-26s %s\n' "$name" "$url"; PASS=$((PASS + 1))
  else
    printf 'FAIL  %-26s %s\n        HTTP %s%s  body: %s\n' "$name" "$url" "$code" \
      "${err:+ curl: $err}" "$body"
    FAIL=$((FAIL + 1))
  fi
}

# ws_probe NAME URL — sends a real WebSocket upgrade and expects 101.
# curl prints the response head and then blocks on the (long-lived) socket;
# --max-time 3 ends it (exit 28, expected) — only the status line decides.
ws_probe() {
  local name="$1" url="$2" head
  head="$(curl -sS -k -i --max-time 3 \
      -H 'Connection: Upgrade' -H 'Upgrade: websocket' \
      -H 'Sec-WebSocket-Version: 13' \
      -H 'Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==' \
      "$url" 2>/dev/null || true)"
  case "$head" in
    *" 101 "*)
      printf 'ok    %-26s %s  (101 Switching Protocols)\n' "$name" "$url"
      PASS=$((PASS + 1)) ;;
    *)
      printf 'FAIL  %-26s %s\n        no 101 from the edge — got: %s\n' \
        "$name" "$url" "$(printf '%s' "$head" | head -1)"
      FAIL=$((FAIL + 1)) ;;
  esac
}

echo "smoke: $SCHEME://$HOST (opencloud :9200, editor :8082)"

# OpenCloud — the same probe its compose healthcheck uses.
probe "opencloud idp"  "$OC_URL/.well-known/openid-configuration"
# Editor host (docserver) — the editor UI and its liveness, as in the README.
probe "docserver /health" "$ED_URL/health" "ok"
probe "editor /word/"     "$ED_URL/word/"
# Co-editing, all through the edge's routed paths:
#   /coauthoring/health → the coauthoring service (its JSON names itself —
#                         the docserver's /health is plain text, so a wrong
#                         backend cannot pass this)
#   /sessions            → session API (list; `[]` on a fresh stack)
#   /ws/{id}             → the WebSocket upgrade passthrough
probe "coauthoring /health" "$ED_URL/coauthoring/health" "coauthoring-service"
probe "coauthoring /sessions" "$ED_URL/sessions"
ws_probe "coauthoring /ws upgrade" "$ED_URL/ws/smoke-$$?user_id=smoke&username=smoke"

echo "smoke: $PASS ok, $FAIL failed"
[ "$FAIL" -eq 0 ]
