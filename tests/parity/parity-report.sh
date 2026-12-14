#!/usr/bin/env bash
# parity-report.sh — the CONTINUOUS parity engine for all six WO editors.
#
# This is the campaign's done gate. It builds every editor once, serves them,
# runs each app's per-command sweep, and prints a uniform per-app gap report:
#
#   PARITY <app> controls=<N> ok=<o> err=<e> dead=<d> nodispatch=<nd> gaps=<g>
#   ...
#   TOTAL gaps=<g> of 6 editors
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
# word-dom (the contenteditable semantic-DOM word editor) is staged like the
# others through the shared builder, but MEASURED through its own flows, not a
# sweep: it has no ribbon-spec census — its parity contract is its browser
# flows (gate/<flow>.labels, committed manifests). Its PARITY line is computed
# from representative flows: every check their manifests require must PASS,
# and a flow that cannot run counts every manifest check it failed to execute
# as a gap (a dead gate must never read as a gate with nothing to test).
set -uo pipefail
ROOT="$(git rev-parse --show-toplevel)"
cd "$ROOT"
export PATH="$HOME/.cargo/bin:$HOME/.rustup/bin:$PATH"
E2E_NM="${WO_E2E_NODE_MODULES:-/tmp/wo-pw/node_modules}"
[ -d "$E2E_NM/@playwright/test" ] || { echo "parity-report: playwright not found at $E2E_NM" >&2; exit 2; }
# Playwright's browser cache: a campaign worktree's HOME is an isolated dir
# whose .cache/ms-playwright is empty, and then every sweep dies at
# chromium.launch with "Executable doesn't exist" — no PARITY line at all, and
# (before the not-measured guard below) the report still printed a vacuous
# FULL PARITY. Same guarded fallback as word-dom's gate/common.sh: when the
# local cache holds no chromium, fall back to the real user cache (legion's);
# PLAYWRIGHT_BROWSERS_PATH wins if already set.
if [ -z "${PLAYWRIGHT_BROWSERS_PATH:-}" ] && ! ls "$HOME/.cache/ms-playwright" 2>/dev/null | grep -q chromium; then
  export PLAYWRIGHT_BROWSERS_PATH=/home/weiss/.cache/ms-playwright
fi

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
  pdf-leptos) echo pdf;; word-dom) echo word-dom;; esac; }
for app in ribbon-leptos sheet-leptos presentation-leptos visio-leptos pdf-leptos word-dom; do
  dir="$(map_editor "$app")"
  if ! bash "$ROOT/scripts/build-editor-wasm.sh" "$app" "$STAGE/$dir" >&2; then
    echo "parity-report: build FAILED for $app" >&2; exit 2
  fi
  # fixtures (so commands that need a doc can find one at the app root)
  [ -d "apps/web/apps/$app/tests/fixture" ] && cp -a "apps/web/apps/$app/tests/fixture/." "$STAGE/$dir/" 2>/dev/null || true
  # word-dom has no tests/fixture: its documents ride in dist/ (the served
  # root) — the same files its gate flows open by name (gate/common.sh).
  if [ "$app" = word-dom ]; then
    cp assets/templates/new/en-US/new.docx "$STAGE/$dir/letter.docx"
    cp assets/demo.docx "$STAGE/$dir/demo.docx"
    cp apps/web/apps/ribbon-leptos/tests/fixture/rich-fixture.docx "$STAGE/$dir/rich-fixture.docx"
  fi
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

# word-dom: measured through its own gate flows (see the header). Two
# representative flows cover its parity shape — `gui` is the chrome census
# (toolbar/ribbon/statusbar: every button an icon + a name, at three window
# sizes) and `table` is core editing through the model (caret, typing, bold,
# undo, split/join, Save → reopen) — run via the app's own gate runner
# (gate/common.sh, the same runner accept.sh uses; WO_E2E_NODE_MODULES is
# passed per command: an export outside does not reach it). Gaps are
# manifest-required checks without a PASS: a FAIL is `err`, a check a flow
# failed to execute (gate-start failure, harness crash, timeout) is `dead` —
# never a silent zero.
WD_FLOWS="gui table"
wd_controls=0; wd_ok=0; wd_err=0; wd_dead=0
for flow in $WD_FLOWS; do
  labels="apps/web/apps/word-dom/gate/$flow.labels"
  req=$(grep -c -v -e '^#' -e '^~' -e '^[[:space:]]*$' "$labels")
  req=${req:-0}
  out=$(WO_E2E_NODE_MODULES="$E2E_NM" timeout -k 5 400 \
        bash apps/web/apps/word-dom/gate/common.sh "apps/web/apps/word-dom/gate/$flow.cjs" 2>&1); rc=$?
  ok=$(grep -c '^PASS ' <<<"$out"); ok=${ok:-0}
  err=$(grep -c '^FAIL ' <<<"$out"); err=${err:-0}
  [ "$ok" -le "$req" ] || ok=$req
  [ "$err" -le "$req" ] || err=$req
  dead=$((req - ok - err)); [ "$dead" -ge 0 ] || dead=0
  wd_controls=$((wd_controls + req)); wd_ok=$((wd_ok + ok))
  wd_err=$((wd_err + err)); wd_dead=$((wd_dead + dead))
  grep -E "^FLOW $flow" <<<"$out" || echo "  word-dom: flow $flow produced no FLOW line (exit $rc)"
  if [ "$rc" -ge 2 ] || [ "$rc" -eq 124 ]; then
    echo "  word-dom: flow $flow COULD NOT RUN (exit $rc) — its $req manifest checks count as gaps" >&2
    grep -E "^gate:" <<<"$out" | head -n 1 >&2
  fi
done
echo "PARITY word-dom controls=$wd_controls ok=$wd_ok err=$wd_err dead=$wd_dead nodispatch=0 gaps=$((wd_err + wd_dead))" >>"$REPORT"

# A sweep that cannot run emits NO PARITY line — a dead measurement, never a
# zero-gap one (GATES.md: a gate that cannot start must fail loudly, never be
# mistaken for a gate with nothing to test). Name every editor that produced
# no PARITY line and refuse the vacuous total.
UNMEASURED=""
for app in ribbon-leptos sheet-leptos presentation-leptos visio-leptos pdf-leptos word-dom; do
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
echo "TOTAL gaps=$TOTAL across 6 editors (0 = full parity)"
rm -f "$REPORT"
[ "$TOTAL" -eq 0 ] || exit 1
echo "parity-report: FULL PARITY — all 6 editors report zero gaps"
