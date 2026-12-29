#!/usr/bin/env bash
# ---------------------------------------------------------------------------
# X34-TOUR — the guided tour, RE-RUN driver.
#
# The tour page (demo/tour/index.html) drives 7 steps — open → format → table
# → comment → track-changes → collab → export — in BOTH editors (ribbon-leptos
# default, word-dom switchable), every step naming its editor, its ledger row
# and its verdict (equivalent / WO-honest-gap / OO-only). This script re-runs
# the tour FROM THE COMMITTED STAND and re-checks every claim the page makes:
#
#   1. the fixture is ONE fixture: demo/files/demo.docx == assets/demo.docx
#      (the scripts/make-demo-docx.py bytes — no second fixture, loud failure
#      on drift);
#   2. the labelled L4 deferrals are re-counted fresh from the committed
#      census/ledger/ledger.json — the page's figures (math 11 / embedded
#      chart 8 / tracked-changes 4 / draw:frame 2 / styles 7 / block 4 /
#      fields 1 = 37) are NEVER trusted as literals: they must re-derive;
#   3. the ODT keep-rate source still says 57/94 and census-odt-acts.json
#      still carries 37 lost rows;
#   4. every greppable token of the page is present;
#   5. the 7-step driving plan (editor · ledger row · verdict) is printed.
#
# FINDINGS are RECORDED, never skipped silently (the no-skip rule).
# Python: /usr/bin/python3 only. No Rust involved — cargo fmt/clippy untouched.
# ---------------------------------------------------------------------------
set -u

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
PAGE="$ROOT/demo/tour/index.html"
FIXTURE_A="$ROOT/assets/demo.docx"
FIXTURE_B="$ROOT/demo/files/demo.docx"
GEN="$ROOT/scripts/make-demo-docx.py"
HARNESS=""
for c in "${WO_HARNESS:-}" "$ROOT/../wo-test-harness" "$ROOT/../../git/wo-test-harness" /home/weiss/git/wo-test-harness; do
	if [ -n "$c" ] && [ -f "$c/census/ledger/ledger.json" ]; then HARNESS="$c"; break; fi
done

fails=0
findings=0

say() { echo "tour: $*"; }
fail() { echo "tour: FAIL — $*"; fails=$((fails + 1)); }
finding() { echo "tour: FINDING — $*"; findings=$((findings + 1)); }

say "root = $ROOT"

# --- 1. the fixture: one document, no second fixture ----------------------
if [ -f "$FIXTURE_A" ] && [ -f "$FIXTURE_B" ]; then
	sa="$(sha256sum "$FIXTURE_A" | cut -d' ' -f1)"
	sb="$(sha256sum "$FIXTURE_B" | cut -d' ' -f1)"
	if [ "$sa" = "$sb" ]; then
		say "PASS fixture — assets/demo.docx == demo/files/demo.docx (sha256 $sa)"
	else
		fail "fixture drift — assets/demo.docx ($sa) != demo/files/demo.docx ($sb); re-run scripts/make-demo-docx.py in the server tree and re-bake, do NOT hand-edit either copy"
	fi
else
	fail "fixture missing — assets/demo.docx / demo/files/demo.docx"
fi
if [ -f "$GEN" ]; then
	say "PASS fixture-source — scripts/make-demo-docx.py present (headings, bold/italic runs, centered embedded PNG banner, bullet list, table with header row, native page break)"
else
	fail "fixture-source missing — scripts/make-demo-docx.py"
fi
SRV="/home/weiss/git/World-Office/server"
if [ -f "$SRV/assets/demo.docx" ]; then
	sc="$(sha256sum "$SRV/assets/demo.docx" | cut -d' ' -f1)"
	sa="$(sha256sum "$FIXTURE_A" | cut -d' ' -f1)"
	if [ "$sc" = "$sa" ]; then
		say "PASS fixture-origin — $SRV/assets/demo.docx (the make-demo-docx.py output) carries the same bytes"
	else
		fail "fixture-origin drift — $SRV/assets/demo.docx ($sc) != committiertes Fixture ($sa)"
	fi
