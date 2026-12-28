'use strict';
// PDF-LEPTOS EFFECT PROBE — Edit > Clear all annotations (the survivor verb).
// One click empties the engine's annotation layer on EVERY page — the pages themselves
// (sizes, text) stay untouched. Read OUT OF THE ENGINE with window.woProbe('doc').
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Annotate:cmd-clear-annotations', verdict: 'proved', effect: 'fixture annotation + a placed one — one click — the engine holds 0 annotations across both pages while the page text stays; the empty-document refusal is honest' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.setup(page, 'place highlight 300 417');
  L.assert((await L.doc(page)).annotations === 2, 'the seed model holds 2 annotations');
  await L.tab(page, 'Edit');
  await L.click(page, 'cmd-clear-annotations');
  const d = await L.doc(page);
  L.assert(d.annotations === 0, `the annotation layer is empty (${d.annotations})`);
  L.assert(d.page_count === 2, 'the pages stay');
  L.assert(d.pages[0].text_chars > 0, 'the page text stays (page content is immutable)');
  // The empty case refuses honestly.
  const refused = await L.click(page, 'cmd-clear-annotations', 3000);
  L.assert((refused || '').includes('the document has no annotations'), `the empty case refuses honestly ("${String(refused).slice(0, 70)}")`);
  L.assert((await L.doc(page)).annotations === 0, 'still empty, nothing faked');
};
