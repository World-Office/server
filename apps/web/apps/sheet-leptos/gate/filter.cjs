'use strict';
// SHEET-LEPTOS EFFECT PROBE — Data > Filter.
// The autofilter installs over the used block in the ENGINE and toggles off again — read from the sheet model, not the status.
// Setup goes through window.woSetup (the app's own op path), the control is driven by a
// REAL bus click, and the result is read OUT OF THE ENGINE with window.woProbe — the
// status line is never the proof.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Data:cmd-filter', verdict: 'proved', effect: 'header + 2 data rows — one click puts autofilter range A1:B3 in the engine, a second click removes it' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.setup(page, 'set A1 Item', 'set B1 Qty', 'set A2 pads', 'set B2 1', 'set A3 pens', 'set B3 2');
  await L.tab(page, 'Data');
  await L.click(page, 'cmd-filter');
  const on = await L.probe(page, 'sheet');
  L.assert(on.autofilter && on.autofilter.range === 'A1:B3', `autofilter range in the engine (${on.autofilter && on.autofilter.range})`);
  await L.click(page, 'cmd-filter');
  const off = await L.probe(page, 'sheet');
  L.assert(!off.autofilter, 'the second click removed the autofilter from the engine');
};

if (require.main === module) L.solo(__filename, module.exports);