else
	finding "the server tree ($SRV) is not present — the make-demo-docx.py regeneration cannot be driven from here; the byte-identity check above is the committed-stand substitute"
fi

# --- 2. the labelled deferrals, re-counted from the committed ledger ------
if [ -n "$HARNESS" ]; then
	LEDGER="$HARNESS/census/ledger/ledger.json"
	ODT="$HARNESS/census/census/census-odt-acts.json"
	say "harness = $HARNESS"
	if /usr/bin/python3 - "$LEDGER" <<'PYEOF'
import json, re, sys
path = sys.argv[1]
d = json.load(open(path))
feats = d["features"]
rows = []
for f in feats:
    for e in f.get("evidence") or []:
        if "L4 deferred [odt]" in e:
            i = e.find("L4 deferred [odt]") + len("L4 deferred [odt]")
            j = e.find(" — named", i)
            rows.append((f["feature"], e[i:j].strip()))
            break
cnt = {}
for k, label in rows:
    m = re.search(r"math|chart|tracked|track|draw:frame|style|block|field", label, re.I)
    key = m.group(0).lower() if m else "unclassified"
    cnt[key] = cnt.get(key, 0) + 1
want = {"math": 11, "chart": 8, "tracked": 4, "draw:frame": 2, "style": 7, "block": 4, "field": 1}
total = len(rows)
bad = []
for k, v in want.items():
    got = cnt.get(k, 0)
    print("tour:   %-11s %d" % (k, got))
    if got != v:
        bad.append("%s %d!=%d" % (k, got, v))
print("tour:   total       %d (want 37)" % total)
need = {"insert.fractions", "insert.scripts", "insert.radicals", "insert.integrals",
        "insert.large-operators", "insert.brackets", "insert.functions", "insert.accents",
        "insert.limits-and-logarithms", "insert.operators", "insert.matrices"}
got_math = set(k for k, _ in rows if re.search("math", _, re.I))
missing = need - got_math
if missing:
    bad.append("math rows missing: %s" % ",".join(sorted(missing)))
if total != 37 or bad:
    print("tour: DEFERRAL RECOUNT MISMATCH — %s" % "; ".join(bad))
    sys.exit(1)
print("tour:   ledger     %s (generated %s)" % (path, d.get("generated")))
PYEOF
	then
		say "PASS deferral-recount — math 11 / embedded chart 8 / tracked-changes 4 / draw:frame 2 / styles 7 / block 4 / fields 1 = 37 re-derived from the committed ledger"
	else
		fail "deferral-recount — the committed ledger no longer supports the page's labelled figures; re-measure and re-bake the tour page"
	fi
	# the page must quote exactly these counts
	for tok in "math 11" "embedded chart 8" "tracked-changes 4" "draw:frame 2" "= 37"; do
		if grep -q "$tok" "$PAGE"; then
			say "PASS page-label — \"$tok\" present"
		else
			fail "page-label — \"$tok\" missing from demo/tour/index.html"
		fi
	done
	if [ -f "$ODT" ]; then
		lost="$(/usr/bin/python3 -c "import json,sys;d=json.load(open(sys.argv[1]));print(sum(1 for r in d['results'].values() if r.get('verdict')=='lost'))" "$ODT")"
		if [ "$lost" = "37" ]; then
			say "PASS odt-acts — census-odt-acts.json carries the 37 lost rows"
		else
			fail "odt-acts — census-odt-acts.json carries $lost lost rows (want 37)"
		fi
	else
		finding "census/census/census-odt-acts.json not found in $HARNESS — the 37-lost cross-check ran against the ledger only"
	fi
	if [ -f "$HARNESS/census/ledger/COMPLETE-GATE.md" ]; then
		if grep -q "57/94" "$HARNESS/census/ledger/COMPLETE-GATE.md"; then
			say "PASS keep-rate — COMPLETE-GATE.md still says 57/94 (94 measured / 57 survives / 37 lost / 0 session-state)"
		else
			fail "keep-rate — COMPLETE-GATE.md no longer says 57/94; re-measure and re-bake"
		fi
	else
		finding "COMPLETE-GATE.md not found — keep-rate cross-check skipped from the committed stand"
	fi
