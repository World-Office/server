'use strict';
// VISIO-LEPTOS EFFECT PROBE — View > Toggle Minimap.
// One click shows the REAL minimap (the engine flag AND the canvas in the DOM), the second
// hides it again. Read OUT OF THE ENGINE with window.woProbe('layout').
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'View:cmd-minimap', verdict: 'proved', effect: 'one click — the layout flag flips to shown AND the .minimap canvas mounts in the DOM; the second click removes both' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.tab(page, 'View');
  L.assert((await L.layout(page)).minimap === false, 'the minimap starts hidden');
  L.assert((await page.locator('.minimap canvas').count()) === 0, 'no minimap canvas in the DOM');
  await L.click(page, 'cmd-toggle-minimap');
  L.assert((await L.layout(page)).minimap === true, 'the engine flag is shown');
  L.assert((await page.locator('.minimap canvas').count()) === 1, 'the minimap canvas is in the DOM');
  await L.click(page, 'cmd-toggle-minimap');
  L.assert((await L.layout(page)).minimap === false, 'hidden again');
  L.assert((await page.locator('.minimap canvas').count()) === 0, 'the canvas is gone from the DOM');
};
