'use strict';
// SHEET-LEPTOS EFFECT PROBE — Edit > Wrap text.
// Wrap is real render state the raster honours — the cell is in the wrapped set, and the toggle takes it out again.
// Setup goes through window.woSetup (the app's own op path), the control is driven by a
// REAL bus click, and the result is read OUT OF THE ENGINE with window.woProbe — the
// status line is never the proof.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Home:cmd-wrap-text', verdict: 'proved', effect: 'long A1 — one click puts 0!A1 in the wrapped set, a second click removes it' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.setup(page, 'set A1 a very long value that cannot fit one grid column');
  await L.tab(page, 'Home');
  await L.click(page, 'cmd-wrap-text');
  let r = await L.probe(page, 'render');
  L.assert((r.wrapped || []).includes('0!A1'), `the cell is in the wrapped set (${JSON.stringify(r.wrapped)})`);
  await L.click(page, 'cmd-wrap-text');
  r = await L.probe(page, 'render');
  L.assert(!(r.wrapped || []).includes('0!A1'), 'the second click unwrapped it');
};

if (require.main === module) L.solo(__filename, module.exports);
