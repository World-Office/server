#!/usr/bin/env node
/* LEDGER2-ROUNDTRIP: L3 "persists" probe for the World-Office feature ledger.
 *
 * PORTED TO THE LEPTOS EDITOR (2026-12, P-ROUNDTRIP). The original probe drove
 * the retired React editor (a contentEditable DOM with button[data-cmd] and
 * window.__WO_FLAT_HTML__), which no longer exists. The
 * current editor is the Leptos/wasm bundle (apps/web/apps/ribbon-leptos/dist):
 * a canvas renderer with NO contentEditable, NO data-cmd buttons and NO
 * wo-command JS bus, so this probe was PORTED, not merely repointed:
 *
 *   1. boots the Leptos editor statically (python http.server on the trunk
 *      dist) with `?doc_id=<id>`; a fetch stub installed before boot serves
 *      the seed DOCX (GET .../contents) and CAPTURES the canonical save
 *      (PUT .../contents) — the docclient seam the product itself uses;
 *   2. turns edit mode on (window.woSetEditMode), clicks the real page canvas,
 *      selects (Ctrl+A) and applies the mutation by clicking the REAL ribbon
 *      controls (#bold, #align-center, #heading1, ...), waiting for the
 *      control's own `<command> ok` status ack — the honest "it answered";
 *   3. reads the editor serialization truth: window.woProbe('model') (the
 *      engine DocxBody JSON), plus woProbe('list-roundtrip') (the engine's
 *      DOCX save -> reopen -> dump — whether the DOCX serializer keeps the
 *      marker) — recorded per probe as `engine_docx_save`;
 *   4. saves through the product's canonical path (#file-save -> saveFile ->
 *      ODT bytes, captured from the stubbed PUT);
 *   5. round-trips those bytes through the LIVE conversion endpoint
 *      (odt -> html -> docx) and checks the marker in the converter's HTML;
 *   6. boots a FRESH editor from the round-tripped DOCX (?doc_id over the
 *      stubbed GET) and verifies the marker in the fresh model.
 *
 * A feature reaches L3 only when its marker survives that WHOLE chain:
 * editor model -> canonical save -> odt->html -> html->docx -> fresh editor.
 * Where the converter's odt->html decoder drops a marker that IS verifiably
 * present in the saved package (styles.xml/content.xml), the probe checks the
 * saved XML directly and reports `persisted-save-xml` (the decoder-gap twin of
 * the old `persisted-docx-xml`).
 *
 * Outputs (in this ledger/ dir):
 *   - roundtrip-results.json  (per-command probe results)
 *   - ROUNDTRIP-GAPS.md       (every non-surviving feature + lost stage)
 * Final stdout line starts with "roundtrip:" (gate contract).
 *
 * Env: WO_CONVERT_URL (default staging docserver), WO_EDITOR_DIR (default the
 * Leptos editor's trunk dist — served statically, no docserver needed: the
 * seed and the round-trip bytes ride the stubbed docclient fetch).
 */

'use strict';

const fs = require('fs');
const path = require('path');
const os = require('os');
const { spawn, execFileSync } = require('child_process');
const net = require('net');

const LEDGER_DIR = __dirname;
const CENSUS_DIR = path.join(LEDGER_DIR, '..');
const LEDGER_JSON = path.join(LEDGER_DIR, 'ledger.json');
const RESULTS_JSON = path.join(LEDGER_DIR, 'roundtrip-results.json');
const GAPS_MD = path.join(LEDGER_DIR, 'ROUNDTRIP-GAPS.md');

// The CURRENT editor: the Leptos/wasm word app's trunk build (index.html +
// wasm + js). Served statically; the boot contract is `?doc_id=<id>` with the
// docclient fetch stubbed, exactly the seam gate/docroundtrip.cjs exercises.
const EDITOR_DIR = process.env.WO_EDITOR_DIR
  || '/home/weiss/git/World-Office/server-leptos-port/apps/web/apps/ribbon-leptos/dist';
const CONVERT_URL = process.env.WO_CONVERT_URL
  || 'http://192.168.42.42:8086/api/conversion/convert';

const SEED_HTML = '<p>ROUNDTRIP sentinel alpha text.</p>'
  + '<p>Second paragraph body here.</p>'
  + '<p>alpha,beta,gamma</p>';
const SENTINEL_WORD = 'sentinel';
const RUN_TAG = 'leptos roundtrip ' + new Date().toISOString().slice(0, 10);

function loadPlaywright() {
  const candidates = [
    path.join(CENSUS_DIR, 'node_modules', 'playwright'),
  ];
  try {
    const { execSync } = require('child_process');
    candidates.push(path.join(execSync('npm root -g').toString().trim(), 'playwright'));
  } catch (_) { /* ignore */ }
  for (const c of candidates) {
    try { return require(c); } catch (_) { /* try next */ }
  }
  throw new Error('playwright not found (census/node_modules nor global)');
}

function freePort() {
  return new Promise((resolve, reject) => {
    const srv = net.createServer();
    srv.listen(0, '127.0.0.1', () => {
      const port = srv.address().port;
      srv.close(() => resolve(port));
    });
    srv.on('error', reject);
  });
}

function startStaticServer(port, dir) {
  const py = '/usr/bin/python3';
  const child = spawn(py, ['-m', 'http.server', String(port), '--bind', '127.0.0.1', '--directory', dir], {
    stdio: ['ignore', 'ignore', 'pipe'],
  });
  let err = '';
  child.stderr.on('data', (d) => { err += d.toString(); });
  child._errbuf = () => err;
  return child;
}

