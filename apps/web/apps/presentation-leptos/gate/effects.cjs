'use strict';
// effects.cjs — THE presentation-leptos effect cohort: one probe per command-bar control
// (34), each of which (1) sets the state the control needs through window.woSetup, (2)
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

// ── the File verbs: docserver round-trips (X-DOCSERVER) ──────────────────────────────────
// With WO_DOCSERVER_URL set (and the /health preflight green) the control drives the LIVE
// docserver and asserts the real effect; without it the honest refusal is the whole verdict
// — the same assertions the static gate has always made. The docserver-backed controls run
// on their own bridged fresh page (see effect-lib.cjs) so the shared page's local fallbacks
// stay untouched.
const DS = L.DOCSERVER_URL;

// The shared-page honest refusal (no docserver): the app refuses truthfully, the engine is
// untouched, and the refusal names the real boundary. Byte-for-byte the pre-X-DOCSERVER probe.
const fileRefusal = (id, refusal) => async (page) => {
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
};

// File > Save through the LIVE docserver: a docserver document seeded with the fixture pptx
// is booted via ?doc_id=, the deck grows a slide, one click PUTs the app's serialized pptx
// through the live server, and the probe reads the persisted bytes back + re-opens them.
const cmdSaveDs = async (page, L2, base) => {
  const browser = page.context().browser();
  const fixture = require('node:fs').readFileSync(
    require('node:path').join(__dirname, '..', 'tests', 'fixture', 'sample.pptx'));
  const docId = await L.docserverDoc(page.context(), fixture);
  const { ctx, page: p } = await L.docserverPage(browser, base);
  try {
    await L.open(p, `${base}?doc_id=${encodeURIComponent(docId)}`);
    L.assert((await L.status(p)).includes('docserver document'),
      'the app booted from the live docserver document (session set)');
    await L.setup(p, 'add-slide');
    const d = await L.deck(p);
    L.assert(d.slide_count === 4, `the edit is live in the engine (4 slides, got ${d.slide_count})`);
    await L.tab(p, 'File');
    const st = await L.click(p, 'cmd-save', 20000);
    L.assert((st || '').startsWith('saveDocument ok'),
      `one click saved through the live docserver (${String(st).slice(0, 80)})`);
    const saved = await L.docserverContents(page.context(), docId);
    L.assert(saved.subarray(0, 2).toString('latin1') === 'PK',
      'the persisted bytes on the docserver are a pptx zip (PK)');
    L.assert(!saved.equals(fixture),
      'the persisted bytes differ from the boot snapshot (the edit was saved)');
    await p.reload({ waitUntil: 'domcontentloaded', timeout: 30000 });
    await p.waitForFunction(
      () => (document.querySelector('.statusbar')?.textContent || '').includes('ready'),
      null, { timeout: 30000 },
    );
    const back = await L.deck(p);
    L.assert(back.slide_count === 4,
      `the reload re-opened the SAVED bytes off the docserver and the edit came back (${back.slide_count} slides)`);
  } finally { await ctx.close(); }
};

// File > Export HTML through the LIVE docserver: the server's pptx→html conversion of the
// app's OWN serialized deck downloads as presentation.html — real html carrying the deck.
const cmdExportHtmlDs = async (page, L2, base) => {
  const { ctx, page: p } = await L.docserverPage(page.context().browser(), base);
  try {
    await L.open(p, base);
    await L.setup(p, 'fixture');
    await L.tab(p, 'File');
    const d = await L.deck(p);
    L.assert(d.slide_count === 3, `the setup deck is live (${d.slide_count} slides)`);
    const dlPromise = p.waitForEvent('download', { timeout: 20000 });
    const st = await L.click(p, 'cmd-export-html', 20000);
    L.assert((st || '').startsWith('exportHtml ok'),
      `the live docserver converted the deck (${String(st).slice(0, 80)})`);
    const dl = await dlPromise;
    L.assert(dl.suggestedFilename() === 'presentation.html',
      `the download is presentation.html (${dl.suggestedFilename()})`);
    const html = require('node:fs').readFileSync(await dl.path(), 'utf8');
    L.assert(html.startsWith('<!DOCTYPE html>'), 'the bytes are real html (<!DOCTYPE html>)');
    const slides = (html.match(/class="slide"/g) || []).length;
    L.assert(slides === 3, `the html carries the deck's 3 slides (${slides} .slide divs)`);
    for (const t of ['QUARTERLY REVIEW', 'Q1 Results', 'THANKS!']) {
      L.assert(html.includes(t), `the html carries the deck's own text (${t})`);
    }
    const after = await L.deck(p);
    L.assert(after.slide_count === 3 && after.slides[0].shapes === 2,
      'the engine is untouched by the export (3 slides)');
  } finally { await ctx.close(); }
};

