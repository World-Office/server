#!/usr/bin/env bash
# coedit-behav.sh — the browser behavior suite of the co-edit link on the LOCAL trio.
#
# House pattern: common.sh builds the editor (trunk release), serves dist/ on a private
# 127.0.0.1 port and hands the URL to the probe. The probe (coedit-behav.cjs) ignores that
# URL on purpose — it IS its own origin (same machine as coedit-e2e.cjs): it spawns
# wo-docserver + coauthoring-service and a same-origin shim (the co-edit client derives every
# base from window.location.origin, so doc bytes, session socket and the page must share one
# origin), then drives real Chromium contexts through the WOPI boot: self-echo filter,
# presence UI, once-only degrade on a service kill, concurrent same-position typing and a
# rejoin catch-up. Results land in tests/parity/coedit-behav-results.json; the probe's exit
# code is the gate result.
# common.sh prefixes $ROOT itself, so the probe must be passed REPO-RELATIVE.
set -euo pipefail
DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(git -C "$DIR/../.." rev-parse --show-toplevel)"   # …/apps/web/apps/ribbon-leptos -> repo root
REL="${DIR#"${ROOT}"/}"                                    # repo-relative gate dir
[ "$REL" != "$DIR" ] || { echo "coedit-behav.sh: gate dir not under $ROOT" >&2; exit 2; }
exec bash "$DIR/common.sh" "$REL/coedit-behav.cjs"
