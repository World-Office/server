#!/usr/bin/env bash
# build-word-wasm.sh — build the /word/ editor bundle: the Leptos wasm editor
# (apps/web/apps/ribbon-leptos), trunk build --release.
#
# word/ used to be the React canvas editor (documenteditor-react, vite) — that
# app is RETIRED and gone from the tree. The deployed word editor is now the
# trunk-built wasm bundle: a flat dist of index.html + hashed js/wasm/css
# (index.html keeps the data-trunk asset links, the rust link compiles to
# <pkg>-<hash>.js + <pkg>-<hash>_bg.wasm).
#
# Usage: scripts/build-word-wasm.sh [<staging-dir>]
#   <staging-dir>  output dir (default: apps/web/apps/ribbon-leptos/dist)
# Needs trunk (cargo install trunk) and the wasm32-unknown-unknown target.
# Fails loud if the build did not produce index.html + a *_bg.wasm.
set -euo pipefail
REPO="$(git rev-parse --show-toplevel)"
APP="$REPO/apps/web/apps/ribbon-leptos"
OUT="${1:-$APP/dist}"
# normalize the staging dir: a trailing dot is noise in gate-style "$$." temp
# names (checks against the same name sans dot must find the bundle).
OUT="${OUT%.}"

command -v trunk >/dev/null 2>&1 || { echo "build-word-wasm: trunk not on PATH (cargo install trunk)" >&2; exit 1; }
[ -f "$APP/index.html" ] || { echo "build-word-wasm: no trunk index.html in $APP" >&2; exit 1; }
[ -d "$APP/src" ] || { echo "build-word-wasm: $APP is not the ribbon-leptos crate" >&2; exit 1; }

rm -rf "$OUT" && mkdir -p "$OUT"
(cd "$APP" && trunk build --release --dist "$OUT") \
  || { echo "build-word-wasm: trunk build FAILED" >&2; exit 1; }

# a dist without the wasm bundle is not the word editor — refuse to stage it
[ -f "$OUT/index.html" ] || { echo "build-word-wasm: no index.html in $OUT" >&2; exit 1; }
ls "$OUT"/*_bg.wasm >/dev/null 2>&1 || { echo "build-word-wasm: no *_bg.wasm in $OUT" >&2; exit 1; }

# X17-COMPRESS: emit the PRECOMPRESSED bundle — <name>.wasm.gz (gzip -9) beside
# each bundle (measured 38.5% of raw: 3,147,483 / 8,168,268 B). Safety against
# a stale .gz is structural, both sides: `rm -rf $OUT` above means every build
# stages a fresh dir (nothing old survives), and the hashed bundle names mean
# a new build is a new filename — so a stale .gz can never be served for a new
# bundle, and wo-docserver serves a .gz ONLY as a variant of an existing raw
# file (raw gone → 404, never the orphaned .gz). `-c` keeps the raw bundle.
for w in "$OUT"/*_bg.wasm; do
  gzip -9 -c "$w" > "$w.gz" \
    || { echo "build-word-wasm: gzip -9 FAILED for $w" >&2; exit 1; }
done

# X19-BRSERVE: emit the BROTLI variant — <name>.wasm.br (`brotli -q 11`) beside
# each bundle. MEASURED, not hoped: 2,211,570 B = 27.1% of raw — 29.7% fewer
# bytes than gzip's 38.5% — at ~19 s to encode. That cost is BUILD-TIME ONLY:
# the variants ship as stored and wo-docserver negotiates br > gzip > identity
# from disk; NOTHING ever compresses in a request path (X17 measured a runtime
# CompressionLayer at a 2.5x first-paint REGRESSION — it must never return).
command -v brotli >/dev/null 2>&1 \
  || { echo "build-word-wasm: brotli not on PATH (apt install brotli)" >&2; exit 1; }
for w in "$OUT"/*_bg.wasm; do
  brotli -q 11 -c "$w" > "$w.br" \
    || { echo "build-word-wasm: brotli -q 11 FAILED for $w" >&2; exit 1; }
done

echo "build-word-wasm: staged wasm word/ in $OUT ($(ls "$OUT" | wc -l) files)"
