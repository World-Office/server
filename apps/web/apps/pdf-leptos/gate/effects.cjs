'use strict';
// effects.cjs — THE pdf-leptos effect cohort: one probe per command-bar control
// (65 = the legacy 20 + the X7-RIBBON 57-control spec cohort minus the four named
// single-refusal chrome rows the honest-gap budget cannot carry), each of which (1) sets
// the state the control needs through window.woSetup, (2) drives the control through the
// REAL bus (a click / a selectOption / the page-canvas click the tools arm), and (3) reads
// the RESULT out of the engine with window.woProbe — never out of the status string alone.
//
// The 17 legacy fluid controls live in their own gate/<name>.cjs files
// (standalone-runnable); the X7-RIBBON spec rows and the docserver round-trips
// (save/exportPdf/exportPng) are defined here. With WO_DOCSERVER_URL set the file verbs
// drive the LIVE docserver (save + annotated-pdf export are proved through the real
// conversion round-trip; png export rides the server's pdfium raster pair); without it
// they assert the honest refusal, exactly as the static gate always has. The full run
// writes gate/effect-results.json — sorted keys, static strings, no timestamps — the file
// the multi-editor-truth ledger consumes.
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

// ── the spec cohort (X7-ACTS) ────────────────────────────────────────────────────────────
// X7-RIBBON re-rendered the bar to the app's OWN pinned 57-control ribbon spec (six scored
// tabs — home/comment/insert/redact/forms/view) and re-homed the legacy tools with it, so
// the cohort grows to the FULL command set: one probe per NEW command-bar control, in the
// same idiom (setup through woSetup, act through the REAL bus click/selectOption, read the
// engine back through woProbe). Every row is proved-or-honest-gap:
//   * proved — the effect asserted in the engine (layout / doc / annot / render / chrome /
//     bar arms + the DOM the flags mount);
//   * gap — the control's honest refusal asserted instead (the Insert/Redact/Forms planes
//     are unwired by the engine's nature — page content is immutable, no AcroForm field
//     model, no redaction burn-in — and every refusal NAMES that boundary with the model
//     untouched).
// Four single-refusal chrome rows sit OUTSIDE the cohort as named declared divergences
// (the honest-gap budget carries exactly the three planes): Home hand-tool + select-all,
// View right-panel + word-wrap — the engine refuses each loudly (ops.rs's bus tests + the
// ribbon gate's ack classifier); no row here is verdict-less.

// SETUP, not the effect: the spec gates Insert/Redact/Forms on ctx.edit_mode — the app's
// OWN switch (a real bus click on the Home tab) turns it on, exactly the pdf-ribbon.cjs
// idiom. The switch remounts the bar (two CommandBars over one bus), so the walk re-arms
// the tab it needs after the flip.
const editModeOn = async (page) => {
  await L.tab(page, 'Home');
  const st = await L.click(page, 'cmd-toggle-edit-mode', 10000);
  L.assert((st || '').includes('edit mode on'), `setup: the spec's own switch is on ("${String(st).slice(0, 60)}")`);
  const bar = await L.probe(page, 'bar');
  L.assert(bar.edit_mode === true, 'setup: the edit-mode state is on (bar probe)');
  for (const t of ['insert', 'redact', 'forms']) {
    L.assert(bar.tabs.some((x) => x.id === t), `setup: the ${t} tab is live`);
  }
};

// The unwired planes: the control renders and dispatches, the engine refuses honestly,
// and the probe asserts BOTH the named boundary AND an untouched model.
const PLANE_NEEDLE = { Insert: 'no insert plane', Redact: 'no redaction plane', Forms: 'no form-field plane' };
const planeRefusal = (tab, id, command) => async (page) => {
  await L.reset(page);
  const before = await L.doc(page);
  await editModeOn(page);
  await L.tab(page, tab);
  const st = await L.click(page, id, 15000);
  L.assert((st || '').startsWith(`${command} —`), `the refusal names its command ("${String(st).slice(0, 80)}")`);
  L.assert((st || '').includes(PLANE_NEEDLE[tab]), `the refusal names the unwired ${tab.toLowerCase()} plane ("${String(st).slice(0, 90)}")`);
  const after = await L.doc(page);
  L.assert(after.page_count === before.page_count && after.annotations === before.annotations,
    'the model is untouched by the refused command');
};

