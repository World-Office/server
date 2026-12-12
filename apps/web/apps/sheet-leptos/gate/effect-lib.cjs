'use strict';
// effect-lib.cjs — the sheet-leptos EFFECT probes' shared helpers.
//
// The contract every probe follows (the ONE RULE from knowledge/GATES.md):
//   1. SETUP — window.woSetup(...), the gate's setup hook, types cells / anchors the
//      selection through the app's OWN op path (undo history + repaint included). This is
//      what turns the sweep's state-empty refusals ("select more than one cell to merge")
//      into proofs. Setup is NOT the effect under test.
//   2. ACT — the control is driven through the REAL command bus: a click on the bar's
//      button (or a selectOption on its combo), never a call into the wasm module.
//   3. READ — the RESULT is read OUT OF THE ENGINE via window.woProbe('model' | 'sheet' |
//      'selected' | 'cell:A1' | 'render' | 'layout'): the cell value, the formula, the
//      style, the merge range, the sparkline model — not the #status string.
//
// Every probe file exports { meta, probe } and runs standalone when invoked directly
// (`node gate/bold.cjs <url>`); gate/effects.cjs runs the WHOLE cohort in one session and
// writes gate/effect-results.json. gate/effect.sh is the one-command entry.

const RESULTS = require('node:path').join(__dirname, 'effect-results.json');

let failed = 0;
let passed = 0;
const results = {};

function assert(cond, msg) {
  if (cond) { passed++; console.log(`PASS ${msg}`); }
  else { failed++; console.log(`FAIL ${msg}`); }
}

// Array equality with a readable diff (the arrange probes' draw_order checks).
function assertArr(actual, want, msg) {
  const got = JSON.stringify(actual ?? null);
  assert(got === JSON.stringify(want), `${msg} (got ${got}, want ${JSON.stringify(want)})`);
}

// ── page helpers ─────────────────────────────────────────────────────────────────────────

async function open(page, base) {
  await page.goto(base, { waitUntil: 'domcontentloaded', timeout: 30000 });
  await page.waitForFunction(
    () => (document.querySelector('.statusbar')?.textContent || '').includes('ready'),
    null, { timeout: 30000 },
  );
}

function status(page) {
  return page.textContent('.statusbar');
}

// Reset to the blank workbook between controls — every control proves itself from the
// same clean state (the woSetup hook clears cells, sparks, wrapped, clipboard, history).
async function reset(page) {
  const out = await page.evaluate(() => window.woSetup('reset'));
  if (!out.startsWith('setup ok')) throw new Error(`reset refused: ${out}`);
  await page.evaluate(() => window.woSetup('active A1'));
}

// Run setup requests; a refusal is the probe's bug, not the app's.
async function setup(page, ...requests) {
  for (const req of requests) {
    const out = await page.evaluate((r) => window.woSetup(r), req);
    if (!out.startsWith('setup ok')) throw new Error(`setup "${req}" refused: ${out}`);
  }
}

async function tab(page, label) {
  await page.click(`.bar-tab:has-text("${label}")`);
  await page.waitForTimeout(60);
}

// The ACT: a real bus click. Waits for the status line to move (the bus always answers)
// and returns the new status — probes may read it ONLY as a sanity detail, never as proof.
async function click(page, id, timeout = 6000) {
  const prev = await status(page);
  await page.click(`#${id}`, { timeout: 4000 });
  await page
    .waitForFunction(
      (p) => (document.querySelector('.statusbar')?.textContent || '') !== p,
      prev, { timeout },
    )
    .catch(() => {});
  await page.waitForTimeout(60);
  return status(page);
}

// The ACT for a select control (zoom, widths, colors…): dispatch `name value=v`.
async function choose(page, id, value, timeout = 6000) {
  const prev = await status(page);
  await page.selectOption(`#${id}`, value);
  await page
    .waitForFunction(
      (p) => (document.querySelector('.statusbar')?.textContent || '') !== p,
      prev, { timeout },
    )
    .catch(() => {});
  await page.waitForTimeout(60);
  return status(page);
}

// The READ: engine truth out of window.woProbe (JSON-parsed).
async function probe(page, what) {
  const raw = await page.evaluate((w) => window.woProbe(w), what);
  return JSON.parse(raw);
}

async function cell(page, ref) {
  return probe(page, `cell:${ref}`);
}

// Non-white pixel count of the first grid canvas — the paint truth (smoke.cjs's census).
async function ink(page) {
  return page.evaluate(() => {
    const c = document.querySelector('.page canvas');
    if (!c) return -1;
    const d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data;
    let n = 0;
    for (let i = 0; i < d.length; i += 4) if (d[i] !== 255 || d[i + 1] !== 255 || d[i + 2] !== 255) n++;
    return n;
  });
}

