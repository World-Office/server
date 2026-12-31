'use strict';
// effects.cjs — THE presentation-leptos effect cohort: one probe per command-bar control
// (the FULL command set the reshaped bar carries — 128 controls: the five scored spec
// tabs' 111 visible rows, the file/view survivor verbs, and home's arrange sibling), each
// of which (1) sets the state the control needs through window.woSetup, (2) drives the
// control through the REAL bus (a click / a selectOption), and (3) reads the RESULT out of
// the engine with window.woProbe — never out of the status string alone.
//
// The 20 flagship controls live in their own gate/<name>.cjs files (standalone-runnable);
// the rest are defined here. The full run writes gate/effect-results.json — sorted keys,
// static strings, no timestamps — the file the multi-editor-truth ledger consumes. A
// control whose effect cannot be proved in this browser-level gate is asserted as its
// HONEST refusal and recorded with verdict "gap" — the named plane (an external-service
// catalog, an unwired model field, a bar button that cannot carry the command's argument),
// never a silent stub.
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

// ── X9-ACTS: the reshaped bar's full command set ─────────────────────────────────────────
// One probe per NEW / re-homed command-bar command from the ribbon reshape. The arming
// rule (the register.json empty-baseline lesson): the blank presentation has nothing to
// style, so woSetup arms what each family needs — a selected text-bearing shape (the
// inserted text box's run: "Text Box", 18 pt, #1f1f1f) for the font/paragraph families,
// a live transition for the transition duration/sound/advance rows, a selected shape for
// the animation rows — and the control's own click is always the effect under test
// (sibling-command clicks are only deterministic anchors, the bg-solid precedent).

// A refused control: the status line names the plane (the bus's honest `<command> —
// <reason>` shape) and the engine is untouched — a FINDING with its named reason, never a
// silent stub and never a faked effect.
const refused = (key, id, tab, command, reason, effect, ...setupReqs) => ({
  meta: { key, verdict: 'gap', effect },
  probe: async (page) => {
    await L.reset(page);
    if (setupReqs.length) await L.setup(page, ...setupReqs);
    await L.tab(page, tab);
    const before = await L.deck(page);
    const st = await L.click(page, id);
    L.assert((st || '').startsWith(`${command} —`),
      `the honest refusal names the plane (${String(st).slice(0, 90)})`);
    L.assert((st || '').includes(reason.slice(0, 40)),
      `the refusal's reason is the named one (${reason.slice(0, 40)}…)`);
    const after = await L.deck(page);
    L.assert(JSON.stringify(after) === JSON.stringify(before),
      'the engine is untouched by the refused command');
  },
});

// A font-family toggle on the armed text box's run (bold / italic / underline / strike):
// the flag starts off, one click lands it on the RUN in the engine.
const armedTextBox = async (page) => {
  await L.reset(page);
  await L.setup(page, 'insert textbox'); // a real text-bearing shape, auto-selected
  await L.tab(page, 'Home');
  const run = (await L.slide(page)).shapes_detail[0].runs[0];
  L.assert(run.text === 'Text Box' && run.font_pt === 18,
    'the armed text box run is live (Text Box, 18 pt)');
  return run;
};
const runFlag = (key, id, prop, effect) => ({
  meta: { key, verdict: 'proved', effect },
  probe: async (page) => {
    const before = await armedTextBox(page);
    L.assert(before[prop] === false, `${prop} starts off on the run`);
    await L.click(page, id);
    const run = (await L.slide(page)).shapes_detail[0].runs[0];
    L.assert(run[prop] === true, `${prop} lands on the run in the engine (${run[prop]})`);
    L.assert(run.text === 'Text Box', 'the run is still the shape\'s own text');
  },
});

// A paragraph-family write on the armed text box's paragraph.
const armedParas = async (page) => {
  await L.reset(page);
  await L.setup(page, 'insert textbox');
  await L.tab(page, 'Home');
  return (await L.slide(page)).shapes_detail[0].paras[0];
};

// ── the align/distribute plane's helpers ─────────────────────────────────────────────────
// `a:bodyPr anchor` tolerance (EMU math rounds through the nudge path; 0.01 in is huge).
const nearIn = (a, b) => Math.abs(a - b) < 0.01;

// One fresh text frame on the blank deck, selected, Home tab live — starts unanchored.
const armedFrame = async (page) => {
  await L.reset(page);
  await L.setup(page, 'insert textbox'); // a real text frame, auto-selected
  await L.tab(page, 'Home');
  const sh = (await L.slide(page)).shapes_detail[0];
  L.assert(sh.kind === 'textbox' && !sh.anchor,
    `the armed text frame starts unanchored (${sh.anchor})`);
  return sh;
};

// Ink strictly inside the frame's interior, split at the frame's midline (±2 px) — the
// deterministic raster's truth about WHERE the frame paints its text. The selection
// overlay is dismissed first so only the frame's own ink is counted.
const frameInkSplit = async (page, sh) => {
  const layout = await L.layout(page);
  const ppi = layout.canvas_px[0] / layout.slide_in[0];
  await L.setup(page, 'select none');
  return page.evaluate(({ box }) => {
    const c = document.querySelector('.page canvas');
    const d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data;
    const x0 = Math.round(box.x + 3);
    const x1 = Math.round(box.x + box.w - 3);
    const y0 = Math.round(box.y + 3);
    const y1 = Math.round(box.y + box.h - 3);
    const mid = box.y + box.h / 2;
    let top = 0;
    let bottom = 0;
    for (let y = y0; y < y1; y++) {
      for (let x = x0; x < x1; x++) {
        const i = (y * c.width + x) * 4;
        if (d[i] !== 255 || d[i + 1] !== 255 || d[i + 2] !== 255) {
          if (y < mid - 2) top++;
          if (y > mid + 2) bottom++;
        }
      }
    }
    return { top, bottom };
  }, { box: { x: sh.x_in * ppi, y: sh.y_in * ppi, w: sh.w_in * ppi, h: sh.h_in * ppi } });
};

// The full anchor proof for one click: the engine holds the anchor, the canvas pins the
// text to the anchored edge, and the anchor survives the save/reload round-trip (the
// reload setup verb reopens the deck through its own serialized bytes).
const anchorProved = async (page, want) => {
  const sh = (await L.slide(page)).shapes_detail[0];
  L.assert(sh.anchor === want, `bodyPr anchor=${want} landed in the engine (${sh.anchor})`);
  const paint = await frameInkSplit(page, sh);
  if (want === 't') {
    L.assert(paint.top > 0 && paint.bottom === 0,
      `the canvas paints the text at the frame's top edge (top ${paint.top} px, bottom ${paint.bottom})`);
  }
  if (want === 'b') {
    L.assert(paint.bottom > 0 && paint.top === 0,
      `the canvas paints the text at the frame's bottom edge (bottom ${paint.bottom} px, top ${paint.top})`);
  }
  await L.setup(page, 'reload');
  const back = (await L.slide(page)).shapes_detail[0];
  L.assert(back.anchor === want,
    `the anchor survives save/reload through the app's own bytes (${back.anchor})`);
};

// Ink strictly inside the frame's LEFT GUTTER (the left ~20% of the frame's interior,
// vertical middle band) — where the bullet glyph the bullets/numbering plane paints sits.
// The selection overlay is dismissed first so only the frame's own ink is counted.
const frameGutterInk = async (page, sh) => {
  const layout = await L.layout(page);
  const ppi = layout.canvas_px[0] / layout.slide_in[0];
  await L.setup(page, 'select none');
  return page.evaluate(({ box }) => {
    const c = document.querySelector('.page canvas');
    const d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data;
    const x0 = Math.round(box.x + 2);
    const x1 = Math.round(box.x + box.w * 0.2);
    const y0 = Math.round(box.y + 3);
    const y1 = Math.round(box.y + box.h - 3);
    let n = 0;
    for (let y = y0; y < y1; y++) {
      for (let x = x0; x < x1; x++) {
        const i = (y * c.width + x) * 4;
        if (d[i] !== 255 || d[i + 1] !== 255 || d[i + 2] !== 255) n++;
      }
    }
    return n;
  }, { box: { x: sh.x_in * ppi, y: sh.y_in * ppi, w: sh.w_in * ppi, h: sh.h_in * ppi } });
};

// Ink in a band JUST OUTSIDE the shape's right/bottom edge (a few px wide, along the
// edge) — where an a:effectLst outerShdw offset paints. The selection overlay is
// dismissed first so only the shape's own paint is counted.
const shapeShadowInk = async (page, sh) => {
  const layout = await L.layout(page);
  const ppi = layout.canvas_px[0] / layout.slide_in[0];
  await L.setup(page, 'select none');
  return page.evaluate(({ box }) => {
    const c = document.querySelector('.page canvas');
    const d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data;
    const x0 = Math.round(box.x + box.w + 1);
    const x1 = Math.round(box.x + box.w + 5);
    const y0 = Math.round(box.y + 2);
    const y1 = Math.round(box.y + box.h - 2);
    let n = 0;
    for (let y = y0; y < y1; y++) {
      for (let x = x0; x < x1; x++) {
        const i = (y * c.width + x) * 4;
        if (i < 0 || i >= d.length) continue;
        if (d[i] !== 255 || d[i + 1] !== 255 || d[i + 2] !== 255) n++;
      }
    }
    return n;
  }, { box: { x: sh.x_in * ppi, y: sh.y_in * ppi, w: sh.w_in * ppi, h: sh.h_in * ppi } });
};

// Three text frames on exact, uneven spots (through the REAL moveShape path), all
// selected — the distribute anchor.
const armedTrio = async (page) => {
  await L.reset(page);
  await L.setup(page, 'insert textbox', 'insert textbox', 'insert textbox');
  await L.setup(page, 'place 2 x=1 y=1', 'place 3 x=2.5 y=2', 'place 4 x=7 y=5.6');
  await L.setup(page, 'select all');
  await L.tab(page, 'Home');
  const shapes = (await L.slide(page)).shapes_detail;
  L.assert(shapes.length === 3, `three text frames are live (${shapes.length})`);
  const xs = shapes.map((s) => s.x_in);
  const ys = shapes.map((s) => s.y_in);
  const w = shapes[0].w_in;
  const h = shapes[0].h_in;
  const gapsH = [xs[1] - xs[0] - w, xs[2] - xs[1] - w];
  const gapsV = [ys[1] - ys[0] - h, ys[2] - ys[1] - h];
  L.assert(w > 0 && h > 0, `the frames have real bounds (${w}×${h} in)`);
  return {
    xs, ys, w, h,
    distributedBefore: !(nearIn(gapsH[0], gapsH[1]) && nearIn(gapsV[0], gapsV[1])),
    unevenY: !nearIn(gapsV[0], gapsV[1]),
  };
};