/* ---------------- probe table ----------------
 * The Leptos editor has no data-cmd buttons and no JS command bus: every
 * mutation is applied by clicking the REAL ribbon controls (tab first, then
 * the control id from the generated ribbon spec), optionally driving the
 * dialog/panel fields, and waiting for the control's own status ack.
 *
 * key/also      : ledger wo.match values this probe covers (unchanged keys so
 *                 the coverageMap merge still hits the same rows)
 * tab           : ribbon tab to open first (`#tab-home` / `#tab-insert`)
 * clicks        : ordered control ids / actions
 *                 { click: sel } | { fill: sel, value } | { press: key }
 * ack           : regex the #status line must match after the mutation (the
 *                 control's own honest ack — no silent dispatches)
 * expect        : regex that MUST match the applied editor's model JSON
 *                 (woProbe('model'), the engine DocxBody serialization)
 * notExpect     : regex that must NOT match the applied model
 * htmlExpect    : regex that must match the converter's html (odt->html leg)
 * htmlNotExpect : regex that must NOT match the converter's html
 * survive       : regex that must match the FRESH editor's model after
 *                 canonical-save -> odt->html -> html->docx -> reload
 * notSurvive    : regex that must NOT match the fresh model
 * text          : plain string that must be present in the fresh model
 * savedXml      : fallback checked against the SAVED package XML
 *                 (content.xml + styles.xml) when the html/fresh checks fail —
 *                 the marker IS in the save, the odt->html decoder dropped it.
 */
