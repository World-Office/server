'use strict';
// PRESENTATION-LEPTOS EFFECT PROBE — Home > Select all.
// The sweep's state-empty answer ("slide has no shapes to select") turned into a proof:
// woSetup loads the real deck, one click, the engine's selection holds the slide's shapes.
// Setup goes through window.woSetup, the control is driven by a REAL bus click, and the
// result is read OUT OF THE ENGINE with window.woProbe — the status line is never the proof.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Home:cmd-select-all', verdict: 'proved', effect: 'slide 1 (2 shapes) — one click — the engine selection holds both ids with their full records' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.setup(page, 'fixture');
  await L.tab(page, 'Home');
  L.assert((await L.selection(page)).count === 0, 'nothing is selected before the click');
  await L.click(page, 'cmd-select-all');
  const sel = await L.selection(page);
  L.assert(sel.count === 2, `the engine selection holds 2 shapes (${sel.count})`);
  L.assert(JSON.stringify(sel.ids.slice().sort()) === JSON.stringify(['2', '3']), `the ids are the slide's own (${JSON.stringify(sel.ids)})`);
  L.assert(sel.shapes.every((s) => s.kind === 'textbox'), 'the records carry the shapes');
};

if (require.main === module) L.solo(__filename, module.exports);
