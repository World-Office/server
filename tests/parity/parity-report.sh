#!/usr/bin/env bash
# parity-report.sh — the CONTINUOUS parity engine for all six WO editors.
#
# This is the campaign's done gate. It builds every editor once, serves them,
# runs each app's per-command sweep, and prints a uniform per-app gap report:
#
#   PARITY <app> controls=<N> ok=<o> err=<e> dead=<d> nodispatch=<nd> gaps=<g>
#   ...
#   TOTAL gaps=<g> of 5 editors
#
# Exit 0 iff TOTAL gaps == 0 (full parity). While gaps remain, the exit is
# non-zero, so the agentflow director is consulted (goal_unmet / periodic
# check) with THIS report as its done-gate output — the director reads the gap
# list and emits the next closure task. That is the "continuous" part: the
# campaign does not end when the seed tasks do; it ends when every editor
# reports zero parity gaps.
#
# Word (ribbon-leptos) is measured with its own gate/sweep.cjs (the historical
# one, now emitting the same PARITY line). The 4 newer ports share
# apps/web/apps/parity-common/sweep.cjs. All five run against a shared static
# server (no docserver): docserver-dependent commands (new/save/export via the
# docserver) classify as `other`, not `err`/`dead`, so they are NOT counted as
# parity debt here (the docserver round-trip is proven separately by word's
# docroundtrip.sh gate).
#
# FULL PARITY. Same guarded fallback as the gates': when the
# local cache holds no chromium, fall back to the real user cache (legion's);
# PLAYWRIGHT_BROWSERS_PATH wins if already set.
if [ -z "${PLAYWRIGHT_BROWSERS_PATH:-}" ] && ! ls "$HOME/.cache/ms-playwright" 2>/dev/null | grep -q chromium; then
  export PLAYWRIGHT_BROWSERS_PATH=/home/weiss/.cache/ms-playwright
fi

# Same guarded fallback for the playwright node_modules: E2E_NM wins if set; an
# inherited NODE_PATH (the gates export one) wins next; else the shared install.
if [ -z "${E2E_NM:-}" ]; then
  if [ -n "${NODE_PATH:-}" ] && [ -d "$NODE_PATH" ]; then E2E_NM="$NODE_PATH"
  else E2E_NM=/tmp/wo-pw/node_modules; fi
fi

ROOT="$(git rev-parse --show-toplevel)"

STAGE="$(mktemp -d)"
PORT=""
for p in $(shuf -i 8750-8799); do
  if ! (exec 3<>"/dev/tcp/127.0.0.1/$p") 2>/dev/null; then PORT=$p; break; fi
done
[ -n "$PORT" ] || { echo "parity-report: no free port" >&2; exit 2; }

# build all five editors once (word + the 4 ports), into the shared stage
map_editor() { case "$1" in
  ribbon-leptos) echo word;; sheet-leptos) echo sheet;;
  presentation-leptos) echo slide;; visio-leptos) echo diagram;;
  pdf-leptos) echo pdf;; esac; }
for app in ribbon-leptos sheet-leptos presentation-leptos visio-leptos pdf-leptos; do
  dir="$(map_editor "$app")"
  if ! bash "$ROOT/scripts/build-editor-wasm.sh" "$app" "$STAGE/$dir" >&2; then
    echo "parity-report: build FAILED for $app" >&2; exit 2
  fi
  # fixtures (so commands that need a doc can find one at the app root)
  [ -d "apps/web/apps/$app/tests/fixture" ] && cp -a "apps/web/apps/$app/tests/fixture/." "$STAGE/$dir/" 2>/dev/null || true
done

/usr/bin/python3 -m http.server "$PORT" --bind 127.0.0.1 --directory "$STAGE" >/dev/null 2>&1 &
SRV=$!
trap 'kill "$SRV" 2>/dev/null || true; rm -rf "$STAGE"' EXIT
trap 'exit 143' TERM INT HUP
sleep 0.7

# run each app's sweep against the shared server; collect the PARITY lines
REPORT="$(mktemp)"
TOTAL=0
for app in ribbon-leptos sheet-leptos presentation-leptos visio-leptos pdf-leptos; do
  dir="$(map_editor "$app")"
  URL="http://127.0.0.1:$PORT/$dir/"
  NODE_PATH="$E2E_NM" timeout -k 5 400 node "apps/web/apps/$app/gate/sweep.cjs" "$URL" >>"$REPORT" 2>&1
  rc=$?
  if [ $rc -ne 0 ]; then
    echo "  $app: sweep rc=$rc (probe/consistency problem — not a parity gap)"
  fi
done

# A sweep that cannot run emits NO PARITY line — a dead measurement, never a
# zero-gap one (GATES.md: a gate that cannot start must fail loudly, never be
# mistaken for a gate with nothing to test). Name every editor that produced
# no PARITY line and refuse the vacuous total.
UNMEASURED=""
for app in ribbon-leptos sheet-leptos presentation-leptos visio-leptos pdf-leptos; do
  grep -qE "^PARITY ${app} " "$REPORT" || UNMEASURED="$UNMEASURED $app"
done
if [ -n "$UNMEASURED" ]; then
  grep -E "^PARITY|^GAPS|^PAGEERRORS" "$REPORT"
  echo "parity-report: NOT MEASURED (no PARITY line — the sweep/flow could not run):$UNMEASURED" >&2
  echo "parity-report: refusing to report a vacuous total — fix the measurement, do not trust this green" >&2
  exit 1
fi

# print the per-app PARITY lines + the gap detail, then the total
grep -E "^PARITY|^GAPS|^PAGEERRORS" "$REPORT"   # column 0: the task accepts parse these lines
TOTAL=$(grep -E "^PARITY " "$REPORT" | awk -F'gaps=' '{split($2,a," "); t+=a[1]} END{print t+0}')
echo "TOTAL gaps=$TOTAL across 5 editors (0 = full parity)"
rm -f "$REPORT"
[ "$TOTAL" -eq 0 ] || exit 1
echo "parity-report: FULL PARITY — all 5 editors report zero gaps"
