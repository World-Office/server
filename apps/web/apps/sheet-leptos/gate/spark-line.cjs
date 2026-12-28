'use strict';
// SHEET-LEPTOS EFFECT PROBE — Edit > Line sparkline.
// The sparkline is model state (kind, host cell, source block) AND the grid really paints more ink.
// Setup goes through window.woSetup (the app's own op path), the control is driven by a
// REAL bus click, and the result is read OUT OF THE ENGINE with window.woProbe — the
// status line is never the proof.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Insert:cmd-line-sparkline', verdict: 'proved', effect: 'A1:A3 = 1,2,3 — one click — the engine holds a Line sparkline at A1 over A1:A3 and the canvas paints more ink' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.setup(page, 'set A1 1', 'set A2 2', 'set A3 3');
  await L.tab(page, 'Insert');
  const inkBefore = await L.ink(page);
  await L.click(page, 'cmd-line-sparkline');
  const r = await L.probe(page, 'render');
  const s = (r.sparks || [])[0];
  L.assert(!!s, 'the engine holds a sparkline');
  L.assert(s.kind === 'Line' && s.at === 'A1' && s.src === 'A1:A3', `Line at A1 over A1:A3 (${JSON.stringify(s)})`);
  let inkAfter = inkBefore;
  for (let i = 0; i < 20 && inkAfter <= inkBefore; i++) { await page.waitForTimeout(150); inkAfter = await L.ink(page); }
  L.assert(inkAfter > inkBefore, `the grid really paints it (ink ${inkBefore} -> ${inkAfter})`);
};

if (require.main === module) L.solo(__filename, module.exports);