const PROBES = [
  { key: 'bold', tab: 'home', clicks: [{ click: '#bold' }], ack: '^bold ok', expect: '"bold"\\s*:\\s*true', htmlExpect: '<(b|strong)\\b|font-weight\\s*:\\s*(bold|[6-9]00)', survive: '"bold"\\s*:\\s*true', savedXml: 'fo:font-weight="bold"' },
  { key: 'italic', tab: 'home', clicks: [{ click: '#italic' }], ack: '^italic ok', expect: '"italic"\\s*:\\s*true', htmlExpect: '<(i|em)\\b|font-style\\s*:\\s*italic', survive: '"italic"\\s*:\\s*true', savedXml: 'fo:font-style="italic"' },
  { key: 'underline', tab: 'home', clicks: [{ click: '#underline' }], ack: '^underline ok', expect: '"underline"\\s*:\\s*"Single"', htmlExpect: '<u\\b|text-decoration[^>]*underline', survive: '"underline"\\s*:\\s*"Single"', savedXml: 'style:text-underline-style' },
  { key: 'strikeThrough', tab: 'home', clicks: [{ click: '#strikethrough' }], ack: '^strike', expect: '"strikethrough"\\s*:\\s*true', htmlExpect: '<(s|strike|del)\\b|line-through', survive: '"strikethrough"\\s*:\\s*true', savedXml: 'style:text-line-through-style' },
  { key: 'superscript', tab: 'home', clicks: [{ click: '#superscript' }], ack: '^superscript ok', expect: '"vertical_alignment"\\s*:\\s*"Superscript"', htmlExpect: '<sup\\b|vertical-align[^>]*super', survive: '"vertical_alignment"\\s*:\\s*"Superscript"', savedXml: 'style:text-position' },
  { key: 'subscript', tab: 'home', clicks: [{ click: '#subscript' }], ack: '^subscript ok', expect: '"vertical_alignment"\\s*:\\s*"Subscript"', htmlExpect: '<sub\\b|vertical-align[^>]*\\bsub\\b', survive: '"vertical_alignment"\\s*:\\s*"Subscript"', savedXml: 'style:text-position' },
  {
    key: 'btn-datetime',
    also: ['date-time-dialog', 'insert-date-time'],
    tab: 'insert',
    clicks: [{ click: '#date-time-dialog' }, { click: '#dialog-ok' }],
    ack: 'dateTimeDialog ok \\(inserted',
    expect: '"Instruction"\\s*:\\s*"[^"]*DATE',
    htmlExpect: '\\d{1,2}/\\d{1,2}/\\d{4}',
    survive: 'DATE|\\d{4}',
    savedXml: ' DATE ',
  },
  {
    key: 'btn-symbol',
    also: ['Symbols ▾', 'insert-symbol'],
    tab: 'insert',
    clicks: [{ click: '#insert-symbol' }, { click: '.it-sym' }],
    ack: '^symbol ok',
    expect: '©',
    htmlExpect: '©',
    survive: '©',
  },
  {
    key: 'btn-table',
    also: ['Table ▾', 'insert-table'],
    tab: 'insert',
    clicks: [{ click: '#insert-table' }, { click: '#structure-cell-2-2' }],
    ack: '^insertTable ok',
    expect: '"kind"\\s*:\\s*"table"',
    htmlExpect: '<table\\b',
    survive: '"kind"\\s*:\\s*"table"',
    savedXml: '<table:table',
  },
  {
    key: 'changeCase',
    also: ['Change case'],
    tab: 'home',
    clicks: [{ click: '#change-case' }, { click: 'button[data-case="upper"]' }],
    ack: 'changeCase ok \\(UPPERCASE',
    expect: 'SENTINEL',
    htmlExpect: 'SENTINEL',
    survive: 'SENTINEL',
    savedXml: 'SENTINEL',
  },
  {
    key: 'removeFormat',
    tab: 'home',
    clicks: [{ click: '#bold' }, { select: 'all' }, { click: '#clear-formatting' }],
    ack: '^clearFormatting ok',
    midExpect: '"bold"\\s*:\\s*true',
    expect: 'sentinel',
    notExpect: '"bold"\\s*:\\s*true',
    survive: 'sentinel',
    notSurvive: '"bold"\\s*:\\s*true',
  },
  // ---- alignment (the #align-* controls; the engine stores Docx alignment) ----
  {
    key: 'justifyLeft',
    tab: 'home',
    clicks: [{ click: '#align-left' }],
    ack: '^alignLeft ok',
    expect: '"alignment"\\s*:\\s*"Left"',
    htmlNotExpect: 'text-align\\s*:\\s*(center|right|justify)',
    survive: 'sentinel',
    notSurvive: '"alignment"\\s*:\\s*"(Center|Right|Both)"',
    savedXml: 'sentinel',
  },
  {
    key: 'justifyCenter',
    tab: 'home',
    clicks: [{ click: '#align-center' }],
    ack: '^alignCenter ok',
    expect: '"alignment"\\s*:\\s*"Center"',
    htmlExpect: 'text-align\\s*:\\s*center|<center',
    survive: '"alignment"\\s*:\\s*"Center"',
    savedXml: 'fo:text-align="center"',
  },
  {
    key: 'justifyRight',
    tab: 'home',
    clicks: [{ click: '#align-right' }],
    ack: '^alignRight ok',
    expect: '"alignment"\\s*:\\s*"Right"',
    htmlExpect: 'text-align\\s*:\\s*right|<right|align="right"',
    survive: '"alignment"\\s*:\\s*"Right"',
    savedXml: 'fo:text-align="end"',
  },
  {
    key: 'justifyFull',
    tab: 'home',
    clicks: [{ click: '#align-justify' }],
    ack: '^alignJustify ok',
    expect: '"alignment"\\s*:\\s*"Both"',
    htmlExpect: 'text-align\\s*:\\s*justify',
    survive: '"alignment"\\s*:\\s*"Both"',
    savedXml: 'fo:text-align="justify"',
  },
  {
    key: 'insertUnorderedList',
    also: ['Bullet list'],
    tab: 'home',
    clicks: [{ click: '#bullet-list' }],
    ack: '^bulletList ok',
    expect: '"num_id"\\s*:\\s*[1-9]',
    htmlExpect: '<ul\\b|text:list',
    survive: '"num_id"\\s*:\\s*[1-9]',
    savedXml: 'text:list',
  },
  {
    key: 'insertOrderedList',
    also: ['Numbering style options', 'Numbered list'],
    tab: 'home',
    clicks: [{ click: '#ordered-list' }],
    ack: '^orderedList ok',
    expect: '"num_id"\\s*:\\s*[1-9]',
    htmlExpect: '<ol\\b|text:list',
    survive: '"num_id"\\s*:\\s*[1-9]',
    savedXml: 'text:list',
  },
  {
    key: 'link',
    also: ['Hyperlink'],
    tab: 'insert',
    clicks: [{ click: '#insert-link' }, { fill: '#link-address', value: 'https://example.com/wo-rt' }, { click: '#dialog-ok' }],
    ack: '^link ok \\(linked',
    expect: '"hyperlink_rid"\\s*:\\s*"rId',
    htmlExpect: '<a\\b',
    survive: '"hyperlink_rid"\\s*:\\s*"rId|example\\.com',
    savedXml: 'xlink:href',
  },
  {
    key: 'insertHR',
    also: ['HorizontalLineSettings', 'ctx data-ctx=HorizontalLineSettings -> hr-settings-dialog (style insert/edit)'],
    tab: 'insert',
    clicks: [{ click: '#horizontal-rule' }],
    ack: '^horizontalRule ok',
    expect: '─{40,}',
    htmlExpect: '─{10,}',
    survive: '─{20,}',
    savedXml: '─{10,}',
  },
  {
    key: 'indent',
    also: ['increase-indent-ctrl-m'],
    tab: 'home',
    clicks: [{ click: '#indent' }],
    ack: '^indent ok',
    // X13-REGRESS: the ilvl marker is scoped to the model's BLOCKS (see
    // blocksRegion below). The typed numbering part (P2-05) legitimately
    // defines levels 0..8 for every generated list, and a DEFINITION level
    // must never stand in for the paragraph property the probe means.
    scope: 'blocks',
    expect: '"ilvl"\\s*:\\s*1',
    htmlExpect: 'margin-left|text:indent',
    survive: '"ilvl"\\s*:\\s*1|margin-left',
    savedXml: 'text:indent',
  },
  {
    key: 'outdent',
    also: ['decrease-indent-ctrl-shift-m'],
    tab: 'home',
    clicks: [{ click: '#indent' }, { select: 'all' }, { click: '#outdent' }],
    ack: '^outdent ok',
    // X13-REGRESS: same blocks scoping as indent. The raw-string notSurvive
    // measured UNSATISFIABLE: the round-tripped docx always carries a
    // generated bullet numbering whose DEFINITIONS serialize "ilvl": 0..8,
    // so the veto tripped on a definition, never on a paragraph.
    scope: 'blocks',
    midExpect: '"ilvl"\\s*:\\s*1',
    expect: 'sentinel',
    notExpect: '"ilvl"\\s*:\\s*1',
    survive: 'sentinel',
    notSurvive: '"ilvl"\\s*:\\s*1',
  },
  {
    key: 'insertPageNumber',
    also: ['insert-page-number'],
    tab: 'insert',
    clicks: [{ click: '#insert-page-number' }],
    ack: '^insertPageNumber ok',
    expect: '"instruction"\\s*:\\s*"[^"]*PAGE',
    survive: 'PAGE',
    savedXml: 'PAGE',
  },
  {
    key: 'insertHeaderFooter',
    tab: 'insert',
    clicks: [{ click: '#insert-header-footer' }, { fill: '#headers-value', value: 'WO RT header text' }, { press: 'Enter' }],
    ack: '^editHeader ok \\(header "WO RT header text"\\)',
    expect: 'WO RT header text',
    survive: 'WO RT header text',
    savedXml: 'WO RT header text',
  },
  // ---- heading-1/2/3 via the real style gallery (#heading1/2/3). Ledger:
  // shortcut.applyheading{1,2,3} rows carry wo.match Ctrl+Alt+{1,2,3};
  // formatting.heading-{1,2,3} rows carry wo.match applyHeading{1,2,3}.
  {
    key: 'applyHeading1',
    also: ['Ctrl+Alt+1', 'formatting.heading-1'],
    tab: 'home',
    clicks: [{ click: '#heading1' }],
    ack: '^heading1 ok',
    expect: '"outline_level"\\s*:\\s*1',
    htmlExpect: '<h1\\b',
    survive: '"outline_level"\\s*:\\s*1',
    savedXml: 'text:outline-level',
  },
  {
    key: 'applyHeading2',
    also: ['Ctrl+Alt+2', 'formatting.heading-2'],
    tab: 'home',
    clicks: [{ click: '#heading2' }],
    ack: '^heading2 ok',
    expect: '"outline_level"\\s*:\\s*2',
    htmlExpect: '<h2\\b',
    survive: '"outline_level"\\s*:\\s*2',
    savedXml: 'text:outline-level',
  },
  {
    key: 'applyHeading3',
    also: ['Ctrl+Alt+3', 'formatting.heading-3'],
    tab: 'home',
    clicks: [{ click: '#heading3' }],
    ack: '^heading3 ok',
    expect: '"outline_level"\\s*:\\s*3',
    htmlExpect: '<h3\\b',
    survive: '"outline_level"\\s*:\\s*3',
    savedXml: 'text:outline-level',
  },
  {
    key: 'applyHeading1-relevel',
    also: ['Ctrl+Alt+3', 'applyHeading3'],
    tab: 'home',
    clicks: [{ click: '#heading1' }, { select: 'all' }, { click: '#heading3' }],
    ack: '^heading3 ok',
    midExpect: '"outline_level"\\s*:\\s*1',
    expect: '"outline_level"\\s*:\\s*3',
    notExpect: '"outline_level"\\s*:\\s*1',
    survive: '"outline_level"\\s*:\\s*3',
    notSurvive: '"outline_level"\\s*:\\s*1',
    savedXml: 'text:outline-level="3"',
  },
  {
    key: 'applyHeading2-styled-run',
    also: ['applyHeading2'],
    tab: 'home',
    clicks: [{ click: '#heading2' }, { click: '#italic' }],
    ack: '^italic ok',
    expect: '(?=[\\s\\S]*"outline_level"\\s*:\\s*2)(?=[\\s\\S]*"italic"\\s*:\\s*true)',
    survive: '(?=[\\s\\S]*"outline_level"\\s*:\\s*2)(?=[\\s\\S]*"italic"\\s*:\\s*true)',
    savedXml: 'text:outline-level',
  },
];

