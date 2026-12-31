'use strict';
// effects.cjs — THE visio-leptos effect cohort: one probe per command-bar control
// (35 — the reshaped X10-RIBBON bar: the 30 measured controls plus the 5 new spec
// commands toggle-editor-mode / toggle-word-wrap / show-toolbar / show-statusbar /
// show-left-panel, and cmd-export-svg re-homed File → View with its docserver-backed
// download proof — CZ-5 closed the export plane), each of which (1) sets the state the
// control needs through window.woSetup, (2) drives the control through the REAL bus (a
// click / a selectOption), and (3) reads the RESULT out of the engine with window.woProbe —
// never out of the status string alone.
//
// The 24 fluid controls live in their own gate/<name>.cjs files (standalone-runnable);
// the remaining 11 are defined here: the four docserver-dependent file verbs (proved
// through the LIVE server when WO_DOCSERVER_URL answers, honest refusals when it does
// not), the two Edit hosts E-FORMAT-HONESTY turned from declared gaps into proved
// controls (find, formatDocument), and the 5 X10-RIBBON spec controls (the two chrome
// Show toggles PROVED against the real DOM, the word-wrap store flip PROVED off the
// probe's bar chrome, and editor-mode PROVED since PZ-EDITOR-MODE — the generated
// outline surface, canvas ⇄ outline — leaving the unshipped left-panel surface as the
// one chrome gap). The full run writes gate/effect-results.json — sorted keys, static
// strings, no timestamps — the file the multi-editor-truth ledger consumes.
//
//   usage:  node gate/effects.cjs <served-url> [Home:cmd-add-slide ...]  (filter = skip the results write)

const path = require('node:path');
const L = require('./effect-lib.cjs');

// ── the standalone controls ──────────────────────────────────────────────────────────────
const FILES = [
  'new-document.cjs',
  'insert-rectangle.cjs', 'insert-process.cjs', 'insert-decision.cjs', 'insert-ellipse.cjs',
  'duplicate-shape.cjs', 'move-shape.cjs', 'delete-shape.cjs', 'connect-shapes.cjs',
  'select-all.cjs', 'clear-selection.cjs', 'undo.cjs', 'redo.cjs',
  'zoom.cjs', 'zoom-in.cjs', 'zoom-out.cjs', 'fit-page.cjs', 'fit-width.cjs',
  'minimap.cjs', 'snap.cjs', 'theme.cjs',
  'cut.cjs', 'copy.cjs', 'paste.cjs', 'replace.cjs',
];

// ── the inline controls ──────────────────────────────────────────────────────────────────

// The File verbs: docserver round-trips (X-DOCSERVER).
// ── the File verbs: docserver round-trips (X-DOCSERVER) ──────────────────────────────────
// With WO_DOCSERVER_URL set (and the /health preflight green) the control drives the LIVE
// docserver and asserts the real effect; without it the honest refusal is the whole verdict
// — the same assertions the static gate has always made. The docserver-backed controls run
// on their own bridged fresh page (see effect-lib.cjs) so the shared page stays untouched.
const DS = L.DOCSERVER_URL;

// The shared-page honest refusal (no docserver): the app refuses truthfully, the engine is
// untouched, and the refusal names the real boundary. Byte-for-byte the pre-X-DOCSERVER
// probe. (tabName: the control's tab — X10-RIBBON re-homed cmd-export-svg File → View.)
const fileRefusal = (id, refusal, tabName = 'File') => async (page) => {
  await L.reset(page);
  await L.setup(page, 'fixture');
  await L.tab(page, tabName);
  const d = await L.doc(page);
  L.assert(d.shapes === 4, `the sample diagram is live (${d.shapes} shapes)`);
  const st = await L.click(page, id, 15000);
  L.assert((st || '').startsWith(refusal), `the honest refusal names the boundary (${String(st).slice(0, 80)})`);
  const after = await L.doc(page);
  L.assert(after.shapes === 4 && after.page_count === 1,
    'the engine is untouched by the refused command');
};

