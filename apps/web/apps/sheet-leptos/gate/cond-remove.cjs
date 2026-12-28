'use strict';
// SHEET-LEPTOS EFFECT PROBE — Home > Remove conditional format.
// The sweep's "no conditional-format fill to remove" refusal turned into a proof: apply the fill first (a real click), then remove it, and the fill is gone from the engine.
// Setup goes through window.woSetup (the app's own op path), the control is driven by a
// REAL bus click, and the result is read OUT OF THE ENGINE with window.woProbe — the
// status line is never the proof.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Home:cmd-cond-remove', verdict: 'proved', effect: 'cond-format click then remove click — cell A4 background #e2efda is gone from the engine' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.setup(page, 'set A1 1', 'set A2 2', 'set A3 3', 'set A4 10', 'range A1:A4');
  await L.tab(page, 'Home');
  await L.click(page, 'cmd-conditional-formatting');
  const had = await L.cell(page, 'A4');
  L.assert(had.style && had.style.background_color === '#e2efda', `the setup fill landed (${had.style && had.style.background_color})`);
  await L.click(page, 'cmd-cond-remove');
  const gone = await L.cell(page, 'A4');
  L.assert(!gone.style || !gone.style.background_color, `the fill is gone from the engine (${gone.style && gone.style.background_color})`);
};

if (require.main === module) L.solo(__filename, module.exports);
