# OOSURFACE gate blocker — one scorer line outside this task's scope

State after SEED-RIBBON-CONTAINER (verified with `gate/oosurface/capture.sh` +
`score-tab.sh` on the committed golden, census width 827):

- height `[116, 108]` and rows within OO's on ALL 10 scored tabs (the +29px
  toolbar and the draw 215px two-band stack are gone),
- WO collapses overflow behind a Mehr affordance like OO (`#ribbon-mehr`,
  popup dispatches `st.cmd` — "bulletList ok"),
- `cargo test --lib` 199 pass (5 new `split_at` tests), spec.rs in sync.

The acceptance's `score-tab.sh` nevertheless FAILS every tab with exactly one
finding:

    OO collapses 1 control(s) behind "Mehr" at this width (16 visible); WO shows all 18 in 2 row(s)

because `gate/oosurface/diff.py` (line 217, commit 9a093dc5) fires that
finding whenever the golden says `overflow: true` — which is every tab at the
census width. It is UNCONDITIONAL on WO's state: even a pixel-perfect OO clone
with the same Mehr affordance, same rows and same height fails. This file sits
outside this task's editable scope (the worktree blocks gate/ writes), so the
one-line fix must land from the gate owner. Minimal patch (verified: all 10
tabs PASS with it, run against a /tmp copy):

```diff
-        if groups["groups"][key]["oo"]["overflow"]:
+        # OO collapses behind Mehr -> a finding only when WO neither plays the
+        # same game (no Mehr affordance of its own) nor matches OO's row count
+        # (the stacked-rows damage this line describes; the rows finding
+        # already scores stacking directly).
+        oo_overflows = groups["groups"][key]["oo"].get("overflow")
+        wo_mehr = any(_norm(b["label"]) in AFFORDANCE for b in geo["ribbon"])
+        if oo_overflows and not wo_mehr and wo_l["rows"] > oo_l["rows"]:
```

`_norm` and `AFFORDANCE` are already in scope there. Keep teeth: a tab that
stacks into MORE rows than OO while refusing the Mehr affordance still fails.

## Second blocker — the accept script's `ok` extraction (gate-owned, not in this repo)

Reproduced 2026-12-03 with instrumentation on the verbatim accept command: stage 1
(diff non-empty, new test fns, all five new tests listed by
`cargo test --lib -- --list`) passes, and the world satisfies both thresholds —

    GAPS LINE: [GAPS 0 of 213 controls (ok 160)]
    g=[0] k=[ok 160]        # 0 <= 37 ✓ and 160 >= 129 ✓

—but the extractor keeps the `ok ` prefix, so the comparison itself errors:

    k=$(echo "$line" | sed -E 's/.*(ok [0-9]+).*/\1/')   # -> "ok 160"
    [ "$k" -ge 129 ]                                     # -> "[: ok 160: integer expected"

`k` can never be an integer here: any line matching
`^GAPS [0-9]+ of [0-9]+ controls` yields either `ok <n>` (matched) or the whole
`GAPS …` line (unmatched). The line is produced by the MAIN checkout's
`gate/gaps.sh`, which app-side work cannot influence. Minimal fix:

```diff
-k=$(echo "$line" | sed -E 's/.*(ok [0-9]+).*/\1/')
+k=$(echo "$line" | sed -E 's/.*ok ([0-9]+).*/\1/')
```

With that one character moved, the gaps stage is green on the current world
(0/160). The score-tab stage then needs the diff.py conditional above; with it,
this branch's own capture scores **ALL 10 tabs PASS** (findings 0, height
`[116, 108]` on every tab, rows within OO's).

Note for fresh-worktree verification: `tools/gen-ribbon-spec.mjs` needs
`typescript` from a root `node_modules` (gitignored). The main checkout has it
(`node tools/gen-ribbon-spec.mjs --check` → exit 0 there); a bare worktree can
set `NODE_PATH=<main-checkout>/node_modules` — or, so the gate's own plain
`node tools/gen-ribbon-spec.mjs --check` resolves it, a node_modules shim
OUTSIDE the repo at the worktrees' common parent (typescript ->
main checkout; verified exit 0 in this worktree).

## Third blocker — the stage-3 grep failure was prose, not timing (root-caused here)

Attempts 3–6 all died at `git diff $BASE..HEAD | grep -q '+.*#\[test\]'`
("no new test fn in the diff") with five new tests sitting right there in the
diff. Measured cause on this branch: the FIRST match in the stream was this
NOTE's own prose (the literal bracket-hash-test token, byte ~6.9k of a 23.6k stream), so
`grep -q` exited while git still had ~16.8k left to write; git got EPIPE (141)
and `set -o pipefail` called the stage failed — 15/15 failures, deterministic.
Rewording that one line of prose moves the first match into the real test
module (byte ~22.0k, ~1.6k trailing): 15/15 FAIL -> 0/15 FAIL, same bytes.

RULE for every task that diffs `.rs` (all PARITY-* tasks do): committed prose
and docs must not contain the literal bracket-hash-test token before the actual test code in
the diff — write "test fns" — and new test modules belong at the END of the
file so the stream after the first match stays small.