// File > Save through the LIVE docserver: a docserver document seeded with the fixture vsdx
// is booted via ?doc_id=, a process shape is inserted, one click PUTs the app's serialized
// vsdx through the live server, and the probe reads the persisted bytes back + re-opens them.
const cmdSaveDs = async (page, L2, base) => {
  const browser = page.context().browser();
  const fixture = require('node:fs').readFileSync(
    require('node:path').join(__dirname, '..', 'tests', 'fixture', 'sample.vsdx'));
  const docId = await L.docserverDoc(page.context(), fixture);
  const { ctx, page: p } = await L.docserverPage(browser, base);
  try {
    await L.open(p, `${base}?doc_id=${encodeURIComponent(docId)}`);
    L.assert((await L.status(p)).includes('docserver document'),
      'the app booted from the live docserver document (session set)');
    await L.setup(p, 'insert process');
    const d = await L.doc(p);
    L.assert(d.shapes === 5, `the edit is live in the engine (5 shapes, got ${d.shapes})`);
    await L.tab(p, 'File');
    const st = await L.click(p, 'cmd-save', 20000);
    L.assert((st || '').startsWith('saveDocument ok'),
      `one click saved through the live docserver (${String(st).slice(0, 80)})`);
    const saved = await L.docserverContents(page.context(), docId);
    L.assert(saved.subarray(0, 2).toString('latin1') === 'PK',
      'the persisted bytes on the docserver are a vsdx zip (PK)');
    L.assert(!saved.equals(fixture),
      'the persisted bytes differ from the boot snapshot (the edit was saved)');
    await p.reload({ waitUntil: 'domcontentloaded', timeout: 30000 });
    await p.waitForFunction(
      () => (document.querySelector('.statusbar')?.textContent || '').includes('ready'),
      null, { timeout: 30000 },
    );
    const back = await L.doc(p);
    L.assert(back.shapes === 5,
      `the reload re-opened the SAVED bytes off the docserver and the edit came back (${back.shapes} shapes)`);
  } finally { await ctx.close(); }
};

// File > Export SVG/PNG against the LIVE docserver (CZ-5 — the export plane is closed).
// The server's matrix carries REAL vsdx→svg and vsdx→png pairs now (the x2t diagram
// renderer), so one click returns converted bytes and the app hands them to the browser as
// a download. The probe asserts the REAL download: the browser's download event, the
// suggested filename, and the bytes themselves (the SVG's own markup / the PNG's own
// container, read back off disk), plus the untouched engine.
const exportDs = (id, verb, fmt, tabName = 'File') => async (page, L2, base) => {
  const { ctx, page: p } = await L.docserverPage(page.context().browser(), base);
  try {
    await L.open(p, base);
    await L.setup(p, 'fixture');
    await L.tab(p, tabName);
    const d = await L.doc(p);
    L.assert(d.shapes === 4, `the sample diagram is live (${d.shapes} shapes)`);
    const downloading = p.waitForEvent('download', { timeout: 30000 });
    const st = await L.click(p, id, 30000);
    const download = await downloading;
    L.assert((st || '').startsWith(`${verb} ok`),
      `one click exported through the live docserver (${String(st).slice(0, 100)})`);
    L.assert((st || '').includes(`downloaded as diagram.${fmt}`),
      `the ack names the download (diagram.${fmt}: ${String(st).slice(0, 90)})`);
    L.assert(download.suggestedFilename() === `diagram.${fmt}`,
      `the browser downloaded diagram.${fmt} (${download.suggestedFilename()})`);
    const bytes = require('node:fs').readFileSync(await download.path());
    L.assert(bytes.length > 500, `the download carries real bytes (${bytes.length})`);
    if (fmt === 'png') {
      L.assert(
        bytes.subarray(0, 8).equals(Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a])),
        'the bytes are a PNG (signature + IHDR)',
      );
      L.assert(bytes.subarray(12, 16).toString('latin1') === 'IHDR', 'the first chunk is IHDR');
      const w = bytes.readUInt32BE(16);
      const h = bytes.readUInt32BE(20);
      L.assert(w === 816 && h === 1056, `the raster is the letter page at 96 dpi (${w}×${h})`);
    } else {
      const text = bytes.toString('utf8');
      L.assert(
        text.includes('<svg') && text.includes('http://www.w3.org/2000/svg'),
        'the bytes are an SVG document',
      );
      L.assert(
        text.includes('<rect') && text.includes('<line'),
        'the diagram made it into the vector (silhouettes + connector ink)',
      );
      L.assert(text.includes('>Start</text>'), 'the fixture\'s first label is in the vector');
    }
    const after = await L.doc(p);
    L.assert(after.shapes === 4 && after.page_count === 1,
      'the engine is untouched by the export');
  } finally { await ctx.close(); }
};

