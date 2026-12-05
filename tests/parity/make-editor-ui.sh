#!/usr/bin/env bash
# make-editor-ui.sh — stage the editor-ui bundle for a legion deploy.
#
# Prod (legion, opencloud-compose) serves editor UI from
# ~/editor-ui-<sha>/{word,sheet,slide,diagram,pdf} via ro compose mounts. The
# compose file points at ~/editor-ui-latest, a SYMLINK to the release dir —
# a flip re-points the symlink and recreates the container (the mounts of a
# running container are fixed at creation). Never cp/rm through the symlink:
# `cp -a ~/editor-ui-latest ~/editor-ui-<new>` copies the LINK, and the next
# rm -rf lands in the live release (2026-11-25: that cost the 3c8c1f9 bundle).
# There is NO automated deploy (see .github/workflows/deploy.yml NOTE):
# production is VPN-only, GitHub runners cannot reach it.
#
# word/  = the Leptos WASM editor (wo-ribbon-leptos), trunk build --release
#          from the tree (build_word() -> scripts/build-word-wasm.sh). The
#          React canvas editor is RETIRED — the app is gone from the tree;
#          the wasm editor replaced it as the deployed word editor.
#          sheet/slide/diagram/pdf still come from the suite artifact zip
#          (no wasm port — React remains their editor).
#
# Every dir gets build-info.json {sha} — deploy-freshness.cjs gates on it.
#
# Usage: tests/parity/make-editor-ui.sh <sha7> <artifact-zip|artifact-id>
#   <artifact-zip>  already-downloaded frontend-dist zip (sheet/slide/diagram/pdf)
# Output: ~/editor-ui-<sha>/ on legion, plus flip instructions.
# (word/ is built locally — needs trunk + the wasm32 target, see
#  scripts/build-word-wasm.sh.)
set -euo pipefail
SHA="${1:?usage: make-editor-ui.sh <sha7> [artifact-zip|artifact-id]}"
ZIP="${2:-}"
REPO="$(git rev-parse --show-toplevel)"
STAGE="/tmp/editor-ui-$SHA"

rm -rf "$STAGE" && mkdir -p "$STAGE"
if [ -n "$ZIP" ] && [ -f "$ZIP" ]; then
  /usr/bin/python3 - "$ZIP" "$STAGE" <<'EOF'
import sys, zipfile, json, pathlib
zip_path, stage = sys.argv[1], sys.argv[2]
zipfile.ZipFile(zip_path).extractall(stage)
EOF
else
  echo "usage: make-editor-ui.sh <sha7> <frontend-dist.zip>" >&2
  echo "  fetch: cd $REPO/server && gh api repos/:owner/:repo/actions/runs/<deploy-run-id>/artifacts" >&2
  exit 1
fi
build_word() {
  local OUT="$1"
  bash "$REPO/scripts/build-word-wasm.sh" "$OUT/word" \
    || { echo "word wasm build failed" >&2; exit 1; }
}
# word/ = ALWAYS built fresh from the tree as the wasm editor (needs trunk);
# the artifact zip's word/, if any, is the retired React build — never ship it.
build_word "$STAGE"
for d in sheet slide diagram pdf; do
  [ -d "$STAGE/$d" ] || { echo "missing $d in artifact" >&2; exit 1; }
done
# word/ comes from build_word (always, fresh wasm from the tree) — nothing
# else to copy for it; the zip is only sheet/slide/diagram/pdf now.
mkdir -p "$STAGE/word"
printf '{"sha":"%s","builtAt":"%s"}\n' "$SHA" "$(date -u +%F)" > "$STAGE/build-info.json"
for d in word sheet slide diagram pdf; do cp "$STAGE/build-info.json" "$STAGE/$d/build-info.json"; done

cat <<EOF
staged: $STAGE
deploy:
  ssh legion-vpn "test ! -e ~/editor-ui-$SHA"            # new release dir, never write through an existing one
  rsync -a $STAGE/ legion-vpn:~/editor-ui-$SHA/
  ssh legion-vpn "ln -sfn editor-ui-$SHA editor-ui-latest && docker compose -p opencloud-compose --project-directory /home/weiss/opencloud-compose -f /home/weiss/opencloud-compose/docker-compose.yml up -d --no-deps docserver"
verify: node tests/parity/surfaces/deploy-freshness.cjs
EOF