else
	finding "the wo-test-harness repo is not reachable (set WO_HARNESS=...) — the deferral recount and the keep-rate check cannot run; the fixture and page checks below still ran, nothing was silently skipped"
fi

# --- 3. the page's own claims, grepped -------------------------------------
if [ -f "$PAGE" ]; then
	for tok in demo.docx make-demo-docx ribbon-leptos word-dom equivalent WO-honest-gap OO-only \
		"file.file" "formatting.bold-ctrl-b" "table.insert-custom-table" "review.add-comment" \
		"review.track-changes" "review.co-editing-mode" "file.download-as" \
		Bericht.docx de-DE 827 2026-11-27 demo827-de-DE 3ab6ebc7 9f1f9ada \
		"insertTable" "formatPainter" "insertIcon" "toggleEditorMode" \
		"coeditingmode" "verdict-review.json" "x15-parity.log"; do
		if grep -q "$tok" "$PAGE"; then
			say "PASS page — $tok"
		else
			fail "page — token missing from demo/tour/index.html: $tok"
		fi
	done
else
	fail "tour page missing — demo/tour/index.html"
fi

# --- 4. the live-drive targets --------------------------------------------
if [ -f "$ROOT/demo/ribbon-leptos/index.html" ]; then
	say "PASS drive-target — demo/ribbon-leptos/ (committed build the step links open)"
else
	fail "drive-target — demo/ribbon-leptos/index.html missing"
fi
if [ -d "$ROOT/demo/word-dom" ]; then
	say "PASS drive-target — demo/word-dom/"
else
	finding "demo/word-dom/ is not committed in this repo — step 1's word-dom link relies on the staged word-dom build (demo/index.html STALE_BUILDS: sha a63a4ee6, builtAt 2026-12-13T23:12:19Z); the link is honest about WHICH editor it drives, the build is staged, not baked here"
fi

# --- 5. the driving plan ----------------------------------------------------
cat <<'PLAN'

tour: the driving plan — 7 steps, editor · ledger row · verdict
tour:  1. open           | ribbon-leptos + word-dom | file.file (L2)                                  | equivalent
tour:  2. format         | ribbon-leptos + word-dom | formatting.bold-ctrl-b / -italic / -underline (L3) · word-dom.flows.gate (font 6/6) | equivalent
tour:  3. table          | ribbon-leptos + word-dom | table.table + table.insert-custom-table (L3) · word-dom.flows.gate (itable 5/5, table 19/19) | equivalent (+ deferred [l1]: draw-table, erase-table)
tour:  4. comment        | ribbon-leptos + word-dom | review.add-comment / ctx.add-comment (L3) · word-dom.flows.gate (comments 5/5) | word-dom equivalent; ribbon-leptos WO-honest-gap (serializer gap review.comment, L4 dialog probe BROKEN)
tour:  5. track-changes  | ribbon-leptos + word-dom | review.track-changes (L3) · word-dom.flows.gate (track 5/5) | equivalent toggle (+ tracked-changes 4, deferred [odt]: accept/reject ODT persistence)
tour:  6. collab         | ribbon-leptos            | file.collaboration / review.co-editing-mode (L2)| equivalent (+ OO-only: coeditingmode, verdict-review.json; word-dom hat hier keine eigene Oberfläche)
tour:  7. export         | word-dom + ribbon-leptos | word-dom.flows.gate (fileio 4/4) · shortcut.save / shortcut.saveas (L2) | word-dom equivalent; docx roundtrip 28/28 equivalent (+ file.save / file.download-as noop; ODT keep-rate 57/94 = the 37 labelled deferrals)
PLAN

if [ "$fails" -gt 0 ]; then
	echo "tour: RESULT — FAIL ($fails failed check(s), $findings finding(s))"
	exit 1
fi
echo "tour: RESULT — PASS ($findings finding(s) recorded, none skipped)"
exit 0
