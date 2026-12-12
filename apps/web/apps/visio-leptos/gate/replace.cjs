'use strict';
// VISIO-LEPTOS EFFECT PROBE — Edit > Replace.
// The bar button carries no value: value-less it relabels the selection's shapes from the
// model's OWN names in the ENGINE (text becomes the serialized name). Read OUT OF THE
// ENGINE with window.woProbe('shape:<id>').
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Edit:cmd-replace', verdict: 'proved', effect: 'Rectangle.1 with label "Rectangle" — one click — the ENGINE label becomes the model name "Rectangle.1"; a second click relabels nothing (labels already carry the names)' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.setup(page, 'insert rectangle');
  let sh = await L.shape(page, '1');
  L.assert(sh.text === 'Rectangle' && sh.name === 'Rectangle.1',
    `the seed label ("${sh.text}") differs from the model name ("${sh.name}")`);
  await L.tab(page, 'Edit');
  await L.click(page, 'cmd-replace');
  sh = await L.shape(page, '1');
  L.assert(sh.text === 'Rectangle.1', `the engine label now carries the model name ("${sh.text}")`);
  L.assert((await L.render(page)).undo_depth === 2, 'the relabel is undoable (insert + replace)');
  await L.click(page, 'cmd-replace');
  sh = await L.shape(page, '1');
  L.assert(sh.text === 'Rectangle.1', 'the second click relabels nothing (already named)');
  L.assert((await L.doc(page)).shapes === 1, 'the document shape count is untouched');
};
