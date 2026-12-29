#!/usr/bin/env bash
# deploy-legion.sh — deploy the current tree to legion production.
#
# Runs on legion (the self-hosted runner) because production is VPN-only.
# Stages all six wasm editors (word, sheet, slide, diagram, pdf, word-dom) from
# THIS tree, builds the docserver image from the staged UI, wires the compose
# docserver service (AI env, dataprovider URL, the word-dom editor-ui mount),
# upgrades OpenCloud to the pinned rolling version, and recreates the
# opencloud-compose containers. Verifies the live endpoints.
#
# Usage: OPENCLOUD_VERSION=9.2.0 scripts/deploy-legion.sh
#
# The way back: scripts/rollback-legion.sh. A UI-only deploy is a symlink flip
# plus a docserver restart (step 3), so the rollback is the same two
# primitives in reverse: flip ~/editor-ui-latest to the PREVIOUS staged
# bundle, restart the docserver, verify the live build-info.json reports the
# old sha for every staged editor. This script appends each deployed sha to
# ~/.editor-ui-history (step 1) so the rollback resolves "previous" exactly —
# the bundle dirs' mtimes order builds (cp -a preserves them), not deploys.
# Run its --dry-run first; it refuses when no previous bundle is on record.
#
# AI gateway wiring: the docserver's POST /ai/generate calls the litellm
# gateway (AI_BASE_URL, default http://192.168.42.20:4000/v1) and forwards
# AI_API_KEY as the bearer. The key never lives in this repo or in the compose
# file: it is resolved from the environment or from the ansible-managed secret
# file on legion (~/secrets/ai-api-key, 0600), then handed to docker compose
# as an interpolation variable for the docserver service.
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

# ── AI gateway env (docserver /ai/generate) ─────────────────────────────────
# Resolution order: AI_API_KEY env → ansible-managed secret file → legacy
# LITELLM_API_KEY env → empty (docserver then calls the gateway anonymously,
# exactly as before this wiring existed). The secret file is provisioned by
# ansible from the vault; this script only reads it, never writes keys.
AI_SECRET_FILE="${AI_SECRET_FILE:-$HOME/secrets/ai-api-key}"
AI_API_KEY="${AI_API_KEY:-}"
if [ -z "$AI_API_KEY" ] && [ -r "$AI_SECRET_FILE" ]; then
  AI_API_KEY="$(tr -d '\r\n' < "$AI_SECRET_FILE")"
fi
if [ -z "$AI_API_KEY" ] && [ -n "${LITELLM_API_KEY:-}" ]; then
  AI_API_KEY="$LITELLM_API_KEY"
fi
# AI_BASE_URL defaults to the docserver's built-in VPS gateway; a
# companion ansible-managed file can override it the same way.
AI_BASE_URL="${AI_BASE_URL:-}"
if [ -z "$AI_BASE_URL" ] && [ -r "$AI_SECRET_FILE.base_url" ]; then
  AI_BASE_URL="$(tr -d '\r\n' < "$AI_SECRET_FILE.base_url")"
fi
export AI_API_KEY AI_BASE_URL
if [ -n "$AI_API_KEY" ]; then
  echo "ai gateway: AI_API_KEY resolved (${#AI_API_KEY} chars), base ${AI_BASE_URL:-<docserver default>}"
else
  echo "ai gateway: no key yet (env/ansible-managed $AI_SECRET_FILE unset) — /ai/generate stays anonymous" >&2
fi

# ── 1. Stage the six wasm editors fresh from the tree ───────────────────────
bash "$REPO/tests/parity/make-editor-ui.sh" "$SHA" >/tmp/editor-ui-stage.log 2>&1
STAGE="/tmp/editor-ui-$SHA"
NEW="$HOME/editor-ui-$SHA"
if [ ! -e "$NEW" ]; then
  cp -a "$STAGE" "$NEW"          # new release dir; never write through a symlink
fi
ln -sfn "editor-ui-$SHA" "$HOME/editor-ui-latest"

# Deploy history for the rollback path (scripts/rollback-legion.sh): a flip
# log, one sha per line, this deploy appended on top. The rollback reads it
# bottom-up to find the bundle that was serving before the current one; a
# missing or stale entry makes the rollback REFUSE and ask for --to rather
# than guess. Idempotent: re-running the same deploy does not duplicate.
if [ "$(tail -n 1 "$HOME/.editor-ui-history" 2>/dev/null)" != "$SHA" ]; then
  echo "$SHA" >> "$HOME/.editor-ui-history"
fi