// A transition-anchored probe: the blank slide has no transition to time or apply, so the
// fade click is the deterministic anchor (a real transition, the model's 1.0 s default).
const armedTransition = async (page) => {
  await L.reset(page);
  await L.tab(page, 'Transitions');
  await L.click(page, 'cmd-effect-fade');
  const t = (await L.slide(page)).transition;
  L.assert(t && t.effect === 'Fade', 'the anchor Fade transition is live');
  return t;
};

// An animation-anchored probe: the timing/duration/delay rows need a live animation
// record, so the entrance click is the deterministic anchor on the selected shape.
const armedAnimation = async (page) => {
  await L.reset(page);
  await L.setup(page, 'insert shape'); // a real shape, auto-selected
  await L.tab(page, 'Animation');
  await L.click(page, 'cmd-anim-entrance');
  const a = (await L.slide(page)).animations_detail[0];
  L.assert(a && a.category === 'entrance', 'the anchor entrance animation is live');
  return a;
};

const CONTROLS_NEW = [
  // ── Home > clipboard: the shape clipboard through cut / copy / paste ──
  {
    meta: { key: 'Home:cmd-cut', verdict: 'proved', effect: 'inserted text box selected — one cut click — the shape is GONE from the engine slide (0 shapes), the selection is empty, and the render probe holds the shape-clipboard depth 1 (the copies sit on the clipboard)' },
    probe: async (page) => {
      await L.reset(page);
      await L.setup(page, 'insert textbox');
      await L.tab(page, 'Home');
      const id = (await L.selection(page)).ids[0];
      L.assert(id === '2', `the inserted text box is selected (${id})`);
      await L.click(page, 'cmd-cut');
      const s = await L.slide(page);
      L.assert(s.shapes_detail.length === 0, `the cut shape left the slide (${s.shapes_detail.length} shapes)`);
      L.assert((await L.selection(page)).count === 0, 'the selection is cleared');
      L.assert((await L.render(page)).clipboard === 1, 'the shape-clipboard depth is 1');
    },
  },
  {
    meta: { key: 'Home:cmd-copy', verdict: 'proved', effect: 'inserted text box selected — one copy click — the deck is untouched (still 1 shape) and the render probe holds the shape-clipboard depth 1 with the selection kept' },
    probe: async (page) => {
      await L.reset(page);
      await L.setup(page, 'insert textbox');
      await L.tab(page, 'Home');
      const before = await L.deck(page);
      await L.click(page, 'cmd-copy');
      const after = await L.deck(page);
      L.assert(JSON.stringify(after) === JSON.stringify(before), 'the deck is untouched by the copy');
      L.assert((await L.render(page)).clipboard === 1, 'the shape-clipboard depth is 1');
      L.assert((await L.selection(page)).ids.includes('2'), 'the selection survives the copy');
    },
  },
  {
    meta: { key: 'Home:cmd-paste', verdict: 'proved', effect: 'copy anchor — one paste click — the engine slide holds 2 shapes, the fresh-id clone (#3) is the selection, and the clipboard still holds 1' },
    probe: async (page) => {
      await L.reset(page);
      await L.setup(page, 'insert textbox');
      await L.tab(page, 'Home');
      await L.click(page, 'cmd-copy'); // deterministic anchor: the clipboard holds shape 2
      L.assert((await L.render(page)).clipboard === 1, 'the anchor copy landed');
      await L.click(page, 'cmd-paste');
      const s = await L.slide(page);
      L.assert(s.shapes_detail.length === 2, `the clone landed on the slide (${s.shapes_detail.length} shapes)`);
      L.assert(s.shapes_detail[1].id === '3' && s.shapes_detail[1].text === 'Text Box',
        'the clone carries a fresh id and the same text');
      L.assert((await L.selection(page)).ids.includes('3'), 'the clone is selected');
      L.assert((await L.render(page)).clipboard === 1, 'the clipboard still holds the copy');
    },
  },
  // ── the format painter: the two-click paint mode ──
  // The bar's first click ARMS the mode (the selected source's style bundle — fill, the
  // run ink — is captured and the button shows the armed state); the SECOND click is a
  // CANVAS click on the target shape, and it lands the bundle through one mutation (one
  // undo entry holds the revert). A second button click, Esc, and an empty-canvas click
  // disarm without touching the deck.
  {
    meta: { key: 'Home:cmd-format-painter', verdict: 'proved',
      effect: 'two-click paint — the painter click arms from the selected source (fill #4f81bd + ink #C00000 captured, the button visually armed), the canvas click on the target lands the bundle (fill + ink on shape 2, the mode disarms, one undo entry), one undo reverts the painted fill, and the second-click/Esc/empty-canvas lanes disarm untouched' },
    probe: async (page) => {
      await L.reset(page);
      // Seed TWO shapes through the REAL bus: id 2 the plain text box (the TARGET) and
      // id 3 the filled insert-shape (the SOURCE), then ink the source via the palette.
      await L.setup(page, 'insert textbox', 'insert shape', 'select 3');
      await L.tab(page, 'Home');
      await L.choose(page, 'cmd-text-color', '#c00000');
      const target0 = await L.shape(page, '2');
      L.assert(target0.fill === null, `the target starts unfilled (${target0.fill})`);
      L.assert(target0.runs[0].color === '#1F1F1F', `the target starts with its own ink (${target0.runs[0].color})`);
      // Click 1: the painter ARMS from the selected source.
      await L.click(page, 'cmd-format-painter');
      const armed = await L.probe(page, 'painter');
      L.assert(armed.armed === true && armed.source === '3', `the first click armed the mode from shape 3 (${JSON.stringify(armed).slice(0, 80)})`);
      L.assert(armed.fill === '#4f81bd', `the source's fill is in the bundle (${armed.fill})`);
      L.assert(armed.run && armed.run.color === '#C00000', `the source's ink is in the bundle (${armed.run && armed.run.color})`);
      L.assert(await page.evaluate(() => document.body.classList.contains('format-painter')),
        'the armed body class is on');
      L.assert((await page.evaluate(() =>
        getComputedStyle(document.querySelector('#cmd-format-painter')).backgroundColor)) === 'rgb(207, 224, 245)',
        'the button shows its distinct armed fill');
      // Click 2: a CANVAS click on the target shape — a point inside shape 2 but clear of
      // every other shape (the canvas hit-test takes the TOPMOST shape at the point),
      // slide inches → canvas px at the 96 dpi / zoom 100 the reset restores.
      const shapes = (await L.slide(page)).shapes_detail;
      const t = shapes.find((s) => s.id === '2');
      const others = shapes.filter((s) => s.id !== '2');
      const clear = (fx, fy) => {
        const xin = t.x_in + t.w_in * fx, yin = t.y_in + t.h_in * fy;
        return others.every((o) =>
          xin < o.x_in || xin > o.x_in + o.w_in || yin < o.y_in || yin > o.y_in + o.h_in)
          ? [Math.round(xin * 96), Math.round(yin * 96)]
          : null;
      };
      let pt = null;
      for (const [fx, fy] of [[.5, .5], [.12, .12], [.88, .12], [.12, .88], [.88, .88], [.5, .06], [.5, .94]])
        { pt = clear(fx, fy); if (pt) break; }
      L.assert(pt, 'the target has a canvas point clear of the other shapes');
      await page.click('.page canvas', { position: { x: pt[0], y: pt[1] } });
      await page.waitForTimeout(120);
      const painted = await L.shape(page, '2');
      L.assert(painted.fill === '#4f81bd', `the source's fill landed on the target (${painted.fill})`);
      L.assert(painted.runs[0].color === '#C00000', `the source's ink landed on the target's run (${painted.runs[0].color})`);
      L.assert(painted.text === 'Text Box' && painted.w_in === target0.w_in,
        'the paint left the target\'s text and geometry alone');
      L.assert((await L.selection(page)).ids.includes('2'), 'the target is the selection after the paint');
      L.assert((await L.probe(page, 'painter')).armed === false, 'the paint disarmed the mode');
      L.assert(!(await page.evaluate(() => document.body.classList.contains('format-painter'))),
        'the armed body class is off');
      // ONE undo entry for the apply: one undo click and the painted fill is gone again.
      const depth = (await L.render(page)).undo_depth;
      await L.click(page, 'cmd-undo');
      L.assert((await L.render(page)).undo_depth === depth - 1, 'the apply is exactly one undo entry');
      L.assert((await L.shape(page, '2')).fill === null, 'one undo reverts the painted fill');
      // The disarm lanes — a second button click, Esc, an empty-canvas click — none touch
      // the deck (the undo took history to 3; the lane clicks add no entries).
      const deckBefore = JSON.stringify(await L.deck(page));
      for (const lane of ['button', 'esc', 'empty']) {
        await L.setup(page, 'select 3');
        await L.click(page, 'cmd-format-painter');
        L.assert((await L.probe(page, 'painter')).armed === true, `the mode re-arms (lane ${lane})`);
        if (lane === 'button') await L.click(page, 'cmd-format-painter');
        if (lane === 'esc') { await page.keyboard.press('Escape'); await page.waitForTimeout(60); }
        if (lane === 'empty') { await page.click('.page canvas', { position: { x: 5, y: 5 } }); await page.waitForTimeout(60); }
        L.assert((await L.probe(page, 'painter')).armed === false, `lane ${lane} disarms`);
        L.assert(!(await page.evaluate(() => document.body.classList.contains('format-painter'))),
          `lane ${lane} clears the armed body class`);
      }
      L.assert(JSON.stringify(await L.deck(page)) === deckBefore, 'the disarm lanes never touched the deck');
    },
  },

  // ── Home > font: run-flag toggles, size steps, the ink paints ──
  runFlag('Home:cmd-bold', 'cmd-bold', 'bold',
    'text box run selected — one bold click — the run\'s bold flag is true in the engine'),
  runFlag('Home:cmd-italic', 'cmd-italic', 'italic',
    'text box run selected — one italic click — the run\'s italic flag is true in the engine'),
  runFlag('Home:cmd-underline', 'cmd-underline', 'underline',
    'text box run selected — one underline click — the run carries underline (Single) in the engine'),
  runFlag('Home:cmd-strikethrough', 'cmd-strikethrough', 'strikethrough',
    'text box run selected — one strike click — the run\'s strikethrough flag is true in the engine'),
  {
    meta: { key: 'Home:cmd-font-size-increase', verdict: 'proved', effect: 'text box run at 18 pt — one A+ click — the run\'s font_size is 20 pt (200 half-points stepped) in the engine' },
    probe: async (page) => {
      const before = await armedTextBox(page);
      L.assert(before.font_pt === 18, `the run starts at 18 pt (${before.font_pt})`);
      await L.click(page, 'cmd-font-size-increase');
      const run = (await L.slide(page)).shapes_detail[0].runs[0];
      L.assert(run.font_pt === 20, `the run grew to 20 pt (${run.font_pt})`);
    },
  },
  {
    meta: { key: 'Home:cmd-font-size-decrease', verdict: 'proved', effect: 'text box run at 18 pt — one A- click — the run\'s font_size is 16 pt in the engine' },
    probe: async (page) => {
      const before = await armedTextBox(page);
      L.assert(before.font_pt === 18, `the run starts at 18 pt (${before.font_pt})`);
      await L.click(page, 'cmd-font-size-decrease');
      const run = (await L.slide(page)).shapes_detail[0].runs[0];
      L.assert(run.font_pt === 16, `the run shrank to 16 pt (${run.font_pt})`);
    },
  },
  {
    meta: { key: 'Home:cmd-text-color', verdict: 'proved', effect: 'select value=#c00000 on the armed run — the run\'s color is #C00000 in the engine (the palette value, normalized)' },
    probe: async (page) => {
      const before = await armedTextBox(page);
      L.assert(before.color === '#1F1F1F', `the run starts ink #1F1F1F (${before.color})`);
      await L.choose(page, 'cmd-text-color', '#c00000');
      const run = (await L.slide(page)).shapes_detail[0].runs[0];
      L.assert(run.color === '#C00000', `the run color landed (${run.color})`);
    },
  },
  {
    meta: { key: 'Home:cmd-highlight', verdict: 'proved', effect: 'select value=#ffff00 on the armed run — the run\'s highlight is #FFFF00 in the engine (was null)' },
    probe: async (page) => {
      const before = await armedTextBox(page);
      L.assert(before.highlight === null, 'the run starts unhighlighted');
      await L.choose(page, 'cmd-highlight', '#ffff00');
      const run = (await L.slide(page)).shapes_detail[0].runs[0];
      L.assert(run.highlight === '#FFFF00', `the highlight landed (${run.highlight})`);
    },
  },

  // ── Home > paragraph: the wired alignment/indent/spacing/direction writes + the
  //    typed-body planes that honestly refuse ──
  {
    meta: { key: 'Home:cmd-align-left', verdict: 'proved', effect: 'text box paragraph unaligned — one align-left click — the paragraph\'s alignment is Left in the engine' },
    probe: async (page) => {
      L.assert((await armedParas(page)).alignment === null, 'the paragraph starts unaligned');
      await L.click(page, 'cmd-align-left');
      L.assert((await L.slide(page)).shapes_detail[0].paras[0].alignment === 'left',
        'alignment left landed on the paragraph');
    },
  },
  {
    meta: { key: 'Home:cmd-align-center', verdict: 'proved', effect: 'text box paragraph unaligned — one align-center click — the paragraph\'s alignment is Center in the engine' },
    probe: async (page) => {
      L.assert((await armedParas(page)).alignment === null, 'the paragraph starts unaligned');
      await L.click(page, 'cmd-align-center');
      L.assert((await L.slide(page)).shapes_detail[0].paras[0].alignment === 'center',
        'alignment center landed on the paragraph');
    },
  },
  {
    meta: { key: 'Home:cmd-align-right', verdict: 'proved', effect: 'text box paragraph unaligned — one align-right click — the paragraph\'s alignment is Right in the engine' },
    probe: async (page) => {
      L.assert((await armedParas(page)).alignment === null, 'the paragraph starts unaligned');
      await L.click(page, 'cmd-align-right');
      L.assert((await L.slide(page)).shapes_detail[0].paras[0].alignment === 'right',
        'alignment right landed on the paragraph');
    },
  },
  {
    meta: { key: 'Home:cmd-indent-increase', verdict: 'proved', effect: 'text box paragraph at indent 0 — one indent click — the paragraph\'s indent_left is 360 twips (0.25 in) in the engine' },
    probe: async (page) => {
      L.assert((await armedParas(page)).indent_left === null, 'the paragraph starts at indent 0');
      await L.click(page, 'cmd-indent-increase');
      L.assert((await L.slide(page)).shapes_detail[0].paras[0].indent_left === 360,
        'indent_left 360 twips landed');
    },
  },
  {
    meta: { key: 'Home:cmd-indent-decrease', verdict: 'proved', effect: 'indent anchor (360 twips) — one outdent click — the paragraph\'s indent_left is back to 0 in the engine' },
    probe: async (page) => {
      await armedParas(page);
      await L.click(page, 'cmd-indent-increase'); // deterministic anchor: a real indent
      L.assert((await L.slide(page)).shapes_detail[0].paras[0].indent_left === 360,
        'the anchor indent landed (360 twips)');
      await L.click(page, 'cmd-indent-decrease');
      L.assert((await L.slide(page)).shapes_detail[0].paras[0].indent_left === 0,
        'indent_left back to 0 after the outdent');
    },
  },
  {
    meta: { key: 'Home:cmd-line-spacing', verdict: 'proved', effect: 'text box paragraph at default spacing — one line-spacing click — spacing_line is 360 (1.5 lines, 240ths of a line) in the engine; the second click reaches double (480)' },
    probe: async (page) => {
      L.assert((await armedParas(page)).spacing_line === null, 'the paragraph starts at default spacing');
      await L.click(page, 'cmd-line-spacing');
      L.assert((await L.slide(page)).shapes_detail[0].paras[0].spacing_line === 360,
        'spacing_line 360 (1.5 lines) landed');
      await L.click(page, 'cmd-line-spacing');
      L.assert((await L.slide(page)).shapes_detail[0].paras[0].spacing_line === 480,
        'the cycle reaches 480 (double)');
    },
  },
  {
    meta: { key: 'Home:cmd-text-direction', verdict: 'proved', effect: 'text box paragraph LTR — one text-direction click — the paragraph\'s bidi flag is true (right-to-left) in the engine' },
    probe: async (page) => {
      L.assert((await armedParas(page)).bidi === false, 'the paragraph starts left-to-right');
      await L.click(page, 'cmd-text-direction');
      L.assert((await L.slide(page)).shapes_detail[0].paras[0].bidi === true,
        'bidi true (right-to-left) landed');
    },
  },
  // ── the text-formatting plane: bullets / numbering on the typed slide text body ──
  // The flat slide model carries no bullet field, so the app holds the paragraphs'
  // a:buChar / a:buAutoNum in its own rich-body plane (the bodyPr-anchor plane's twin):
  // the command writes the map, serialize re-emits the bullets through the engine's rich
  // slide writer, every open re-reads them, and the canvas paints the glyph in the
  // paragraph's left gutter. The click toggles (all-paragraphs-this-bullet → clear).
  {
    meta: { key: 'Home:cmd-bullets', verdict: 'proved',
      effect: 'text frame paragraphs bullet-less — one Bullets click — every paragraph carries a:buChar "•" in the engine, the canvas paints the bullet glyph in the frame\'s left gutter, the glyph survives save/reload (the reloaded bytes parse back buChar "•"), and one more click toggles it off' },
    probe: async (page) => {
      const sh = await armedFrame(page);
      L.assert((sh.bullets || []).every((b) => !b), 'the paragraphs start bullet-less');
      const gutter0 = await frameGutterInk(page, sh);
      L.assert(gutter0 === 0, `the frame's left gutter starts empty (${gutter0} px)`);
      await L.setup(page, 'select 2'); // the gutter census dismissed the selection
      await L.click(page, 'cmd-bullets');
      const on = (await L.slide(page)).shapes_detail[0];
      L.assert(on.bullets && on.bullets.length === on.paras.length
        && on.bullets.every((b) => b && b.kind === 'char' && b.character === '•'),
        `a:buChar "•" landed on every paragraph (${JSON.stringify(on.bullets)})`);
      const gutter1 = await frameGutterInk(page, on);
      L.assert(gutter1 > gutter0,
        `the canvas paints the bullet in the left gutter (${gutter0} → ${gutter1} px)`);
      await L.setup(page, 'reload');
      const back = (await L.slide(page)).shapes_detail[0];
      L.assert((back.bullets || []).every((b) => b && b.kind === 'char' && b.character === '•'),
        `the bullet survives save/reload through the app's own bytes (${JSON.stringify(back.bullets)})`);
      await L.setup(page, 'select 2'); // the reload reopens with an empty selection
      await L.click(page, 'cmd-bullets');
      const off = (await L.slide(page)).shapes_detail[0];
      L.assert((off.bullets || []).every((b) => !b), 'one more click toggles the bullet back off');
    },
  },
  {
    meta: { key: 'Home:cmd-numbering', verdict: 'proved',
      effect: 'text frame paragraphs un-numbered — one Numbering click — every paragraph carries a:buAutoNum arabicPeriod startAt 1 in the engine, the canvas paints the "1." ordinal in the frame\'s left gutter, and the numbering survives save/reload (the reloaded bytes parse back buAutoNum)' },
    probe: async (page) => {
      const sh = await armedFrame(page);
      L.assert((sh.bullets || []).every((b) => !b), 'the paragraphs start un-numbered');
      const gutter0 = await frameGutterInk(page, sh);
      L.assert(gutter0 === 0, `the frame's left gutter starts empty (${gutter0} px)`);
      await L.setup(page, 'select 2'); // the gutter census dismissed the selection
      await L.click(page, 'cmd-numbering');
      const on = (await L.slide(page)).shapes_detail[0];
      L.assert(on.bullets && on.bullets.length === on.paras.length
        && on.bullets.every((b) => b && b.kind === 'autonum' && b.type === 'arabicPeriod' && b.start_at === 1),
        `a:buAutoNum arabicPeriod startAt 1 landed (${JSON.stringify(on.bullets)})`);
      const gutter1 = await frameGutterInk(page, on);
      L.assert(gutter1 > gutter0,
        `the canvas paints the ordinal in the left gutter (${gutter0} → ${gutter1} px)`);
      await L.setup(page, 'reload');
      const back = (await L.slide(page)).shapes_detail[0];
      L.assert((back.bullets || []).every((b) => b && b.kind === 'autonum' && b.type === 'arabicPeriod'),
        `the numbering survives save/reload through the app's own bytes (${JSON.stringify(back.bullets)})`);
    },
  },
  // The vertical-anchor plane: one click lands the bodyPr anchor (t/ctr/b) on the armed
  // text frame — the engine holds it, the canvas paint pins the text to that edge, and
  // it survives the real save/reload round-trip (the reload setup verb reopens the deck
  // through its own serialized bytes).
  {
    meta: { key: 'Home:cmd-align-top', verdict: 'proved', effect: 'text frame unanchored — one align-top click — the shape\'s bodyPr anchor is t in the engine, the canvas paints the text at the frame\'s top edge, and the anchor survives save/reload (the reloaded bytes carry anchor="t")' },
    probe: async (page) => {
      await armedFrame(page);
      await L.click(page, 'cmd-align-top');
      await anchorProved(page, 't');
    },
  },
  {
    meta: { key: 'Home:cmd-align-middle', verdict: 'proved', effect: 'top-anchored frame — one align-middle click — the shape\'s bodyPr anchor is ctr in the engine (the canvas recenters) and the anchor survives save/reload (anchor="ctr" in the reloaded bytes)' },
    probe: async (page) => {
      await armedFrame(page);
      await L.click(page, 'cmd-align-top');
      L.assert((await L.slide(page)).shapes_detail[0].anchor === 't', 'the anchor anchor is t first');
      await L.click(page, 'cmd-align-middle');
      await anchorProved(page, 'ctr');
    },
  },
  {
    meta: { key: 'Home:cmd-align-bottom', verdict: 'proved', effect: 'text frame unanchored — one align-bottom click — the shape\'s bodyPr anchor is b in the engine, the canvas paints the text at the frame\'s bottom edge, and the anchor survives save/reload (anchor="b" in the reloaded bytes)' },
    probe: async (page) => {
      await armedFrame(page);
      await L.click(page, 'cmd-align-bottom');
      await anchorProved(page, 'b');
    },
  },
  // The distribute plane: the bar button is the shapes' own multi-select verb — the
  // current-slide selection spreads with EVEN GAPS across the selection bounding box
  // (the extremes pin to its edges; real geometry on the model's bounds, no stub).
  {
    meta: { key: 'Home:cmd-distribute-h', verdict: 'proved', effect: 'three shapes placed unevenly (x 1/2.5/7 in) and multi-selected — one distribute-h click — the shapes\' x positions sit at 1/4/7 in the engine (even gaps across the selection bounding box); a one-shape selection refuses honestly' },
    probe: async (page) => {
      const trio = await armedTrio(page);
      L.assert(trio.distributedBefore, `the shapes start unevenly (${trio.xs.join(', ')})`);
      // the honest boundary: one shape cannot distribute
      await L.setup(page, 'select 2');
      const st = await L.click(page, 'cmd-distribute-h');
      L.assert((st || '').includes('at least two'),
        `a one-shape selection refuses honestly (${String(st).slice(0, 80)})`);
      await L.setup(page, 'select all');
      await L.click(page, 'cmd-distribute-h');
      const xs = (await L.slide(page)).shapes_detail.map((s) => s.x_in);
      L.assert(nearIn(xs[0], 1) && nearIn(xs[1], 4) && nearIn(xs[2], 7),
        `the x positions spread evenly over the bbox (1/4/7 in, got ${xs.join('/')})`);
      const gaps = [xs[1] - xs[0] - trio.w, xs[2] - xs[1] - trio.w];
      L.assert(nearIn(gaps[0], gaps[1]),
        `the gaps are even (${gaps.map((g) => g.toFixed(3)).join(' vs ')} in)`);
    },
  },
  {
    meta: { key: 'Home:cmd-distribute-v', verdict: 'proved', effect: 'three shapes placed unevenly (y 1/2/5.6 in) and multi-selected — one distribute-v click — the shapes\' y positions sit at 1/3.3/5.6 in the engine (even gaps across the selection bounding box)' },
    probe: async (page) => {
      const trio = await armedTrio(page);
      L.assert(trio.unevenY, `the shapes start unevenly (${trio.ys.join(', ')})`);
      await L.click(page, 'cmd-distribute-v');
      const ys = (await L.slide(page)).shapes_detail.map((s) => s.y_in);
      L.assert(nearIn(ys[0], 1) && nearIn(ys[1], 3.3) && nearIn(ys[2], 5.6),
        `the y positions spread evenly over the bbox (1/3.3/5.6 in, got ${ys.join('/')})`);
      const gaps = [ys[1] - ys[0] - trio.h, ys[2] - ys[1] - trio.h];
      L.assert(nearIn(gaps[0], gaps[1]),
        `the gaps are even (${gaps.map((g) => g.toFixed(3)).join(' vs ')} in)`);
    },
  },

  // ── Home > drawing: the shape verb + the unwired gallery + the arrange sibling ──
  {
    meta: { key: 'Home:cmd-shapes', verdict: 'proved', effect: 'blank slide — one Shapes click — the engine holds a textbox shape filled #4f81bd (the palette fill) with real bounds and it is selected' },
    probe: async (page) => {
      await L.reset(page);
      await L.tab(page, 'Home');
      L.assert((await L.slide(page)).shapes_detail.length === 0, 'the slide starts empty');
      await L.click(page, 'cmd-shapes');
      const sh = (await L.slide(page)).shapes_detail[0];
      L.assert(sh && sh.kind === 'textbox', `a shape landed (${sh && sh.kind})`);
      L.assert(sh.fill === '#4f81bd', `the palette fill landed (${sh.fill})`);
      L.assert(sh.w_in > 0 && sh.h_in > 0, 'the shape has real bounds');
      L.assert((await L.selection(page)).count === 1, 'the insert selects the new shape');
    },
  },
  // The quick-style gallery: named presets over the shape's own `effect` field
  // (a:effectLst shadow/glow/reflection — the field the model carries, the engine
  // writes and re-reads, so a preset survives save/reload through the plain bytes).
  // The bar button carries no argument slot, so one click CYCLES the gallery
  // (none → subtle → glow → reflection → none); the canvas paints the preset's shadow.
  {
    meta: { key: 'Home:cmd-quick-styles', verdict: 'proved',
      effect: 'plain shape selected — one Quick Styles click — the engine holds the gallery\'s subtle preset (a:effectLst outerShdw dx 38100 / dy 25400 / #7F7F7F in the shape\'s own effect field), the canvas paints the offset shadow strip, the cycle walks glow → reflection, the preset survives save/reload, and the cycle closes on none (the effect record cleared)' },
    probe: async (page) => {
      await L.reset(page);
      await L.setup(page, 'insert shape'); // the filled rect, auto-selected
      await L.tab(page, 'Home');
      const sh = (await L.slide(page)).shapes_detail[0];
      L.assert(sh.effect === null, `the shape starts style-less (${JSON.stringify(sh.effect)})`);
      const shadow0 = await shapeShadowInk(page, sh);
      L.assert(shadow0 === 0, `no shadow paints at the start (${shadow0} px)`);
      await L.setup(page, 'select 2'); // the shadow census dismissed the selection
      await L.click(page, 'cmd-quick-styles');
      const e1 = (await L.slide(page)).shapes_detail[0].effect;
      L.assert(e1 && e1.shadow && e1.shadow.dx_emu === 38100 && e1.shadow.dy_emu === 25400
        && e1.shadow.color === '#7F7F7F',
        `the subtle preset landed in the engine (${JSON.stringify(e1)})`);
      const shadow1 = await shapeShadowInk(page, sh);
      L.assert(shadow1 > shadow0,
        `the canvas paints the offset shadow (${shadow0} → ${shadow1} px)`);
      await L.setup(page, 'select 2');
      await L.click(page, 'cmd-quick-styles');
      L.assert(((await L.slide(page)).shapes_detail[0].effect || {}).glow,
        'the cycle reaches the glow preset');
      await L.setup(page, 'select 2');
      await L.click(page, 'cmd-quick-styles');
      const e3 = (await L.slide(page)).shapes_detail[0].effect;
      L.assert(e3 && e3.reflection && !e3.shadow && !e3.glow,
        `the cycle reaches the reflection preset (${JSON.stringify(e3)})`);
      await L.setup(page, 'reload');
      const back = (await L.slide(page)).shapes_detail[0].effect;
      L.assert(back && back.reflection && !back.shadow && !back.glow,
        `the preset survives save/reload through the shape's own effect field (${JSON.stringify(back)})`);
      await L.setup(page, 'select 2'); // the reload reopens with an empty selection
      await L.click(page, 'cmd-quick-styles');
      L.assert((await L.slide(page)).shapes_detail[0].effect === null,
        'the cycle closes on none — the effect record cleared from the engine');
    },
  },
  {
    meta: { key: 'Home:cmd-arrange', verdict: 'proved', effect: 'two shapes, the FIRST selected — one arrange click — the engine\'s shape Vec order swaps (the selection is brought forward one z-index)' },
    probe: async (page) => {
      await L.reset(page);
      await L.setup(page, 'insert textbox', 'insert shape'); // shapes #2, #3 (#3 selected)
      await L.setup(page, 'select 2');
      await L.tab(page, 'Home');
      const ids0 = (await L.slide(page)).shapes_detail.map((s) => s.id);
      L.assert(ids0.join(',') === '2,3', `shape 2 is the bottom of the z-order (${ids0})`);
      await L.click(page, 'cmd-arrange');
      const ids = (await L.slide(page)).shapes_detail.map((s) => s.id);
      L.assert(ids.join(',') === '3,2', `the z-order swapped (${ids})`);
    },
  },

  // ── Home > slideshow: the player plane, for real ──
  // Start Slideshow raises the FULL-SCREEN player surface (lib.rs's Player component —
  // fixed inset-0, black, the slide painted through the app's one raster seam) staged on
  // the current slide; a click on the surface stages the next slide; Esc exits and lands
  // the editor on the slide the show stopped on.
  {
    meta: { key: 'Home:cmd-start-slideshow', verdict: 'proved',
      effect: 'the 3-slide fixture deck — one Start Slideshow click raises the full-screen player (.player, fixed inset-0 over the editor): the player probe reads active=true staged on slide 1 of 3 and the player canvas really painted the slide (non-black ink), one click on the surface stages slide 2 (probe: slide 2, still active), and Esc exits (active=false, the surface is gone, the editor lands on the slide the show stopped on)' },
    probe: async (page) => {
      await L.reset(page);
      await L.setup(page, 'fixture');
      L.assert((await L.deck(page)).slide_count === 3, 'the fixture deck is live (3 slides)');
      L.assert(await page.locator('.player').count() === 0, 'no player surface before the command');
      await L.tab(page, 'Home');
      const st = await L.click(page, 'cmd-start-slideshow');
      L.assert((st || '').startsWith('startPresentation ok'),
        `the show is live (${String(st).slice(0, 80)})`);
      const pane = page.locator('.player');
      L.assert(await pane.count() === 1, 'the full-screen player surface is in the DOM');
      const p0 = await L.probe(page, 'player');
      L.assert(p0.active === true && p0.slide === 1 && p0.count === 3,
        `the player is staged on slide 1 of 3 (${p0.slide}/${p0.count})`);
      const painted = await page.evaluate(() => {
        const c = document.querySelector('.player-canvas');
        if (!c || !c.width || !c.height) return 0;
        const d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data;
        let n = 0;
        for (let i = 0; i < d.length; i += 4) if (d[i] || d[i + 1] || d[i + 2]) n++;
        return n;
      });
      L.assert(painted > 0, `the player canvas really painted the slide (${painted} non-black px)`);
      await pane.click();
      await page.waitForTimeout(200);
      const p1 = await L.probe(page, 'player');
      L.assert(p1.active === true && p1.slide === 2, `the click staged slide 2 (${p1.slide})`);
      await page.keyboard.press('Escape');
      await page.waitForTimeout(200);
      const p2 = await L.probe(page, 'player');
      L.assert(p2.active === false, 'Esc exits the show (active=false)');
      L.assert(await page.locator('.player').count() === 0, 'the player surface is gone');
      L.assert((await L.slide(page)).index === 1,
        'the editor landed on the slide the show stopped on (slide 2)');
    },
  },
  // The find/replace plane: the bar buttons are the one-click dispatches, and the
  // term/with pair rides the app's own find bar (two inputs under the command bar —
  // richer bar surfaces are app DOM). Find builds a REAL cursor over the deck-wide
  // matches and SELECTS the stop's shape (the visible hit); a repeat click advances
  // the cursor (find-next). Replace rewrites every hit in the engine and persists.
  {
    meta: { key: 'Home:cmd-find', verdict: 'proved',
      effect: 'two text frames carrying "Text Box", the term typed in the app\'s find bar — one Find click SELECTS the first hit (shape 2, the cursor probe names hit 1 of 2), the next click advances the cursor to shape 3 (hit 2 of 2) — the hits are really selected in the engine, never a silent no-op' },
    probe: async (page) => {
      await L.reset(page);
      await L.setup(page, 'insert textbox', 'insert textbox');
      await L.tab(page, 'Home');
      await page.fill('#find-term', 'text');
      await L.setup(page, 'select none');
      L.assert((await L.selection(page)).count === 0, 'the search starts with no hit selected');
      await L.click(page, 'cmd-find');
      const sel1 = await L.selection(page);
      L.assert(sel1.ids.includes('2') && sel1.count === 1,
        `the first hit is selected in the engine (${JSON.stringify(sel1.ids)})`);
      const c1 = await L.probe(page, 'find');
      L.assert(c1.active && c1.term === 'text' && c1.hits === 2 && c1.pos === 1 && c1.shape === '2',
        `the cursor sits on hit 1 of 2 (${JSON.stringify(c1)})`);
      await L.click(page, 'cmd-find');
      const sel2 = await L.selection(page);
      L.assert(sel2.ids.includes('3') && sel2.count === 1,
        `find-next advances to shape 3 (${JSON.stringify(sel2.ids)})`);
      const c2 = await L.probe(page, 'find');
      L.assert(c2.hits === 2 && c2.pos === 2 && c2.shape === '3',
        `the cursor advanced to hit 2 (${JSON.stringify(c2)})`);
    },
  },
  {
    meta: { key: 'Home:cmd-replace', verdict: 'proved',
      effect: 'two text frames carrying "Text Box", term "text" / with "prose" in the app\'s find bar — one Replace click rewrites every hit in the engine (both runs become "prose Box"), the find cursor drops with the text it pointed at, and the rewrite persists through save/reload (the reloaded bytes carry "prose Box")' },
    probe: async (page) => {
      await L.reset(page);
      await L.setup(page, 'insert textbox', 'insert textbox');
      await L.tab(page, 'Home');
      await page.fill('#find-term', 'text');
      await page.fill('#find-with', 'prose');
      const st = await L.click(page, 'cmd-replace');
      L.assert((st || '').startsWith('replace ok'),
        `the rewrite ran (${String(st).slice(0, 80)})`);
      const texts = (await L.slide(page)).shapes_detail.map((s) => s.text);
      L.assert(texts.join('|') === 'prose Box|prose Box',
        `both runs rewritten in the engine (${texts.join('|')})`);
      L.assert((await L.probe(page, 'find')).active === false,
        'the find cursor dropped with the text it pointed at');
      await L.setup(page, 'reload');
      const back = (await L.slide(page)).shapes_detail.map((s) => s.text);
      L.assert(back.join('|') === 'prose Box|prose Box',
        `the rewrite persists through save/reload (${back.join('|')})`);
    },
  },

  // ── Home > zoom: the fit-width fit ──
  {
    meta: { key: 'Home:cmd-fit-to-width', verdict: 'proved', effect: 'one click — the layout zoom equals the viewport WIDTH fit the command implements and the canvas fits the window\'s width' },
    probe: async (page) => {
      await L.reset(page);
      await L.tab(page, 'Home');
      await L.choose(page, 'cmd-zoom-level', '50').catch(() => {}); // move off the fit first
      const [vw] = await page.evaluate(() => [window.innerWidth]);
      const l0 = await L.layout(page);
      // the command's own fit math: 90% of the viewport width over the slide's pixel width
      const fit = Math.round(Math.min(400, Math.max(10, ((vw * 0.9) * 100) / (l0.slide_in[0] * 96))));
      await L.click(page, 'cmd-fit-to-width');
      const l = await L.layout(page);
      L.assert(l.zoom === fit, `the engine zoom is the width fit (${l.zoom} vs computed ${fit})`);
      L.assert(l.canvas_px[0] > 0 && l.canvas_px[0] <= vw + 1,
        `the canvas fits the window width (${l.canvas_px[0]} px ≤ ${vw + 1})`);
    },
  },

  // ── Insert: the spec's own tab — the wired inserters + the external-service refusals ──
  {
    meta: { key: 'Insert:cmd-insert-new-slide', verdict: 'proved', effect: 'blank deck — one Insert-tab New Slide click — the engine holds 2 slides, the new one empty and current (the insert tab\'s twin of the home verb)' },
    probe: async (page) => {
      await L.reset(page);
      await L.tab(page, 'Insert');
      await L.click(page, 'cmd-insert-new-slide');
      const d = await L.deck(page);
      L.assert(d.slide_count === 2, `the deck holds 2 slides (${d.slide_count})`);
      L.assert(d.current === 1, 'the new slide is current');
      L.assert(d.slides[1].shapes === 0, 'the new slide is empty');
    },
  },
  {
    meta: { key: 'Insert:cmd-insert-table', verdict: 'proved', effect: 'blank slide — one Table click — the engine holds a table shape (2×2 cells, 3.0×1.6 in) and it is selected' },
    probe: async (page) => {
      await L.reset(page);
      await L.tab(page, 'Insert');
      await L.click(page, 'cmd-insert-table');
      const sh = (await L.slide(page)).shapes_detail[0];
      L.assert(sh && sh.kind === 'table', `a table landed (${sh && sh.kind})`);
      L.assert(Math.abs(sh.w_in - 3.0) < 0.01 && Math.abs(sh.h_in - 1.6) < 0.01,
        `the table is 3.0×1.6 in (${sh.w_in}×${sh.h_in})`);
      L.assert((await L.selection(page)).count === 1, 'the insert selects the table');
    },
  },
  {
    meta: { key: 'Insert:cmd-insert-connector-bent', verdict: 'proved', effect: 'blank slide — one Bent Connector click — the engine holds a bentConnector3 with an end arrow and the 2.25 pt default stroke' },
    probe: async (page) => {
      await L.reset(page);
      await L.tab(page, 'Insert');
      await L.click(page, 'cmd-insert-connector-bent');
      const sh = (await L.slide(page)).shapes_detail[0];
      L.assert(sh && sh.kind === 'connector', `a connector landed (${sh && sh.kind})`);
      L.assert(sh.connector_type === 'bentConnector3', `the bent geometry (${sh.connector_type})`);
      L.assert(sh.end_arrow === true && sh.start_arrow === false, 'end arrow only');
      L.assert(sh.line_width_emu === 28575, `the 2.25 pt stroke (${sh.line_width_emu} EMU)`);
    },
  },
  {
    meta: { key: 'Insert:cmd-insert-connector-curved', verdict: 'proved', effect: 'blank slide — one Curved Connector click — the engine holds a curvedConnector3 with an end arrow and the 2.25 pt default stroke' },
    probe: async (page) => {
      await L.reset(page);
      await L.tab(page, 'Insert');
      await L.click(page, 'cmd-insert-connector-curved');
      const sh = (await L.slide(page)).shapes_detail[0];
      L.assert(sh && sh.kind === 'connector', `a connector landed (${sh && sh.kind})`);
      L.assert(sh.connector_type === 'curvedConnector3', `the curved geometry (${sh.connector_type})`);
      L.assert(sh.end_arrow === true, 'end arrow only');
    },
  },
  {
    meta: { key: 'Insert:cmd-insert-picture', verdict: 'proved', effect: 'blank slide — one Picture click — the engine holds a picture shape carrying real embedded PNG bytes (2.4×1.8 in) and it is selected' },
    probe: async (page) => {
      await L.reset(page);
      await L.tab(page, 'Insert');
      await L.click(page, 'cmd-insert-picture');
      const sh = (await L.slide(page)).shapes_detail[0];
      L.assert(sh && sh.kind === 'picture', `a picture landed (${sh && sh.kind})`);
      L.assert(Math.abs(sh.w_in - 2.4) < 0.01 && Math.abs(sh.h_in - 1.8) < 0.01,
        `the picture is 2.4×1.8 in (${sh.w_in}×${sh.h_in})`);
      L.assert((await L.selection(page)).count === 1, 'the insert selects the picture');
    },
  },
  {
    meta: { key: 'Insert:cmd-insert-wordart', verdict: 'proved', effect: 'blank slide — one WordArt click — the engine holds a text box whose run reads "WordArt" at 40 pt in #1f3864 and it is selected' },
    probe: async (page) => {
      await L.reset(page);
      await L.tab(page, 'Insert');
      await L.click(page, 'cmd-insert-wordart');
      const sh = (await L.slide(page)).shapes_detail[0];
      L.assert(sh && sh.kind === 'textbox', `a text box landed (${sh && sh.kind})`);
      const r = sh.runs[0];
      L.assert(r.text === 'WordArt', `the run carries the WordArt text (${r.text})`);
      L.assert(r.font_pt === 40, `at 40 pt (${r.font_pt})`);
      L.assert(r.color === '#1f3864', `in #1f3864 (${r.color})`);
    },
  },
  {
    meta: { key: 'Insert:cmd-insert-date-time', verdict: 'proved', effect: 'blank slide — one Date & Time click — the engine holds a text box whose run carries today\'s UTC date (ISO y-m-d) at 14 pt in #595959' },
    probe: async (page) => {
      await L.reset(page);
      await L.tab(page, 'Insert');
      await L.click(page, 'cmd-insert-date-time');
      const r = (await L.slide(page)).shapes_detail[0].runs[0];
      L.assert(/^\d{4}-\d{2}-\d{2}$/.test(r.text), `the run carries an ISO date (${r.text})`);
      const today = new Date().toISOString().slice(0, 10);
      const yday = new Date(Date.now() - 86400000).toISOString().slice(0, 10);
      L.assert(r.text === today || r.text === yday, `the date is today's UTC day (${r.text})`);
      L.assert(r.font_pt === 14 && r.color === '#595959', `at 14 pt in #595959 (${r.font_pt}, ${r.color})`);
    },
  },
  {
    meta: { key: 'Insert:cmd-insert-slide-number', verdict: 'proved', effect: 'blank deck — one Slide Number click — the engine holds a text box whose run carries the VIEWED slide\'s number ("1" on slide 1) at 14 pt' },
    probe: async (page) => {
      await L.reset(page);
      await L.tab(page, 'Insert');
      await L.click(page, 'cmd-insert-slide-number');
      const r = (await L.slide(page)).shapes_detail[0].runs[0];
      L.assert(r.text === '1', `the run carries the slide number (${r.text})`);
      L.assert(r.font_pt === 14 && r.color === '#595959', `at 14 pt in #595959 (${r.font_pt}, ${r.color})`);
    },
  },
  {
    meta: { key: 'Insert:cmd-insert-symbol', verdict: 'proved', effect: 'blank slide — one Symbol click — the engine holds a text box whose run carries the Ω glyph (U+03A9) at 28 pt in #1f1f1f' },
    probe: async (page) => {
      await L.reset(page);
      await L.tab(page, 'Insert');
      await L.click(page, 'cmd-insert-symbol');
      const r = (await L.slide(page)).shapes_detail[0].runs[0];
      L.assert(r.text === 'Ω', `the run carries the glyph (${r.text})`);
      L.assert(r.font_pt === 28 && r.color === '#1f1f1f', `at 28 pt in #1f1f1f (${r.font_pt}, ${r.color})`);
    },
  },
  {
    meta: { key: 'Insert:cmd-insert-icons', verdict: 'proved', effect: 'blank deck — one Icons click — the built-in catalog serves the insert: the engine holds a picture shape carrying the default icon\'s geometry (name "Icon: star", prst star5, a real code-native PNG, its catalog paths riding the shape) and it is selected with one undo entry; the catalog exposes >= 12 named icons' },
    probe: async (page) => {
      await L.reset(page);
      // The catalog is the ground truth: >= 12 named icons, star first (the honest
      // default when no icon is chosen).
      const cat = await L.probe(page, 'icons');
      L.assert(cat.count >= 12, `the built-in catalog exposes >= 12 named icons (${cat.count})`);
      L.assert(cat.default === 'star' && cat.names[0] === 'star', 'no choice means the first catalog icon (star)');
      await L.tab(page, 'Insert');
      const st = await L.click(page, 'cmd-insert-icons');
      L.assert((st || '').startsWith('insertIcon ok — star icon ('), `the click serves the catalog's default (${String(st).slice(0, 60)})`);
      const sh = (await L.slide(page)).shapes_detail[0];
      L.assert(sh && sh.kind === 'picture', `a shape landed (${sh && sh.kind})`);
      L.assert(sh.name === 'Icon: star', `the shape carries the icon's marker name (${sh.name})`);
      L.assert(sh.icon === 'star', `the shape names its icon (${sh.icon})`);
      L.assert(sh.prst === 'star5', `the shape carries the icon's preset geometry (${sh.prst})`);
      L.assert(sh.icon_commands >= 20, `the icon's real path data rides the engine (${sh.icon_commands} commands)`);
      L.assert(sh.png === true && sh.png_px[0] === 128 && sh.png_px[1] === 128,
        `the icon geometry is in the shape as a real PNG (${sh.png_px && sh.png_px.join('x')})`);
      L.assert((await L.selection(page)).count === 1, 'the insert selects the icon shape');
      L.assert((await L.render(page)).undo_depth === 1, 'one undo entry for the insert');
    },
  },
  refused('Insert:cmd-insert-3d', 'cmd-insert-3d', 'Insert', 'insert3dModel',
    '3D models are an external service plane',
    'GAP: insert-3d — 3D models need a stocked model catalog + a 3D raster path, neither wired (the named refusal) — the probe asserts the honest refusal and an untouched empty slide'),
  refused('Insert:cmd-insert-online-picture', 'cmd-insert-online-picture', 'Insert', 'insertOnlinePicture',
    'online pictures are an external service plane',
    'GAP: insert-online-picture — a stock-image search over the network; no service is wired (the named refusal) — the probe asserts the honest refusal and an untouched empty slide'),
  refused('Insert:cmd-insert-photo-album', 'cmd-insert-photo-album', 'Insert', 'insertPhotoAlbum',
    'a photo album composes pictures from the local disk or a stock service',
    'GAP: insert-photo-album — neither the disk-picker plane nor a stock service is wired (the named refusal) — the probe asserts the honest refusal and an untouched empty slide'),
  refused('Insert:cmd-insert-link', 'cmd-insert-link', 'Insert', 'insertLink',
    'hyperlinks need a slide relationship part',
    'GAP: insert-link — hyperlinks ride a slide relationship part (r:id on the run) and the presentation writer emits no relationship parts yet (the named refusal) — the probe asserts the honest refusal and an untouched empty slide'),
  refused('Insert:cmd-insert-header-footer', 'cmd-insert-header-footer', 'Insert', 'insertHeaderFooter',
    'headers/footers in the slide-master/layout placeholders',
    'GAP: insert-header-footer — decks keep headers/footers in master/layout placeholder parts this editor neither parses nor writes (the named refusal) — the probe asserts the honest refusal and an untouched empty slide'),
  refused('Insert:cmd-insert-video', 'cmd-insert-video', 'Insert', 'insertVideo',
    'video needs a media file picker',
    'GAP: insert-video — no media picker/stocked library and no media relationship part is wired (the named refusal) — the probe asserts the honest refusal and an untouched empty slide'),
  refused('Insert:cmd-insert-audio', 'cmd-insert-audio', 'Insert', 'insertAudio',
    'audio needs a media file picker',
    'GAP: insert-audio — no media picker/stocked library and no media relationship part is wired (the named refusal) — the probe asserts the honest refusal and an untouched empty slide'),
  refused('Insert:cmd-insert-equation', 'cmd-insert-equation', 'Insert', 'insertEquation',
    'equations are OMML math runs',
    'GAP: insert-equation — OMML math runs have no carrier in this editor\'s flat TextBody (the named refusal) — the probe asserts the honest refusal and an untouched empty slide'),

  // ── Design: the theme presets + the background color combos + bg-reset ──
  ...[
    ['Design:cmd-theme-standard', 'cmd-theme-standard', 'Office Standard', '#4472C4'],
    ['Design:cmd-theme-dark', 'cmd-theme-dark', 'Office Dark', '#2F2F2F'],
    ['Design:cmd-theme-gradient', 'cmd-theme-gradient', 'Office Gradient', '#70AD47'],
    ['Design:cmd-theme-modern', 'cmd-theme-modern', 'Office Modern', '#ED7D31'],
  ].map(([key, id, name, accent1]) => ({
    meta: { key, verdict: 'proved', effect: `one ${id} click — the engine deck carries the theme {name ${name}, accent1 ${accent1}} (the 12-color scheme's identity slot)` },
    probe: async (page) => {
      await L.reset(page);
      await L.tab(page, 'Design');
      L.assert((await L.deck(page)).theme === null, 'the blank deck carries no theme');
      await L.click(page, id);
      const t = (await L.deck(page)).theme;
      L.assert(t && t.name === name, `the deck theme is ${name} (${t && t.name})`);
      L.assert(t.accent1 === accent1, `accent1 carries the identity (${t.accent1})`);
    },
  })),
  {
    meta: { key: 'Design:cmd-bg-reset', verdict: 'proved', effect: 'background solid via a click, then bg-reset — the slide background record is GONE from the engine again (the inherited default)' },
    probe: async (page) => {
      await L.reset(page);
      await L.tab(page, 'Design');
      await L.click(page, 'cmd-bg-solid'); // deterministic anchor: a real background exists
      L.assert((await L.slide(page)).background !== null, 'the anchor background landed');
      await L.click(page, 'cmd-bg-reset');
      L.assert((await L.slide(page)).background === null,
        'the background record is gone (the inherited default)');
    },
  },
  {
    meta: { key: 'Design:cmd-bg-color', verdict: 'proved', effect: 'select value=#70ad47 — the engine holds the slide background {type Solid, color #70AD47} (the palette value, normalized)' },
    probe: async (page) => {
      await L.reset(page);
      await L.tab(page, 'Design');
      L.assert((await L.slide(page)).background === null, 'the slide starts with no background record');
      await L.choose(page, 'cmd-bg-color', '#70ad47');
      const bg = (await L.slide(page)).background;
      L.assert(bg && bg.type === 'Solid', `a solid background landed (${bg && bg.type})`);
      L.assert(bg.color === '#70AD47', `in the picked color (${bg.color})`);
    },
  },
  {
    meta: { key: 'Design:cmd-bg-color-start', verdict: 'proved', effect: 'select value=#2f5496 — the engine holds a Gradient background whose FIRST stop is #2F5496 (the end stop auto-filled white)' },
    probe: async (page) => {
      await L.reset(page);
      await L.tab(page, 'Design');
      await L.choose(page, 'cmd-bg-color-start', '#2f5496');
      const bg = (await L.slide(page)).background;
      L.assert(bg && bg.type === 'Gradient', `a gradient background landed (${bg && bg.type})`);
      L.assert(bg.gradient_stops && bg.gradient_stops[0].color === '#2F5496',
        `the start stop carries the picked color (${bg.gradient_stops && bg.gradient_stops[0].color})`);
      L.assert(bg.gradient_stops[1].color === '#ffffff', 'the end stop auto-filled white');
    },
  },
  {
    meta: { key: 'Design:cmd-bg-color-end', verdict: 'proved', effect: 'select value=#ed7d31 — the engine holds a Gradient background whose SECOND stop is #ED7D31 (the start stop auto-filled white)' },
    probe: async (page) => {
      await L.reset(page);
      await L.tab(page, 'Design');
      await L.choose(page, 'cmd-bg-color-end', '#ed7d31');
      const bg = (await L.slide(page)).background;
      L.assert(bg && bg.type === 'Gradient', `a gradient background landed (${bg && bg.type})`);
      L.assert(bg.gradient_stops && bg.gradient_stops[1].color === '#ED7D31',
        `the end stop carries the picked color (${bg.gradient_stops && bg.gradient_stops[1].color})`);
      L.assert(bg.gradient_stops[0].color === '#ffffff', 'the start stop auto-filled white');
    },
  },

  // ── Transitions: the effect palette, the duration steps, advance, apply-to-all ──
  ...[
    ['Transitions:cmd-effect-push', 'cmd-effect-push', 'Push'],
    ['Transitions:cmd-effect-wipe', 'cmd-effect-wipe', 'Wipe'],
    ['Transitions:cmd-effect-split', 'cmd-effect-split', 'Split'],
    ['Transitions:cmd-effect-reveal', 'cmd-effect-reveal', 'Reveal'],
    ['Transitions:cmd-effect-checker', 'cmd-effect-checker', 'Checker'],
    ['Transitions:cmd-effect-zoom', 'cmd-effect-zoom', 'Zoom'],
    ['Transitions:cmd-effect-morph', 'cmd-effect-morph', 'Morph'],
    ['Transitions:cmd-effect-circle', 'cmd-effect-circle', 'Circle'],
    ['Transitions:cmd-effect-uncover', 'cmd-effect-uncover', 'Uncover'],
    ['Transitions:cmd-effect-cover', 'cmd-effect-cover', 'Cover'],
  ].map(([key, id, variant]) => ({
    meta: { key, verdict: 'proved', effect: `one click — the engine holds the slide transition {${variant}, 1.0 s model default, advance Manual}` },
    probe: async (page) => {
      await L.reset(page);
      await L.tab(page, 'Transitions');
      L.assert((await L.slide(page)).transition === null, 'the slide starts with no transition');
      await L.click(page, id);
      const t = (await L.slide(page)).transition;
      L.assert(t && t.effect === variant, `the engine holds the ${variant} transition (${t && t.effect})`);
      L.assert(t.duration === 1.0, `1.0 s duration (${t.duration})`);
      L.assert(t.advance_mode === 'Manual', `advance on click (${t.advance_mode})`);
    },
  })),
  {
    meta: { key: 'Transitions:cmd-effect-none', verdict: 'proved', effect: 'fade anchor — one effect-none click — the slide transition record is GONE from the engine again' },
    probe: async (page) => {
      await armedTransition(page);
      await L.click(page, 'cmd-effect-none');
      L.assert((await L.slide(page)).transition === null,
        'the transition record is gone from the engine');
    },
  },
  ...[
    ['Transitions:cmd-duration-very-fast', 'cmd-duration-very-fast', 0.25, 'very fast'],
    ['Transitions:cmd-duration-fast', 'cmd-duration-fast', 0.5, 'fast'],
    ['Transitions:cmd-duration-slow', 'cmd-duration-slow', 1.5, 'slow'],
    ['Transitions:cmd-duration-very-slow', 'cmd-duration-very-slow', 3.0, 'very slow'],
  ].map(([key, id, secs, name]) => ({
    meta: { key, verdict: 'proved', effect: `fade anchor — one ${name} click — the slide transition's duration is ${secs} s in the engine` },
    probe: async (page) => {
      const t = await armedTransition(page);
      L.assert(t.duration === 1.0, 'the anchor starts at the 1.0 s default');
      await L.click(page, id);
      const after = (await L.slide(page)).transition;
      L.assert(after && after.duration === secs, `the duration is ${secs} s (${after && after.duration})`);
      L.assert(after.effect === 'Fade', 'the effect survives the re-time');
    },
  })),
  {
    meta: { key: 'Transitions:cmd-duration-normal', verdict: 'proved', effect: 'fade anchor re-timed to 0.25 s — one normal click — the transition\'s duration is back to 1.0 s in the engine' },
    probe: async (page) => {
      await armedTransition(page);
      await L.click(page, 'cmd-duration-very-fast'); // move off the default first
      L.assert((await L.slide(page)).transition.duration === 0.25, 'the anchor re-time landed (0.25 s)');
      await L.click(page, 'cmd-duration-normal');
      L.assert((await L.slide(page)).transition.duration === 1.0, 'the duration is 1.0 s (normal)');
    },
  },
  // The sound plane, for real: the transition sound rides the app's per-slide sound map
  // (the flat engine struct has no field — the app's own map does) and re-emits into the
  // slide part's <p:transition> on save. sound-select opens the app's chooser panel; the
  // stocked pick / typed file path lands on the slide's transition through the chooser's
  // Apply; sound-none clears it. Persistence is proved through the app's OWN serialize →
  // open round-trip (woSetup reload), never through view state alone.
  {
    meta: { key: 'Transitions:cmd-sound-none', verdict: 'proved',
      effect: 'armed with a live Fade transition carrying applause.wav (landed through the chooser\'s own Apply leg) — one No Sound click clears it (the slide probe\'s transition.sound reads null, the status names what it cleared); a second click on the now-silent slide honestly reports nothing to clear with the Fade untouched; the cleared state survives the app\'s save/reload round-trip — the next deck bytes carry no sound' },
    probe: async (page) => {
      await armedTransition(page);
      // arm a real sound first, through the chooser's own path (sound-select's Apply leg)
      await L.click(page, 'cmd-sound-select');
      await page.selectOption('#cmd-sound-stock', 'applause.wav');
      await L.click(page, 'cmd-sound-apply');
      const armed = (await L.slide(page)).transition;
      L.assert(armed && armed.sound === 'applause.wav',
        `the slide carries a sound to clear (${armed && armed.sound})`);
      const st = await L.click(page, 'cmd-sound-none');
      L.assert((st || '').startsWith('setTransitionSoundNone ok'),
        `the clear answered (${String(st).slice(0, 80)})`);
      L.assert((st || '').includes('applause.wav'),
        'the status names what it cleared (was applause.wav)');
      const after = (await L.slide(page)).transition;
      L.assert(after && after.sound === null, `the sound is gone (${after && after.sound})`);
      L.assert(after.effect === 'Fade', 'the Fade transition itself is untouched');
      const st2 = await L.click(page, 'cmd-sound-none');
      L.assert((st2 || '').includes('no sound'),
        `the second click is honest about the silence (${String(st2).slice(0, 80)})`);
      L.assert((await L.slide(page)).transition.sound === null,
        'still silent after the second click');
      await L.setup(page, 'reload'); // the app's own serialize → open round-trip
      const reloaded = (await L.slide(page)).transition;
      L.assert(reloaded && reloaded.effect === 'Fade' && reloaded.sound === null,
        'the silence persists through the save/reload round-trip (no sound in the deck bytes)');
    },
  },
  {
    meta: { key: 'Transitions:cmd-sound-select', verdict: 'proved',
      effect: 'armed with a live Fade transition — one Sound click opens the app\'s sound chooser panel (stocked-sound select + file-path box + Apply/Cancel in the DOM); picking a stocked sound (chime.wav) and Apply lands it on the slide\'s transition (the slide probe\'s transition.sound reads it back) and closes the chooser; reopening and typing a file path lands that too; both survive the app\'s save/reload round-trip — the sound is persisted in the deck bytes, not just view state' },
    probe: async (page) => {
      await armedTransition(page);
      L.assert(await page.locator('.sound-chooser').count() === 0,
        'no chooser before the command');
      const st = await L.click(page, 'cmd-sound-select');
      L.assert((st || '').startsWith('setTransitionSound ok'),
        `the chooser opened (${String(st).slice(0, 80)})`);
      L.assert(await page.locator('.sound-chooser').count() === 1,
        'the sound chooser panel is in the DOM');
      const stocked = await page.locator('#cmd-sound-stock option').count();
      L.assert(stocked > 8, `the chooser stocks a real sound list (${stocked} options)`);
      await page.selectOption('#cmd-sound-stock', 'chime.wav');
      await L.click(page, 'cmd-sound-apply');
      let t = (await L.slide(page)).transition;
      L.assert(t && t.sound === 'chime.wav', `the stocked pick landed (${t && t.sound})`);
      L.assert(await page.locator('.sound-chooser').count() === 0,
        'Apply closes the chooser');
      // the other leg: a typed file path rides the exact same field
      await L.click(page, 'cmd-sound-select');
      await page.fill('#sound-path', 'media/my-whoosh.wav');
      await L.click(page, 'cmd-sound-apply');
      t = (await L.slide(page)).transition;
      L.assert(t && t.sound === 'media/my-whoosh.wav',
        `the typed file path landed over the stock pick (${t && t.sound})`);
      await L.setup(page, 'reload'); // the app's own serialize → open round-trip
      const reloaded = (await L.slide(page)).transition;
      L.assert(reloaded && reloaded.effect === 'Fade'
        && reloaded.sound === 'media/my-whoosh.wav',
        `the sound survives the save/reload round-trip (${reloaded && reloaded.sound})`);
    },
  },
  {
    meta: { key: 'Transitions:cmd-advance-click', verdict: 'proved', effect: 'fade anchor re-armed timed (after 5 s) — one advance-click — the transition\'s advance_mode is Manual again in the engine' },
    probe: async (page) => {
      await armedTransition(page);
      await L.choose(page, 'cmd-advance-after', '5'); // move off Manual first
      L.assert((await L.slide(page)).transition.advance_mode === 'Timed',
        'the anchor timed advance landed');
      await L.click(page, 'cmd-advance-click');
      const t = (await L.slide(page)).transition;
      L.assert(t && t.advance_mode === 'Manual', `advance on click again (${t && t.advance_mode})`);
    },
  },
  {
    meta: { key: 'Transitions:cmd-advance-after', verdict: 'proved', effect: 'fade anchor — select value=5 — the transition advances Timed after 5 s in the engine (advance_mode Timed, advance_timing 5)' },
    probe: async (page) => {
      const t = await armedTransition(page);
      L.assert(t.advance_mode === 'Manual', 'the anchor starts advance-on-click');
      await L.choose(page, 'cmd-advance-after', '5');
      const after = (await L.slide(page)).transition;
      L.assert(after && after.advance_mode === 'Timed', `the advance mode is Timed (${after && after.advance_mode})`);
      L.assert(after.advance_timing === 5, `after 5 s (${after.advance_timing})`);
    },
  },
  {
    meta: { key: 'Transitions:cmd-apply-transition-all', verdict: 'proved', effect: '2-slide deck, Fade anchored on slide 1 — one apply-to-all click — EVERY slide row in the engine deck carries the Fade transition' },
    probe: async (page) => {
      await L.reset(page);
      await L.setup(page, 'add-slide'); // two slides; addSlide lands on the new slide 2
      await L.setup(page, 'slide 1');
      await L.tab(page, 'Transitions');
      await L.click(page, 'cmd-effect-fade'); // anchor on slide 1
      L.assert(((await L.deck(page)).slides[0].transition || {}).effect === 'Fade',
        'the anchor Fade is on slide 1');
      await L.click(page, 'cmd-apply-transition-all');
      const rows = (await L.deck(page)).slides;
      L.assert(rows.length === 2, `the deck still holds 2 slides (${rows.length})`);
      for (const [i, r] of rows.entries()) {
        L.assert((r.transition || {}).effect === 'Fade', `slide ${i + 1} carries the Fade transition`);
      }
    },
  },

  // ── Animation: categories, timing, duration, delay on the selected shape's record ──
  ...[
    ['Animation:cmd-anim-entrance', 'entrance', 'appear'],
    ['Animation:cmd-anim-emphasis', 'emphasis', 'pulse'],
    ['Animation:cmd-anim-exit', 'exit', 'disappear'],
    ['Animation:cmd-anim-motion-path', 'path', 'lines'],
  ].map(([key, category, effect]) => ({
    meta: { key, verdict: 'proved', effect: `selected shape — one click — the engine holds the shape's animation record {category ${category}, effect ${effect}, start onClick, 1.0 s, delay 0}` },
    probe: async (page) => {
      await L.reset(page);
      await L.setup(page, 'insert shape');
      await L.tab(page, 'Animation');
      L.assert((await L.slide(page)).animations === 0, 'the slide starts with no animation records');
      await L.click(page, key.replace(/^[^:]+:/, ''));
      const a = (await L.slide(page)).animations_detail[0];
      L.assert(a && a.category === category, `the record's category is ${category} (${a && a.category})`);
      L.assert(a.effect === effect, `with the ${effect} effect (${a.effect})`);
      L.assert(a.target === '2', `the record targets the selected shape (${a.target})`);
      L.assert(a.start === 'onClick' && a.duration === 1.0 && a.delay === 0,
        'the model defaults ride along (onClick, 1.0 s, 0 s)');
    },
  })),
  {
    meta: { key: 'Animation:cmd-anim-none', verdict: 'proved', effect: 'entrance anchor — one anim-none click — the shape\'s animation record is GONE from the engine (0 records)' },
    probe: async (page) => {
      await armedAnimation(page);
      await L.click(page, 'cmd-anim-none');
      const s = await L.slide(page);
      L.assert(s.animations === 0, `the record is gone (${s.animations} records)`);
      L.assert(s.animations_detail.length === 0, 'the animations_detail list is empty');
    },
  },
  // The animation pane, for real: the Pane button toggles the side panel (lib.rs's
  // AnimPane — a view over the slide's animation records, never a mutation of them);
  // the pane lists the CURRENT slide's records and a second click closes it.
  {
    meta: { key: 'Animation:cmd-anim-pane', verdict: 'proved',
      effect: 'armed with a selected shape carrying an entrance animation — one Pane click opens the side panel (.anim-pane in the DOM) titled with the slide it views, and the panel really lists the slide\'s animation record (the record\'s category and target shape are in the pane\'s text); a second click closes it; the engine\'s animation list is untouched throughout — the pane is a view, not a mutation' },
    probe: async (page) => {
      const a = await armedAnimation(page);
      L.assert(await page.locator('.anim-pane').count() === 0,
        'no animation pane before the command');
      const st = await L.click(page, 'cmd-anim-pane');
      L.assert((st || '').startsWith('openAnimationPane ok'),
        `the pane command answered (${String(st).slice(0, 80)})`);
      const pane = page.locator('.anim-pane');
      L.assert(await pane.count() === 1, 'the animation pane is in the DOM');
      const txt = await pane.textContent();
      L.assert((txt || '').includes('Animation Pane'), 'the pane names itself');
      L.assert((txt || '').includes('slide 1'), 'the pane titles the slide it views');
      L.assert((txt || '').includes(a.category) && (txt || '').includes(a.target),
        `the pane lists the slide's animation record (${a.category} on shape ${a.target})`);
      await L.click(page, 'cmd-anim-pane');
      L.assert(await page.locator('.anim-pane').count() === 0,
        'the second click closes the pane');
      const s = await L.slide(page);
      L.assert(s.animations === 1 && s.animations_detail[0].effect === a.effect,
        'the engine\'s animation list is untouched by the pane (1 record)');
    },
  },
  ...[
    ['Animation:cmd-timing-with-previous', 'withPrevious'],
    ['Animation:cmd-timing-after-previous', 'afterPrevious'],
  ].map(([key, start]) => ({
    meta: { key, verdict: 'proved', effect: `entrance anchor — one click — the shape's animation record starts ${start} in the engine` },
    probe: async (page) => {
      const a = await armedAnimation(page);
      L.assert(a.start === 'onClick', 'the anchor starts on click');
      await L.click(page, key.replace(/^[^:]+:/, ''));
      L.assert((await L.slide(page)).animations_detail[0].start === start,
        `the record starts ${start}`);
    },
  })),
  {
    meta: { key: 'Animation:cmd-timing-onclick', verdict: 'proved', effect: 'entrance anchor re-armed with-previous — one timing-onclick — the animation record starts onClick again in the engine' },
    probe: async (page) => {
      await armedAnimation(page);
      await L.click(page, 'cmd-timing-with-previous'); // move off the default first
      L.assert((await L.slide(page)).animations_detail[0].start === 'withPrevious',
        'the anchor re-arm landed (withPrevious)');
      await L.click(page, 'cmd-timing-onclick');
      L.assert((await L.slide(page)).animations_detail[0].start === 'onClick',
        'the record starts onClick again');
    },
  },
  ...[
    ['Animation:cmd-duration-fast', 0.5, 'fast'],
    ['Animation:cmd-duration-slow', 1.5, 'slow'],
    ['Animation:cmd-duration-very-slow', 2.5, 'very slow'],
  ].map(([key, secs, name]) => ({
    meta: { key, verdict: 'proved', effect: `entrance anchor — one ${name} click — the animation record's duration is ${secs} s in the engine` },
    probe: async (page) => {
      const a = await armedAnimation(page);
      L.assert(a.duration === 1.0, 'the anchor starts at the 1.0 s default');
      await L.click(page, key.replace(/^[^:]+:/, ''));
      L.assert((await L.slide(page)).animations_detail[0].duration === secs,
        `the record's duration is ${secs} s`);
    },
  })),
  {
    meta: { key: 'Animation:cmd-duration-normal', verdict: 'proved', effect: 'entrance anchor re-timed to 0.5 s — one normal click — the animation record\'s duration is back to 1.0 s in the engine' },
    probe: async (page) => {
      await armedAnimation(page);
      await L.click(page, 'cmd-duration-fast'); // move off the default first
      L.assert((await L.slide(page)).animations_detail[0].duration === 0.5,
        'the anchor re-time landed (0.5 s)');
      await L.click(page, 'cmd-duration-normal');
      L.assert((await L.slide(page)).animations_detail[0].duration === 1.0,
        'the record\'s duration is 1.0 s (normal)');
    },
  },
  {
    meta: { key: 'Animation:cmd-delay-select', verdict: 'proved', effect: 'entrance anchor — select value=0.25 — the animation record\'s delay is 0.25 s in the engine (was 0)' },
    probe: async (page) => {
      const a = await armedAnimation(page);
      L.assert(a.delay === 0, 'the anchor starts undelayed');
      await L.choose(page, 'cmd-delay-select', '0.25');
      L.assert((await L.slide(page)).animations_detail[0].delay === 0.25,
        'the record\'s delay is 0.25 s');
    },
  },
];