// The function-arguments host: fill the panel's fields and confirm.
async function fillFuncPanel(page, values) {
  await page.waitForSelector('.funcpanel', { timeout: 6000 });
  const inputs = await page.$$('.fx-input');
  if (inputs.length < values.length) throw new Error(`panel has ${inputs.length} fields, need ${values.length}`);
  for (let i = 0; i < values.length; i++) await inputs[i].fill(values[i]);
  await page.click('#fx-confirm');
  await page.waitForFunction(
    () => (document.querySelector('.statusbar')?.textContent || '').includes(' ok '),
    null, { timeout: 6000 },
  ).catch(() => {});
}

// ── runners ──────────────────────────────────────────────────────────────────────────────

// Record one control's outcome for effect-results.json (static strings only — deterministic).
function record(key, verdict, effect) {
  results[key] = { verdict, effect };
}

// Run one control module { meta, probe } against a live page. A probe that asserts false
// or throws marks the control "failed" in the results (never a silent "proved").
async function runControl(page, mod, base) {
  const { meta, probe: fn } = mod;
  const before = failed;
  try {
    await fn(page, module.exports, base);
  } catch (e) {
    failed++;
    console.log(`FAIL ${meta.key} — probe threw: ${String(e.message || e).split('\n')[0]}`);
  }
  if (failed === before) {
    record(meta.key, meta.verdict, meta.effect);
    console.log(`DONE ${meta.key} → ${meta.verdict}`);
    return true;
  }
  record(meta.key, 'failed', meta.effect);
  return false;
}

// Standalone entry: `node gate/<name>.cjs <url>` — build+serve with gate/effect-one.sh.
async function solo(file, mod) {
  const { chromium } = require('playwright');
  const base = process.argv[2];
  if (!base) { console.error(`usage: node ${file} <served-url>`); process.exit(2); }
  const browser = await chromium.launch({ args: ['--no-sandbox', '--disable-dev-shm-usage'] });
  const page = await (await browser.newContext({
    viewport: { width: 1600, height: 1000 },
  })).newPage();
  const errors = [];
  page.on('pageerror', (e) => errors.push(String(e).split('\n')[0]));
  let rc = 0;
  try {
    await open(page, base);
    await runControl(page, mod, base);
  } catch (e) {
    console.error(`FAIL ${mod.meta.key} — ${String(e.message || e).split('\n')[0]}`);
    rc = 1;
  }
  if (errors.length) { console.error(`FAIL ${mod.meta.key} — page errors: ${errors.join(' | ')}`); rc = 1; }
  await browser.close();
  process.exit(rc || (failed ? 1 : 0));
}

// Write gate/effect-results.json — sorted keys, static strings, no timestamps/ports.
function writeResults(note) {
  const fs = require('node:fs');
  const controls = {};
  for (const k of Object.keys(results).sort()) controls[k] = results[k];
  const doc = {
    note,
    generated_by: 'gate/effect.sh — the sheet-leptos effect cohort (gate/effects.cjs)',
    counts: {
      controls: Object.keys(controls).length,
      proved: Object.values(controls).filter((r) => r.verdict === 'proved').length,
      gap: Object.values(controls).filter((r) => r.verdict === 'gap').length,
    },
    controls,
  };
  fs.writeFileSync(RESULTS, JSON.stringify(doc, null, 2) + '\n');
  console.log(`effect-results: ${doc.counts.proved} proved, ${doc.counts.gap} gap of ${doc.counts.controls}`);
}

// ── the docserver leg (X-DOCSERVER) ──────────────────────────────────────────────────────
// WO_DOCSERVER_URL (falling back to the coedit stack's DOCSERVER_URL) names the LIVE
// wo-docserver the file-path controls drive save/export through. Unset → those controls
// run their honest-refusal probes (a static gate has no docserver). Set-but-unreachable →
// the preflight FAILS loudly with the URL in the message; a gate that silently degrades to
// "skip" is a gate that measures nothing (the bundle-checker lesson).
const DOCSERVER_URL = process.env.WO_DOCSERVER_URL || process.env.DOCSERVER_URL || '';

// PREFLIGHT, not a skip: /health must answer "ok" within 10s or the run dies here.
async function preflightDocserver(context) {
  if (!DOCSERVER_URL) return;
  let resp;
  try {
    resp = await context.request.get(`${DOCSERVER_URL}/health`, { timeout: 10000 });
  } catch (e) {
    throw new Error(
      `docserver preflight FAILED — WO_DOCSERVER_URL ${DOCSERVER_URL}/health did not answer within 10s (${String(e).split('\n')[0]})`,
    );
  }
  const body = (await resp.text()).trim();
  if (!resp.ok() || !body.includes('ok')) {
    throw new Error(
      `docserver preflight FAILED — WO_DOCSERVER_URL ${DOCSERVER_URL}/health answered HTTP ${resp.status()} "${body.slice(0, 60)}"`,
    );
  }
}

