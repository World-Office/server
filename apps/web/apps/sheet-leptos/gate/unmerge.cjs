'use strict';
// SHEET-LEPTOS EFFECT PROBE — Home > Unmerge cells.
// The sweep's "range is not merged" refusal turned into a proof: merge first (a real click), then unmerge, and the engine drops the range.
// Setup goes through window.woSetup (the app's own op path), the control is driven by a
// REAL bus click, and the result is read OUT OF THE ENGINE with window.woProbe — the
// status line is never the proof.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Home:cmd-unmerge', verdict: 'proved', effect: 'merge click then unmerge click over A1:B2 — the engine holds merges [] again' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.setup(page, 'set A1 top-left', 'range A1:B2');
  await L.tab(page, 'Home');
  await L.click(page, 'cmd-merge-cells');
  const merged = await L.probe(page, 'sheet');
  L.assert(merged.merges.includes('A1:B2'), `the setup merge landed (${JSON.stringify(merged.merges)})`);
  await L.click(page, 'cmd-unmerge');
  const after = await L.probe(page, 'sheet');
  L.assert(after.merges.length === 0, `unmerge removed the range from the engine (${JSON.stringify(after.merges)})`);
};

if (require.main === module) L.solo(__filename, module.exports);