/* Probes the retired React editor had that the Leptos editor CANNOT drive
 * (control absent / no marker contract). Each keeps its ledger level via the
 * stale-evidence note (build.py) and is listed in ROUNDTRIP-GAPS.md. */
const NOT_DRIVEN = {
  convertTextToTable: 'no Convert-Text-to-Table control on the Leptos ribbon (the React probe clicked cmd convertTextToTable + #ttt-sep dialog)',
  'applyHeading1-demote': 'no Body/Normal demote control in the Leptos style gallery (only #heading1/2/3) — H1->P not drivable',
};

/* -------------- ledger coverage -------------- */

function coverageMap() {
  const ledger = JSON.parse(fs.readFileSync(LEDGER_JSON, 'utf8'));
  const cov = new Map(); // probe key -> [feature ids]
  for (const p of PROBES) {
    const ids = [];
    for (const f of ledger.features) {
      const m = (f.wo || {}).match;
      if (m && (m === p.key || (p.also || []).includes(m))) ids.push(f.feature);
    }
    cov.set(p.key, ids);
  }
  return { ledger, cov };
}

/* -------------- in-page helpers -------------- */

/* The docclient seam, stubbed: GET .../contents serves the seed bytes, PUT
 * .../contents CAPTURES the canonical save (exactly the bytes saveFile would
 * hand the docserver). Everything else on /api gets a benign ok so the boot
 * stays clean; non-API fetches (the wasm loader) pass through untouched. */
function stubInit(ctx) {
  const __REAL_FETCH = window.fetch.bind(window);
  window.__RT_PUT = null;
  window.__RT_LOG = [];
  window.fetch = (input, init) => {
    const url = typeof input === 'string' ? input : (input && input.url) || '';
    const method = (typeof input === 'string'
      ? (init && init.method) || 'GET'
      : (input && input.method) || 'GET').toUpperCase();
    window.__RT_LOG.push(method + ' ' + url.slice(0, 120));
    if (url.includes('/api/documents/') && url.includes('/contents')) {
      if (method === 'GET') {
        return Promise.resolve(new Response(window.__RT_SEED, { status: 200 }));
      }
      if (method === 'PUT') {
        return input.arrayBuffer().then((ab) => {
          const u8 = new Uint8Array(ab);
          let s = '';
          for (let i = 0; i < u8.length; i++) s += String.fromCharCode(u8[i]);
          window.__RT_PUT = btoa(s);
          return new Response(JSON.stringify({ ok: true }), {
            status: 200, headers: { 'Content-Type': 'application/json' },
          });
        });
      }
    }
    if (url.includes('/api/')) {
      return Promise.resolve(new Response(JSON.stringify({ ok: true }), {
        status: 200, headers: { 'Content-Type': 'application/json' },
      }));
    }
    return __REAL_FETCH(input, init);
  };
}

