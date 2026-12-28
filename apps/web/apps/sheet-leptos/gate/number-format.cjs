'use strict';
// SHEET-LEPTOS EFFECT PROBE — Home > Currency format.
// The currency click writes the $ format code into the cell style.
// Setup goes through window.woSetup (the app's own op path), the control is driven by a
// REAL bus click, and the result is read OUT OF THE ENGINE with window.woProbe — the
// status line is never the proof.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Home:cmd-currency-format', verdict: 'proved', effect: 'A1=5 — one click — cell A1 style.number_format is $#,##0.00 in the engine' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.setup(page, 'set A1 5');
  await L.tab(page, 'Home');
  await L.click(page, 'cmd-currency-format');
  const c = await L.cell(page, 'A1');
  L.assert(c.style && c.style.number_format === '$#,##0.00', `the format code is in the engine (${c.style && c.style.number_format})`);
};

if (require.main === module) L.solo(__filename, module.exports);
