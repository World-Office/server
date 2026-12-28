#!/usr/bin/env bash
# gate/oosurface/height-floor.sh <outdir> — the X12 wo-ribbon-height floor gate.
#
# ONE capture.sh run into <outdir> (build + serve + capture at the 827px census width,
# merged with the committed OO golden), then score-tab.sh <outdir> <tab> for all 10 tabs.
# Emits one greppable HEIGHT-FLOOR TAB line per tab plus a final HEIGHT-FLOOR PASS n/10
# line. Exits non-zero unless n = 10.
#
# No scorer logic lives here — it composes the EXISTING capture/score pair (capture.sh +
# diff.py via score-tab.sh), so a fix can only win by moving the rendered DOM.
#
#   usage: bash gate/oosurface/height-floor.sh /tmp/x12-wire
#   env:   WO_E2E_NODE_MODULES (playwright), PYTHON (default /usr/bin/python3)
set -uo pipefail
ROOT="$(git rev-parse --show-toplevel)"
HERE="$ROOT/apps/web/apps/ribbon-leptos/gate/oosurface"
OUT="${1:?usage: height-floor.sh <outdir>}"
TABS=(home ins draw layout links review protect view plugins ai)

rm -rf "$OUT"   # the gate owns its outdir (fixed /tmp path): a re-run starts from a clean capture
mkdir -p "$OUT"

echo "height-floor: capturing the CURRENT checkout into $OUT (one capture.sh run)"
if ! bash "$HERE/capture.sh" "$OUT"; then
  # FAIL, not PASS: a capture that produced nothing proves nothing, and printing
  # "PASS 0/10" here made af's failure log read as a pass (and would fool any
  # gate that greps for HEIGHT-FLOOR PASS). Keep the exit 1; fix the word.
  echo "HEIGHT-FLOOR FAIL 0/10 (capture failed — nothing measured; this is NOT a pass)"
  exit 1
fi

PASS=0
for tab in "${TABS[@]}"; do
  if VERDICT="$(bash "$HERE/score-tab.sh" "$OUT" "$tab" 2>&1)"; then
    RC=0
  else
    RC=1
  fi
  LINE="$(printf '%s\n' "$VERDICT" | head -n 1)"
  echo "HEIGHT-FLOOR TAB $tab ${LINE}"
  [ "$RC" -eq 0 ] && PASS=$((PASS + 1))
done

echo "HEIGHT-FLOOR PASS $PASS/10"
[ "$PASS" -eq 10 ]
