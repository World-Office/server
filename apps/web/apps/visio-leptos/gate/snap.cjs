'use strict';
// VISIO-LEPTOS EFFECT PROBE — View > Snap to Grid (checkbox).
// The toggle flips the engine's snap flag AND changes what the NEXT nudge really does:
// with snap on, a shape off the 0.25 in grid lands back on it. Read OUT OF THE ENGINE
// with window.woProbe('layout' / 'shape:<id>').
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'View:cmd-snap', verdict: 'proved', effect: 'a shape nudged OFF the grid (x 4.56) — snap on — the next nudge lands the shape EXACTLY on the 0.25 in grid (x 5.0), where snap-off would leave 5.06' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  L.assert((await L.layout(page)).snap === false, 'snap starts off');
  await L.setup(page, 'insert rectangle', 'move dx=0.31 dy=0');
  let sh = await L.shape(page, '1');
  L.assert(sh.x_in === 4.56, `the seed nudge leaves the shape OFF the grid (x ${sh.x_in})`);
  await L.tab(page, 'View');
  await L.click(page, 'cmd-snap-to-grid');
  L.assert((await L.layout(page)).snap === true, 'the engine snap flag is on');
  await L.tab(page, 'Home');
  await L.click(page, 'cmd-move'); // a real nudge with snap active
  sh = await L.shape(page, '1');
  L.assert(sh.x_in === 5.0, `the nudge landed ON the grid (x ${sh.x_in}, not 5.06)`);
  L.assert((sh.x_in * 4) % 1 === 0, `${sh.x_in} is a multiple of 0.25 in`);
};