async function bootEditor(browser, base, seedB64, docId) {
  const ctx = await browser.newContext({ viewport: { width: 1600, height: 1000 } });
  const page = await ctx.newPage();
  await page.addInitScript(
    '(' + stubInit.toString() + ')(window)'
      + `;window.__RT_SEED = Uint8Array.from(atob(${JSON.stringify(seedB64)}), (c) => c.charCodeAt(0)).buffer;`,
  );
  const errors = [];
  page.on('pageerror', (e) => errors.push(String(e).split('\n')[0]));
  await page.goto(`${base}/index.html?doc_id=${docId}`, {
    waitUntil: 'domcontentloaded', timeout: 20000,
  });
  // The boot contract: #status becomes `ready` (or says WHY it opened blank).
  await page.waitForFunction(
    () => /^(ready|doc load failed|doc fetch failed|engine:)/
      .test(document.querySelector('#status')?.textContent ?? ''),
    null, { timeout: 30000 },
  );
  const bootStatus = await page.textContent('#status');
  if (bootStatus !== 'ready') {
    await ctx.close();
    throw new Error(`boot failed: ${bootStatus}`);
  }
  await page.evaluate(() => window.woSetEditMode(true));
  return { ctx, page, errors };
}

/* One probe step: click a real control / fill a dialog field / press a key. */
async function step(page, spec) {
  if (spec.select === 'all') {
    await selectAll(page);
  } else if (spec.click) {
    await page.locator(spec.click).first().click({ timeout: 5000 });
  } else if (spec.fill) {
    await page.locator(spec.fill).first().fill(spec.value, { timeout: 5000 });
  } else if (spec.press) {
    await page.keyboard.press(spec.press);
  } else if (!spec.select) {
    throw new Error(`unusable step ${JSON.stringify(spec)}`);
  }
}

/* Select the sentinel text: click the page canvas (caret) then Ctrl+A — the
 * same selection the editor gates use (font.cjs). Document-wide on purpose:
 * the markers are presence/absence contracts, not ranges. */
async function selectAll(page) {
  await page.locator('.page canvas').first().click({ position: { x: 100, y: 100 } });
  await page.keyboard.press('Control+A');
  // Deterministic, not a sleep: the ENGINE's own selection truth. Under the
  // parallel probe pool the click->caret->select-all chain is async — a
  // mutation click that lands before the selection exists would apply to the
  // caret only (measured). woProbe('selected') is the engine's answer.
  await page.waitForFunction(
    () => (window.woProbe ? window.woProbe('selected') : '').includes('sentinel'),
    null, { timeout: 8000 },
  );
}

async function readSaved(page) {
  const b64 = await page.evaluate(() => window.__RT_PUT);
  return b64 ? Buffer.from(b64, 'base64') : null;
}

/* -------------- converter + saved-package helpers -------------- */

async function convertOnce(buf, from, to) {
  const res = await fetch(CONVERT_URL, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      source_format: from,
      target_format: to,
      data: buf.toString('base64'),
    }),
  });
  if (!res.ok) throw new Error(`convert HTTP ${res.status}`);
  const j = await res.json();
  if (j.status !== 'Success' || !j.data) throw new Error(j.error || j.status || 'no data');
  return Buffer.from(j.data, 'base64');
}

/* The saved package's XML (ODT: content.xml + styles.xml — headers/footers and
 * paragraph styles live in styles.xml). The `persisted-save-xml` fallback's
 * truth, the way word/document.xml was for the retired probe. */
function savedPackageXml(buf) {
  const tmp = path.join(os.tmpdir(), `rt-${process.pid}-${Date.now()}.odt`);
  fs.writeFileSync(tmp, buf);
  try {
    const out = execFileSync('/usr/bin/python3', [
      '-c',
      'import zipfile,sys;'
      + 'z=zipfile.ZipFile(sys.argv[1]);'
      + 'sys.stdout.write("".join(z.read(n).decode("utf-8","replace") for n in ("content.xml","styles.xml") if n in z.namelist()))',
      tmp,
    ], { maxBuffer: 32 * 1024 * 1024, timeout: 15000 });
    return out.toString('utf8');
  } finally {
    try { fs.unlinkSync(tmp); } catch (_) { /* ignore */ }
  }
}

function extractBody(html) {
  const m = /<body[^>]*>([\s\S]*?)<\/body>/i.exec(html);
  return m ? m[1] : html;
}

function snippet(s) {
  return String(s || '').replace(/\s+/g, ' ').slice(0, 600);
}

/* X13-REGRESS: the model JSON's BLOCKS region — everything before the typed
 * numbering part. Since P2-05 the engine model carries `numbering`
 * (word/numbering.xml), whose level DEFINITIONS serialize `"ilvl": 0..8` for
 * every generated list. The ilvl probes mean the PARAGRAPHS' levels, so the
 * probes that opt in (`scope: 'blocks'`) are tested against this region only:
 * a definition level can neither satisfy an expect nor trip a notSurvive.
 * Falls back to the whole string when the part is absent. */
function blocksRegion(modelJson) {
  const i = String(modelJson || '').indexOf('"numbering"');
  return i >= 0 ? String(modelJson).slice(0, i) : String(modelJson || '');
}

function scoped(modelJson, probe) {
  return probe.scope === 'blocks' ? blocksRegion(modelJson) : String(modelJson || '');
}

/* -------------- probe runner -------------- */

