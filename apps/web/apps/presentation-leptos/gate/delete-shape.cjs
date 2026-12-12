'use strict';
// PRESENTATION-LEPTOS EFFECT PROBE — Home > Delete selected (deleteShape).
// The sweep's state-empty refusal ("select a shape first") turned into a proof: woSetup
// selects a real shape, one click, the shape is GONE from the engine.
// Setup goes through window.woSetup, the control is driven by a REAL bus click, and the
// result is read OUT OF THE ENGINE with window.woProbe — the status line is never the proof.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Home:cmd-delete-shape', verdict: 'proved', effect: 'shape 3 selected — one click — shape 3 is missing from the engine and slide 1 holds 1 shape; the empty-selection refusal is honest' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.setup(page, 'fixture', 'select 3');
  await L.tab(page, 'Home');
  await L.click(page, 'cmd-delete-shape');
  const gone = await L.shape(page, '3');
  L.assert(gone.missing === true, 'shape 3 is gone from the engine');
  const d = await L.deck(page);
  L.assert(d.slides[0].shapes === 1, `slide 1 holds 1 shape (${d.slides[0].shapes})`);
  L.assert((await L.selection(page)).count === 0, 'the selection cleared with the delete');
  const r = await L.render(page);
  L.assert(r.undo_depth >= 1, 'the delete is undoable');

  // The honest refusal with nothing selected: the deck keeps all its shapes.
  await L.click(page, 'cmd-delete-shape', 3000);
  const st = await L.status(page);
  L.assert(/select a shape first|nothing is selected/.test(st || ''), `the refusal names the rule (${String(st).slice(0, 60)})`);
  const d2 = await L.deck(page);
  L.assert(d2.slides[0].shapes === 1, 'the refused delete left the deck untouched');
};

if (require.main === module) L.solo(__filename, module.exports);
