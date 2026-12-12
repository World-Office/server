'use strict';
// effects.cjs — THE presentation-leptos effect cohort: one probe per command-bar control
// (33), each of which (1) sets the state the control needs through window.woSetup, (2)
// drives the control through the REAL bus (a click / a selectOption), and (3) reads the
// RESULT out of the engine with window.woProbe — never out of the status string alone.
//
// The 20 flagship controls live in their own gate/<name>.cjs files (standalone-runnable);
// the remaining 13 are defined here. The full run writes gate/effect-results.json — sorted
// keys, static strings, no timestamps — the file the multi-editor-truth ledger consumes. A
// control whose effect cannot be proved in this browser-level gate is asserted as its
// HONEST refusal and recorded with verdict "gap".
//
//   usage:  node gate/effects.cjs <served-url> [Home:cmd-add-slide ...]  (filter = skip the results write)

const path = require('node:path');
const L = require('./effect-lib.cjs');

// ── the standalone controls ──────────────────────────────────────────────────────────────
const FILES = [
  'new-document.cjs', 'export-pptx.cjs',
  'add-slide.cjs', 'duplicate-slide.cjs', 'delete-slide.cjs', 'move-slide-up.cjs',
  'first-slide.cjs', 'prev-slide.cjs', 'next-slide.cjs', 'last-slide.cjs',
  'move-shape.cjs', 'delete-shape.cjs', 'select-all.cjs', 'clear-selection.cjs',
  'undo.cjs', 'redo.cjs',
  'insert-textbox.cjs', 'insert-shape.cjs', 'insert-connector.cjs', 'insert-chart.cjs',
];

// ── the inline controls ──────────────────────────────────────────────────────────────────

// The honest gaps: the app refuses truthfully (no docserver on the static gate), the engine
// is untouched, and the refusal names the real boundary.
const docserverGap = (key, id, refusal, effect) => ({
  meta: { key, verdict: 'gap', effect },
  probe: async (page) => {
    await L.reset(page);
    await L.setup(page, 'fixture');
    await L.tab(page, 'File');
    const d = await L.deck(page);
    L.assert(d.slide_count === 3, `the setup deck is live (${d.slide_count} slides)`);
    const st = await L.click(page, id, 15000);
    L.assert((st || '').startsWith(refusal), `the honest refusal names the docserver boundary (${String(st).slice(0, 80)})`);
    const after = await L.deck(page);
    L.assert(after.slide_count === 3 && after.slides[0].shapes === 2,
      'the engine is untouched by the refused command');
  },
});

// A Design-tab click whose effect is the CURRENT slide's background record.
const background = (key, id, type, color, effect) => ({
  meta: { key, verdict: 'proved', effect },
  probe: async (page) => {
    await L.reset(page);
    await L.tab(page, 'Design');
    L.assert((await L.slide(page)).background === null, 'the slide starts with no background record');
    await L.click(page, id);
    const bg = (await L.slide(page)).background;
    L.assert(bg && bg.type === type, `the engine holds the ${type} background (${bg && bg.type})`);
    L.assert(bg.color === color, `with the expected color (${bg.color})`);
  },
});

// A View-tab zoom step whose effect is the layout truth (zoom + the canvas pixel size).
const zoomStep = (key, id, want, canvasW, effect) => ({
  meta: { key, verdict: 'proved', effect },
  probe: async (page) => {
    await L.reset(page);
    await L.tab(page, 'View');
    const before = await L.layout(page);
    L.assert(before.zoom === 100, `the layout starts at zoom 100 (${before.zoom})`);
    await L.click(page, id);
    const after = await L.layout(page);
    L.assert(after.zoom === want, `zoom ${want} in the layout (${after.zoom})`);
    L.assert(after.canvas_px[0] === canvasW, `the canvas really is ${canvasW} px wide (${after.canvas_px[0]})`);
  },
});

