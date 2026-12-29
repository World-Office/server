#!/usr/bin/env bash
# build-editor-wasm.sh - build a Leptos wasm editor bundle (trunk build --release).
#
# Generalizes the per-app build: every editor in apps/web/apps is a standalone
# trunk workspace, so one script stages any of them. make-editor-ui.sh stages
# all five editors through this script.
#
# Usage: scripts/build-editor-wasm.sh <app-name> [<staging-dir>]
#   app-name     the app dir under apps/web/apps (ribbon-leptos | visio-leptos |
#                pdf-leptos | presentation-leptos | sheet-leptos)
#   staging-dir  output dir (default: apps/web/apps/<app>/dist)
# Needs trunk (cargo install trunk) and the wasm32-unknown-unknown target.
# Fails loud if the build did not produce index.html + a *_bg.wasm.
set -euo pipefail
APP_NAME="${1:?usage: build-editor-wasm.sh <app-name> [staging-dir]}"
REPO="$(git rev-parse --show-toplevel)"
APP="$REPO/apps/web/apps/$APP_NAME"
OUT="${2:-$APP/dist}"
OUT="${OUT%.}"   # a trailing dot (gate-style "$$." temp names) is noise
# Normalize BEFORE the cd into $APP: a relative staging dir is relative to the
# CALLER's cwd (gates pass e.g. "apps/web/apps/<app>/dist" from the repo root),
# not to the trunk cwd ($APP) — unresolved, trunk built into
# <app>/apps/web/apps/<app>/dist and the real dist stayed empty.
case "$OUT" in
  /*) ;;
  *) OUT="$PWD/$OUT" ;;
esac

command -v trunk >/dev/null 2>&1 || { echo "build-editor-wasm: trunk not on PATH (cargo install trunk)" >&2; exit 1; }
[ -f "$APP/index.html" ] || { echo "build-editor-wasm: no trunk index.html in $APP" >&2; exit 1; }
[ -d "$APP/src" ] || { echo "build-editor-wasm: $APP is not a trunk app (no src/)" >&2; exit 1; }

rm -rf "$OUT" && mkdir -p "$OUT"
(cd "$APP" && trunk build --release --dist "$OUT") \
  || { echo "build-editor-wasm: trunk build FAILED for $APP_NAME" >&2; exit 1; }

# a dist without the wasm bundle is not an editor - refuse to stage it
[ -f "$OUT/index.html" ] || { echo "build-editor-wasm: no index.html in $OUT" >&2; exit 1; }

# trunk emits ABSOLUTE asset links in index.html (href="/pkg-hash.js"). The
# docserver serves each editor under a SUBPATH (/word/, /sheet/, ...) - absolute
# links 404 there and the app renders empty (2026-12-05 prod incident: word/ was
# deployed but every asset 404'd). Rewrite them relative (./...), matching only
# filenames the dist actually contains so we never touch a real route.
/usr/bin/python3 - "$OUT/index.html" "$OUT" <<'PYREL'
import os, re, sys
p, out = sys.argv[1], sys.argv[2]
tops = set(os.listdir(out))
s = open(p).read()
pat = re.compile(r'(["\'])(/[^"\']+?)\1')
def rel(m):
    q, path = m.group(1), m.group(2)
    top = path.strip("/").split("/")[0]
    return q + "./" + path.strip("/") + q if top in tops else m.group(0)
open(p, "w").write(pat.sub(rel, s))
PYREL

# verify: no absolute link that names a real dist file may remain (the rewrite
# must be total, or the editor ships half-broken like the 2026-12-05 incident).
REMAIN=$(/usr/bin/python3 - "$OUT/index.html" "$OUT" <<'PYCHK'
import os, re, sys
p, out = sys.argv[1], sys.argv[2]
tops = set(os.listdir(out))
s = open(p).read()
bad = [m.group(2) for m in re.finditer(r'(["\'])(/[^"\']+?)\1', s) if m.group(2).strip("/").split("/")[0] in tops]
print(" ".join(bad))
PYCHK
)
[ -z "$REMAIN" ] || { echo "build-editor-wasm: $APP_NAME dist still has absolute asset links ($REMAIN) - rewrite missed" >&2; exit 1; }

ls "$OUT"/*_bg.wasm >/dev/null 2>&1 || { echo "build-editor-wasm: no *_bg.wasm in $OUT" >&2; exit 1; }

# X17-COMPRESS: emit the PRECOMPRESSED bundle - <name>.wasm.gz (gzip -9) beside
# each bundle, same as build-word-wasm.sh (measured 38.5% of raw). Every editor
# build runs `rm -rf $OUT` first and the bundle names are hashed, so a stale
# .gz can never be served for a new bundle; `-c` keeps the raw bundle.
for w in "$OUT"/*_bg.wasm; do
  gzip -9 -c "$w" > "$w.gz" \
    || { echo "build-editor-wasm: gzip -9 FAILED for $w" >&2; exit 1; }
done

# X19-BRSERVE: emit the BROTLI variant - <name>.wasm.br (`brotli -q 11`) beside
# each bundle, same as build-word-wasm.sh. MEASURED on the word bundle:
# 2,211,570 B = 27.1% of raw, 29.7% fewer bytes than gzip's 38.5%, at ~19 s to
# encode - build-time only, wo-docserver negotiates br > gzip > identity from
# the staged files and never compresses in a request path.
command -v brotli >/dev/null 2>&1 \
  || { echo "build-editor-wasm: brotli not on PATH (apt install brotli)" >&2; exit 1; }
for w in "$OUT"/*_bg.wasm; do
  brotli -q 11 -c "$w" > "$w.br" \
    || { echo "build-editor-wasm: brotli -q 11 FAILED for $w" >&2; exit 1; }
done

echo "build-editor-wasm: staged wasm $APP_NAME in $OUT ($(ls "$OUT" | wc -l) files)"