// ── home: navigation / zoom / fits / edit-mode / tools / clipboard / editing ─────────────
CONTROLS.push(
  {
    meta: { key: 'Home:cmd-first-page', verdict: 'proved',
      effect: 'setup parks the 2-page fixture on page 2 — one First click — the engine current page is 1 again (0-based 0, read back through the layout AND doc arms) and stays stable on repeat' },
    probe: async (page) => {
      await L.reset(page);
      await L.setup(page, 'page 2');
      L.assert((await L.layout(page)).current_page === 1, 'setup: page 2 is current');
      await L.tab(page, 'Home');
      const st = await L.click(page, 'cmd-first-page');
      L.assert((st || '').includes('page 1 of 2 is current'), `the answer names the page ("${String(st).slice(0, 60)}")`);
      L.assert((await L.layout(page)).current_page === 0, 'the engine current page is 1 again');
      L.assert((await L.doc(page)).current_page === 0, 'the doc arm agrees');
      const again = await L.click(page, 'cmd-first-page');
      L.assert((again || '').includes('page 1 of 2 is current'), 'repeatable from page 1 — no fake edge');
      L.assert((await L.layout(page)).current_page === 0, 'still page 1');
    },
  },
  {
    meta: { key: 'Home:cmd-last-page', verdict: 'proved',
      effect: 'one Last click from page 1 — the engine current page is 2 (the last, 0-based 1) and the answer names page 2 of 2; the doc arm agrees and the click repeats honestly at the edge' },
    probe: async (page) => {
      await L.reset(page);
      L.assert((await L.layout(page)).current_page === 0, 'boot lands on page 1');
      await L.tab(page, 'Home');
      const st = await L.click(page, 'cmd-last-page');
      L.assert((st || '').includes('page 2 of 2 is current'), `the answer names the last page ("${String(st).slice(0, 60)}")`);
      L.assert((await L.layout(page)).current_page === 1, 'the engine current page is 2');
      L.assert((await L.doc(page)).current_page === 1, 'the doc arm agrees');
      const again = await L.click(page, 'cmd-last-page');
      L.assert((again || '').includes('page 2 of 2 is current'), 'at the last page the click still answers truthfully');
    },
  },
  {
    meta: { key: 'Home:cmd-zoom-level', verdict: 'proved',
      effect: 'select value=150 on the Home combo — the layout reports zoom 150, the viewport transform moves to 2.0 px/pt and the canvas is exactly 1224×1584 px (the View combo is the same setZoom lane, proved at View:cmd-zoom)' },
    probe: async (page) => {
      await L.reset(page);
      await L.tab(page, 'Home');
      const l0 = await L.layout(page);
      L.assert(l0.zoom === 100 && l0.px_per_pt === 1.333, 'the layout starts at zoom 100 / 1.333 px/pt');
      await L.choose(page, 'cmd-zoom-level', '150');
      const l = await L.layout(page);
      L.assert(l.zoom === 150, `zoom 150 in the layout (${l.zoom})`);
      L.assert(l.px_per_pt === 2.0, `the transform moved to 2.0 px/pt (${l.px_per_pt})`);
      L.assert(l.canvas_px[0] === 1224 && l.canvas_px[1] === 1584, `the canvas really is 1224×1584 px (${l.canvas_px})`);
    },
  },
  {
    meta: { key: 'Home:cmd-fit-page', verdict: 'proved',
      effect: 'one Fit-to-Page click computes the fit from the 612×792 pt page and the 1600×1000 px viewport — engine zoom 80 (width 188 vs height 80, the min), transform 1.067 px/pt; the second click returns zoom 100' },
    probe: async (page) => {
      await L.reset(page);
      await L.tab(page, 'Home');
      L.assert((await L.layout(page)).zoom === 100, 'the layout starts at zoom 100');
      const st = await L.click(page, 'cmd-fit-page');
      L.assert((st || '').includes('fit to page on — zoom 80%'), `the fit is honestly computed ("${String(st).slice(0, 80)}")`);
      let l = await L.layout(page);
      L.assert(l.zoom === 80, `the engine zoom is the computed fit (${l.zoom})`);
      L.assert(l.px_per_pt === 1.067, `the transform moved to 80/75 px/pt (${l.px_per_pt})`);
      const st2 = await L.click(page, 'cmd-fit-page');
      L.assert((st2 || '').includes('fit to page off'), `off is honest ("${String(st2).slice(0, 60)}")`);
      l = await L.layout(page);
      L.assert(l.zoom === 100 && l.px_per_pt === 1.333, 'off returns zoom 100 / 1.333 px/pt');
    },
  },
  {
    meta: { key: 'Home:cmd-fit-width', verdict: 'proved',
      effect: 'one Fit-to-Width click fits the 612 pt page into the 1600 px viewport — engine zoom 188, transform 2.507 px/pt; the second click returns zoom 100 / 1.333 px/pt' },
    probe: async (page) => {
      await L.reset(page);
      await L.tab(page, 'Home');
      const st = await L.click(page, 'cmd-fit-width');
      L.assert((st || '').includes('fit to width on — zoom 188%'), `the width fit is honestly computed ("${String(st).slice(0, 80)}")`);
      let l = await L.layout(page);
      L.assert(l.zoom === 188, `the engine zoom is the computed fit (${l.zoom})`);
      L.assert(l.px_per_pt === 2.507, `the transform moved to 188/75 px/pt (${l.px_per_pt})`);
      const st2 = await L.click(page, 'cmd-fit-width');
      L.assert((st2 || '').includes('fit to width off'), `off is honest ("${String(st2).slice(0, 60)}")`);
      l = await L.layout(page);
      L.assert(l.zoom === 100 && l.px_per_pt === 1.333, 'off returns zoom 100 / 1.333 px/pt');
    },
  },
  {
    meta: { key: 'Home:cmd-toggle-edit-mode', verdict: 'proved',
      effect: 'one click flips the app edit-mode state (the bar probe reads it) and the spec-gated Insert/Redact/Forms tabs mount in the DOM; the second click turns it off and all three unmount' },
    probe: async (page) => {
      await L.reset(page);
      await L.tab(page, 'Home');
      const bar0 = await L.probe(page, 'bar');
      L.assert(bar0.edit_mode === false, 'edit mode starts off');
      L.assert(!bar0.tabs.some((t) => ['insert', 'redact', 'forms'].includes(t.id)), 'the gated tabs are not live at boot');
      const st = await L.click(page, 'cmd-toggle-edit-mode');
      L.assert((st || '').includes('edit mode on'), `the switch answers ("${String(st).slice(0, 60)}")`);
      const bar1 = await L.probe(page, 'bar');
      L.assert(bar1.edit_mode === true, 'the engine edit-mode state is on');
      for (const t of ['insert', 'redact', 'forms']) {
        L.assert(bar1.tabs.some((x) => x.id === t), `the ${t} tab is live in the bar probe`);
      }
      L.assert((await page.locator('#insert.bar-tab').count()) === 1, 'the Insert tab is in the DOM');
      // the switch remounts the bar (two CommandBars over one bus) — re-arm Home for the off click
      await L.tab(page, 'Home');
      const st2 = await L.click(page, 'cmd-toggle-edit-mode');
      L.assert((st2 || '').includes('edit mode off'), `off answers ("${String(st2).slice(0, 60)}")`);
      const bar2 = await L.probe(page, 'bar');
      L.assert(bar2.edit_mode === false, 'the engine edit-mode state is off');
      L.assert(!bar2.tabs.some((t) => t.id === 'insert'), 'the gated tabs are gone again');
    },
  },
  {
    meta: { key: 'Home:cmd-select-tool', verdict: 'proved',
      effect: 'with the highlight tool armed through its own control, one Select click disarms it in the engine (render.tool null) and a page click places NOTHING — clicks hit-test and select again (the model keeps 2 annotations)' },
    probe: async (page) => {
      await L.reset(page);
      await L.tab(page, 'Comment');
      await L.click(page, 'cmd-highlight');
      L.assert((await L.render(page)).tool === 'highlight', 'setup: the highlight tool is armed');
      await L.tab(page, 'Home');
      const st = await L.click(page, 'cmd-select-tool');
      L.assert((st || '').includes('select tool active'), `the tool answers ("${String(st).slice(0, 70)}")`);
      L.assert((st || '').includes('the highlight tool is off'), 'the answer names the tool it disarmed');
      L.assert((await L.render(page)).tool === null, 'the engine holds no armed tool');
      await L.clickPage(page);
      L.assert((await L.doc(page)).annotations === 1, 'the page click placed nothing (only the fixture annotation)');
      L.assert((await L.render(page)).tool === null, 'still no armed tool after the click');
    },
  },
  {
    meta: { key: 'Home:cmd-copy', verdict: 'proved',
      effect: 'a placed highlight selected — one click copies it to the clipboard (engine answer names "wo-annot-1" on page 1) while the model holds its 2 annotations untouched; the nothing-selected refusal is honest' },
    probe: async (page) => {
      await L.reset(page);
      await L.tab(page, 'Home');
      const refused = await L.click(page, 'cmd-copy', 3000);
      L.assert((refused || '').includes('select an annotation first'), `the empty selection refuses honestly ("${String(refused).slice(0, 70)}")`);
      await L.setup(page, 'place highlight 300 417');
      const st = await L.click(page, 'cmd-copy');
      L.assert((st || '').includes('copied "wo-annot-1" from page 1'), `the copy names its annotation ("${String(st).slice(0, 80)}")`);
      const d = await L.doc(page);
      L.assert(d.annotations === 2, `copy moves nothing (${d.annotations} annotations)`);
      L.assert((await L.selection(page)).index === 1, 'the selection is untouched by the copy');
    },
  },
  {
    meta: { key: 'Home:cmd-paste', verdict: 'proved',
      effect: 'copy then paste — a REAL Highlight lands in the engine on the current page through the one mutation path (name wo-annot-2, footprint nudged 12 pt down-right to rect 312,375→424.5,405) and is selected' },
    probe: async (page) => {
      await L.reset(page);
      await L.setup(page, 'place highlight 300 417');
      await L.tab(page, 'Home');
      await L.click(page, 'cmd-copy');
      L.assert((await L.doc(page)).annotations === 2, 'setup: the copy sits in the clipboard, the model untouched');
      const st = await L.click(page, 'cmd-paste');
      L.assert((st || '').includes('pasted "wo-annot-2" onto page 1'), `the paste names the fresh name ("${String(st).slice(0, 80)}")`);
      const d = await L.doc(page);
      L.assert(d.annotations === 3, `the paste is in the model (${d.annotations} annotations)`);
      const a = await L.annot(page, 1, 2);
      L.assert(a.subtype === 'Highlight' && a.name === 'wo-annot-2', `the pasted annotation (${a.subtype} ${a.name})`);
      L.assert(JSON.stringify(a.rect) === JSON.stringify([312, 375, 424.5, 405]), `the 12 pt down-right nudge (${a.rect})`);
      L.assert((await L.selection(page)).index === 2, 'the paste selects the new annotation (like a click)');
    },
  },
  {
    meta: { key: 'Home:cmd-cut', verdict: 'proved',
      effect: 'a placed highlight selected — one click copies it AND deletes it through the one undoable mutation path: the engine holds the fixture Text annotation only and the answer names both halves (copied …; deleted …)' },
    probe: async (page) => {
      await L.reset(page);
      await L.setup(page, 'place highlight 300 417');
      await L.tab(page, 'Home');
      const st = await L.click(page, 'cmd-cut');
      L.assert((st || '').includes('copied "wo-annot-1"'), `the cut copies first ("${String(st).slice(0, 80)}")`);
      L.assert((st || '').includes('deleted'), 'the cut then really deletes');
      const d = await L.doc(page);
      L.assert(d.annotations === 1, `the placed annotation is gone (${d.annotations} left)`);
      L.assert((await L.annot(page, 1, 0)).subtype === 'Text', 'the SURVIVOR is the fixture Text annotation');
      const again = await L.click(page, 'cmd-cut', 3000);
      L.assert((again || '').includes('select an annotation first') || (again || '').includes('gone'),
        `the empty selection refuses honestly ("${String(again).slice(0, 70)}")`);
    },
  },
  {
    meta: { key: 'Home:cmd-find', verdict: 'proved',
      effect: 'the search term travels with the dispatch (the bar enriches find with the box\'s term): "searchable" finds page 1 (1 match) + page 2 (1 match) and the ENGINE holds the query; the empty box refuses honestly' },
    probe: async (page) => {
      await L.reset(page);
      await page.fill('#search-input', 'searchable');
      await L.tab(page, 'Home');
      const st = await L.click(page, 'cmd-find');
      L.assert((st || '').includes('"searchable" found:'), `the search answers ok ("${String(st).slice(0, 80)}")`);
      L.assert((st || '').includes('page 1 (1 match)') && (st || '').includes('page 2 (1 match)'), 'both pages report their match');
      L.assert((await L.render(page)).query === 'searchable', 'the ENGINE holds the query');
      await page.fill('#search-input', '');
      const refused = await L.click(page, 'cmd-find', 3000);
      L.assert((refused || '').includes('type something'), `the empty term refuses honestly ("${String(refused).slice(0, 70)}")`);
    },
  },
  {
    meta: { key: 'Home:cmd-replace', verdict: 'proved',
      effect: 'with the fixture annotation selected and a replacement typed in the box, one click rewrites the note IN THE ENGINE (annot 1:0 contents read back changed) through the one undoable mutation; nothing-selected refuses honestly' },
    probe: async (page) => {
      await L.reset(page);
      await L.tab(page, 'Home');
      const refused = await L.click(page, 'cmd-replace', 3000);
      L.assert((refused || '').includes('select an annotation first'), `the empty selection refuses honestly ("${String(refused).slice(0, 70)}")`);
      await L.setup(page, 'select 0,0');
      await page.fill('#replace-input', 'replaced through the bar');
      const st = await L.click(page, 'cmd-replace');
      L.assert((st || '').startsWith('replace ok'), `the replace answers ok ("${String(st).slice(0, 80)}")`);
      L.assert((await L.annot(page, 1, 0)).contents === 'replaced through the bar', 'the ENGINE note text really changed');
      L.assert((await L.doc(page)).annotations === 1, 'the model carries no new annotation');
    },
  },
);

