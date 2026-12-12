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
#          sheet/slide/diagram/pdf = the Leptos WASM ports (sheet-leptos,
#          presentation-leptos, visio-leptos, pdf-leptos), trunk build --release
#          from the tree (build_suite() -> scripts/build-editor-wasm.sh). The
#          React suite is retired — 2026-12-05, all five editors are wasm.
#
# Every dir gets build-info.json {sha} — deploy-freshness.cjs gates on it.
#
# Usage: tests/parity/make-editor-ui.sh <sha7>
#   ALL five editors are built locally from the tree — needs trunk + the
#   wasm32-unknown-unknown target (see scripts/build-editor-wasm.sh).
# Output: ~/editor-ui-<sha>/ on legion, plus flip instructions.
set -euo pipefail
SHA="${1:?usage: make-editor-ui.sh <sha7> [artifact-zip|artifact-id]}"
ZIP="${2:-}"
REPO="$(git rev-parse --show-toplevel)"
STAGE="/tmp/editor-ui-$SHA"

rm -rf "$STAGE" && mkdir -p "$STAGE"
# A legacy artifact zip is accepted but IGNORED: every editor is built fresh
# from the tree below, so a stale (or React) bundle in a zip can never ship.
if [ -n "$ZIP" ]; then echo "note: artifact zip given but ignored — all five editors build from the tree"; fi
# Every editor is ALWAYS built fresh from the tree as the wasm app (trunk).
# app dir -> editor-ui subdir; the retired React suite never ships.
build_editor() {
  local app="$1" dir="$2"
  bash "$REPO/scripts/build-editor-wasm.sh" "$app" "$STAGE/$dir" \
    || { echo "$dir wasm build failed" >&2; exit 1; }
}
# SEQUENTIAL on purpose. Concurrent builds were tried and reverted the same day: the legion
# runner's cgroup is capped at MemoryMax=8G (ansible-managed github_runner role) and a cold
# parallel run of five trunk/rustc processes sits right at that ceiling (measured MemoryCurrent
# 7.5G, and two deploy runs died with "the self-hosted runner lost communication with the
# server" -- the OOM signature). The host has ~38 GB free, but the cap is the cap; 3 seconds of
# wall-clock is not worth an OOM on the deploy path. If this is ever parallelised again, raise
# the runner's MemoryMax first.
build_editor ribbon-leptos        word
build_editor sheet-leptos         sheet
build_editor presentation-leptos  slide
build_editor visio-leptos         diagram
build_editor pdf-leptos           pdf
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