// File > Export ODP through the LIVE docserver: the router chains pptx → wo-presentation →
// odp (the fleet's only ODF presentation serializer — the engine writes pptx only), so the
// app sends its canonical pptx. The probe proves the DOWNLOADED BYTES: a real ODF container
// (PK, stored mimetype entry naming the presentation form) whose inflated content.xml
// carries the deck's 3 draw:pages and the deck's own texts — not a status string.
const cmdExportOdpDs = async (page, L2, base) => {
  const { ctx, page: p } = await L.docserverPage(page.context().browser(), base);
  try {
    await L.open(p, base);
    await L.setup(p, 'fixture');
    await L.tab(p, 'File');
    const d = await L.deck(p);
    L.assert(d.slide_count === 3, `the setup deck is live (${d.slide_count} slides)`);
    const dlPromise = p.waitForEvent('download', { timeout: 20000 });
    const st = await L.click(p, 'cmd-export-odp', 20000);
    L.assert((st || '').startsWith('exportOdp ok'),
      `the live docserver converted the deck (${String(st).slice(0, 80)})`);
    const dl = await dlPromise;
    L.assert(dl.suggestedFilename() === 'presentation.odp',
      `the download is presentation.odp (${dl.suggestedFilename()})`);
    const buf = require('node:fs').readFileSync(await dl.path());
    L.assert(buf.subarray(0, 2).toString('latin1') === 'PK', 'the bytes are a zip container (PK)');
    L.assert((st || '').includes(`→ ${buf.length} bytes`),
      `the status sentence names the SAME byte count the download holds (${buf.length})`);
    const m = buf.indexOf('application/vnd.oasis.opendocument.presentation');
    L.assert(m > 0, 'the bytes carry the stored ODF mimetype entry (a real presentation container)');
    const nameAt = buf.indexOf('content.xml');
    L.assert(nameAt > 0, 'the bytes carry a content.xml entry');
    const method = buf.readUInt16LE(nameAt - 22);
    const csize = buf.readUInt32LE(nameAt - 12);
    L.assert(method === 8 && csize > 0, `content.xml is a deflated entry with ${csize} bytes`);
    const xml = require('node:zlib').inflateRawSync(
      buf.subarray(nameAt + buf.readUInt16LE(nameAt - 4) + buf.readUInt16LE(nameAt - 2),
        nameAt + buf.readUInt16LE(nameAt - 4) + buf.readUInt16LE(nameAt - 2) + csize)).toString('utf8');
    const pages = (xml.match(/<draw:page[ >]/g) || []).length;
    L.assert(pages === 3, `content.xml carries the deck's 3 draw:pages (${pages})`);
    for (const t of ['QUARTERLY REVIEW', 'Q1 Results', 'THANKS!']) {
      L.assert(xml.includes(t), `content.xml carries the deck's own text (${t})`);
    }
    const after = await L.deck(p);
    L.assert(after.slide_count === 3 && after.slides[0].shapes === 2,
      'the engine is untouched by the export (3 slides)');
  } finally { await ctx.close(); }
};

