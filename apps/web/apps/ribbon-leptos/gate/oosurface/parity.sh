#!/usr/bin/env bash
# gate/oosurface/parity.sh <tabkey> [--min-coverage N] — per-tab OO-surface parity gate.
#
# Builds THIS worktree's app, captures the ribbon at the OO census width (827px), scores
# the requested tab against the committed OnlyOffice golden. Exit 0 iff the tab has no
# layout finding AND (with --min-coverage) coverage >= N. Path-safe from any worktree.
#
#   usage: bash gate/oosurface/parity.sh home --min-coverage 90
#   env:   WO_E2E_NODE_MODULES (playwright), PYTHON (default /usr/bin/python3)
set -euo pipefail
ROOT="$(git rev-parse --show-toplevel)"
HERE="$ROOT/apps/web/apps/ribbon-leptos/gate/oosurface"
TAB="${1:?usage: parity.sh <tabkey> [--min-coverage N]}"
shift || true
MIN_ARGS=()
if [ "${1:-}" = "--min-coverage" ]; then MIN_ARGS=(--min-coverage "${2:?--min-coverage needs a number}"); fi
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
bash "$HERE/capture.sh" "$WORK" >/dev/null 2>&1 || { echo "parity: capture failed" >&2; exit 1; }
bash "$HERE/score-tab.sh" "$WORK" "$TAB" "${MIN_ARGS[@]+"${MIN_ARGS[@]}"}"