const CONTROLS = [
  // ── File: the two docserver round-trips are honest gaps on the static gate ──
  docserverGap('File:cmd-save', 'cmd-save', 'saveDocument —',
    'GAP: save needs the docserver (no docserver on the static gate) — the probe asserts the honest refusal and an untouched 3-slide deck'),
  docserverGap('File:cmd-export-html', 'cmd-export-html', 'exportHtml —',
    'GAP: html export needs the docserver conversion service (no docserver on the static gate) — the probe asserts the honest refusal and an untouched 3-slide deck'),

  // ── Design: background records, slide size, transition ──
  background('Design:cmd-bg-solid', 'cmd-bg-solid', 'Solid', '#ffffff',
    'one click — the engine holds the slide background {type Solid, color #ffffff}'),
  background('Design:cmd-bg-gradient', 'cmd-bg-gradient', 'Gradient', '#e0e8ff',
    'one click — the engine holds the slide background {type Gradient, color #e0e8ff}'),
  {
    meta: { key: 'Design:cmd-bg-none', verdict: 'proved', effect: 'background solid via a click, then bg-none — the slide background record is GONE from the engine again' },
    probe: async (page) => {
      await L.reset(page);
      await L.tab(page, 'Design');
      await L.click(page, 'cmd-bg-solid'); // deterministic anchor: a real background exists
      L.assert((await L.slide(page)).background !== null, 'the anchor background landed');
      await L.click(page, 'cmd-bg-none');
      L.assert((await L.slide(page)).background === null, 'the background record is gone from the engine (paints white)');
    },
  },
  {
    meta: { key: 'Design:cmd-size-standard', verdict: 'proved', effect: 'widescreen deck — one click — the engine slide size is 4:3 (10×7.5 in, cx 9144000) and the canvas follows' },
    probe: async (page) => {
      await L.reset(page);
      await L.tab(page, 'Design');
      const before = await L.deck(page);
      L.assert(before.slide_size.cx_emu === 12192000, `the deck starts widescreen (${before.slide_size.cx_emu})`);
      await L.click(page, 'cmd-size-standard');
      const d = await L.deck(page);
      L.assert(d.slide_size.cx_emu === 9144000 && d.slide_size.cy_emu === 6858000,
        `the engine holds the 4:3 size (${d.slide_size.cx_emu}x${d.slide_size.cy_emu} EMU)`);
      L.assert(d.slide_size.w_in === 10 && d.slide_size.h_in === 7.5, '10×7.5 in exactly');
      const l = await L.layout(page);
      L.assert(l.canvas_px[0] === 960, `the canvas followed (960 px wide, got ${l.canvas_px[0]})`);
    },
  },
  {
    meta: { key: 'Design:cmd-size-widescreen', verdict: 'proved', effect: 'standard 4:3 deck (anchored by a click) — one click — the engine slide size is widescreen (cx 12192000)' },
    probe: async (page) => {
      await L.reset(page);
      await L.tab(page, 'Design');
      await L.click(page, 'cmd-size-standard'); // deterministic anchor: really 4:3 first
      L.assert((await L.deck(page)).slide_size.cx_emu === 9144000, 'the anchor 4:3 size landed');
      await L.click(page, 'cmd-size-widescreen');
      const d = await L.deck(page);
      L.assert(d.slide_size.cx_emu === 12192000 && d.slide_size.cy_emu === 6858000,
        `the engine holds widescreen (${d.slide_size.cx_emu}x${d.slide_size.cy_emu} EMU)`);
    },
  },
  {
    meta: { key: 'Design:cmd-transition-fade', verdict: 'proved', effect: 'one click — the engine holds the slide transition {Fade, 0.7 s, advance Manual}' },
    probe: async (page) => {
      await L.reset(page);
      await L.tab(page, 'Design');
      L.assert((await L.slide(page)).transition === null, 'the slide starts with no transition');
      await L.click(page, 'cmd-transition-fade');
      const t = (await L.slide(page)).transition;
      L.assert(t && t.effect === 'Fade', `the engine holds a Fade transition (${t && t.effect})`);
      L.assert(t.duration === 0.7, `0.7 s duration (${t.duration})`);
      L.assert(t.advance_mode === 'Manual', `advance on click (${t.advance_mode})`);
    },
  },

  // ── View: zoom steps, fit, slide list ──
  {
    meta: { key: 'View:cmd-zoom', verdict: 'proved', effect: 'select value=150 — the layout reports zoom 150 and the slide canvas is exactly 1920 px wide' },
    probe: async (page) => {
      await L.reset(page);
      await L.tab(page, 'View');
      await L.choose(page, 'cmd-zoom', '150');
      const l = await L.layout(page);
      L.assert(l.zoom === 150, `zoom 150 in the layout (${l.zoom})`);
      L.assert(l.canvas_px[0] === 1920, `the canvas is 1920 px wide (${l.canvas_px[0]})`);
      L.assert((await L.ink(page)) >= 0, 'a canvas exists to paint on');
    },
  },
  zoomStep('View:cmd-zoom-in', 'cmd-zoom-in', 125, 1600,
    'one click from 100 — the layout reports zoom 125 and the canvas is exactly 1600 px wide'),
  zoomStep('View:cmd-zoom-out', 'cmd-zoom-out', 75, 960,
    'one click from 100 — the layout reports zoom 75 and the canvas is exactly 960 px wide'),
  {
    meta: { key: 'View:cmd-fit-slide', verdict: 'proved', effect: 'one click — the layout zoom equals the viewport-fit math the command implements (min of width/height fits, rounded)' },
    probe: async (page) => {
      await L.reset(page);
      await L.tab(page, 'View');
      await L.click(page, 'cmd-zoom-in', 3000).catch(() => {}); // move off the default first
      const [vw, vh] = await page.evaluate(() => [window.innerWidth, window.innerHeight]);
      const l0 = await L.layout(page);
      const fit = Math.round(Math.min((vw * 0.9) / (l0.slide_in[0] * 96), (vh * 0.9) / (l0.slide_in[1] * 96)) * 100);
      await L.click(page, 'cmd-fit-slide');
      const l = await L.layout(page);
      L.assert(l.zoom === fit, `the engine zoom is the viewport fit (${l.zoom} vs computed ${fit})`);
      L.assert(l.canvas_px[0] > 0 && l.canvas_px[0] <= Math.ceil(vw), `the canvas fits the window (${l.canvas_px[0]} px ≤ ${Math.ceil(vw)})`);
    },
  },
  {
    meta: { key: 'View:cmd-slide-list', verdict: 'proved', effect: 'one click hides the slide list (engine slide_list false, 0 thumbnails in the DOM), the second brings it back' },
    probe: async (page) => {
      await L.reset(page);
      await L.setup(page, 'fixture');
      await L.tab(page, 'View');
      L.assert((await L.layout(page)).slide_list === true, 'the slide list starts shown');
      L.assert((await L.rows(page)) === 3, '3 thumbnails in the DOM');
      await L.click(page, 'cmd-slide-list');
      L.assert((await L.layout(page)).slide_list === false, 'slide_list is false in the engine');
      L.assert((await L.rows(page)) === 0, 'the thumbnails are gone from the DOM');
      await L.click(page, 'cmd-slide-list');
      L.assert((await L.layout(page)).slide_list === true, 'slide_list is true again');
      L.assert((await L.rows(page)) === 3, 'the thumbnails are back');
    },
  },
];