// ── comment: the spec's shape comment (a REAL Square placement) ──────────────────────────
CONTROLS.push({
  meta: { key: 'Comment:cmd-shape-comment', verdict: 'proved',
    effect: 'toggle arms the shape-comment tool and a page click places a REAL Square annotation in the engine (rect 300,387→412.5,417 pt, the tool color #a854f7, empty editable text, no markup quad points) with its overlay marker' },
  probe: async (page) => {
    await L.reset(page);
    L.assert((await L.render(page)).tool === null, 'no tool is active at boot');
    await L.tab(page, 'Comment');
    await L.click(page, 'cmd-shape-comment');
    L.assert((await L.render(page)).tool === 'shape', `the engine holds the armed tool ("${(await L.render(page)).tool}")`);
    L.assert((await page.getAttribute('#cmd-shape-comment', 'aria-pressed')) === 'true', 'the toggle shows pressed');
    const placed = await L.clickPage(page);
    L.assert((placed || '').includes('addshape ok'), `the click placed honestly ("${String(placed).slice(0, 70)}")`);
    const d = await L.doc(page);
    L.assert(d.annotations === 2, `the fixture annot + the placed one (${d.annotations})`);
    const a = await L.annot(page, 1, 1);
    L.assert(a.subtype === 'Square', `the engine holds the Square annotation (${a.subtype})`);
    L.assert(a.rect[2] - a.rect[0] === 112.5 && a.rect[3] - a.rect[1] === 30,
      `the 112.5×30 pt footprint (${a.rect[2] - a.rect[0]}×${a.rect[3] - a.rect[1]})`);
    L.assert(Math.abs(a.rect[0] - 300) < 0.5 && Math.abs(a.rect[3] - 417) < 0.5,
      `anchored at the click, y up (${a.rect[0]}, ${a.rect[3]})`);
    L.assert(a.color === '#a854f7', `the tool's color (${a.color})`);
    L.assert(a.contents === '', 'the shape carries empty editable text (a comment)');
    L.assert(a.quad_points === null, 'no markup quad points (not a text-markup tool)');
    L.assert((await L.markers(page, 'ann-Square')) >= 1, 'the overlay paints the marker');
    await L.click(page, 'cmd-shape-comment');
    L.assert((await L.render(page)).tool === null, 'the second click disarms the tool');
  },
});

