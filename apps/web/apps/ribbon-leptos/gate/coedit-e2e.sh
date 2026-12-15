#!/usr/bin/env bash
# coedit-e2e.sh — the browser-level co-edit e2e on the LOCAL trio.
#
# House pattern: common.sh builds the editor (trunk release), serves dist/ on a private
# 127.0.0.1 port and hands the URL to the probe. The probe (coedit-e2e.cjs) ignores that
# URL on purpose: it IS its own origin — it spawns wo-docserver + coauthoring-service and
# a same-origin shim (the co-edit client derives every base from window.location.origin,
# so doc bytes, session socket and the page must share one origin), then drives three
# real Chromium contexts through the WOPI boot. Results land in
# tests/parity/coedit-e2e-results.json; the probe's exit code is the gate result.
# common.sh prefixes $ROOT itself, so the probe must be passed REPO-RELATIVE.
set -euo pipefail
DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(git -C "$DIR/../.." rev-parse --show-toplevel)"   # …/apps/web/apps/ribbon-leptos -> repo root
REL="${DIR#"${ROOT}"/}"                                    # repo-relative gate dir
[ "$REL" != "$DIR" ] || { echo "coedit-e2e.sh: gate dir not under $ROOT" >&2; exit 2; }
exec bash "$DIR/common.sh" "$REL/coedit-e2e.cjs"
