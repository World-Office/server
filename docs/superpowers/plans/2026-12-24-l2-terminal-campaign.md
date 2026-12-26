# Campaign plan: wo-l2-terminal (X2) — settle the L2 tier

Completion roadmap campaign #2 (roadmap `325c342e4`). Base 2026-12-24:
harness `ebc3a08` (X1 closed — **L1 = 0**, the first terminal), server
`c64e826a5` (X1-WIRE merged: ctx.undo/redo + find wired), ledger 544
{L1 0, L2 187, L3 172, L4 185}, deploy green.

## Scope — the measured 52 non-shortcut L2 rows

- **8 backstage tabs** (file.file/draw/layout/references/collaboration/
  protection/view/plugins) — UI surfaces; L2-terminal is their honest
  ceiling (they act; the model cannot "hold" a tab). The probe confirms
  with quoted byte-identity.
- **Persistence candidates**: formatting.multilevel-list, insert.drop-cap,
  and every other acting row whose effect SHOULD live in the docx.
- **Routed rows**: insert.shape + insert.smartart stay for X3 (the shape
  serializer campaign) — the probe records them as `defer-x3`, X2 does not
  judge them.

## The four tasks (serial) — the X-PERSIST round-trip pattern

1. **X2-MEASURE** (glm-flash, harness): walk all 52 through the docx lane —
   mutate via the row's own affordance → the app's own `serialize_document`
   (live-handle scan) → dist save → `?doc=` reboot → verdict survives /
   lost / session-state (quoted byte-identity) / defer-x3.
   census-l2-acts.{cjs,json} + tests/parity copy. Floor: ≥50/52, controls.
2. **X2-WIRE** (glm-54, server): close the closable serializer legs the
   probe proved dropped (grep wo-ooxml serializer parts FIRST — extend the
   pattern; no redesign). gate/l2-roundtrip.cjs ACT+SURVIVE-OK per fixed
   row.
3. **X2-REPROBE** (glm-flash, harness): re-walk the touched rows — the
   LEDGER's provenance.
4. **X2-LEDGER** (glm-flash, harness): survivors → L3 (persist evidence
   quoted); backstage tabs → L2-terminal (quoted reason); the rest of L2
   audited for a quoted reason. Floors: L1 stays 0; L3 ≥ 172 + (reprobe
   survivors); rows 544; totals == scan; chart 17 guard; checks green;
   GATES.md note; same-day determinism.

## Honest deferrals expected (named in advance)

Zoom/view/session toggles never persist (OO doesn't either — session
state); backstage tabs are navigation; shape/smartart wait for X3. If the
probe contradicts these, the measurement wins.