for (const f of FILES) CONTROLS.push(require(path.join(__dirname, f)));
for (const c of CONTROLS_NEW) CONTROLS.push(c);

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
      'presentation-leptos EFFECT results — one probe per command-bar control (the FULL command ' +
      'set the reshaped bar carries: the five scored spec tabs\' 111 visible rows, the file/view ' +
      'survivor verbs, and home\'s arrange sibling). Each probe sets the state the control needs ' +
      'through window.woSetup (the app\'s own op paths), drives the control through the REAL bus ' +
      '(a click / selectOption), and reads the RESULT out of the engine with window.woProbe (deck / ' +
      'slide / selection / shape:<id> / layout / render — theme, runs, paragraphs, animation ' +
      'records included). verdict "proved" = the effect was asserted in the engine; verdict "gap" = ' +
      'the control\'s effect does not exist in this app (an external-service catalog, an unwired ' +
      'model plane, a docserver round-trip on the static gate) and the probe asserts the HONEST ' +
      'refusal instead, with its named reason in the effect text. With WO_DOCSERVER_URL set the ' +
      'file-path controls drive the LIVE docserver and are proved through the real round-trip.',
    );
  }
  console.log(`effect cohort: ${L.passed} asserts passed, ${L.failed} failed, ${controls.length} control(s)`);
  process.exit(broken || L.failed ? 1 : 0);
})().catch((e) => { console.error('EFFECTS runtime error —', e.message); process.exit(2); });