# ── 2. Build the docserver image ONLY when the SERVER changed ───────────────
# Measured 2026-12-12: the compose file bind-mounts ~/editor-ui-latest/{word,sheet,slide,
# diagram,pdf,word-dom} over /app/editor-ui, so the image's own COPY frontend-dist layer is SHADOWED
# on every deploy (verified: the image layer carries the files, the running container serves
# the mounts). Rebuilding the image for a UI-only change therefore re-bakes ~15 MB nothing
# reads. Two paths, one rule — the image is rebuilt when the SERVER can change:
#   * the docserver crate / workspace manifests / its assets changed, or
#   * no image exists yet (first deploy on this host), or
#   * UI_DEPLOY_FORCE_IMAGE=1 (the manual escape hatch).
# A UI-only deploy just re-points the symlink and recreates the container: seconds, not minutes.
# .github/workflows/build-docserver-image.yml still bakes the UI into an image on demand, so
# the mount-less deployment path keeps working — this only stops the AUTOMATED deploy from
# paying for it every time.
cd "$REPO"
SERVER_CHANGED=0
if [ "${UI_DEPLOY_FORCE_IMAGE:-0}" = "1" ]; then
  SERVER_CHANGED=1; echo "image build: forced (UI_DEPLOY_FORCE_IMAGE=1)"
elif ! docker image inspect worldoffice/documentserver:latest >/dev/null 2>&1; then
  SERVER_CHANGED=1; echo "image build: none present on this host"
else
  # The tree the CURRENT image was built from, if the last deploy recorded one.
  PREV="$(cat "$HOME/.wo-docserver-src-sha" 2>/dev/null || echo "")"
  if [ -n "$PREV" ] && [ "$PREV" != "$SHA" ]; then
    if ! git diff --quiet "$PREV" "$SHA" -- \
        core/crates/wo-docserver services core-enterprise services-enterprise \
        Cargo.toml Cargo.lock assets 2>/dev/null; then
      SERVER_CHANGED=1; echo "image build: server-side paths changed since $PREV"
    fi
  elif [ -z "$PREV" ]; then
    # No record (an image built by hand, or the first deploy under this rule): build once.
    SERVER_CHANGED=1; echo "image build: no recorded source sha — building once to establish the baseline"
  fi
fi

if [ "$SERVER_CHANGED" = "1" ]; then
  rm -rf frontend-dist
  mkdir -p frontend-dist
  cp -a "$NEW/." frontend-dist/
  docker build -t worldoffice/documentserver:latest \
    -f core/crates/wo-docserver/Dockerfile . >/tmp/docserver-build.log 2>&1
  rm -rf frontend-dist
  echo "$SHA" > "$HOME/.wo-docserver-src-sha"
else
  echo "image build: SKIPPED — the UI is volume-mounted; recreating the container is enough"
fi
echo "docserver image: $(docker images worldoffice/documentserver --format '{{.ID}} {{.CreatedSince}}')"

# ── 2b. Wire the AI env into the compose docserver service ──────────────────
# The compose file gets interpolation placeholders ("${AI_API_KEY:-}") only —
# docker compose substitutes the resolved values from the environment above at
# `up` time, so no secret is ever written into the compose file. Idempotent.
if ! grep -q 'AI_API_KEY:' "$COMPOSE"; then
  cp -a "$COMPOSE" "$COMPOSE.bak-ai-$SHA-$(date +%Y%m%d%H%M%S)"
  /usr/bin/python3 - "$COMPOSE" <<'PY'
import re, sys
path = sys.argv[1]
lines = open(path).read().splitlines(True)
out, in_docserver, inserted = [], False, False
for line in lines:
    out.append(line)
    if re.match(r"^  docserver:\s*$", line):
        in_docserver = True
    elif re.match(r"^  \S", line):
        in_docserver = False
    elif in_docserver and not inserted and re.match(r"^(\s+)environment:\s*$", line):
        ind = line[: -len(line.lstrip())]
        out.append(ind + "  # AI gateway — values are interpolated by docker compose from\n")
        out.append(ind + "  # scripts/deploy-legion.sh; the key itself never lands in this file.\n")
        out.append(ind + '  AI_API_KEY: "${AI_API_KEY:-}"\n')
        out.append(ind + '  AI_BASE_URL: "${AI_BASE_URL:-}"\n')
        inserted = True
if not inserted:
    sys.exit("docserver environment block not found in compose")
open(path, "w").write("".join(out))
PY
fi

# ── 2c. Wire the WOPI dataprovider URL into the compose opencloud service ───
# The collaboration container dials the dataprovider URL the storage registry
# advertises. The default (http://localhost:9158) is loopback INSIDE the
# opencloud container — cross-container GetFile/PutFile dial nothing and the
# WOPI contents read/write seam 500s (ocis-e2e check editor-save / editor-load).
# Bind the dataprovider on all interfaces and advertise the compose-net name.
# Idempotent, same pattern as 2b.
if ! grep -q 'STORAGE_USERS_DATA_SERVER_URL:' "$COMPOSE"; then
  cp -a "$COMPOSE" "$COMPOSE.bak-dataprovider-$SHA-$(date +%Y%m%d%H%M%S)"
  /usr/bin/python3 - "$COMPOSE" <<'PY'
