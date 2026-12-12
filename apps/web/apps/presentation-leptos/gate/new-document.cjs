'use strict';
// PRESENTATION-LEPTOS EFFECT PROBE — File > New.
// No docserver on the static gate — the click must still produce the REAL local effect: a
// fresh BLANK one-slide deck in the engine, honestly reported as a local fallback.
// Setup goes through window.woSetup (the app's own paths), the control is driven by a REAL
// bus click, and the result is read OUT OF THE ENGINE with window.woProbe — the status
// line is never the proof.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'File:cmd-new', verdict: 'proved', effect: '3-slide deck + a shape — one click — the engine holds a fresh blank one-slide deck (0 shapes), honestly reported as a LOCAL unsaved blank' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.setup(page, 'fixture', 'insert textbox');
  const before = await L.deck(page);
  L.assert(before.slide_count === 3 && before.slides[0].shapes === 3,
    `the setup deck is non-blank (${before.slide_count} slides, ${before.slides[0].shapes} shapes on slide 1)`);
  await L.tab(page, 'File');
  const st = await L.click(page, 'cmd-new', 15000);
  const d = await L.deck(page);
  L.assert(d.slide_count === 1, `the engine holds a fresh blank deck (${d.slide_count} slide(s))`);
  L.assert(d.slides[0].shapes === 0, `the fresh deck has no shapes (${d.slides[0].shapes})`);
  L.assert(/blank local presentation/.test(st || ''), `the status names the real local fallback (${String(st).slice(0, 70)})`);
  const r = await L.render(page);
  L.assert(r.undo_depth === 0, `history restarts with the new deck (undo depth ${r.undo_depth})`);
};

if (require.main === module) L.solo(__filename, module.exports);
