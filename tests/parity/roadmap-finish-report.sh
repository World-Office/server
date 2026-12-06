#!/usr/bin/env bash
# roadmap-finish-report.sh — done gate for the "finish the roadmap" campaign.
# Multi-repo (server-leptos-port + wo-test-harness). Prints column-0 PASS/GAP +
# FINISH gaps=N; exit 0 only when all finishable items are green. OUT OF SCOPE
# (stated in the goal, not gated here): chart-3D, the v1.0.0 TAG + desktop builds,
# BEH-29 (needs OO rig), Phase 4 (mobile), Phase 5 (enterprise).
set -uo pipefail
SERVER=/home/weiss/git/World-Office/server-leptos-port
HARNESS=/home/weiss/git/World-Office/wo-test-harness
cd "$SERVER"
export PATH="$HOME/.cargo/bin:$HOME/.rustup/bin:$PATH"
export WO_E2E_NODE_MODULES="${WO_E2E_NODE_MODULES:-/tmp/wo-pw/node_modules}"
GAPS=0
note() { if [ "$1" = ok ]; then echo "PASS $2 — $3"; else echo "GAP $2 — $3"; GAPS=$((GAPS+1)); fi; }
FILEMENU="$SERVER/apps/web/apps/ribbon-leptos/src/ribbon/ops/file.rs"

# ── E1: word has a REAL Export/Download-As control (not Open/Save, not a comment) ──
if grep -vE "^\s*//" "$FILEMENU" 2>/dev/null \
   | grep -qiE 'id="export|id="download|on:click=.*[Ee]xport|"exportDoc|export_document|download_as'; then
  note ok E1 "word File menu has a real Export/Download-As control"
else
  note gap E1 "no real Export/Download-As control in word (only Open/Save; a comment is not a control)"
fi

# ── E2: it is wired to a real conversion path, not an honest stub ─────────────
if grep -qiE "export_document|conversion|/api/conversion|convert" "$FILEMENU" 2>/dev/null \
   && ! grep -qE "export.*not (yet|available)|no export (path|host)|not implemented" "$FILEMENU"; then
  note ok E2 "word export is wired to a real conversion path (not a stub)"
else
  note gap E2 "word export absent or still an honest stub"
fi

# ── E3: v1.0.0 CHANGELOG present + non-trivial ────────────────────────────────
if [ -f "$SERVER/CHANGELOG.md" ] && [ "$(wc -l < "$SERVER/CHANGELOG.md")" -gt 20 ]; then
  note ok E3 "CHANGELOG.md present ($(wc -l < "$SERVER/CHANGELOG.md") lines)"
else
  note gap E3 "CHANGELOG.md missing or too thin for v1.0.0"
fi

# ── E4: release-checklist.md present ─────────────────────────────────────────
if [ -f "$SERVER/release-checklist.md" ] && [ "$(wc -l < "$SERVER/release-checklist.md")" -gt 10 ]; then
  note ok E4 "release-checklist.md present ($(wc -l < "$SERVER/release-checklist.md") lines)"
else
  note gap E4 "release-checklist.md missing"
fi

# ── M1: Phase-2 L4 conformance probes exist for the non-docx editors ─────────
L4S=$(ls "$HARNESS/census/ledger/" 2>/dev/null | grep -iE "sheet|slide|cell" | grep -iE "l4|conform|fidelity" | wc -l)
L4P=$(ls "$HARNESS/census/ledger/" 2>/dev/null | grep -iE "pdf|slide" | grep -iE "l4|conform|fidelity" | wc -l)
if [ "$((L4S+L4P))" -ge 2 ]; then
  note ok M1 "non-docx L4/conformance probes present ($L4S sheet/slide + $L4P pdf/slide)"
else
  note gap M1 "non-docx L4 fidelity probes missing (sheet/slide/pdf/visio have none; word has 32)"
fi

# ── M2: BEH-26/27/28 (sheet/slide/diagram editing cohort) measured ────────────
BEHCOHORT=$(grep -lE "BEH-2[678]" "$HARNESS/census/ledger/"beh-cohort*.test.mjs 2>/dev/null | wc -l)
if [ "$BEHCOHORT" -ge 1 ]; then
  note ok M2 "BEH-26/27/28 OCO editing cohort probe present"
else
  note gap M2 "BEH-26/27/28 (sheet/slide/diagram UI editing) not yet measured (a behavioral cohort)"
fi

# ── R1: no 5-app command-parity regression ───────────────────────────────────
TG="$(timeout 1500 bash "$SERVER/tests/parity/parity-report.sh" 2>/dev/null | grep -oE 'TOTAL gaps=[0-9]+' | tail -1 | grep -oE '[0-9]+')"
if [ -n "$TG" ] && [ "$TG" -eq 0 ]; then note ok R1 "5-app command parity intact (TOTAL gaps=0)"; else note gap R1 "5-app command parity regressed (TOTAL gaps=${TG:-?})"; fi

# ── R2: word lib tests green (the anchor app) ────────────────────────────────
if (cd "$SERVER/apps/web/apps/ribbon-leptos" && timeout 400 cargo test --lib > /tmp/fin-w-$$.log 2>&1) \
   && ! grep -E "test result:" /tmp/fin-w-$$.log | grep -v " 0 failed" | grep -q .; then
  note ok R2 "word lib tests green"
else
  note gap R2 "word lib tests failed"
fi

echo "FINISH gaps=$GAPS (E1 export-ctrl / E2 export-wired / E3 changelog / E4 checklist / M1 L4-non-docx / M2 BEH-26-28 / R1 parity / R2 word)"
[ "$GAPS" -eq 0 ] || exit 1
echo "FINAL: roadmap finish items green (chart-3D, v1.0.0 tag, BEH-29, Phase 4/5 remain as separate efforts)"