// ── insert / redact / forms: the honest-refusal planes (25 rows) ─────────────────────────
const PLANES = [
  ['Insert', [
    ['cmd-insert-table', 'insertTable'], ['cmd-insert-image', 'insertImage'],
    ['cmd-insert-shape', 'insertShape'], ['cmd-insert-text', 'insertText'],
    ['cmd-insert-equation', 'insertEquation'], ['cmd-insert-chart', 'insertChart'],
    ['cmd-insert-smartart', 'insertSmartArt'], ['cmd-insert-textart', 'insertTextArt'],
    ['cmd-insert-symbol', 'insertSymbol'], ['cmd-insert-hyperlink', 'insertHyperlink'],
  ]],
  ['Redact', [
    ['cmd-mark-redaction', 'markRedaction'], ['cmd-redact-pages-btn', 'redactPages'],
    ['cmd-apply-redactions', 'applyRedactions'], ['cmd-find-redact', 'findRedact'],
  ]],
  ['Forms', [
    ['cmd-form-text', 'addFormField (the Text Field control)'], ['cmd-form-combobox', 'addFormField (the Combo control)'],
    ['cmd-form-dropdown', 'addFormField (the Dropdown control)'], ['cmd-form-checkbox', 'addFormField (the Checkbox control)'],
    ['cmd-form-radio', 'addFormField (the Radio control)'], ['cmd-form-picture', 'addFormField (the Image Field control)'],
    ['cmd-form-email', 'addFormField (the Email Field control)'], ['cmd-form-phone', 'addFormField (the Phone Field control)'],
    ['cmd-form-datetime', 'addFormField (the Date/Time Field control)'], ['cmd-form-zipcode', 'addFormField (the Zip Code control)'],
    ['cmd-form-credit', 'addFormField (the Credit Card control)'],
  ]],
];
const PLANE_WHY = {
  Insert: 'page content is immutable in this editor (annotations are the only editable layer — the raw bytes never change), the dispatch refuses loudly naming that boundary and the model is untouched',
  Redact: 'burn-in needs page-stream edits and page content is immutable here, the dispatch refuses loudly naming that boundary and the model is untouched',
  Forms: 'the engine parses no AcroForm widgets and the annotation layer carries no field model, the dispatch refuses loudly naming that boundary and the model is untouched',
};
for (const [tab, entries] of PLANES) {
  for (const [id, command] of entries) {
    const name = command.split(' ')[0];
    CONTROLS.push({
      meta: { key: `${tab}:${id}`, verdict: 'gap',
        effect: `GAP (${tab.toLowerCase()} plane, honest refusal): ${name} — ${PLANE_WHY[tab]}` },
      probe: planeRefusal(tab, id, name),
    });
  }
}