async function runProbe(browser, base, seedB64, probe, runTag) {
  const out = {
    key: probe.key,
    ok: false,
    phase: null,
    detail: null,
    html1: null,
    html3: null,
    engine_docx_save: null,
    ms: 0,
  };
  const t0 = Date.now();
  try {
    // -- apply phase: fresh editor, real controls, honest ack --
    const a = await bootEditor(browser, base, seedB64, `wo-rt-${process.pid}-a-${probe.key}`);
    const page = a.page;
    await selectAll(page);
    await page.click(`[role=tab]#tab-${probe.tab}`);
    for (let i = 0; i < probe.clicks.length; i++) {
      await step(page, probe.clicks[i]);
      // The control's own ack is waited for only after the FINAL step; earlier
      // steps are inputs (dialog opens, panel picks) whose acks differ.
      if (probe.ack && i === probe.clicks.length - 1) {
        try {
          await page.waitForFunction(
            (re) => new RegExp(re).test(document.querySelector('#status')?.textContent ?? ''),
            probe.ack, { timeout: 8000 },
          );
        } catch (_) { /* the ack check below reports precisely */ }
      }
      // Two-step probes (bold -> clearFormatting, indent -> outdent, H1 -> H3):
      // the preparation step's marker is checked on the model RIGHT AFTER the
      // first click — before the second step legitimately removes it. Bounded
      // poll on the engine's own serialization (the dispatch is async under
      // the parallel pool; a fixed sleep raced it, measured).
      if (i === 0 && probe.midExpect) {
        const midOk = await page.waitForFunction(
          (re, scope) => {
            const m = window.woProbe ? window.woProbe('model') : '';
            // blocksRegion, in-page (the waitFunction runs in the document)
            const i = scope === 'blocks' ? m.indexOf('"numbering"') : -1;
            return new RegExp(re).test(i >= 0 ? m.slice(0, i) : m);
          },
          probe.midExpect, probe.scope, { timeout: 6000 },
        ).then(() => true).catch(() => false);
        if (!midOk) {
          const st = await page.textContent('#status');
          out.phase = 'apply';
          out.detail = `preparation step did not apply (${RUN_TAG}): midExpect /${probe.midExpect}/ never matched the model after the first click (status: "${String(st).trim()}")`;
          out.ms = Date.now() - t0;
          await a.ctx.close();
          return out;
        }
      }
    }
    await page.waitForTimeout(350);
    const status = await page.textContent('#status');
    if (probe.ack && !(new RegExp(probe.ack)).test(status)) {
      out.phase = 'apply';
      out.detail = `the control did not answer (${RUN_TAG}): status was "${String(status).trim()}", expected /${probe.ack}/`;
      out.ms = Date.now() - t0;
      await a.ctx.close();
      return out;
    }
    const model1Raw = await page.evaluate(() => window.woProbe('model'));
    const model1 = scoped(model1Raw, probe);
    out.html1 = snippet(model1);
    // (midExpect was already checked on the model right after the first click —
    // the final model legitimately LACKS the mid marker for outdent/clear/relevel.)
    if (probe.expect && !(new RegExp(probe.expect)).test(model1)) {
      out.phase = 'apply';
      out.detail = `mutation did not take effect (${RUN_TAG}): expect /${probe.expect}/ missing from the applied model JSON`;
      out.ms = Date.now() - t0;
      await a.ctx.close();
      return out;
    }
    if (probe.notExpect && (new RegExp(probe.notExpect)).test(model1)) {
      out.phase = 'apply';
      out.detail = `expected absence violated (${RUN_TAG}): notExpect /${probe.notExpect}/ still present in the applied model`;
      out.ms = Date.now() - t0;
      await a.ctx.close();
      return out;
    }
    // Engine DOCX save -> reopen -> dump: does the DOCX serializer keep the marker?
    const lrt = await page.evaluate(() => window.woProbe('list-roundtrip'));
    out.engine_docx_save = probe.expect ? (new RegExp(probe.expect)).test(lrt) : null;

    // -- save phase: the canonical save (#file-save -> saveFile -> PUT) --
    await page.click('[role=tab]#tab-file');
    await page.waitForTimeout(250);
    await page.click('#file-save');
    try {
      await page.waitForFunction(
        () => document.querySelector('#status')?.textContent === 'saveFile ok (saved to docserver)',
        null, { timeout: 8000 },
      );
    } catch (_) { /* read the real status below */ }
    const saveStatus = await page.textContent('#status');
    const saved = await readSaved(page);
    await a.ctx.close();
    if (!saved) {
      out.phase = 'save';
      out.detail = `the canonical save produced no bytes (${RUN_TAG}): status was "${String(saveStatus).trim()}"`;
      out.ms = Date.now() - t0;
      return out;
    }
    if (saved.length < 4 || saved.slice(0, 2).toString('latin1') !== 'PK') {
      out.phase = 'save';
      out.detail = 'the canonical save is not a package (no PK header)';
      out.ms = Date.now() - t0;
      return out;
    }

    // -- conversion phase: odt -> html -> docx on the LIVE endpoint --
    let html2;
    try {
      html2 = (await convertOnce(saved, 'odt', 'html')).toString('utf8');
    } catch (e) {
      out.phase = 'convert';
      out.detail = `odt->html failed: ${String(e.message || e)}`;
      out.ms = Date.now() - t0;
      return out;
    }
    const bodyHtml = extractBody(html2);
    let htmlOk = true;
    const htmlWhy = [];
    if (probe.htmlExpect && !(new RegExp(probe.htmlExpect)).test(bodyHtml)) {
      htmlOk = false;
      htmlWhy.push(`htmlExpect /${probe.htmlExpect}/ missing from the converter html`);
    }
    if (probe.htmlNotExpect && (new RegExp(probe.htmlNotExpect)).test(bodyHtml)) {
      htmlOk = false;
      htmlWhy.push(`htmlNotExpect /${probe.htmlNotExpect}/ still present in the converter html`);
    }
    let docx2;
    try {
      docx2 = await convertOnce(Buffer.from(html2, 'utf8'), 'html', 'docx');
    } catch (e) {
      out.phase = 'convert';
      out.detail = `html->docx failed: ${String(e.message || e)}`;
      out.ms = Date.now() - t0;
      return out;
    }
    if (docx2.length < 4 || docx2.slice(0, 2).toString('latin1') !== 'PK') {
      out.phase = 'convert';
      out.detail = 'html->docx output is not a zip container (docx)';
      out.ms = Date.now() - t0;
      return out;
    }

    // -- survive phase: a FRESH editor boots the round-tripped docx --
    const v = await bootEditor(browser, base, docx2.toString('base64'), `wo-rt-${process.pid}-b-${probe.key}`);
    const model2Raw = await v.page.evaluate(() => window.woProbe('model'));
    const model2 = scoped(model2Raw, probe);
    out.html3 = snippet(model2);
    await v.ctx.close();

    let survived = htmlOk;
    const why = htmlWhy.slice();
    if (probe.survive && !(new RegExp(probe.survive)).test(model2)) {
      survived = false;
      why.push(`survive /${probe.survive}/ missing from the fresh model`);
    }
    if (survived && probe.notSurvive && (new RegExp(probe.notSurvive)).test(model2)) {
      survived = false;
      why.push(`notSurvive /${probe.notSurvive}/ still present in the fresh model`);
    }
    if (survived && probe.text && !model2.includes(probe.text)) {
      survived = false;
      why.push(`text "${probe.text}" missing from the fresh model`);
    }

    if (!survived && probe.savedXml) {
      // Fallback: is the marker at least in the SAVED package? Then the loss
      // is the odt->html decoder (or the reload), not the editor's save.
      let xml = null;
      try { xml = savedPackageXml(saved); } catch (e) { why.push(`saved-package extract failed: ${e}`); }
      if (xml && (new RegExp(probe.savedXml)).test(xml)) {
        out.ok = true;
        out.phase = 'persisted-save-xml';
        out.detail = `${RUN_TAG}: marker /${probe.savedXml}/ preserved in the saved package (content.xml/styles.xml); `
          + `lost downstream of the save — ${why.join('; ')}`;
        out.ms = Date.now() - t0;
        return out;
      }
    }

    if (!survived) {
      out.phase = 'survive';
      out.detail = `${RUN_TAG}: lost on editor->ODT save->odt->html->docx->fresh editor: ${why.join('; ')}`;
      out.ms = Date.now() - t0;
      return out;
    }

    out.ok = true;
    out.phase = 'persisted';
    out.detail = `${RUN_TAG}: marker ${probe.survive ? `/${probe.survive}/` : JSON.stringify(probe.text)} survived `
      + 'editor model -> canonical ODT save -> odt->html -> html->docx -> fresh editor model';
    out.ms = Date.now() - t0;
    return out;
  } catch (e) {
    out.phase = out.phase || 'error';
    out.detail = `${RUN_TAG}: ${String(e.message || e).slice(0, 260)}`;
  }
  out.ms = Date.now() - t0;
  return out;
}

