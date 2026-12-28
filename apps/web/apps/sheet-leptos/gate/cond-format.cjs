'use strict';
// SHEET-LEPTOS EFFECT PROBE — Home > Conditional format.
// Above-average cells of the block get the accent fill in the ENGINE (a real style on real cells), below-average cells stay clean.
// Setup goes through window.woSetup (the app's own op path), the control is driven by a
// REAL bus click, and the result is read OUT OF THE ENGINE with window.woProbe — the
// status line is never the proof.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Home:cmd-conditional-formatting', verdict: 'proved', effect: 'block 1,2,3,10 — after one click cell A4 (above the 4-average) carries background #e2efda in the engine, A1 carries none' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.setup(page, 'set A1 1', 'set A2 2', 'set A3 3', 'set A4 10', 'range A1:A4');
  await L.tab(page, 'Home');
  await L.click(page, 'cmd-conditional-formatting');
  const hot = await L.cell(page, 'A4');
  L.assert(hot.style && hot.style.background_color === '#e2efda', `the above-average cell carries the accent fill (${hot.style && hot.style.background_color})`);
  const cold = await L.cell(page, 'A1');
  L.assert(!cold.style || !cold.style.background_color, 'the below-average cell carries no fill');
};

if (require.main === module) L.solo(__filename, module.exports);