import sys
path = sys.argv[1]
text = open(path).read()
anchor = "      NATS_NATS_HOST: 0.0.0.0\n"
if anchor not in text:
    sys.exit("opencloud environment anchor (NATS_NATS_HOST) not found in compose")
add = anchor + (
    "      # WOPI GetFile/PutFile: the collaboration container dials the dataprovider\n"
    "      # URL the storage registry advertises (see scripts/deploy-legion.sh 2c).\n"
    "      STORAGE_USERS_HTTP_ADDR: \"0.0.0.0:9158\"\n"
    "      STORAGE_USERS_DATA_SERVER_URL: \"http://opencloud:9158/data\"\n"
)
open(path, "w").write(text.replace(anchor, add, 1))
PY
fi

# ── 2d. Wire the word-dom editor-ui mount into the compose docserver service ─
# word-dom is the sixth editor: step 1 stages ~/editor-ui-<sha>/word-dom and wo-docserver
# registers the /word-dom/ routes, but a route without a mount serves nothing -- on
# 2026-12-14 https://editor.cloud.graphwiz.ai/word-dom/ 404'd while the bundle sat staged,
# because the compose listed the five original mounts only. The five were written by hand;
# this one is wired like 2b/2c: idempotent, backed up first, same shape as its siblings.
# A NEW bind-mount is a compose CONFIG change, not a UI-only flip: step 3's `up -d` then
# RECREATES the docserver container, because a `restart` keeps the mount set the container
# was created with and would go on serving the old five.
WORD_DOM_MOUNT_ADDED=0
if ! grep -q 'editor-ui-latest/word-dom:/app/editor-ui/word-dom:ro' "$COMPOSE"; then
  cp -a "$COMPOSE" "$COMPOSE.bak-word-dom-$SHA-$(date +%Y%m%d%H%M%S)"
  /usr/bin/python3 - "$COMPOSE" <<'PY'
import sys
path = sys.argv[1]
text = open(path).read()
anchor = "      - /home/weiss/editor-ui-latest/pdf:/app/editor-ui/pdf:ro\n"
if text.count(anchor) != 1:
    sys.exit("docserver pdf editor-ui mount anchor not found (or ambiguous) in compose")
add = anchor + "      - /home/weiss/editor-ui-latest/word-dom:/app/editor-ui/word-dom:ro\n"
open(path, "w").write(text.replace(anchor, add, 1))
PY
  WORD_DOM_MOUNT_ADDED=1
  echo "compose: word-dom editor-ui mount added (backup $COMPOSE.bak-word-dom-*)"
fi

# ── 3. Pin OpenCloud rolling version and recreate the stack ───────────────
if ! grep -q "opencloud-rolling:$OPENCLOUD_VERSION" "$COMPOSE"; then
  cp -a "$COMPOSE" "$COMPOSE.bak-deploy-$SHA-$(date +%Y%m%d%H%M%S)"
  sed -i "s|opencloud-rolling:[0-9.]*|opencloud-rolling:$OPENCLOUD_VERSION|g" "$COMPOSE"
fi
DS_BEFORE="$(docker compose -p opencloud-compose --project-directory "$COMPOSE_DIR" \
  -f "$COMPOSE" ps -q docserver 2>/dev/null || true)"
docker compose -p opencloud-compose --project-directory "$COMPOSE_DIR" \
  -f "$COMPOSE" up -d >/tmp/compose-up.log 2>&1
# `up -d` is a NO-OP when the image tag did not change (same :latest id) — and a UI-only
# deploy flips the editor-ui-latest symlink WITHOUT rebuilding the image, so the container
# would keep serving the previous bundle. Restart the docserver explicitly in that case: the
# bind mounts are re-read on restart, which is the whole point of the volume-mounted UI.
# A NEW mount (2d) is different: it only exists for a container CREATED after the compose
# edit, which `up -d` does because the service config changed. Prove it did — a container
# that kept its id kept its old mount set, and a later 404 on /word-dom/ would be the
# first symptom. The check is scoped to the deploy that added the mount, so a restart-only
# UI flip (same id, by design) is not mistaken for it.
if [ "$WORD_DOM_MOUNT_ADDED" = "1" ]; then
  DS_AFTER="$(docker compose -p opencloud-compose --project-directory "$COMPOSE_DIR" \
    -f "$COMPOSE" ps -q docserver 2>/dev/null || true)"
  if [ -z "$DS_AFTER" ] || [ "$DS_AFTER" = "$DS_BEFORE" ]; then
    echo "compose gained the word-dom mount but the docserver container was NOT recreated" \
         "(id ${DS_AFTER:-none}, was ${DS_BEFORE:-none}) — a restart cannot pick up a new bind-mount" >&2
    tail -n 20 /tmp/compose-up.log >&2 || true
    exit 1
  fi
  echo "docserver recreated for the word-dom mount (${DS_BEFORE:-none} -> $DS_AFTER)"
