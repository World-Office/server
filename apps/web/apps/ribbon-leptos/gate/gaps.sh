#!/bin/bash
# DIAGNOSTIC REPORT — not a done gate (AGENTS.md, "Done means user outcomes", 2026-12-12).
#
# Until 2026-12-12 this script WAS the `af` goal.done gate ("exit 0 iff gaps == 0"). That made
# "N of N controls answer ok in #status" the target, and the loop optimised for exactly that
# (~306.6M tokens; the Word editor was still unusable). The gap count tells you WHY a family is
# stuck. It is never an acceptance condition.
#
# A gap is a control whose sweep answer is an honest `(not available — <reason>)` or a real
# `failed — <error>`. Everything else that is not `ok` is a sweep artifact (a pick-a prompt, a zoom
# readout, the headless clipboard …) and not a gap — the catalogue rule
# (docs/superpowers/plans/2026-11-29-leptos-port-gap-catalogue.md). Exit 0 = report written, whatever the
# count; exit 2 = the sweep produced no rows (a crash — never read that as "zero gaps"). Prints a
# compact summary and writes the full report to $WO_GAPS_OUT (default /tmp/wo-gaps.md). Parallel runs
# must each set WO_GAPS_OUT and WO_GAPS_LOG per worktree — the sweep's own server port is already
# unique per run (common.sh), these two paths are not.
set -u
cd "$(git rev-parse --show-toplevel)" || exit 2
LOG="${WO_GAPS_LOG:-/tmp/wo-gaps-sweep.log}"
export WO_GAPS_OUT="${WO_GAPS_OUT:-/tmp/wo-gaps.md}"
export WO_E2E_NODE_MODULES="${WO_E2E_NODE_MODULES:-/tmp/wo-pw/node_modules}"
bash apps/web/apps/ribbon-leptos/gate/common.sh apps/web/apps/ribbon-leptos/gate/sweep.cjs >"$LOG" 2>&1
# ponytail: prefer /usr/bin/python3; a PATH `python3` is used only if it is a REAL interpreter (a venv shim whose
# target is gone prints an error yet exits 0 — `python3 -c 'import re'` alone would pick the dead shim and the
# sweep would read as "no rows"). A real interpreter answers the probe with `1`.
PYTHON="${PYTHON:-/usr/bin/python3}"
if [ "$(python3 -c 'import re; print(1)' 2>/dev/null)" = "1" ]; then PYTHON=python3; fi
[ -x "$PYTHON" ] || PYTHON=/usr/bin/python3
exec "$PYTHON" - "$LOG" <<'EOF'
import os, re, sys, collections
rows = []
for l in open(sys.argv[1], errors="replace"):
    m = re.match(r"^PASS (.+?):(\S+) (ok|err|other) «(.*)» \((.*)\)$", l.rstrip("\n"))
    if m:
        rows.append(dict(tab=m[1], id=m[2], cls=m[3], st=m[4]))
def reason(st):
    m = re.search(r"not available — (.*)$", st) or re.search(r"failed — (.*)$", st)
    # The status is "<command> (not available — <reason>)": drop the wrapper's closing paren.
    return m.group(1).rstrip(")") if m else None
# An honest `failed — <reason>` (a module Err per the host-module contract, ADR-F3: a specific
# sentence naming what the engine lacks) is a control that ANSWERS HONESTLY, exactly like the
# UNAVAILABLE register's `(not available — <reason>)`. lib.rs formats both from the same contract;
# counting one as a gap and not the other punished the mandated behaviour (workers turned honest
# Errs into fake Oks to pass). A `failed —` row is a gap only when it is NOT an honest refusal:
# an empty/generic reason or a real error (NotAllowedError, SWEEP-ERR, …). The four frozen
# context no-op sentences are `ok` in the sweep and never reach here.
HONEST_ERR = re.compile(r"^[A-Za-z][^.]{20,}")
def is_gap(r):
    why = reason(r["st"])
    if why is None:
        return False
    if "not available — " in r["st"]:
        return True
    return not HONEST_ERR.match(why) or re.search(r"Error\b|SWEEP-ERR|^internal$", why) is not None
FAMILY = [  # (substring of the reason, family) — first match wins
    ("comments op", "comments"), ("revision op", "revisions"), ("tracked changes", "revisions"),
    ("needs fields", "toc"), ("has no fields", "fields"), ("footnote", "notes"), ("endnote", "notes"),
    ("headers and footers", "headers"), ("watermark", "headers"),
    ("language", "lang"), ("hyphenation", "lang"), ("line numbering", "lang"), ("columns", "lang"), ("drop-cap", "lang"),
    ("theme", "page_decor"), ("page background", "page_decor"), ("content control", "page_decor"), ("breaks panel", "page_decor"),
    ("shape", "shapes"), ("chart", "shapes"), ("image model", "shapes"), ("ink", "shapes"), ("floating", "shapes"),
    ("equation", "shapes"), ("text-box", "shapes"), ("text-art", "shapes"), ("dictionaries", "spell"),
    ("file picker", "file"), ("plugins", "plugins"), ("ai ", "ai"), ("not wired", "ai"),
]
def family(r):
    why = reason(r["st"]) or ""
    for key, fam in FAMILY:
        if key in why:
            return fam
    return "editor"
gaps = [r for r in rows if r["cls"] != "ok" and is_gap(r)]
if not rows:
    print("GAPS ? — the sweep produced no rows (crash; see " + sys.argv[1] + ")"); sys.exit(2)
by = collections.defaultdict(list)
for r in gaps:
    by[family(r)].append(r)
full = ["# Measured gaps — %d of %d controls (ok %d)\n" % (len(gaps), len(rows), sum(r["cls"] == "ok" for r in rows))]
for fam in sorted(by, key=lambda f: -len(by[f])):
    full.append("\n## %s — %d\n" % (fam, len(by[fam])))
    for r in by[fam]:
        full.append("- `%s` (%s) · %s" % (r["id"], r["tab"], reason(r["st"])))
open(os.environ["WO_GAPS_OUT"], "w").write("\n".join(full) + "\n")
# WHY each family is stuck, before the counts: a director planning the next rung needs
# "the engine has no floating objects", not a sample of ids. One line per DISTINCT reason
# with the ids it covers (nine chart controls share one reason), oldest family first; the
# `GAPS` summary is LAST so it survives the 1500-char tail a director actually sees.
# "the engine has no chart model (no 3-D view of it)" and "(nothing to size)" are ONE
# blocker for a planner: key on the reason's leading clause.
seen = {}
for r in gaps:
    head = re.split(r"\s*[(\u2014]", reason(r["st"]), maxsplit=1)[0].strip()
    seen.setdefault((family(r), head), []).append(r["id"])
for (fam, why), ids in sorted(seen.items(), key=lambda kv: (len(kv[1]), kv[0])):
    print("why %s — %d gap(s) %s: %s" % (fam, len(ids), " ".join("`%s`" % i for i in ids[:5]) + (" …" if len(ids) > 5 else ""), why))
print("GAPS %d of %d controls (ok %d) — full report: %s" % (len(gaps), len(rows), sum(r["cls"] == "ok" for r in rows), os.environ["WO_GAPS_OUT"]))
for fam in sorted(by, key=lambda f: -len(by[f])):
    print("%s %d" % (fam, len(by[fam])))
print("DIAGNOSTIC ONLY — a gap count is never a done condition (AGENTS.md: Done means user outcomes)")
sys.exit(0)
EOF
