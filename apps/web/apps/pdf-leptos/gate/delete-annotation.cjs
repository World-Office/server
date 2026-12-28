'use strict';
// PDF-LEPTOS EFFECT PROBE — Edit > Delete selected annotation (the survivor verb).
// One click removes the SELECTED annotation from the engine's model (page content is
// immutable by design — the raw bytes never change). Setup through window.woSetup (the
// place path selects the placed annotation, exactly like a click would), the control
// driven by a REAL bus click, the result read OUT OF THE ENGINE with window.woProbe.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Annotate:cmd-delete-annotation', verdict: 'proved', effect: 'a placed Highlight selected — one click — the engine holds the fixture annotation only again; the nothing-selected AND stale-pointer refusals are honest (the selection pointer itself stays put — measured)' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.tab(page, 'Edit');
  const refused = await L.click(page, 'cmd-delete-annotation', 3000);
  L.assert((refused || '').includes('select an annotation first'), `the empty selection refuses honestly ("${String(refused).slice(0, 70)}")`);
  L.assert((await L.doc(page)).annotations === 1, 'the refused delete left the model untouched');
  await L.setup(page, 'place highlight 300 417');
  L.assert((await L.doc(page)).annotations === 2, 'the placed annotation is in the model');
  const sel = await L.selection(page);
  L.assert(sel.page === 0 && sel.index === 1, 'the placement selected it (like a click)');
  await L.click(page, 'cmd-delete-annotation');
  const d = await L.doc(page);
  L.assert(d.annotations === 1, `the placed annotation is gone (${d.annotations} left)`);
  L.assert((await L.annot(page, 1, 0)).subtype === 'Text', 'the SURVIVOR is the fixture Text annotation');
  L.assert((await L.annot(page, 1, 1)).missing === true, 'index 1 no longer exists');
  // Measured: the selection POINTER stays where it was (no re-clear on delete) — and the
  // app is honest about it: a second delete refuses, the annotation is gone.
  const after = await L.selection(page);
  L.assert(after.page === 0 && after.index === 1, `the selection pointer stays at (0,1) (${after.page},${after.index})`);
  const refused2 = await L.click(page, 'cmd-delete-annotation', 3000);
  L.assert((refused2 || '').includes('the selected annotation is gone'), `the stale pointer refuses honestly ("${String(refused2).slice(0, 70)}")`);
  L.assert((await L.doc(page)).annotations === 1, 'still exactly the fixture annotation');
};
