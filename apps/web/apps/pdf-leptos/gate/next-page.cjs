'use strict';
// PDF-LEPTOS EFFECT PROBE — Home > Next page (the spec placement).
// One click makes page 2 the current page in the engine (the page every command targets).
// Setup through window.woSetup, the control driven by a REAL bus click, the result read
// OUT OF THE ENGINE with window.woProbe('layout' / 'doc').
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'View:cmd-next-page', verdict: 'proved', effect: 'a 2-page document on page 1 — one click — the engine current page is 2 (0-based 1); at the last page the refusal is honest' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.tab(page, 'Home');
  L.assert((await L.layout(page)).current_page === 0, 'boot lands on page 1');
  await L.click(page, 'cmd-next-page');
  let l = await L.layout(page);
  L.assert(l.current_page === 1, `the engine current page is 2 (${l.current_page})`);
  // The edge is honest: another click refuses and the current page stays.
  const refused = await L.click(page, 'cmd-next-page', 3000);
  L.assert((refused || '').includes('already the last'), `the edge refuses honestly ("${String(refused).slice(0, 60)}")`);
  l = await L.layout(page);
  L.assert(l.current_page === 1, 'still page 2');
};