// ── the rest of the inline controls ──────────────────────────────────────────────────────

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
  // ── File: the docserver round-trips — proved through the LIVE server when
  // WO_DOCSERVER_URL is set, honest refusals when it is not ──
  {
    meta: DS
      ? { key: 'File:cmd-save', verdict: 'proved',
          effect: 'docserver-backed save: a live docserver document seeded with the fixture pptx is booted via ?doc_id=, the deck grows a 4th slide, one click — saveDocument PUTs the app\'s serialized pptx through the live server, the bytes read back differ from the boot snapshot (a zip), and the reload from the same ?doc_id= re-opens the SAVED deck with 4 slides in the engine' }
      : { key: 'File:cmd-save', verdict: 'gap',
          effect: 'GAP: save needs the docserver (no docserver on the static gate) — the probe asserts the honest refusal and an untouched 3-slide deck' },
    probe: DS ? cmdSaveDs : fileRefusal('cmd-save', 'saveDocument —'),
  },
  {
    meta: DS
      ? { key: 'File:cmd-export-html', verdict: 'proved',
          effect: 'docserver-backed html export: the LIVE server\'s pptx→html conversion of the app\'s own serialized 3-slide deck downloads as presentation.html — real html (<!DOCTYPE html>) whose 3 .slide divs carry the deck\'s own texts (QUARTERLY REVIEW / Q1 Results / THANKS!), engine untouched' }
      : { key: 'File:cmd-export-html', verdict: 'gap',
          effect: 'GAP: html export needs the docserver conversion service (no docserver on the static gate) — the probe asserts the honest refusal and an untouched 3-slide deck' },
    probe: DS ? cmdExportHtmlDs : fileRefusal('cmd-export-html', 'exportHtml —'),
  },
  {
    meta: DS
      ? { key: 'File:cmd-export-odp', verdict: 'proved',
          effect: 'docserver-backed ODP export: the LIVE server\'s chain pptx→wo-presentation→odp (the fleet\'s only ODF presentation serializer — the engine writes pptx only) converts the app\'s own serialized 3-slide deck and presentation.odp downloads — the probe proves the BYTES (PK zip, stored mimetype application/vnd.oasis.opendocument.presentation, inflated content.xml carrying 3 draw:pages + the deck\'s own texts QUARTERLY REVIEW / Q1 Results / THANKS!, status names the same byte count), engine untouched' }
      : { key: 'File:cmd-export-odp', verdict: 'gap',
          effect: 'GAP: ODP export needs the docserver conversion chain pptx→wo-presentation→odp (no docserver on the static gate, and the engine has no ODP serializer of its own) — the probe asserts the honest refusal and an untouched 3-slide deck' },
    probe: DS ? cmdExportOdpDs : fileRefusal('cmd-export-odp', 'exportOdp —'),
  },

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
    meta: { key: 'Design:cmd-slide-size-standard', verdict: 'proved', effect: 'widescreen deck — one click — the engine slide size is 4:3 (10×7.5 in, cx 9144000) and the canvas follows' },
    probe: async (page) => {
      await L.reset(page);
      await L.tab(page, 'Design');
      const before = await L.deck(page);
      L.assert(before.slide_size.cx_emu === 12192000, `the deck starts widescreen (${before.slide_size.cx_emu})`);
      await L.click(page, 'cmd-slide-size-standard');
      const d = await L.deck(page);
      L.assert(d.slide_size.cx_emu === 9144000 && d.slide_size.cy_emu === 6858000,
        `the engine holds the 4:3 size (${d.slide_size.cx_emu}x${d.slide_size.cy_emu} EMU)`);
      L.assert(d.slide_size.w_in === 10 && d.slide_size.h_in === 7.5, '10×7.5 in exactly');
      const l = await L.layout(page);
      L.assert(l.canvas_px[0] === 960, `the canvas followed (960 px wide, got ${l.canvas_px[0]})`);
    },
  },
  {
    meta: { key: 'Design:cmd-slide-size-widescreen', verdict: 'proved', effect: 'standard 4:3 deck (anchored by a click) — one click — the engine slide size is widescreen (cx 12192000)' },
    probe: async (page) => {
      await L.reset(page);
      await L.tab(page, 'Design');
      await L.click(page, 'cmd-slide-size-standard'); // deterministic anchor: really 4:3 first
      L.assert((await L.deck(page)).slide_size.cx_emu === 9144000, 'the anchor 4:3 size landed');
      await L.click(page, 'cmd-slide-size-widescreen');
      const d = await L.deck(page);
      L.assert(d.slide_size.cx_emu === 12192000 && d.slide_size.cy_emu === 6858000,
        `the engine holds widescreen (${d.slide_size.cx_emu}x${d.slide_size.cy_emu} EMU)`);
    },
  },
  {
    meta: { key: 'Transitions:cmd-effect-fade', verdict: 'proved', effect: 'one click — the engine holds the slide transition {Fade, 1.0 s model default, advance Manual}' },
    probe: async (page) => {
      await L.reset(page);
      await L.tab(page, 'Transitions');
      L.assert((await L.slide(page)).transition === null, 'the slide starts with no transition');
      await L.click(page, 'cmd-effect-fade');
      const t = (await L.slide(page)).transition;
      L.assert(t && t.effect === 'Fade', `the engine holds a Fade transition (${t && t.effect})`);
      L.assert(t.duration === 1.0, `1.0 s duration (${t.duration})`);
      L.assert(t.advance_mode === 'Manual', `advance on click (${t.advance_mode})`);
    },
  },

  // ── View: zoom steps, fit, slide list ──
  {
    meta: { key: 'Home:cmd-zoom-level', verdict: 'proved', effect: 'select value=150 — the layout reports zoom 150 and the slide canvas is exactly 1920 px wide' },
    probe: async (page) => {
      await L.reset(page);
      await L.tab(page, 'Home');
      await L.choose(page, 'cmd-zoom-level', '150');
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
    meta: { key: 'Home:cmd-fit-to-page', verdict: 'proved', effect: 'one click — the layout zoom equals the viewport-fit math the command implements (min of width/height fits, rounded)' },
    probe: async (page) => {
      await L.reset(page);
      await L.tab(page, 'Home');
      await L.choose(page, 'cmd-zoom-level', '175').catch(() => {}); // move off the default first
      const [vw, vh] = await page.evaluate(() => [window.innerWidth, window.innerHeight]);
      const l0 = await L.layout(page);
      const fit = Math.round(Math.min((vw * 0.9) / (l0.slide_in[0] * 96), (vh * 0.9) / (l0.slide_in[1] * 96)) * 100);
      await L.click(page, 'cmd-fit-to-page');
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

  // X-DOCSERVER preflight, not a skip: a set-but-unreachable WO_DOCSERVER_URL fails LOUDLY
  // here (URL in the message) instead of silently degrading the file-path controls.
  if (L.DOCSERVER_URL) {
    await L.preflightDocserver(context);
    console.log(`effects: docserver ${L.DOCSERVER_URL} health ok — the file-path controls drive the live server`);
  } else {
    console.log('effects: no WO_DOCSERVER_URL — the file-path controls assert the honest refusal');
  }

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
      'presentation-leptos EFFECT results — one probe per command-bar control (34). Each probe ' +
      'sets the state the control needs through window.woSetup (the app\'s own op paths), drives ' +
      'the control through the REAL bus (a click / selectOption), and reads the RESULT out of the ' +
      'engine with window.woProbe (deck / slide / selection / shape:<id> / layout / render). ' +
      'verdict "proved" = the effect was asserted in the engine; verdict "gap" = the control\'s ' +
      'effect does not exist without the docserver and the probe asserts the honest refusal ' +
      'instead (save / html export are docserver round-trips). With WO_DOCSERVER_URL set those ' +
      'file-path controls drive the LIVE docserver — save and the pptx→html conversion are ' +
      'proved through the real round-trip; without the URL they assert the honest refusal.',
    );
  }
  console.log(`effect cohort: ${L.passed} asserts passed, ${L.failed} failed, ${controls.length} control(s)`);
  process.exit(broken || L.failed ? 1 : 0);
})().catch((e) => { console.error('EFFECTS runtime error —', e.message); process.exit(2); });
