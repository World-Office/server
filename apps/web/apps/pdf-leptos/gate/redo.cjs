'use strict';
// PDF-LEPTOS EFFECT PROBE — Edit > Redo.
// One click re-applies exactly the undone placement — the annotation is back with the
// same geometry. Setup through window.woSetup, the control driven by a REAL bus click,
// the result read OUT OF THE ENGINE with window.woProbe('doc' / 'annot').
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Edit:cmd-redo', verdict: 'proved', effect: 'place then undo — one redo click — the Highlight is back in the engine with the same rect and redo is exhausted; the nothing-to-redo refusal is honest' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.setup(page, 'place highlight 300 417');
  await L.tab(page, 'Edit');
  await L.click(page, 'cmd-undo');
  L.assert((await L.doc(page)).annotations === 1, 'the undo landed (1 annot)');
  await L.click(page, 'cmd-redo');
  const d = await L.doc(page);
  L.assert(d.annotations === 2, `the placement is back (${d.annotations} annots)`);
  const a = await L.annot(page, 1, 1);
  L.assert(a.subtype === 'Highlight', `the SAME annotation returned (${a.subtype})`);
  L.assert(JSON.stringify(a.rect) === JSON.stringify([300, 387, 412.5, 417]), 'with the same geometry');
  L.assert((await L.render(page)).redo_depth === 0, 'redo is exhausted');
  // Drained again, the next redo refuses honestly.
  const refused = await L.click(page, 'cmd-redo', 3000);
  L.assert((refused || '').includes('nothing to redo'), `the drained redo refuses ("${String(refused).slice(0, 60)}")`);
};
