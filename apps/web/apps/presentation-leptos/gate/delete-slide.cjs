'use strict';
// PRESENTATION-LEPTOS EFFECT PROBE — Home > Delete Slide.
// The CURRENT slide is the one that goes; the neighbours close the gap. Also proves the
// honest refusal when only one slide is left (an engine rule, not a status string).
// Setup goes through window.woSetup, the control is driven by a REAL bus click, and the
// result is read OUT OF THE ENGINE with window.woProbe — the status line is never the proof.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Home:cmd-delete-slide', verdict: 'proved', effect: 'slide 2 of 3 deleted — the engine holds 2 slides and the old slide 3 (text box + chart) is now slide 2; the last slide refuses to be deleted' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.setup(page, 'fixture', 'slide 2');
  await L.tab(page, 'Home');
  await L.click(page, 'cmd-delete-slide');
  let d = await L.deck(page);
  L.assert(d.slide_count === 2, `the engine holds 2 slides (${d.slide_count})`);
  L.assert(d.slides[1].shapes === 2, `the old slide 3 closed the gap at index 1 (${d.slides[1].shapes} shapes)`);
  L.assert(d.current === 0, `the view moved back to slide 1 (${d.current})`);

  // The honest refusal: a deck keeps at least one slide — twice more and the engine says no.
  await L.click(page, 'cmd-delete-slide');
  await L.click(page, 'cmd-delete-slide', 3000);
  d = await L.deck(page);
  L.assert(d.slide_count === 1, `the last slide survives (${d.slide_count} slide(s))`);
  const st = await L.status(page);
  L.assert(/cannot be deleted|at least one slide/.test(st || ''), `the refusal names the rule (${String(st).slice(0, 70)})`);
};

if (require.main === module) L.solo(__filename, module.exports);