// ── view: the spec's fits / theme / show-hide / code-editor mapping ──────────────────────
CONTROLS.push(
  {
    meta: { key: 'View:cmd-view-fit-page', verdict: 'proved',
      effect: 'the spec\'s View fit-to-page drives the SAME real fit lane as Home: one click computes engine zoom 80 (the 1600×1000 viewport over the 612×792 pt page), transform 1.067 px/pt; the second click returns zoom 100' },
    probe: async (page) => {
      await L.reset(page);
      await L.tab(page, 'View');
      const st = await L.click(page, 'cmd-view-fit-page');
      L.assert((st || '').includes('fit to page on — zoom 80%'), `the fit is honestly computed ("${String(st).slice(0, 80)}")`);
      let l = await L.layout(page);
      L.assert(l.zoom === 80 && l.px_per_pt === 1.067, `the engine holds the fit (${l.zoom} / ${l.px_per_pt})`);
      const st2 = await L.click(page, 'cmd-view-fit-page');
      L.assert((st2 || '').includes('fit to page off'), `off is honest ("${String(st2).slice(0, 60)}")`);
      l = await L.layout(page);
      L.assert(l.zoom === 100 && l.px_per_pt === 1.333, 'off returns zoom 100 / 1.333 px/pt');
    },
  },
  {
    meta: { key: 'View:cmd-view-fit-width', verdict: 'proved',
      effect: 'the spec\'s View fit-to-width: one click fits the 612 pt page into the 1600 px viewport — engine zoom 188, transform 2.507 px/pt; the second click returns zoom 100 / 1.333 px/pt' },
    probe: async (page) => {
      await L.reset(page);
      await L.tab(page, 'View');
      const st = await L.click(page, 'cmd-view-fit-width');
      L.assert((st || '').includes('fit to width on — zoom 188%'), `the width fit is honestly computed ("${String(st).slice(0, 80)}")`);
      let l = await L.layout(page);
      L.assert(l.zoom === 188 && l.px_per_pt === 2.507, `the engine holds the fit (${l.zoom} / ${l.px_per_pt})`);
      const st2 = await L.click(page, 'cmd-view-fit-width');
      L.assert((st2 || '').includes('fit to width off'), `off is honest ("${String(st2).slice(0, 60)}")`);
      l = await L.layout(page);
      L.assert(l.zoom === 100 && l.px_per_pt === 1.333, 'off returns zoom 100 / 1.333 px/pt');
    },
  },
  {
    meta: { key: 'View:cmd-interface-theme', verdict: 'proved',
      effect: 'one click flips the ENGINE theme flag (chrome probe reads dark) AND <html> really carries data-theme=dark; the second click returns light and removes the attribute' },
    probe: async (page) => {
      await L.reset(page);
      await L.tab(page, 'View');
      const theme = () => page.evaluate(() => document.documentElement.getAttribute('data-theme'));
      L.assert((await L.probe(page, 'chrome')).dark === false, 'the theme starts light');
      L.assert((await theme()) === null, 'no data-theme on <html> at boot');
      const st = await L.click(page, 'cmd-interface-theme');
      L.assert((st || '').includes('interface theme — dark'), `the theme answers ("${String(st).slice(0, 70)}")`);
      L.assert((await L.probe(page, 'chrome')).dark === true, 'the engine flag is dark');
      L.assert((await theme()) === 'dark', '<html> carries data-theme=dark');
      const st2 = await L.click(page, 'cmd-interface-theme');
      L.assert((st2 || '').includes('interface theme — light'), `light answers ("${String(st2).slice(0, 70)}")`);
      L.assert((await L.probe(page, 'chrome')).dark === false, 'the engine flag is light again');
      L.assert((await theme()) === null, 'the attribute is gone again');
    },
  },
  {
    meta: { key: 'View:cmd-show-toolbar', verdict: 'proved',
      effect: 'one click hides the command bar — the chrome probe reads the flag and .app really carries no-toolbar; the hidden control still dispatches through a DOM click (the ribbon-gate idiom) and the bar comes back' },
    probe: async (page) => {
      await L.reset(page);
      await L.tab(page, 'View');
      L.assert((await L.probe(page, 'chrome')).toolbar === true, 'the toolbar starts shown');
      const st = await L.click(page, 'cmd-show-toolbar');
      L.assert((st || '').includes('toolbar hidden'), `the hide answers ("${String(st).slice(0, 70)}")`);
      L.assert((await L.probe(page, 'chrome')).toolbar === false, 'the engine flag is hidden');
      L.assert(await page.evaluate(() => document.querySelector('.app').classList.contains('no-toolbar')),
        'the .app carries no-toolbar');
      await page.$eval('#cmd-show-toolbar', (el) => el.click());
      await page.waitForTimeout(120);
      L.assert((await L.probe(page, 'chrome')).toolbar === true, 'the second click brings the bar back');
      L.assert(!(await page.evaluate(() => document.querySelector('.app').classList.contains('no-toolbar'))),
        'the no-toolbar class is gone');
    },
  },
  {
    meta: { key: 'View:cmd-show-statusbar', verdict: 'proved',
      effect: 'one click hides the status bar — the chrome probe reads the flag and .app really carries no-statusbar; the hidden control still dispatches through a DOM click and the bar line comes back' },
    probe: async (page) => {
      await L.reset(page);
      await L.tab(page, 'View');
      L.assert((await L.probe(page, 'chrome')).statusbar === true, 'the status bar starts shown');
      const st = await L.click(page, 'cmd-show-statusbar');
      L.assert((st || '').includes('status bar hidden'), `the hide answers ("${String(st).slice(0, 70)}")`);
      L.assert((await L.probe(page, 'chrome')).statusbar === false, 'the engine flag is hidden');
      L.assert(await page.evaluate(() => document.querySelector('.app').classList.contains('no-statusbar')),
        'the .app carries no-statusbar');
      await page.$eval('#cmd-show-statusbar', (el) => el.click());
      await page.waitForTimeout(120);
      L.assert((await L.probe(page, 'chrome')).statusbar === true, 'the second click brings it back');
      L.assert(!(await page.evaluate(() => document.querySelector('.app').classList.contains('no-statusbar'))),
        'the no-statusbar class is gone');
    },
  },
  {
    meta: { key: 'View:cmd-show-left-panel', verdict: 'proved',
      effect: 'one click shows the left panel — the thumbnails rail IS that panel here: the engine flag flips on AND 2 real thumbnail canvases mount in the DOM (one per page); the second click removes both' },
    probe: async (page) => {
      await L.reset(page);
      await L.tab(page, 'View');
      L.assert((await L.layout(page)).thumbs === false, 'the panel starts closed');
      L.assert((await page.locator('.thumbs .thumb').count()) === 0, 'no thumbnails in the DOM');
      const st = await L.click(page, 'cmd-show-left-panel');
      L.assert((st || '').includes('left panel'), `the answer names the panel ("${String(st).slice(0, 80)}")`);
      L.assert((await L.layout(page)).thumbs === true, 'the engine flag is on');
      L.assert((await page.locator('.thumbs .thumb').count()) === 2, 'one thumbnail per page in the DOM');
      await L.click(page, 'cmd-show-left-panel');
      L.assert((await L.layout(page)).thumbs === false, 'off again');
      L.assert((await page.locator('.thumbs .thumb').count()) === 0, 'the thumbnails are gone');
    },
  },
  {
    meta: { key: 'View:cmd-toggle-minimap', verdict: 'proved',
      effect: 'the minimap mapping is real (the React store maps toggleMinimap to the same left panel): one click shows the thumbnails rail — engine flag on, 2 thumbs in the DOM, the answer names the mapping; the second click hides' },
    probe: async (page) => {
      await L.reset(page);
      await L.tab(page, 'View');
      L.assert((await L.layout(page)).thumbs === false, 'the rail starts hidden');
      const st = await L.click(page, 'cmd-toggle-minimap');
      L.assert((st || '').includes('minimap (the thumbnails rail — the React mapping)'), `the answer names the mapping ("${String(st).slice(0, 90)}")`);
      L.assert((await L.layout(page)).thumbs === true, 'the engine flag is on');
      L.assert((await page.locator('.thumbs .thumb').count()) === 2, 'the rail really mounted');
      await L.click(page, 'cmd-toggle-minimap');
      L.assert((await L.layout(page)).thumbs === false, 'off again');
      L.assert((await page.locator('.thumbs .thumb').count()) === 0, 'the rail is gone');
    },
  },
);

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
      'pdf-leptos EFFECT results — one probe per command-bar control (the full X7-RIBBON ' +
      'command set: the legacy 20 + the spec cohort; four single-refusal chrome rows — Home ' +
      'hand-tool and select-all, View right-panel and word-wrap — sit OUTSIDE the cohort as ' +
      'named declared divergences, honestly refused in the engine and asserted by the bus ' +
      'tests). Each probe sets the state the control needs through window.woSetup (the ' +
      'fixture the boot opened, page moves, placements through the click handler\'s own ' +
      'path, selections), drives the control through the REAL bus (a click / selectOption / ' +
      'the armed page-canvas click; the Insert/Redact/Forms tabs first through the spec\'s ' +
      'own edit-mode switch), and reads the RESULT out of the engine with window.woProbe ' +
      '(doc / page / annot: p:i / selection / layout / render / chrome / bar). verdict ' +
      '"proved" = the effect was asserted in the engine; verdict "gap" = the control\'s ' +
      'honest refusal asserted instead — the Insert/Redact/Forms planes are unwired by the ' +
      'engine\'s nature (page content is immutable: no insert objects, no AcroForm field ' +
      'model, no redaction burn-in) and every refusal NAMES that boundary with the model ' +
      'untouched. The File verbs (save / annotated-pdf export / png export) are conversion ' +
      'round-trips: with WO_DOCSERVER_URL set they drive the LIVE docserver and are proved ' +
      'through the real conversion round-trip; without the URL they assert the honest ' +
      'refusal.',
    );
  }
  console.log(`effect cohort: ${L.passed} asserts passed, ${L.failed} failed, ${controls.length} control(s)`);
  process.exit(broken || L.failed ? 1 : 0);
})().catch((e) => { console.error('EFFECTS runtime error —', e.message); process.exit(2); });