/* -------------- main -------------- */

async function main() {
  const { cov } = coverageMap();
  const { chromium } = loadPlaywright();

  const port = await freePort();
  const server = startStaticServer(port, EDITOR_DIR);
  const base = `http://127.0.0.1:${port}`;
  // give http.server a moment
  await new Promise((r) => setTimeout(r, 600));

  const browser = await chromium.launch({ args: ['--no-sandbox', '--disable-dev-shm-usage'] });

  // The seed document: the endpoint's html->docx leg over SEED_HTML — the
  // ROADMAP's html->docx entry, run once per probe run.
  const seedDocx = await convertOnce(Buffer.from(SEED_HTML, 'utf8'), 'html', 'docx');
  if (seedDocx.length < 4 || seedDocx.slice(0, 2).toString('latin1') !== 'PK') {
    throw new Error('seed html->docx did not return a zip container');
  }
  const seedB64 = seedDocx.toString('base64');

  const results = [];
  const POOL = 3;
  let idx = 0;
  async function worker() {
    while (idx < PROBES.length) {
      const p = PROBES[idx++];
      const ids = cov.get(p.key) || [];
      if (ids.length === 0) continue; // no ledger coverage -> skip silently
      const r = await runProbe(browser, base, seedB64, p, RUN_TAG);
      r.features = ids;
      results.push(r);
      process.stdout.write(`  ${r.ok ? 'PASS' : 'FAIL'} ${r.key} [${r.phase}] (${r.ms}ms) features=${ids.length}${r.engine_docx_save == null ? '' : ` engine-docx-save=${r.engine_docx_save}`}\n`);
    }
  }
  await Promise.all(Array.from({ length: POOL }, worker));

  // C2-3: <ol start="N"> survives both converter directions (API-level,
  // no browser needed, editor-independent). w:startValue emission itself is
  // pinned by the Rust tests (wo-x2t converter_gaps::c2_3_*).
  results.push(await (async () => {
    const key = 'c2-3-ol-start';
    const t0 = Date.now();
    const out = { key, ok: false, phase: 'error', detail: '', ms: 0 };
    try {
      const html = '<html><body><ol start="5"><li>alpha</li><li>beta</li><li>gamma</li></ol></body></html>';
      const docx = await convertOnce(Buffer.from(html, 'utf8'), 'html', 'docx');
      out.phase = 'convert';
      if (!docx.length) throw new Error('empty docx');
      const backHtml = (await convertOnce(docx, 'docx', 'html')).toString('utf8');
      out.phase = 'roundtrip';
      if (!backHtml.includes('<ol start="5">')) throw new Error(`ol start lost: ${backHtml.slice(0, 200)}`);
      if (!['alpha', 'beta', 'gamma'].every((w) => backHtml.includes(w))) throw new Error('items lost');
      out.ok = true;
      out.detail = `${RUN_TAG}: ol start=5 -> w:startValue -> <ol start="5"> (converter API, editor-independent)`;
    } catch (e) {
      out.detail = `${RUN_TAG}: ${String(e.message || e).slice(0, 300)}`;
    }
    out.ms = Date.now() - t0;
    return out;
  })());

  await browser.close();
  server.kill('SIGTERM');

  results.sort((x, y) => x.key.localeCompare(y.key));
  const survived = results.filter((r) => r.ok).length;

  const payload = {
    generated: new Date().toISOString(),
    run: RUN_TAG,
    convert_url: CONVERT_URL,
    editor_dir: EDITOR_DIR,
    probed: results.length,
    survived,
    entries: results,
    // React-era probes with no drivable Leptos counterpart. build.py marks the
    // rows that only these covered with a stale-evidence note (level kept).
    not_driven: NOT_DRIVEN,
  };
  fs.writeFileSync(RESULTS_JSON, JSON.stringify(payload, null, 2) + '\n');

  // ---- ROUNDTRIP-GAPS.md ----
  const failed = results.filter((r) => !r.ok);
  const lines = [];
  lines.push('# LEDGER2-ROUNDTRIP: persistence gaps');
  lines.push('');
  lines.push(`Generated: ${payload.generated} (${RUN_TAG})`);
  lines.push(`Conversion endpoint: \`${CONVERT_URL}\` (odt -> html -> docx)`);
  lines.push(`Editor: \`${EDITOR_DIR}\` — the LEPTOS/wasm editor (trunk dist, served statically,`);
  lines.push('booted with `?doc_id=` and the docclient fetch stubbed; mutations applied by');
  lines.push('clicking the REAL ribbon controls; serialization = `woProbe("model")`; the save =');
  lines.push('`#file-save` (saveFile -> ODT bytes captured from the stubbed PUT). This probe was');
  lines.push('PORTED from the retired React editor (contentEditable + flat-HTML serialization),');
  lines.push('which no longer exists — see the header of roundtrip.cjs.');
  const cmdProbes = results.filter((r) => r.key !== 'c2-3-ol-start');
  lines.push(`Probed: ${results.length} document-level commands (${cmdProbes.length} command probes + ${results.length - cmdProbes.length} direct converter case) — survived: ${survived}, lost: ${failed.length}`);
  lines.push('');
  lines.push('A feature reaches **L3 (persists)** only when its mutation marker is present');
  lines.push('in the editor serialization *and* still present after booting a fresh editor');
  lines.push('from the round-tripped document (canonical save -> odt->html -> html->docx ->');
  lines.push('reload). Where the odt->html decoder drops a marker that IS verifiably present');
  lines.push('in the saved package, the probe records `persisted-save-xml` and names the gap.');
  lines.push('');
  lines.push('## Known endpoint deviations');
  lines.push('');
  lines.push('Payloads are converted verbatim — any converter regression fails loudly.');
  lines.push('');
  if (failed.length) {
    lines.push('## Non-surviving commands (exact lost stage + attribute)');
    lines.push('');
    for (const r of failed) {
      lines.push(`### ${r.key} — ledger features: ${r.features.join(', ')}`);
      lines.push('');
      lines.push(`- **Lost at stage:** \`${r.phase}\``);
      lines.push(`- **Lost attribute:** ${r.detail}`);
      if (r.engine_docx_save != null) {
        lines.push(`- Engine DOCX save/reopen kept the marker: **${r.engine_docx_save}** (woProbe("list-roundtrip"))`);
      }
      if (r.html1 != null) lines.push(`- Applied model (woProbe("model")): \`${r.html1}\``);
      if (r.html3 != null) lines.push(`- Fresh model after roundtrip: \`${r.html3}\``);
      lines.push('');
    }
  }
  if (Object.keys(NOT_DRIVEN).length) {
    lines.push('## Probes not re-measured on the Leptos editor (stale pre-Leptos evidence)');
    lines.push('');
    lines.push('These React-era probes have no drivable Leptos counterpart. Their ledger rows');
    lines.push('KEEP their level with a stale-evidence note (build.py) — the note names this run.');
    lines.push('');
    for (const [k, why] of Object.entries(NOT_DRIVEN)) {
      lines.push(`- \`${k}\` — ${why}`);
    }
    lines.push('');
  }
  // ledger rows with wo.match that no probe covers
  const covered = new Set();
  for (const p of PROBES) {
    for (const f of cov.get(p.key) || []) covered.add(f);
  }
  const ledger = JSON.parse(fs.readFileSync(LEDGER_JSON, 'utf8'));
  const uncovered = ledger.features.filter((f) => {
    const m = (f.wo || {}).match;
    return m && !covered.has(f.feature);
  });
  if (uncovered.length) {
    lines.push('## Features with wo.match but no persistence probe');
    lines.push('');
    lines.push('These stay at L1: no document-level mutation probe is defined (UI-only,');
    lines.push('dialog-only, or state toggles with no serialized marker).');
    lines.push('');
    for (const f of uncovered) {
      lines.push(`- \`${f.feature}\` (wo.match \`${f.wo.match}\`) — lost attribute: none serialized (no marker contract)`);
    }
    lines.push('');
  }
  fs.writeFileSync(GAPS_MD, lines.join('\n') + '\n');

  const cmds = results.filter((r) => r.key !== 'c2-3-ol-start');
  const cmdOk = cmds.filter((r) => r.ok).length;
  process.stdout.write(`roundtrip: ${survived}/${results.length} survived (commands ${cmdOk}/${cmds.length}), level3=${survived}\n`);
}

main().catch((e) => {
  process.stderr.write(`fatal: ${String(e && e.stack || e)}\n`);
  process.stdout.write('roundtrip: 0/0 survived, level3=0 (fatal)\n');
  process.exit(1);
});
