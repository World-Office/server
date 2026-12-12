'use strict';
// effects.cjs — THE pdf-leptos effect cohort: one probe per command-bar control
// (20), each of which (1) sets the state the control needs through window.woSetup, (2)
// drives the control through the REAL bus (a click / a selectOption / the page-canvas
// click the tools arm), and (3) reads the RESULT out of the engine with window.woProbe —
// never out of the status string alone.
//
// The 17 fluid controls live in their own gate/<name>.cjs files (standalone-runnable);
// the remaining 3 (the docserver round-trips save/exportPdf/exportPng) are defined here.
// With WO_DOCSERVER_URL set they drive the LIVE docserver (save + annotated-pdf export are
// proved through the real conversion round-trip; png export quotes the server's own
// UnsupportedFormat answer — no pdf→png pair exists); without it they assert the honest
// refusal, exactly as the static gate always has. The full run writes
// gate/effect-results.json — sorted keys, static strings, no timestamps — the file the
// multi-editor-truth ledger consumes.
//
//   usage:  node gate/effects.cjs <served-url> [Annotate:cmd-toggle-stamp ...]  (filter = skip the results write)

const path = require('node:path');
const L = require('./effect-lib.cjs');

// ── the standalone controls ──────────────────────────────────────────────────────────────
const FILES = [
  'new-document.cjs',
  'tool-highlight.cjs', 'tool-strikeout.cjs', 'tool-underline.cjs',
  'tool-textnote.cjs', 'tool-stamp.cjs', 'tool-freetext.cjs',
  'delete-annotation.cjs', 'clear-annotations.cjs',
  'zoom.cjs', 'zoom-in.cjs', 'zoom-out.cjs', 'next-page.cjs', 'prev-page.cjs',
  'toggle-thumbnails.cjs',
  'undo.cjs', 'redo.cjs',
];

// ── the inline controls ──────────────────────────────────────────────────────────────────

// The docserver-dependent file verbs: on the static gate the refusal IS the honest
// behavior — the probe asserts the refusal names the real boundary and the MODEL is
// untouched, then records the control as an honest gap (verdict "gap").
// ── the File verbs: docserver round-trips (X-DOCSERVER) ──────────────────────────────────
// With WO_DOCSERVER_URL set (and the /health preflight green) the control drives the LIVE
// docserver and asserts the real effect; without it the honest refusal is the whole verdict
// — the same assertions the static gate has always made. The docserver-backed controls run
// on their own bridged fresh page (see effect-lib.cjs) so the shared page stays untouched.
const DS = L.DOCSERVER_URL;

// The shared-page honest refusal (no docserver): the seeded model is live, the app refuses
// truthfully, and the model is untouched. Byte-for-byte the pre-X-DOCSERVER probe.
const fileRefusal = (id, refusal) => async (page) => {
  await L.reset(page);
  await L.setup(page, 'place highlight 300 417');
  await L.tab(page, 'File');
  const d = await L.doc(page);
  L.assert(d.annotations === 2, `the seeded model is live (${d.annotations} annotations)`);
  await L.drainRenders(page);
  const st = await L.click(page, id, 15000);
  L.assert((st || '').startsWith(refusal), `the honest refusal names the boundary (${String(st).slice(0, 80)})`);
  const after = await L.doc(page);
  L.assert(after.page_count === 2 && after.annotations === 2,
    'the model is untouched by the refused command');
};