// The transport bridge: the app's docclient talks to window.location.origin
// (wo-editor-shell::docclient::base_url) and the static gate server has no /api routes —
// this page-scoped shim carries every /api/* request to the LIVE docserver named by
// $WO_DOCSERVER_URL and returns the server's real answer untouched. It invents nothing —
// no bytes, no status, no document: the live server answers every call the app makes.
async function installDocserverBridge(page) {
  await page.route('**/api/**', async (route) => {
    const req = route.request();
    const u = new URL(req.url());
    const headers = {};
    const ct = req.headers()['content-type'];
    if (ct) headers['content-type'] = ct;
    // conversion.rs's wire contract declares the request Json ("request Json {"source_format",
    // ...}"), but the shell's shared transport (docclient::send) sets no Content-Type, and
    // axum's Json extractor then answers 415 before the conversion even runs. The fix belongs
    // in core/crates/wo-editor-shell — OUTSIDE this task's file scope — so the bridge
    // completes the DECLARED contract instead (follow-up: set the header in the shell).
    if (!ct && req.method() === 'POST' && u.pathname === '/api/conversion/convert') {
      headers['content-type'] = 'application/json';
    }
    const resp = await page.context().request.fetch(`${DOCSERVER_URL}${u.pathname}${u.search}`, {
      method: req.method(),
      headers,
      data: req.postDataBuffer() ?? undefined,
      timeout: 60000,
    });
    await route.fulfill({ response: resp });
  });
}

// A REAL document on the live docserver holding `bytes` (the app's own format) for the
// ?doc_id= boots: POST /api/documents/new + PUT /api/documents/{id}/contents → the id.
async function docserverDoc(context, bytes) {
  const created = await context.request.post(`${DOCSERVER_URL}/api/documents/new`, { timeout: 15000 });
  if (!created.ok()) throw new Error(`docserver /api/documents/new answered HTTP ${created.status()}`);
  const id = (await created.json()).doc_id;
  if (!id) throw new Error('docserver /api/documents/new returned no doc_id');
  const put = await context.request.put(`${DOCSERVER_URL}/api/documents/${id}/contents`, {
    data: bytes, timeout: 30000,
  });
  if (!put.ok()) throw new Error(`docserver PUT /api/documents/${id}/contents answered HTTP ${put.status()}`);
  return id;
}

// The persisted bytes back off the live docserver: GET /api/documents/{id}/contents.
async function docserverContents(context, id) {
  const resp = await context.request.get(`${DOCSERVER_URL}/api/documents/${id}/contents`, { timeout: 30000 });
  if (!resp.ok()) throw new Error(`docserver GET /api/documents/${id}/contents answered HTTP ${resp.status()}`);
  return await resp.body();
}

// One call to the live conversion endpoint — what the app's export verbs ride. Returns the
// server's own answer { status, data?, error? } (data decoded), for probes that must quote
// the server's actual words.
async function docserverConvert(context, from, to, bytes) {
  const resp = await context.request.post(`${DOCSERVER_URL}/api/conversion/convert`, {
    data: { source_format: from, target_format: to, data: bytes.toString('base64') },
    timeout: 60000,
  });
  if (!resp.ok()) return { status: `HTTP ${resp.status()}`, data: null, error: '' };
  const j = await resp.json();
  return { status: j.status, data: j.data ? Buffer.from(j.data, 'base64') : null, error: j.error || '' };
}

// A fresh page on the static gate whose /api/* the bridge carries to the live docserver —
// the docserver-backed controls run here so the cohort's shared page stays untouched (its
// no-docserver refusals — e.g. File > New's local fallback — must stay exactly as they are).
async function docserverPage(browser, base) {
  const ctx = await browser.newContext({ viewport: { width: 1600, height: 1000 } });
  const page = await ctx.newPage();
  await installDocserverBridge(page);
  return { ctx, page };
}

module.exports = {
  RESULTS, assert, assertArr, open, status, reset, setup, tab, click, choose, probe, cell,
  ink, fillFuncPanel, record, runControl, solo, writeResults,
  DOCSERVER_URL, preflightDocserver, installDocserverBridge,
  docserverDoc, docserverContents, docserverConvert, docserverPage,
  get failed() { return failed; },
  get passed() { return passed; },
};
