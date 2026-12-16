# Co-edit convergence — the same-position fix (X-COA-CONV)

Measured defect (`gate/coedit-behav.cjs`, floor `concurrent-same-position`, first measured
on branch `tf/X-COA-CLIENT`): two editors typing at the SAME caret path published the
IDENTICAL op path sequence over a fully serialized wire, yet their models diverged —
same length, different text. Root cause: each op's path is in its author's coordinate
space; a peer applying that path literally after its own concurrent typing lands the text
at the wrong offset, and the engine moved neither the remote path nor the local caret.
Position-based ops are order-dependent for same-position inserts, and each site applies
its own ops at generation — out of relay order.

## The fix: vector-stamped operational transformation, client-side only

The coauthoring service relays `document_op` frames **verbatim**, so the whole mechanism
lives in the client stack; the service is untouched.

1. **Causal stamp** — every envelope carries `seen` (`wo-editor-shell/src/coedit.rs`,
   `ModelOpEnvelope.seen`): the author's per-user receive heads (`CoEdit::heads`) at
   generation. Additive wire field; the service ignores what it does not know. Absent
   stamps (old clients, the service's `/ops` replay) parse as an empty map.
2. **Transform engine** — `wo-editor-shell/src/transform.rs` (`TransformLog`): each site
   keeps every applied op with its stamps, in application order. An incoming op is
   transformed against every history entry **concurrent** with it — exact vector-clock
   test in both directions; causally ordered entries are skipped (their effect is already
   in the path). Concurrent same-position inserts are ordered by the deterministic
   comparator `(author user id, revision)`, so the merged order cannot depend on timing.
   Entry spans are **rebased against every applied op** (own and remote) so they always
   carry current-document coordinates.
3. **Application** — `ribbon-leptos/src/ribbon/ops/coedit.rs` `apply_converged_op`:
   transform → `wo_renderer_wasm::apply_op_ordered` → record.
4. **Caret** — `wo-renderer-wasm/src/lib.rs` `move_cursor_for_remote_op` (reachable via
   `apply_op_ordered(handle, op_json, caret_after_remote)`; plain `apply_op` delegates
   with the neutral rule, so every other caller and existing test is unchanged): the DOCX
   caret moves with applied text — insert at/before it pushes it right, delete subtracts
   its overlap and clamps; the `==` case is the same comparator's call
   (`CoEdit::self_merges_after`). The next local keystroke therefore ships a path naming
   the same logical spot the other site will resolve identically.

## Proof

- `transform.rs` hosts a two-site simulation (CoEdit + TransformLog + the engine caret
  rule; a relay that delivers in ship order with randomized lag, self-echo filtered like
  the real client). 300+ randomized schedules assert byte-identical convergence, in-order
  preservation of each site's typing and no duplication/loss, plus uneven-run shapes and
  deterministic unit tests for the causal skip, the tie-break mirror, shift/clamp and
  format-range rules.
- The browser suite (`gate/coedit-behav.cjs`) is green 10/10 asserts on repeated runs:
  both models byte-identical after 15+15 concurrent same-position keystrokes, the merged
  paragraph ordered by the comparator (A's block, then B's) on both sides.
- Regression floors stay green: self-echo-filter, presence-ui-renders (now also clearing
  the departed peer's flag — `ParticipantEvent::Left` re-syncs the cursor store),
  degrade-once-stays-solo, rejoin-catches-up (late-join replay stays literal — a fresh
  joiner has an empty history and converges through the serialized order).

## Known limits (honest)

- Concurrency detection uses the author's global receive-heads map; with 3+ users a
  cross-stream edge (head raised by a third user while missing one specific op) can miss a
  transform — the result is the pre-fix behavior (possible divergence), never corruption.
- Concurrent delete/insert overlap expands the delete deterministically (delete wins);
  concurrent deletes overlap-merge. The rules are unit-pinned but the randomized
  simulation ships inserts only (like the suite), so delete-concurrency is not sim-proven.
- Enter (paragraph split) is engine-local and still not shipped as an op — unchanged gap.
- The service's `/ops` replay loses the stamp (its own envelope type re-serializes);
  harmless, a late joiner must apply literally anyway.
- Presence cursor paths are not transformed — flags may be a few characters off during
  heavy concurrent typing; no floor asserts them.
