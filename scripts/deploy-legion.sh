#!/usr/bin/env bash
# deploy-legion.sh — deploy the current tree to legion production.
#
# Runs on legion (the self-hosted runner) because production is VPN-only.
# Stages all five wasm editors from THIS tree, builds the docserver image
# from the staged UI, upgrades OpenCloud to the pinned rolling version, and
# recreates the opencloud-compose containers. Verifies the live endpoints.
#
# Usage: OPENCLOUD_VERSION=9.2.0 scripts/deploy-legion.sh
set -euo pipefail

REPO="$(git rev-parse --show-toplevel)"
SHA="$(git rev-parse --short HEAD)"
COMPOSE_DIR="/home/weiss/opencloud-compose"
COMPOSE="$COMPOSE_DIR/docker-compose.yml"
OPENCLOUD_VERSION="${OPENCLOUD_VERSION:-9.2.0}"
# Verify the deployed containers from legion itself (the public host may be
# unreachable from the runner).
PUBLIC_URL="${PUBLIC_URL:-http://192.168.42.42:8082}"
CLOUD_URL="${CLOUD_URL:-http://192.168.42.42:9200}"

export PATH="$HOME/.cargo/bin:$PATH"

# ── 1. Stage the five wasm editors fresh from the tree ──────────────────────
bash "$REPO/tests/parity/make-editor-ui.sh" "$SHA" >/tmp/editor-ui-stage.log 2>&1
STAGE="/tmp/editor-ui-$SHA"
NEW="$HOME/editor-ui-$SHA"
if [ ! -e "$NEW" ]; then
  cp -a "$STAGE" "$NEW"          # new release dir; never write through a symlink
fi
ln -sfn "editor-ui-$SHA" "$HOME/editor-ui-latest"

# ── 2. Build the docserver image from the staged UI ────────────────────────
cd "$REPO"
rm -rf frontend-dist
mkdir -p frontend-dist
cp -a "$NEW/." frontend-dist/
docker build -t worldoffice/documentserver:latest \
  -f core/crates/wo-docserver/Dockerfile . >/tmp/docserver-build.log 2>&1
rm -rf frontend-dist
echo "docserver image: $(docker images worldoffice/documentserver --format '{{.ID}} {{.CreatedSince}}')"

# ── 3. Pin OpenCloud rolling version and recreate the stack ───────────────
if ! grep -q "opencloud-rolling:$OPENCLOUD_VERSION" "$COMPOSE"; then
  cp -a "$COMPOSE" "$COMPOSE.bak-deploy-$SHA-$(date +%Y%m%d%H%M%S)"
  sed -i "s|opencloud-rolling:[0-9.]*|opencloud-rolling:$OPENCLOUD_VERSION|g" "$COMPOSE"
fi
docker compose -p opencloud-compose --project-directory "$COMPOSE_DIR" \
  -f "$COMPOSE" up -d >/tmp/compose-up.log 2>&1

# ── 4. Verify the live deployment ─────────────────────────────────────────
for i in $(seq 1 30); do
  if curl -fsS --max-time 5 "$PUBLIC_URL/health" 2>/dev/null | grep -q "ok"; then break; fi
  sleep 2
  [ "$i" -eq 30 ] && { echo "health never came up" >&2; exit 1; }
done
curl -fsS --max-time 10 "$PUBLIC_URL/api/auth/status" | grep -q "auth_enabled"
curl -fsS --max-time 10 "$PUBLIC_URL/hosting/discovery" | grep -q "<policy>"
curl -fsS --max-time 10 "$PUBLIC_URL/word/" | grep -qE "_bg.wasm|data-trunk"
if curl -fsS --max-time 10 "$PUBLIC_URL/word/" | grep -q 'id="root"'; then
  echo "live /word/ is the retired React editor" >&2
  exit 1
fi
curl -fsS --max-time 10 "$PUBLIC_URL/word/build-info.json" | grep -q "\"sha\":\"$SHA\""
curl -fsS --max-time 15 "$PUBLIC_URL/demo/document" -o /tmp/deploy-demo.docx
/usr/bin/python3 - <<'PY'
import zipfile, sys
z = zipfile.ZipFile("/tmp/deploy-demo.docx")
sys.exit(1 if z.testzip() else 0)
PY
for i in $(seq 1 20); do
  if curl -fsS --max-time 10 "$CLOUD_URL/app/list" 2>/dev/null | /usr/bin/python3 -c '
import json, sys
d = json.load(sys.stdin)
providers = [p for t in d.get("mime-types", []) for p in t.get("app_providers", [])]
sys.exit(0 if providers else 1)'; then break; fi
  sleep 3
  [ "$i" -eq 20 ] && { echo "app registry never populated" >&2; exit 1; }
done
docker ps --format '{{.Names}} | {{.Image}}' | grep -q "opencloud-rolling:$OPENCLOUD_VERSION"
echo "deployed $SHA with OpenCloud $OPENCLOUD_VERSION and verified live"