const CONTROLS = [
  // ── File: the docserver round-trips — proved through the LIVE server when
  // WO_DOCSERVER_URL is set, honest refusals when it is not ──
  {
    meta: DS
      ? { key: 'File:cmd-save', verdict: 'proved',
          effect: 'docserver-backed save: a live docserver document seeded with the fixture vsdx is booted via ?doc_id=, a process shape inserted, one click — saveDocument PUTs the app\'s serialized vsdx through the live server, the bytes read back differ from the boot snapshot (a zip), and the reload from the same ?doc_id= re-opens the SAVED diagram with 5 shapes in the engine' }
      : { key: 'File:cmd-save', verdict: 'gap',
          effect: 'GAP: save needs the docserver (no docserver session on the static gate) — the probe asserts the honest refusal and an untouched 4-shape sample' },
    probe: DS ? cmdSaveDs : fileRefusal('cmd-save', 'saveDocument —'),
  },
  {
    // X10-RIBBON re-homed export-svg file → view (the spec's view/export group — the
    // census's one placement finding). The key follows the control's REAL tab; the move is
    // not a behavior change. CZ-5 made the pair REAL: the live docserver converts.
    meta: DS
      ? { key: 'View:cmd-export-svg', verdict: 'proved',
          effect: 'docserver-backed svg export (CZ-5): one click on the View tab (the X10-RIBBON re-home) POSTs the app\'s canonical vsdx to the LIVE conversion endpoint — the matrix now carries a real vsdx→svg pair, the server renders the parsed shape tree to a standalone SVG — and the app downloads the converted bytes; the probe asserts the browser\'s real download event (suggested name diagram.svg), reads the downloaded file back (<svg with the xmlns, the silhouettes <rect, the connector ink <line, the fixture\'s "Start" label), and an untouched 4-shape engine' }
      : { key: 'View:cmd-export-svg', verdict: 'gap',
          effect: 'GAP: svg export needs the docserver conversion service (status 501 on the static gate) — the probe asserts the honest refusal and an untouched 4-shape sample' },
    probe: DS ? exportDs('cmd-export-svg', 'exportSvg', 'svg', 'View') : fileRefusal('cmd-export-svg', 'exportSvg —', 'View'),
  },
  {
    meta: DS
      ? { key: 'File:cmd-export-png', verdict: 'proved',
          effect: 'docserver-backed png export (CZ-5): one click on the File tab POSTs the app\'s canonical vsdx to the LIVE conversion endpoint — the matrix now carries a real vsdx→png pair, the server rasterizes the parsed shape tree and encodes a real PNG — and the app downloads the converted bytes; the probe asserts the browser\'s real download event (suggested name diagram.png), reads the downloaded file back (PNG signature + IHDR, the letter page raster at 96 dpi = 816×1056), and an untouched 4-shape engine' }
      : { key: 'File:cmd-export-png', verdict: 'gap',
          effect: 'GAP: png export needs the docserver conversion service (status 501 on the static gate) — the probe asserts the honest refusal and an untouched 4-shape sample' },
    probe: DS ? exportDs('cmd-export-png', 'exportPng', 'png') : fileRefusal('cmd-export-png', 'exportPng —'),
  },

// ── Edit: the two former host gaps are REAL hosts now (E-FORMAT-HONESTY) ──
{
  meta: { key: 'Edit:cmd-find', verdict: 'proved',
    effect: 'the plain click searches for the document\'s FIRST label ("Start" — the bar has no text field) and SELECTS the match (woProbe selection ids = ["1"], status counts it); with another shape pre-selected the same click still finds "Start" (the search is document-wide, not selection-scoped); the document is untouched and no undo entry ever lands (selection is not a mutation)' },
  probe: async (page) => {
    await L.reset(page);
    await L.setup(page, 'fixture');
    await L.tab(page, 'Edit');
    const d = await L.doc(page);
    L.assert(d.shapes === 4, `the sample diagram is live (${d.shapes} shapes)`);
    L.assert((await L.selection(page)).count === 0, 'nothing selected before the find');
    const depth0 = (await L.render(page)).undo_depth;
    const st = await L.click(page, 'cmd-find');
    L.assert((st || '').includes('found 1 match(es) for "Start"'),
      `the plain click found the first label (${String(st).slice(0, 80)})`);
    const sel = await L.selection(page);
    L.assert(sel.count === 1 && sel.ids[0] === '1', `the match selected (${JSON.stringify(sel.ids)})`);
    L.assert((await L.render(page)).undo_depth === depth0, 'no undo entry — selection is not a mutation');
    // Document-wide, not selection-scoped: pre-select a different shape, the same click
    // still finds "Start" and selects IT.
    await L.setup(page, 'select 4');
    const st2 = await L.click(page, 'cmd-find');
    L.assert((st2 || '').includes('found 1 match(es) for "Start"'),
      `the search stays document-wide with a selection live (${String(st2).slice(0, 70)})`);
    const sel2 = await L.selection(page);
    L.assert(sel2.count === 1 && sel2.ids[0] === '1', 'the found shape is selected, not the pre-selected one');
    const after = await L.doc(page);
    L.assert(after.shapes === 4 && after.connectors === 3, 'the engine is untouched by find');
  },
},
{
  meta: { key: 'Edit:cmd-format', verdict: 'proved',
    effect: 'one click normalises EVERY shape on the page to the app\'s insert standard — all four fixture fills (#34a853 / #4285f4 / #fbbc04 / #ea4335) become #4472c4 in the ENGINE (woProbe shape reads, stroke #1f1f1f), the run reports "formatted 4 shape(s) across 1 page(s)", and one undo step restores each shape\'s own fill exactly' },
  probe: async (page) => {
    await L.reset(page);
    await L.setup(page, 'fixture');
    await L.tab(page, 'Edit');
    const before = {};
    for (const id of ['1', '2', '3', '4']) before[id] = (await L.shape(page, id)).fill;
    const distinct = [...new Set(Object.values(before))];
    L.assert(distinct.length === 4, `the fixture carries four distinct fills (${distinct.join(',')})`);
    const st = await L.click(page, 'cmd-format');
    L.assert((st || '').includes('formatted 4 shape(s) across 1 page(s): fill #4472c4 stroke #1f1f1f width 0.01'),
      `the document-wide run reports its scope (${String(st).slice(0, 90)})`);
    for (const id of ['1', '2', '3', '4']) {
      const sh = await L.shape(page, id);
      L.assert(sh.fill === '#4472c4' && sh.stroke === '#1f1f1f',
        `shape ${id} carries the standard (fill ${sh.fill}, stroke ${sh.stroke})`);
    }
    L.assert((await L.render(page)).undo_depth === 1, 'the format is undoable (one snapshot)');
    await L.tab(page, 'Home');
    await L.click(page, 'cmd-undo');
    for (const id of ['1', '2', '3', '4']) {
      const sh = await L.shape(page, id);
      // The VSDX roundtrip uppercases hex — compare paint-equal.
      L.assert(String(sh.fill).toLowerCase() === String(before[id]).toLowerCase(),
        `undo restores shape ${id}'s own fill (${sh.fill})`);
    }
    L.assert((await L.doc(page)).shapes === 4, 'the document shape count is untouched');
  },
},

// ── View: the 5 X10-RIBBON spec controls — the reshaped bar's new commands ──────────────
// The verdict contract holds: PROVED = the real effect asserted (chrome flips read off the
// DOM + the probe's bar chrome; the word-wrap store flip), GAP = the unshipped surface,
// the HONEST refusal asserted and the engine untouched. Never fake a surface.
{
  meta: { key: 'View:cmd-show-toolbar', verdict: 'proved',
    effect: 'one click — the chrome toolbar flag flips false AND the .app frame carries no-toolbar so the command bar computes display:none (the controls stay mounted — a DOM click on the hidden checkbox drives the same handler); the second click restores the flag, drops the class and the bar is visible again' },
  probe: async (page) => {
    await L.reset(page);
    await L.tab(page, 'View');
    L.assert((await L.bar(page)).chrome.toolbar === true, 'the command bar starts shown');
    const cls = () => page.evaluate(() => document.querySelector('.app').classList.contains('no-toolbar'));
    const shown = () => page.evaluate(() => getComputedStyle(document.querySelector('.appframe-commandbar')).display !== 'none');
    L.assert((await cls()) === false, 'no no-toolbar class on the frame');
    L.assert((await shown()) === true, 'the command bar computes visible');
    const st = await L.click(page, 'cmd-show-toolbar');
    L.assert((st || '').startsWith('showToolbar ok — command bar hidden'),
      `the ack names the hide (${String(st).slice(0, 80)})`);
    L.assert((await L.bar(page)).chrome.toolbar === false, 'the chrome toolbar flag flipped false');
    L.assert((await cls()) === true, 'the frame carries no-toolbar');
    L.assert((await shown()) === false, 'the command bar computes display:none');
    // The checkbox itself lives in the hidden bar — the DOM click is the same handler.
    await page.$eval('#cmd-show-toolbar', (el) => el.click());
    await page.waitForTimeout(80);
    L.assert((await L.status(page)).startsWith('showToolbar ok — command bar shown'),
      `the re-show ack names it (${String(await L.status(page)).slice(0, 70)})`);
    L.assert((await L.bar(page)).chrome.toolbar === true, 'the chrome toolbar flag is back true');
    L.assert((await cls()) === false, 'no-toolbar is gone from the frame');
    L.assert((await shown()) === true, 'the command bar computes visible again');
  },
},
{
  meta: { key: 'View:cmd-show-statusbar', verdict: 'proved',
    effect: 'one click — the chrome statusbar flag flips false AND the .app frame carries no-statusbar so the status line computes display:none — yet commands still report (the toggle\'s own ack moved the hidden line\'s text); the second click restores the flag, drops the class and the line is visible again' },
  probe: async (page) => {
    await L.reset(page);
    await L.tab(page, 'View');
    L.assert((await L.bar(page)).chrome.statusbar === true, 'the status line starts shown');
    const cls = () => page.evaluate(() => document.querySelector('.app').classList.contains('no-statusbar'));
    const shown = () => page.evaluate(() => getComputedStyle(document.querySelector('.statusbar')).display !== 'none');
    L.assert((await cls()) === false, 'no no-statusbar class on the frame');
    L.assert((await shown()) === true, 'the status line computes visible');
    const st = await L.click(page, 'cmd-show-statusbar');
    L.assert((st || '').startsWith('showStatusbar ok — status bar hidden'),
      `the ack names the hide (${String(st).slice(0, 80)})`);
    L.assert((await L.bar(page)).chrome.statusbar === false, 'the chrome statusbar flag flipped false');
    L.assert((await cls()) === true, 'the frame carries no-statusbar');
    L.assert((await shown()) === false, 'the status line computes display:none');
    // The line is invisible but alive: the checkbox (in the still-shown command bar) drove
    // it, and its text moved — commands report even when the sentence is not visible.
    const st2 = await L.click(page, 'cmd-show-statusbar');
    L.assert((st2 || '').startsWith('showStatusbar ok — status bar shown'),
      `the hidden line still reported and the re-show ack names it (${String(st2).slice(0, 70)})`);
    L.assert((await L.bar(page)).chrome.statusbar === true, 'the chrome statusbar flag is back true');
    L.assert((await cls()) === false, 'no-statusbar is gone from the frame');
    L.assert((await shown()) === true, 'the status line computes visible again');
  },
},
{
  meta: { key: 'View:cmd-toggle-word-wrap', verdict: 'proved',
    effect: 'one click — the store wordWrap flag flips true→false and back (read off woProbe bar chrome — the store flip is the whole effect, parity with the React app\'s own store-only setWordWrap), the ack names the unmounted Monaco code-editor surface the flag would wrap, and the document plus the undo stack are untouched (a store flip is not a document mutation)' },
  probe: async (page) => {
    await L.reset(page);
    await L.tab(page, 'View');
    const wrap = async () => (await L.bar(page)).chrome.word_wrap;
    L.assert((await wrap()) === true, 'the store starts wrapped (the React store default wordWrap = true)');
    const shapes0 = (await L.doc(page)).shapes;
    const st = await L.click(page, 'cmd-toggle-word-wrap');
    L.assert((st || '').startsWith('toggleWordWrap ok — word wrap off'),
      `the ack names the flip (${String(st).slice(0, 80)})`);
    L.assert((st || '').includes('the Monaco code-editor surface is not mounted in this port'),
      'the ack names the unmounted surface the flag would wrap');
    L.assert((await wrap()) === false, 'the store wordWrap flag flipped false');
    const st2 = await L.click(page, 'cmd-toggle-word-wrap');
    L.assert((st2 || '').startsWith('toggleWordWrap ok — word wrap on'),
      `the second click flips it back (${String(st2).slice(0, 70)})`);
    L.assert((await wrap()) === true, 'the store wordWrap flag is back true');
    L.assert((await L.doc(page)).shapes === shapes0, 'the document is untouched by the store flip');
    L.assert((await L.render(page)).undo_depth === 0, 'no undo entry — a store flip is not a document mutation');
  },
},
{
  meta: { key: 'View:cmd-toggle-editor-mode', verdict: 'proved',
    effect: 'one click — the canvas swaps for the generated OUTLINE surface: a read-only mono textarea (PZ-EDITOR-MODE\'s dependency-free v1 of the React app\'s editor-mode code surface — no Monaco, no new dependency) whose text is re-rendered from the LIVE document, one line per node (id/name + silhouette kind) and one per edge (from -> to): the seeded 2 nodes + 1 glued edge all appear by name, an edit made while the outline is up lands in it in place (never a stale snapshot), the second click restores the canvas, and the flips themselves move no document byte, push no undo entry and move no zoom (the probe\'s one undo entry is its own mid-edit insert)' },
  probe: async (page) => {
    await L.reset(page);
    // Seed a SMALL diagram through the app's own paths: 2 nodes + 1 glued edge.
    await L.setup(page, 'insert rectangle', 'insert process', 'connect 1 2');
    await L.tab(page, 'View');
    const canvasShown = () => page.evaluate(() => {
      const c = document.querySelector('.workspace .page canvas');
      return !!c && getComputedStyle(c).display !== 'none';
    });
    L.assert(await canvasShown(), 'the canvas starts visible (canvas mode)');
    const before = await L.doc(page);
    L.assert(before.shapes === 2 && before.connectors === 1 && before.page_count === 1,
      `the seed is live (2 nodes + 1 edge, got ${before.shapes}/${before.connectors})`);
    const names = await page.evaluate(
      () => JSON.parse(window.woProbe('page')).shapes_detail.map((s) => s.name),
    );
    const depth0 = (await L.render(page)).undo_depth;
    const zoom0 = (await L.layout(page)).zoom;
    let depthMid = depth0;

    // FLIP IN — the outline surface replaces the canvas.
    const st = await L.click(page, 'cmd-toggle-editor-mode');
    L.assert((st || '').startsWith('toggleEditorMode ok'),
      `the click answers ok (${String(st).slice(0, 70)})`);
    L.assert((st || '').includes('outline view'), 'the ack names the outline surface');
    await page.waitForSelector('.workspace textarea.outline-view', { timeout: 5000 });
    const surface = () => page.evaluate(() => {
      const t = document.querySelector('.workspace textarea.outline-view');
      return t
        ? { visible: getComputedStyle(t).display !== 'none' && t.offsetParent !== null,
            readonly: t.readOnly, value: t.value }
        : null;
    });
    const s1 = await surface();
    L.assert(s1 && s1.visible, 'the outline surface is visible (textarea in the workspace)');
    L.assert(s1.readonly, 'the outline textarea is read-only (a generated view, not a hand editor)');
    L.assert(await page.evaluate(() => !document.querySelector('.workspace .page')),
      'the canvas is gone while the outline is up (a real surface flip)');
    for (const n of names) {
      L.assert(s1.value.includes(n), `the outline names the seeded node (${n})`);
    }
    const edges = (await L.connectors(page)).edges;
    L.assert(edges.length === 1, 'the seed carries one edge');
    L.assert(s1.value.includes(`${edges[0].from} -> ${edges[0].to}`),
      `the outline carries the edge (${edges[0].from} -> ${edges[0].to})`);
    const em = await L.probe(page, 'editor');
    L.assert(em.mode === 'outline' && em.outline_text === s1.value,
      'the engine-side editor arm agrees with the textarea (mode + text)');
    // LIVE proof: an edit while the outline is up re-renders it — never a stale snapshot.
    // (The edit DOES push an undo entry — it is the app's own insert path — so the
    // no-undo baseline for the flip-out is re-read here; the flips must add none.)
    await L.setup(page, 'insert decision');
    depthMid = (await L.render(page)).undo_depth;
    const s2 = await surface();
    L.assert(s2 && s2.value.includes('Decision.1'),
      'the outline re-rendered from the live doc (the new node appeared in place)');
    L.assert((await L.probe(page, 'editor')).outline_text === s2.value,
      'the editor arm tracks the same live text');
    const mid = await L.doc(page);
    L.assert(mid.shapes === 3 && mid.connectors === 1 && mid.page_count === 1,
      'the doc is the seed + the edit (3 nodes, 1 edge) — the flip added nothing');

    // FLIP OUT — the canvas comes back.
    const st2 = await L.click(page, 'cmd-toggle-editor-mode');
    L.assert((st2 || '').startsWith('toggleEditorMode ok') && (st2 || '').includes('canvas view'),
      `the second click names the canvas (${String(st2).slice(0, 70)})`);
    await page.waitForSelector('.workspace .page canvas', { timeout: 5000 });
    L.assert(await canvasShown(), 'the canvas is back (canvas mode restored)');
    L.assert(await page.evaluate(() => !document.querySelector('.outline-view')),
      'the outline surface is gone');
    L.assert((await L.probe(page, 'editor')).mode === 'canvas',
      'the editor arm reports canvas again');
    const after = await L.doc(page);
    L.assert(after.shapes === mid.shapes && after.connectors === mid.connectors && after.page_count === 1,
      'the doc is unchanged by the toggling itself');
    L.assert((await L.render(page)).undo_depth === depthMid,
      'no undo entry — the mode flips are not mutations (only the mid-edit was)');
    L.assert((await L.layout(page)).zoom === zoom0, 'the layout (zoom) is untouched by the flips');
  },
},
{
  meta: { key: 'View:cmd-show-left-panel', verdict: 'gap',
    effect: 'GAP (the honest refusal): no left-panel surface exists in this port to show — the click answers "showLeftPanel — left panel — no left-panel surface exists in this port to show (the shapes palette lives on the Home tab; the minimap is the Code Editor group\'s own control)", and the engine is untouched' },
  probe: async (page) => {
    await L.reset(page);
    await L.tab(page, 'View');
    const before = await L.doc(page);
    const st = await L.click(page, 'cmd-show-left-panel');
    L.assert((st || '').startsWith('showLeftPanel — left panel — no left-panel surface exists in this port to show'),
      `the honest refusal names the absent surface (${String(st).slice(0, 100)})`);
    L.assert((st || '').includes('the shapes palette lives on the Home tab'),
      'the refusal names where the surfaces actually live');
    const after = await L.doc(page);
    L.assert(after.shapes === before.shapes && after.page_count === before.page_count,
      'the engine is untouched by the refused command');
    L.assert((await L.render(page)).undo_depth === 0, 'no undo entry — the refusal is not a mutation');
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
      'visio-leptos EFFECT results — one probe per command-bar control (35 — the ' +
      'X10-RIBBON reshaped bar: the 30 measured controls plus the 5 new spec commands ' +
      'toggle-editor-mode / toggle-word-wrap / show-toolbar / show-statusbar / ' +
      'show-left-panel, and cmd-export-svg re-homed File → View). Each probe ' +
      'sets the state the control needs through window.woSetup (the app\'s own op paths), ' +
      'drives the control through the REAL bus (a click / selectOption), and reads the ' +
      'RESULT out of the engine with window.woProbe (doc / page / shape:<id> / selection ' +
      '/ connectors / layout / render / bar / editor). verdict "proved" = the effect was ' +
      'asserted in the engine (for the chrome Show toggles: in the DOM as well — the ' +
      'command bar / status line really hide and show; for editor mode: the generated ' +
      'outline textarea really replaces and restores the canvas, re-rendered from the ' +
      'live document on each flip); verdict "gap" = the control\'s effect does not ' +
      'exist in this app — the absent left-panel surface, or the docserver\'s own ' +
      'answer when a file verb needs one and none is wired — and the probe asserts the ' +
      'honest refusal and an untouched engine instead, with the named reason. With ' +
      'WO_DOCSERVER_URL set the save control drives the LIVE docserver (proved through ' +
      'the real save/reload round-trip) and the svg/png exports drive its LIVE ' +
      'vsdx→svg and vsdx→png conversion pairs (CZ-5 closed the export plane: the x2t ' +
      'diagram renderer turns the parsed shape tree into a standalone SVG / a real PNG ' +
      'server-side, the app downloads the converted bytes, and the probe asserts the ' +
      'browser\'s real download event and reads the file back — the SVG\'s own markup, ' +
      'the PNG\'s own container); without the URL they assert the honest refusal.',
    );
  }
  console.log(`effect cohort: ${L.passed} asserts passed, ${L.failed} failed, ${controls.length} control(s)`);
  process.exit(broken || L.failed ? 1 : 0);
})().catch((e) => { console.error('EFFECTS runtime error —', e.message); process.exit(2); });
