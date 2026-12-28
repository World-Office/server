'use strict';
// VISIO-LEPTOS EFFECT PROBE — View > Interface Theme.
// One click flips the engine's dark flag AND the body's dark-canvas class (the canvases
// really render inverted). Read OUT OF THE ENGINE with window.woProbe('layout') + the DOM.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'View:cmd-theme', verdict: 'proved', effect: 'one click — the layout dark flag flips true AND the body carries the dark-canvas class (the canvases invert); the second click removes both' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.tab(page, 'View');
  L.assert((await L.layout(page)).dark === false, 'the theme starts light');
  const hasClass = () => page.evaluate(() => document.body.classList.contains('dark-canvas'));
  L.assert((await hasClass()) === false, 'no dark-canvas class on the body');
  await L.click(page, 'cmd-interface-theme');
  L.assert((await L.layout(page)).dark === true, 'the engine dark flag is true');
  L.assert((await hasClass()) === true, 'the body carries dark-canvas');
  await L.click(page, 'cmd-interface-theme');
  L.assert((await L.layout(page)).dark === false, 'light again');
  L.assert((await hasClass()) === false, 'the class is gone');
};
