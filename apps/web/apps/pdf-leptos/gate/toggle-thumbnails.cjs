'use strict';
// PDF-LEPTOS EFFECT PROBE — View > Toggle Thumbnails.
// One click shows the thumbnail rail (the engine flag AND the real .thumb canvases in the
// DOM), the second hides it. Read OUT OF THE ENGINE with window.woProbe('layout') + the DOM.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'View:cmd-toggle-thumbnails', verdict: 'proved', effect: 'one click — the layout flag flips on AND 2 real thumbnail canvases mount in the DOM (one per page); the second click removes both' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.tab(page, 'View');
  L.assert((await L.layout(page)).thumbs === false, 'thumbnails start off');
  L.assert((await page.locator('.thumbs .thumb').count()) === 0, 'no thumbnails in the DOM');
  await L.click(page, 'cmd-toggle-thumbnails');
  L.assert((await L.layout(page)).thumbs === true, 'the engine flag is on');
  L.assert((await page.locator('.thumbs .thumb').count()) === 2, 'one thumbnail per page in the DOM');
  await L.click(page, 'cmd-toggle-thumbnails');
  L.assert((await L.layout(page)).thumbs === false, 'off again');
  L.assert((await page.locator('.thumbs .thumb').count()) === 0, 'the thumbnails are gone');
};
