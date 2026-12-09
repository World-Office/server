module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

/-- The hoisted degenerate branch of the World-Office fit rule: an unmeasurable
page resets the zoom to exactly 100 percent (a u32 scalar return, no panics). -/
def expectedReturn : TerminalOut :=
  .returned ⟨.scalar ⟨.i32, false, BitVec.ofNat 128 100⟩, ⟨[]⟩⟩

noncomputable def returnsZero (program : Program) : Prop :=
  let entry := entryProgForBody program 0
  let call : Query := { args := [] }
  SatisfiesPost entry call (fun outcome => outcome = expectedReturn) ∧
    (¬ Diverges entry call) ∧ Behavior entry call expectedReturn

noncomputable def specs : Specs := ⟨fun _ _ => True, returnsZero⟩

end Spec

end
