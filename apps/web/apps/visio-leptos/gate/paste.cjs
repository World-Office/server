'use strict';
// VISIO-LEPTOS EFFECT PROBE — Edit > Paste.
// One click re-inserts the clipboard's shapes with FRESH ids, "(copy)" names and Word's
// down-right offset — and repeated pastes walk further. Read OUT OF THE ENGINE with
// window.woProbe('doc' / 'shape:<id>' / 'render').
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Edit:cmd-paste', verdict: 'proved', effect: 'copy of Rectangle.1 — two paste clicks — the engine holds fresh-id copies at +0.25 in then +0.5 in down-right, each paste selected, the offset walk advancing' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.setup(page, 'insert rectangle');
  await L.tab(page, 'Edit');
  await L.click(page, 'cmd-copy'); // the anchor capture (copy itself is probed in copy.cjs)
  L.assert((await L.render(page)).clipboard.shapes === 1, 'the clipboard holds the capture');
  const src = await L.shape(page, '1');
  await L.click(page, 'cmd-paste');
  let d = await L.doc(page);
  L.assert(d.shapes === 2, `the first paste re-inserted (${d.shapes} shapes)`);
  let p1 = await L.shape(page, '2');
  L.assert(p1.name === 'Rectangle.1 (copy)', `the copy name ("${p1.name}")`);
  L.assert(p1.x_in === src.x_in + 0.25 && p1.y_in === src.y_in + 0.25,
    `paste #1 walks +0.25 in down-right (${p1.x_in}, ${p1.y_in})`);
  L.assert((await L.selection(page)).ids[0] === '2', 'the pasted copy is selected');
  await L.click(page, 'cmd-paste');
  d = await L.doc(page);
  L.assert(d.shapes === 3, `the second paste adds another (${d.shapes} shapes)`);
  const p2 = await L.shape(page, '3');
  L.assert(p2.x_in === src.x_in + 0.5 && p2.y_in === src.y_in + 0.5,
    `paste #2 walks +0.5 in (${p2.x_in}, ${p2.y_in})`);
  L.assert((await L.render(page)).clipboard.pastes === 2, 'the offset walk advanced to 2');
};