for (const f of FILES) CONTROLS.push(require(path.join(__dirname, f)));

// ── the cohort runner ────────────────────────────────────────────────────────────────────

(async () => {
  const base = process.argv[2];
  const filter = process.argv.slice(3);
  if (!base) { console.error('usage: node effects.cjs <served-url> [key...]'); process.exit(2); }
  const { chromium } = require('playwright');
  const browser = await chromium.launch({ args: ['--no-sandbox', '--disable-dev-shm-usage'] });
  const context = await browser.newContext({ viewport: { width: 1600, height: 1000 } });
  const page = await context.newPage();
  const errors = [];
  page.on('pageerror', (e) => errors.push(String(e).split('\n')[0]));

  const want = filter.length ? new Set(filter) : null;
  const controls = want ? CONTROLS.filter((c) => want.has(c.meta.key)) : CONTROLS;
  if (want) for (const k of want) {
    if (!CONTROLS.some((c) => c.meta.key === k)) { console.error(`unknown control key ${k}`); process.exit(2); }
  }

  let broken = 0;
  await L.open(page, base);
  for (const c of controls) {
    const good = await L.runControl(page, c, base);
    if (!good) broken++;
  }
  if (errors.length) {
    console.error(`FAIL cohort — page errors: ${errors.join(' | ')}`);
    broken++;
  }
  await browser.close();

  if (!want) {
    L.writeResults(
      'presentation-leptos EFFECT results — one probe per command-bar control (33). Each probe ' +
      'sets the state the control needs through window.woSetup (the app\'s own op paths), drives ' +
      'the control through the REAL bus (a click / selectOption), and reads the RESULT out of the ' +
      'engine with window.woProbe (deck / slide / selection / shape:<id> / layout / render). ' +
      'verdict "proved" = the effect was asserted in the engine; verdict "gap" = the control\'s ' +
      'effect does not exist without the docserver and the probe asserts the honest refusal ' +
      'instead (save / html export are docserver round-trips).',
    );
  }
  console.log(`effect cohort: ${L.passed} asserts passed, ${L.failed} failed, ${controls.length} control(s)`);
  process.exit(broken || L.failed ? 1 : 0);
})().catch((e) => { console.error('EFFECTS runtime error —', e.message); process.exit(2); });