// File > Save through the LIVE docserver: the docserver document the app booted from
// (?doc_id=, seeded with the fixture pdf) receives the ANNOTATED pdf the app produces by
// its own pdf → wo-pdf-document → merge → pdf round-trip through the live conversion
// service, and the persisted bytes re-open in the engine.
const cmdSaveDs = async (page, L2, base) => {
  const browser = page.context().browser();
  const fixture = require('node:fs').readFileSync(
    require('node:path').join(__dirname, '..', 'tests', 'fixture', 'sample.pdf'));
  const docId = await L.docserverDoc(page.context(), fixture);
  const { ctx, page: p } = await L.docserverPage(browser, base);
  try {
    // the pdf cohort's served base already carries ?doc=sample.pdf, and `doc` wins the
    // shell's fixed boot order — strip it so ?doc_id= actually reaches the docclient boot.
    const root = base.split('?')[0];
    await L.open(p, `${root}?doc_id=${encodeURIComponent(docId)}`);
    L.assert((await L.status(p)).includes('docserver document'),
      `the app booted from the live docserver document (status: ${String(await L.status(p)).slice(0, 90)})`);
    await L.setup(p, 'place highlight 300 417');
    const d = await L.doc(p);
    L.assert(d.annotations === 2, `the edit is live in the engine (${d.annotations} annotations)`);
    await L.drainRenders(p);
    await L.tab(p, 'File');
    const st = await L.click(p, 'cmd-save', 30000);
    L.assert((st || '').startsWith('saveDocument ok'),
      `one click saved the ANNOTATED pdf through the live docserver (${String(st).slice(0, 90)})`);
    const saved = await L.docserverContents(page.context(), docId);
    L.assert(saved.subarray(0, 5).toString('latin1') === '%PDF-',
      'the persisted bytes on the docserver are a pdf (%PDF-)');
    L.assert(!saved.equals(fixture),
      'the persisted bytes differ from the boot snapshot (the annotated pdf was saved)');
    await p.reload({ waitUntil: 'domcontentloaded', timeout: 30000 });
    await p.waitForFunction(
      () => (document.querySelector('.statusbar')?.textContent || '').includes('ready'),
      null, { timeout: 30000 },
    );
    // The honest read: the saved bytes come back and boot ("docserver document"),
    // and the RE-OPENED document carries the pages and the annotations — the
    // annotate→save→reopen round trip is lossless (G-PDFSAVE: the conversion
    // service's wo→pdf used to emit annotation objects that collided with the
    // page tree, which made every saved document re-open with 0 pages).
    const st2 = String(await L.status(p));
    L.assert(st2.includes('docserver document'),
      `the reload booted the SAVED bytes off the docserver (${st2.slice(0, 90)})`);
    const back = await L.doc(p);
    L.assert(back.page_count === 2,
      `the saved document re-opens with its pages (${back.page_count} pages)`);
    L.assert(back.annotations === 2,
      `the saved annotations survive the reopen (${back.annotations} annotations)`);
  } finally { await ctx.close(); }
};

// File > Export PDF through the LIVE docserver: the app's annotated bytes are the real
// pdf → wo-pdf-document → merge → pdf round-trip on the live conversion service, and they
// download as annotated.pdf.
const cmdExportPdfDs = async (page, L2, base) => {
  const { ctx, page: p } = await L.docserverPage(page.context().browser(), base);
  try {
    await L.open(p, base);
    await L.setup(p, 'place highlight 300 417');
    await L.tab(p, 'File');
    const d = await L.doc(p);
    L.assert(d.annotations === 2, `the seeded model is live (${d.annotations} annotations)`);
    await L.drainRenders(p);
    const dlPromise = p.waitForEvent('download', { timeout: 30000 });
    const st = await L.click(p, 'cmd-export-pdf', 30000);
    L.assert((st || '').startsWith('exportPdf ok'),
      `the live conversion round-trip produced the annotated pdf (${String(st).slice(0, 90)})`);
    const dl = await dlPromise;
    L.assert(dl.suggestedFilename() === 'annotated.pdf',
      `the download is annotated.pdf (${dl.suggestedFilename()})`);
    const buf = require('node:fs').readFileSync(await dl.path());
    L.assert(buf.subarray(0, 5).toString('latin1') === '%PDF-',
      'the downloaded bytes are a pdf (%PDF-)');
    L.assert(buf.length > 500, `the annotated pdf is a real document (${buf.length} bytes)`);
    const after = await L.doc(p);
    L.assert(after.page_count === 2 && after.annotations === 2,
      'the model is untouched by the export (2 pages, 2 annotations)');
  } finally { await ctx.close(); }
};

// File > Export PNG through the LIVE docserver (G-RASTER): the docserver
// registers a pdfium-backed pdf→png pair, so the conversion endpoint serves a
// real PNG raster of the first page and the app downloads it as page.png.
const cmdExportPngDs = async (page, L2, base) => {
  const { ctx, page: p } = await L.docserverPage(page.context().browser(), base);
  try {
    await L.open(p, base);
    await L.setup(p, 'place highlight 300 417');
    await L.tab(p, 'File');
    const d = await L.doc(p);
    L.assert(d.annotations === 2, `the seeded model is live (${d.annotations} annotations)`);
    await L.drainRenders(p);
    const dlPromise = p.waitForEvent('download', { timeout: 30000 });
    const st = await L.click(p, 'cmd-export-png', 30000);
    L.assert((st || '').startsWith('exportPng ok'),
      `the live pdf→png conversion produced the download (${String(st).slice(0, 90)})`);
    const dl = await dlPromise;
    L.assert(dl.suggestedFilename() === 'page.png',
      `the download is page.png (${dl.suggestedFilename()})`);
    const buf = require('node:fs').readFileSync(await dl.path());
    L.assert(buf.subarray(0, 8).toString('latin1') === '\x89PNG\r\n\x1a\n',
      'the downloaded bytes are a real PNG (signature)');
    L.assert(buf.length > 1000,
      `the png is a rendered page raster, not a stub (${buf.length} bytes)`);
    const after = await L.doc(p);
    L.assert(after.page_count === 2 && after.annotations === 2,
      'the model is untouched by the export (2 pages, 2 annotations)');
  } finally { await ctx.close(); }
};

