#!/usr/bin/env bash
# build-editor-wasm.sh — build a Leptos wasm editor bundle (trunk build --release).
#
# Generalizes the per-app build: every editor in apps/web/apps is a standalone
# trunk workspace, so one script stages any of them. The word editor kept
# build-word-wasm.sh as a thin wrapper for back-compat (the make-editor-ui.sh
# word/ step and the gates call it).
#
# Usage: scripts/build-editor-wasm.sh <app-name> [<staging-dir>]
#   app-name     the app dir under apps/web/apps (ribbon-leptos | visio-leptos
#                | pdf-leptos | presentation-leptos | sheet-leptos)
#   staging-dir  output dir (default: apps/web/apps/<app>/dist)
# Needs trunk (cargo install trunk) and the wasm32-unknown-unknown target.
# Fails loud if the build did not produce index.html + a *_bg.wasm.
set -euo pipefail
APP_NAME="${1:?usage: build-editor-wasm.sh <app-name> [staging-dir]}"
REPO="$(git rev-parse --show-toplevel)"
APP="$REPO/apps/web/apps/$APP_NAME"
OUT="${2:-$APP/dist}"
OUT="${OUT%.}"   # a trailing dot (gate-style "$$." temp names) is noise

command -v trunk >/dev/null 2>&1 || { echo "build-editor-wasm: trunk not on PATH (cargo install trunk)" >&2; exit 1; }
[ -f "$APP/index.html" ] || { echo "build-editor-wasm: no trunk index.html in $APP" >&2; exit 1; }
[ -d "$APP/src" ] || { echo "build-editor-wasm: $APP is not a trunk app (no src/)" >&2; exit 1; }

rm -rf "$OUT" && mkdir -p "$OUT"
(cd "$APP" && trunk build --release --dist "$OUT") \
  || { echo "build-editor-wasm: trunk build FAILED for $APP_NAME" >&2; exit 1; }

# a dist without the wasm bundle is not an editor — refuse to stage it
[ -f "$OUT/index.html" ] || { echo "build-editor-wasm: no index.html in $OUT" >&2; exit 1; }
ls "$OUT"/*_bg.wasm >/dev/null 2>&1 || { echo "build-editor-wasm: no *_bg.wasm in $OUT" >&2; exit 1; }

echo "build-editor-wasm: staged wasm $APP_NAME in $OUT ($(ls "$OUT" | wc -l) files)"
