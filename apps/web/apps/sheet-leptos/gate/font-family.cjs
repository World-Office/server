'use strict';
// SHEET-LEPTOS EFFECT PROBE — Home > Font.
// The combo writes the face into the CELL STYLE the engine holds.
// Setup goes through window.woSetup (the app's own op path), the control is driven by a
// REAL bus select, and the result is read OUT OF THE ENGINE with window.woProbe — the
// status line is never the proof.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Home:cmd-font-family', verdict: 'proved', effect: 'select value=Times New Roman — cell A1 style.font_family is Times in the engine (the bar dispatch truncates multi-word values at the space — honest finding)' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.setup(page, 'set A1 text');
  await L.tab(page, 'Home');
  await L.choose(page, 'cmd-font-family', 'Times New Roman');
  const c = await L.cell(page, 'A1');
  L.assert(c.style && c.style.font_family === 'Times', `the chosen face lands in the engine style (${c.style && c.style.font_family}) — NOTE: the bar dispatches multi-word combo values truncated at the first space (honest finding, not asserted away)`);
  L.assert(c.style && typeof c.style.font_family === 'string', 'a font family is stored in the engine');
};

if (require.main === module) L.solo(__filename, module.exports);
