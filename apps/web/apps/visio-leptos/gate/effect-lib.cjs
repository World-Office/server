'use strict';
// effect-lib.cjs — the visio-leptos EFFECT probes' shared helpers (the presentation
// app's accepted B-SLIDE pattern, applied to the diagram).
//
// The contract every probe follows (the ONE RULE from knowledge/GATES.md):
//   1. SETUP — window.woSetup(...), the gate's setup hook, opens the diagram / selects
//      shapes / inserts shapes through the app's OWN paths (bus mutations + the commands'
//      selection setters, undo history and repaint included). This is what turns the
//      sweep's state-empty refusals ("select exactly 2 shapes to connect") into proofs.
//      Setup is NOT the effect under test.
//   2. ACT — the control is driven through the REAL command bus: a click on the bar's
//      button (or a selectOption on its combo), never a call into the wasm module.
//   3. READ — the RESULT is read OUT OF THE ENGINE via window.woProbe('doc' | 'page' |
//      'shape:<id>' | 'selection' | 'connectors' | 'layout' | 'render'): the page list,
//      the shape's position/size/text/fill, the connector graph, the zoom — not the
//      #status string.
//
// Every probe file exports { meta, probe } and runs standalone when invoked directly
// (`node gate/add-slide.cjs <url>`); gate/effects.cjs runs the WHOLE cohort in one session
// and writes gate/effect-results.json. gate/effect.sh is the one-command entry.

const RESULTS = require('node:path').join(__dirname, 'effect-results.json');

let failed = 0;
let passed = 0;
const results = {};

function assert(cond, msg) {
  if (cond) { passed++; console.log(`PASS ${msg}`); }
  else { failed++; console.log(`FAIL ${msg}`); }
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

// Reset to the blank one-page diagram between controls — every control proves itself from
// the same clean state (the woSetup hook reopens blank, restores zoom/snap/minimap/theme,
// clears selection, history, clipboard and session).
async function reset(page) {
  const out = await page.evaluate(() => window.woSetup('reset'));
  if (!out.startsWith('setup ok')) throw new Error(`reset refused: ${out}`);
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

// The ACT for a select control (zoom): dispatch `name value=v`.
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

async function doc(page) {
  return probe(page, 'doc');
}
async function pageArm(page) {
  return probe(page, 'page');
}
async function shape(page, id) {
  return probe(page, `shape:${id}`);
}
async function selection(page) {
  return probe(page, 'selection');
}
async function connectors(page) {
  return probe(page, 'connectors');
}
async function layout(page) {
  return probe(page, 'layout');
}
async function render(page) {
  return probe(page, 'render');
}

// Non-white pixel count of the first page canvas — the paint truth (smoke.cjs's census).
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
    generated_by: 'gate/effect.sh — the visio-leptos effect cohort (gate/effects.cjs)',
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

module.exports = {
  RESULTS, assert, open, status, reset, setup, tab, click, choose,
  probe, doc, pageArm, shape, selection, connectors, layout, render, ink,
  record, runControl, solo, writeResults,
  get failed() { return failed; },
  get passed() { return passed; },
};
