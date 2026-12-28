'use strict';
// PDF-LEPTOS EFFECT PROBE — Home > Previous page (the spec placement).
// One click steps back to page 1 in the engine; the first-page edge refuses honestly.
// Setup through window.woSetup, the control driven by a REAL bus click, the result read
// OUT OF THE ENGINE with window.woProbe('layout').
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'View:cmd-prev-page', verdict: 'proved', effect: 'page 2 current (setup) — one click — the engine current page is 1 again; at the first page the refusal is honest' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.setup(page, 'page 2');
  L.assert((await L.layout(page)).current_page === 1, 'the setup put us on page 2');
  await L.tab(page, 'Home');
  await L.click(page, 'cmd-prev-page');
  const l = await L.layout(page);
  L.assert(l.current_page === 0, `the engine current page is 1 again (${l.current_page})`);
  const refused = await L.click(page, 'cmd-prev-page', 3000);
  L.assert((refused || '').includes('already the first'), `the edge refuses honestly ("${String(refused).slice(0, 60)}")`);
  L.assert((await L.layout(page)).current_page === 0, 'still page 1');
};
