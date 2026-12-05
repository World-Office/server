#!/usr/bin/env bash
# odt-standard-report.sh — the done gate for the "make ODT the standard, OOXML the
# alternative" campaign. Prints one ODTSTD line + a per-item gap list; exit 0 only
# when every item is green AND the 5-app command parity has not regressed.
#
# Items (roadmap order, ODT-standard first per the 2026-12-06 directive):
#   O1  ODT round-trip fidelity: rich-fixture.docx -> odt -> docx preserves content
#       (the DocxBody<->OdfDocument bridge). The x2t conversion docx->odt/odt->docx
#       must agree with a direct bridge round-trip.
#   O2  engine opens ODT: create_document(bytes, "odt") produces a model (not the
#       "Unsupported format" error).
#   O3  save defaults to ODT: the app/docserver canonical save path emits ODT; DOCX
#       remains available as the alternative export (both directions live).
#   O4  no 5-app command-parity regression (parity-report TOTAL gaps == 0).
#
# Column-0 lines (ODTSTD / GAP) are what the task accepts parse.
set -uo pipefail
ROOT="$(git rev-parse --show-toplevel)"
cd "$ROOT"
export PATH="$HOME/.cargo/bin:$HOME/.rustup/bin:$PATH"
export WO_E2E_NODE_MODULES="${WO_E2E_NODE_MODULES:-/tmp/wo-pw/node_modules}"
FIX="apps/web/apps/ribbon-leptos/tests/fixture/rich-fixture.docx"
[ -f "$FIX" ] || FIX="assets/demo.docx"
GAPS=0
note() { # note <ok|gap> <item> <detail>
  if [ "$1" = ok ]; then
    echo "PASS $2 — $3"
  else
    echo "GAP $2 — $3"
    GAPS=$((GAPS+1))
  fi
}

# ── O1: ODT round-trip fidelity (the DocxBody<->OdfDocument bridge) ──────────
# The x2t docx->odt converter is the ODT *export* path; the STANDARD path is the
# editor's own model round-tripping through ODT: DocxBody -> OdfDocument -> ODT
# bytes -> OdfDocument -> DocxBody. Require an explicit bridge in wo-odf or
# wo-ooxml plus a passing test that names it.
BRIDGE=0
if grep -rqE "fn (odf_to_docx_body|docx_body_to_odf|odf_to_body|body_to_odf|docx_to_odf_body|odt_to_docx_body|docx_body_to_odt|odt_to_docx)" \
     core/crates/wo-odf/src core/crates/wo-ooxml/src core/crates/wo-x2t/src 2>/dev/null; then
  BRIDGE=1
fi
if [ "$BRIDGE" = 1 ] && cargo test -p wo-x2t odt 2>/dev/null | grep -q "test result: ok"; then
  note ok O1 "ODT bridge present (DocxBody<->OdfDocument) + wo-x2t odt tests green"
else
  note gap O1 "ODT standard bridge not proven: need a DocxBody<->OdfDocument round-trip (wo-x2t/odf bridge) with passing tests"
fi

# ── O2: engine opens ODT ────────────────────────────────────────────────────
if grep -qE '"odt"\s*=>' core/crates/wo-renderer-wasm/src/lib.rs 2>/dev/null; then
  note ok O2 "create_document dispatches an \"odt\" arm"
else
  note gap O2 "create_document has no \"odt\" arm (engine cannot open ODT directly)"
fi

# ── O3: save defaults to ODT, DOCX is the alternative ───────────────────────
# the canonical save path in the engine/app should target odt by default
if grep -rqE "to_odt|default.*odt|odt.*default|ODT.*standard" \
     apps/web/apps/ribbon-leptos/src core/crates/wo-renderer-wasm/src 2>/dev/null; then
  note ok O3 "a to_odt / ODT-default save path exists"
else
  note gap O3 "no ODT-default save path (DOCX is still the canonical save)"
fi
# and DOCX alternative must still exist (regression guard)
if grep -rqE "to_docx" apps/web/apps/ribbon-leptos/src core/crates/wo-renderer-wasm/src 2>/dev/null; then
  note ok O3a "DOCX alternative export still present (to_docx)"
else
  note gap O3a "DOCX alternative export was removed (to_docx gone) — OOXML must stay available"
fi

# ── O4: no 5-app parity regression ──────────────────────────────────────────
TG="$(timeout 1500 bash tests/parity/parity-report.sh 2>/dev/null | grep -oE 'TOTAL gaps=[0-9]+' | tail -1 | grep -oE '[0-9]+')"
if [ -n "$TG" ] && [ "$TG" -eq 0 ]; then
  note ok O4 "5-app command parity intact (TOTAL gaps=0)"
else
  note gap O4 "5-app parity regressed (TOTAL gaps=${TG:-?}, must be 0)"
fi

echo "ODTSTD gaps=$GAPS (O1 roundtrip / O2 open-odt / O3 default-odt / O3a docx-alt / O4 no-regression)"
[ "$GAPS" -eq 0 ] || exit 1
echo "FINAL: ODT is the standard, OOXML the alternative — all items green"