fi
if [ "$SERVER_CHANGED" != "1" ]; then
  docker compose -p opencloud-compose --project-directory "$COMPOSE_DIR" \
    -f "$COMPOSE" restart docserver >>/tmp/compose-up.log 2>&1
  echo "docserver restarted so the re-pointed editor-ui mounts are re-read"
fi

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
# The deployed SHA must be what the LIVE server reports — from ALL SIX editors. On a UI-only
# deploy the docserver was RESTARTED a moment ago (step 3), and /health answers "ok" from a
# container that is still coming up -- so polling /health alone lets the build-info check
# below race the restart and read the PREVIOUS bundle. Poll the assertion itself instead:
# 60 x 2s is generous for a container that took ~10s to come back, and a wrong sha after
# that is a real failure. A 404 that never clears names the app: that is a mount the compose
# lacks (2026-12-14, /word-dom/) or a route the running image predates, never a race.
# The checked set is DERIVED from what make-editor-ui.sh stages, not hardcoded: a hardcoded list is
# how /word-dom/ sat at 404 while "wired in" -- add a seventh editor and a hardcoded loop simply
# never looks at it. Parse the staging pairs out of the script itself, so staging and verification
# cannot drift apart.
STAGED_APPS="$(sed -n '/^for pair in/,/do$/p' "$REPO/tests/parity/make-editor-ui.sh" 2>/dev/null \
  | grep -oE '"[a-z0-9-]+ [a-z0-9-]+"' | tr -d '"' | awk '{print $2}' | tr '\n' ' ')"
# A parse that yields nothing must FAIL LOUDLY, not fall back silently. The whole point of deriving the
# set is that verification cannot drift from staging; a quiet fallback to five hardcoded names would
# recreate exactly the hole that let /word-dom/ sit at 404 (a renamed staging loop -> the check silently
# stops looking at the sixth app). The old `|| STAGED_APPS="word sheet slide diagram pdf"` was worse than
# no check: it looks green while verifying less.
if [ -z "$STAGED_APPS" ]; then
  echo "deploy: could not derive the staged app set from tests/parity/make-editor-ui.sh" >&2
  echo "        (the 'for pair in' loop moved or changed shape?). Refusing to verify a guessed" >&2
  echo "        set -- fix the parse rather than letting the deploy check nothing." >&2
  exit 1
fi
# shellcheck disable=SC2086  # intentional word-splitting of the app list
for i in $(seq 1 60); do
  missing=""
  for app in $STAGED_APPS; do
    live="$(curl -fsS --max-time 10 "$PUBLIC_URL/$app/build-info.json" 2>/dev/null || true)"
    echo "$live" | grep -q "\"sha\":\"$SHA\"" || missing="$missing $app"
  done
  [ -z "$missing" ] && break
  if [ "$i" -eq 60 ]; then
    # shellcheck disable=SC2086  # intentional word-splitting of the app list
    for app in $missing; do
      echo "live /$app/build-info.json -> $(curl -sS --max-time 10 -w ' [%{http_code}]' \
        "$PUBLIC_URL/$app/build-info.json" 2>&1 | tr -d '\n' | head -c 160)" >&2
    done
    echo "live build-info never reported sha $SHA for:$missing" >&2; exit 1
  fi
  sleep 2
done
# shellcheck disable=SC2086  # intentional word-splitting of the app list
for app in $STAGED_APPS; do
  echo "live /$app/build-info.json: $(curl -fsS --max-time 10 "$PUBLIC_URL/$app/build-info.json" 2>/dev/null || echo missing)"
done
# AI gateway: POST /ai/generate must answer 200 end-to-end (real litellm call).
# Warn-only so a provisioned-but-down upstream never blocks the stack deploy.
ai_status="$(curl -sS -o /tmp/deploy-ai.out -w '%{http_code}' --max-time 60 \
  -X POST -H 'Content-Type: application/json' \
  -d '{"prompt":"Reply with the single word: ok","format":"markdown"}' \
  "$PUBLIC_URL/ai/generate" 2>/dev/null || true)"
if [ "$ai_status" = "200" ]; then
  echo "ai/generate: 200 ($(head -c 60 /tmp/deploy-ai.out | tr -d '\n')…)"
else
  echo "ai/generate: HTTP ${ai_status:-none} — key $([ -n "$AI_API_KEY" ] && echo 'set, upstream failing' || echo "missing (provision $AI_SECRET_FILE)")" >&2
fi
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
