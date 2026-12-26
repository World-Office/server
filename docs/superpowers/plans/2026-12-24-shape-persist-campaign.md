# Campaign plan: wo-shape-persist (X3) — the last real docx gap

Completion roadmap campaign #3 (roadmap `325c342e4`). Base 2026-12-24:
harness `62953e5` (X2 closed — L3 178, every L2 row carries a quoted
reason), server `30d48c9ee`, ledger 544 {L1 0, L2 181, L3 178, L4 185}.

## The measured gap

insert.shape ACTS (L2, measured) but **drops on the docx round-trip** —
X2-MEASURE's verdict: lost / defer-x3. The serializer carries image,
chart, header, comments, numbering, settings parts — **shapes have no
part**. insert.smartart shares the gap and is **L4-deferred by name**
here: OO's diagram data model + layout engine is a product of its own;
documented, never faked.

## The three tasks (serial)

1. **X3-WIRE** (glm-54, server): the shape parts —
   `core/crates/wo-ooxml/src/serializer/parts/` gains a shapes/drawingml
   leg (the charts.rs pattern: write `wps:`/`a:` shape XML into the
   document body run), the parser mirror reads it back into the model
   (parser/parts/document.rs + the model type if the model lacks a shape
   block kind — extend `wo-ooxml` model.rs + the renderer raster arm as
   needed, grep FIRST). The gate `gate/shape-roundtrip.cjs`: insert a
   shape via its own affordance → the app's `serialize_document` →
   `?doc=` reboot → the reloaded model carries the shape → SURVIVE-OK.
   Floor ≥1 subject; text-in-shape as the stretch subject if the op
   supports it.
2. **X3-PROBE** (glm-flash, harness): the shape/smartart walk —
   census-shape-acts.{cjs,json}: the shape row round-tripped on the fixed
   dist; smartart re-quoted (the drop diff, for the L4 register).
3. **X3-LEDGER** (glm-flash, harness): insert.shape → L3 (quoted
   persistence); insert.smartart → L4 (named deferral, evidence preserved);
   the L2 rows 178-2=179 → audited; floors: L1=0, L3 ≥ 179, rows 544,
   totals==scan, chart 17, checks, GATES.md note, determinism.

## Honest expectations

Shape fidelity may land partial (geometry without style) — the gate
asserts the MODEL carries the shape (kind + geometry), not pixel parity.
If the renderer cannot rasterize the parsed shape yet, the ledger notes
it honestly (the model truth is the persistence bar; rendering polish is
the fleet campaigns' pattern).
