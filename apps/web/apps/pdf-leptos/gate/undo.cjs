'use strict';
// PDF-LEPTOS EFFECT PROBE — Edit > Undo.
// One click restores the engine's PREVIOUS annotation matrix — the placed annotation is
// really gone again (page content is immutable, so the restore is exact). Read OUT OF THE
// ENGINE with window.woProbe('doc' / 'render').
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Edit:cmd-undo', verdict: 'proved', effect: 'a Highlight placed over the fixture annot — one undo click — the engine holds the fixture annotation only, history moved to redo (depth 1); the nothing-to-undo refusal is honest' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.tab(page, 'Edit');
  const refused = await L.click(page, 'cmd-undo', 3000);
  L.assert((refused || '').includes('nothing to undo'), `the empty history refuses honestly ("${String(refused).slice(0, 60)}")`);
  await L.setup(page, 'place highlight 300 417');
  L.assert((await L.doc(page)).annotations === 2, 'the seed placement is in the model');
  await L.click(page, 'cmd-undo');
  const d = await L.doc(page);
  L.assert(d.annotations === 1, `the placement is undone (${d.annotations} annot)`);
  L.assert((await L.annot(page, 1, 0)).subtype === 'Text', 'the fixture annotation is back exactly');
  const r = await L.render(page);
  L.assert(r.undo_depth === 0, `undo exhausted (${r.undo_depth})`);
  L.assert(r.redo_depth === 1, `the undone state waits in redo (${r.redo_depth})`);
};
