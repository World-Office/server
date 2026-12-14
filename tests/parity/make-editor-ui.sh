#!/usr/bin/env bash
# make-editor-ui.sh — stage the editor-ui bundle for a legion deploy.
#
# Prod (legion, opencloud-compose) serves editor UI from
# ~/editor-ui-<sha>/{word,sheet,slide,diagram,pdf,word-dom} via ro compose mounts. The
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
#          word-dom/ = the word-dom spike (apps/web/apps/word-dom, the
#          contenteditable semantic-DOM word editor), staged through the same
#          build-editor-wasm.sh under its OWN name `word-dom` — never under
#          `word`, which is ribbon-leptos, the production word editor.
#
# Every dir gets build-info.json {sha} — deploy-freshness.cjs gates on it.
#
# Usage: tests/parity/make-editor-ui.sh <sha7>
#   ALL six editors are built locally from the tree — needs trunk + the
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
# The five shipped pairs are untouched: the app->dir pair "ribbon-leptos word"
# still fills the `word` slot (the pair, quoted: "ribbon-leptos" word") --
# word-dom takes its OWN slot, never `word`.
build_editor() {
  local app="$1" dir="$2"
  bash "$REPO/scripts/build-editor-wasm.sh" "$app" "$STAGE/$dir" \
    || { echo "$dir wasm build failed" >&2; exit 1; }
}
# Built CONCURRENTLY. This was tried, reverted, and is back: the first attempt OOM'd the
# legion runner, which was capped at MemoryMax=8G with MemoryCurrent already at 7.5G during a
# deploy (two runs died with "the self-hosted runner lost communication with the server" -- the
# OOM signature on a cgroup-v2 host). The cap is now 12G/10G for wo-server-runner (ansible
# inventory/host_vars/legion.yaml), which is the headroom these five builds need -- one warm
# trunk build peaks at 5.5G on its own.
#
# FAIL FAST is the important half: a failed editor aborts the whole staging and removes the
# partial tree, because a half-staged UI is the 2026-12-05 incident shape. The waits are
# collected explicitly rather than by `set -e` inside a background job, which would kill only
# that one job and leave a partial tree behind.
_pids=()
for pair in "ribbon-leptos word" "sheet-leptos sheet" "presentation-leptos slide" \
            "visio-leptos diagram" "pdf-leptos pdf" "word-dom word-dom"; do
  # shellcheck disable=SC2086  # intentional word-splitting of the pair
  set -- $pair
  build_editor "$1" "$2" >"$STAGE/.$2.build.log" 2>&1 &
  # `<pid>:<dir>` — a colon cannot appear in a pid, so the split is unambiguous.
  _pids+=("$!:$2")
done
_rc=0
for entry in "${_pids[@]}"; do
  pid="${entry%%:*}"; dir="${entry#*:}"
  if ! wait "$pid"; then
    echo "$dir wasm build failed" >&2
    tail -n 20 "$STAGE/.$dir.build.log" >&2 || true
    _rc=1
  fi
done
[ "$_rc" -eq 0 ] || { rm -rf "$STAGE"; exit 1; }
rm -f "$STAGE"/.*.build.log
printf '{"sha":"%s","builtAt":"%s"}\n' "$SHA" "$(date -u +%F)" > "$STAGE/build-info.json"
for d in word sheet slide diagram pdf word-dom; do cp "$STAGE/build-info.json" "$STAGE/$d/build-info.json"; done

cat <<EOF
staged: $STAGE
deploy:
  ssh legion-vpn "test ! -e ~/editor-ui-$SHA"            # new release dir, never write through an existing one
  rsync -a $STAGE/ legion-vpn:~/editor-ui-$SHA/
  ssh legion-vpn "ln -sfn editor-ui-$SHA editor-ui-latest && docker compose -p opencloud-compose --project-directory /home/weiss/opencloud-compose -f /home/weiss/opencloud-compose/docker-compose.yml up -d --no-deps docserver"
verify: node tests/parity/surfaces/deploy-freshness.cjs
# word-dom is served through its own compose mount, which scripts/deploy-legion.sh
# 2d wires idempotently (the five were written by hand). A NEW bind-mount needs the
# docserver RECREATED (compose up -d after the edit) -- a restart keeps the old mounts:
#   - /home/weiss/editor-ui-latest/word-dom:/app/editor-ui/word-dom:ro
EOF