const CONTROLS = [
  // ── File: the docserver round-trips — proved through the LIVE server when
  // WO_DOCSERVER_URL is set, honest refusals when it is not ──
  {
    meta: DS
      ? { key: 'File:cmd-save', verdict: 'proved',
          effect: 'docserver-backed save (G-PDFSAVE): the app boots the docserver document via ?doc_id=, places a highlight, and one click runs its pdf → wo-pdf-document → merge → pdf round-trip on the LIVE conversion service and PUTs the annotated pdf through the docserver; the probe then RE-OPENS the persisted bytes off the docserver and asserts the round trip is lossless — 2 pages and both annotations (the fixture\'s + the placed highlight) come back out of the engine' }
      : { key: 'File:cmd-save', verdict: 'gap',
          effect: 'GAP: save needs the docserver conversion round-trip (pdf → wo-pdf-document → pdf; status 501 on the static gate) — the probe asserts the honest refusal and an untouched model' },
    probe: DS ? cmdSaveDs : fileRefusal('cmd-save', 'saveDocument —'),
  },
  {
    meta: DS
      ? { key: 'File:cmd-export-pdf', verdict: 'proved',
          effect: 'docserver-backed annotated-pdf export: the app\'s pdf → wo-pdf-document → merge → pdf round-trip on the LIVE conversion service downloads annotated.pdf — real pdf bytes (%PDF-) carrying the 2-annotation model, engine untouched' }
      : { key: 'File:cmd-export-pdf', verdict: 'gap',
          effect: 'GAP: annotated-pdf export needs the docserver conversion round-trip (status 501 on the static gate) — the probe asserts the honest refusal and an untouched model' },
    probe: DS ? cmdExportPdfDs : fileRefusal('cmd-export-pdf', 'exportPdf —'),
  },
  {
    meta: DS
      ? { key: 'File:cmd-export-png', verdict: 'proved',
          effect: 'docserver-backed png export (G-RASTER): the LIVE conversion service now serves pdf→png (a pdfium raster of page 1 registered by the docserver) — one click converts and downloads page.png; the probe asserts the \x89PNG signature, a real rendered-raster size and an untouched model' }
      : { key: 'File:cmd-export-png', verdict: 'gap',
          effect: 'GAP: png export needs the docserver conversion service (status 501 on the static gate) — the probe asserts the honest refusal and an untouched model' },
    probe: DS ? cmdExportPngDs : fileRefusal('cmd-export-png', 'exportPng —'),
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
      'pdf-leptos EFFECT results — one probe per command-bar control (20). Each probe ' +
      'sets the state the control needs through window.woSetup (the fixture the boot ' +
      'opened, page moves, placements through the click handler\'s own path), drives the ' +
      'control through the REAL bus (a click / selectOption / the armed page-canvas click), ' +
      'and reads the RESULT out of the engine with window.woProbe (doc / page / annot: p:i / ' +
      'selection / layout / render). verdict "proved" = the effect was asserted in the ' +
      'engine; verdict "gap" = the control\'s effect does not exist without the docserver ' +
      '(save / annotated-pdf export / png export are conversion round-trips) — the probe ' +
      'asserts the honest refusal and an untouched model instead. With WO_DOCSERVER_URL set ' +
      'save and the annotated-pdf export drive the LIVE docserver (proved through the real ' +
      'conversion round-trip) and the png export quotes the server\'s own UnsupportedFormat ' +
      'answer (no pdf→png pair); without the URL they assert the honest refusal.',
    );
  }
  console.log(`effect cohort: ${L.passed} asserts passed, ${L.failed} failed, ${controls.length} control(s)`);
  process.exit(broken || L.failed ? 1 : 0);
})().catch((e) => { console.error('EFFECTS runtime error —', e.message); process.exit(2); });
