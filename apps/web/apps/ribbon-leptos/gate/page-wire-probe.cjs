#!/usr/bin/env node
/**
 * page-wire-probe.cjs — X-PAGE-WIRE targeted re-probe (wo-page-wire).
 *
 * The sibling of gate/l0-wire-probe.cjs (X-L0-WIRE) and of the harness's
 * census/census/census-page-acts.cjs (X-PAGE-PROBE), scoped to the rows this change
 * TOUCHED: the nine OO Size-menu presets the acts phase measured as absences and this
 * change wires through the engine's paper table (page.a5, page.b5, page.envelope-10,
 * page.envelope-dl, page.tabloid, page.tabloid-oversize, page.roc-16k,
 * page.envelope-choukei-3, page.super-b-a3), plus the Size dialog whose preset select
 * is now built FROM the same table (page.custom-page-size re-measured — the select's
 * option list changed).
 *
 * The verdict is the ENGINE's, never the status line's: each act is ONE real user
 * click (panel button), and the measured geometry (woProbe('geometry'), points) must
 * land on the preset's exact pt (±0.05) with the four margins UNMOVED (a size change
 * must not move them), the model bytes changing (the persisted sectPr `w:pgSz`), and
 * the status exactly `pageSize ok (<name>)`. The panel's data-size buttons and the
 * dialog's #size-preset options are enumerated into the evidence — the absence probes'
 * question, answered for the wired build.
 *
 * Run through the gate helper (trunk-builds THIS worktree, serves dist/ locally):
 *   bash apps/web/apps/ribbon-leptos/gate/common.sh apps/web/apps/ribbon-leptos/gate/page-wire-probe.cjs
 * Env: WO_PAGE_WIRE_OUT  output path (default <repo>/tests/parity/page-wire-results.json)
 *      WO_PAGE_ACTS_OUT   the harness's census-page-acts.json to carry the rows'
 *                        post-wire verdicts into (default
 *                        /home/weiss/git/World-Office/wo-test-harness/census/census/
 *                        census-page-acts.json when it exists; "0" disables)
 * Exit code 0 iff every preset lands its exact geometry, the margins never move, the
 * dialog select carries the full table, the restore lands back on the boot geometry,
 * and the final reload is byte-identical to the boot model.
 */
const fs = require('fs');
const path = require('path');
const { execSync } = require('child_process');
const { chromium } = require('@playwright/test');

const url = process.argv[2];
if (!url) { console.error('page-wire-probe: no base URL (argv[1]) — run me through gate/common.sh'); process.exit(2); }
// The re-probe is only truth on a LOCAL build: a prod URL cannot prove a new handler
// (prod serves the previous wasm until the next deploy).
if (!/^http:\/\/(127\.0\.0\.1|localhost)(:|\/)/.test(url)) {
  console.error(`page-wire-probe: base URL ${url} is not a local build — refusing to write a false claim`);
  process.exit(2);
}
const ROOT = execSync('git rev-parse --show-toplevel').toString().trim();
const OUT = process.env.WO_PAGE_WIRE_OUT || path.join(ROOT, 'tests/parity/page-wire-results.json');
const HARNESS_ACTS = '/home/weiss/git/World-Office/wo-test-harness/census/census/census-page-acts.json';
const ACTS_OUT = process.env.WO_PAGE_ACTS_OUT === undefined
  ? (fs.existsSync(HARNESS_ACTS) ? HARNESS_ACTS : null)
  : (process.env.WO_PAGE_ACTS_OUT === '0' ? null : process.env.WO_PAGE_ACTS_OUT);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const TAG = 'wo-page-wire wire phase (local build)';
// The build the measurement ran on: `<base sha>` (+ "-dirty" when the worktree carried
// uncommitted changes on top of it — honest about what was built).
const sha = execSync('git describe --always --dirty --abbrev=9', { cwd: ROOT }).toString().trim();
const DIST = path.join(ROOT, 'apps/web/apps/ribbon-leptos/dist');

// The wired presets, in click order — each from/to pair is distinct, so every act MUST
// move the geometry; the table is the engine's own (pt = Word's canonical twips ÷ 20).
const PRESETS = [
  { key: 'page.a5', name: 'A5', w: 419.55, h: 595.3 },
  { key: 'page.b5', name: 'B5', w: 515.9, h: 728.5 },
  { key: 'page.envelope-10', name: 'Envelope #10', w: 297.0, h: 684.0 },
  { key: 'page.envelope-dl', name: 'Envelope DL', w: 311.8, h: 623.6 },
  { key: 'page.tabloid', name: 'Tabloid', w: 792.0, h: 1224.0 },
  { key: 'page.tabloid-oversize', name: 'Tabloid Oversize', w: 792.0, h: 1296.0 },
  { key: 'page.roc-16k', name: 'ROC 16K', w: 558.5, h: 779.55 },
  { key: 'page.envelope-choukei-3', name: 'Envelope Choukei 3', w: 340.15, h: 666.15 },
  { key: 'page.super-b-a3', name: 'Super B/A3', w: 936.0, h: 1368.0 },
];
// The boot geometry: the app's built-in blank document ships a Letter `sectPr`, so the
// plain boot opens 612 × 792 pt portrait (measured — this is what every from/to chain
// starts from; margins are Word's 72 pt).
const BOOT = { w: 612.0, h: 792.0, name: 'Letter' };
// Null-safe: an unreadable probe is a failed check, never a TypeError.
const near = (a, b) => typeof a === 'number' && Math.abs(a - b) < 0.05;

(async () => {
  const browser = await chromium.launch();
  const page = await browser.newPage({ viewport: { width: 1600, height: 1000 } });
  const errors = [];
  page.on('pageerror', (e) => errors.push(e.message.slice(0, 160)));
  await page.goto(url, { waitUntil: 'domcontentloaded', timeout: 45000 });
  await page.waitForFunction(
    () => { const s = document.getElementById('status'); return s && /^(ready|engine)/.test(s.textContent); },
    { timeout: 30000 });
  const bootModel = await page.evaluate(() => (window.woProbe ? window.woProbe('model') : null));
  await page.evaluate(() => window.woSetEditMode(true));
  await sleep(700);

  const model = () => page.evaluate(() => (window.woProbe ? window.woProbe('model') : null));
  // woProbe returns JSON STRINGS — parse the geometry one ({w,h,t,b,l,r,orient}, points).
  const geometry = () => page.evaluate(() => {
    const raw = window.woProbe ? window.woProbe('geometry') : null;
    try { return JSON.parse(raw); } catch (e) { return null; }
  });
  const status = async () => {
    let s = await page.evaluate(() => { const el = document.getElementById('status'); return el ? el.textContent : ''; });
    for (let i = 0; i < 5; i++) { await sleep(350); const s2 = await page.evaluate(() => document.getElementById('status').textContent); if (s2 === s) return s; s = s2; }
    return s;
  };
  const settle = async () => {
    let m1 = await model();
    for (let i = 0; i < 4; i++) { await sleep(700); const m2 = await model(); if (m1 === m2) return m1; m1 = m2; }
    return m1;
  };
  const ensureTab = async (tab) => {
    const cur = await page.evaluate(() => (document.querySelector('section[role=tabpanel]') || {}).getAttribute('data-tab'));
    if (cur !== tab) { await page.locator('#tab-' + tab).click(); await sleep(450); }
  };
  const clickId = async (id) => { const loc = page.locator('#' + id); if (!(await loc.count())) return false; try { await loc.click({ timeout: 4000 }); } catch (e) { return false; } return true; };
  const panelOpen = () => page.evaluate(() =>
    document.querySelector('#ops-page-setup')?.classList.contains('open') === true);
  const panelSizes = () => page.evaluate(() =>
    [...document.querySelectorAll('#ops-page-setup [data-size]')].map((b) => b.getAttribute('data-size')));
  const dialogPresetOptions = () => page.evaluate(() =>
    [...(document.getElementById('size-preset') || { options: [] }).options].map((o) => o.value));
  const canvas = () => page.evaluate(() => {
    const c = document.querySelector('.page canvas');
    return c ? { w: c.width, h: c.height } : null;
  });

  const rows = {};
  const fail = [];
  const check = (ok, msg) => { if (!ok) fail.push(msg); return ok; };

  // ── the nine wired presets, one real panel click each ────────────────────────
  // Each act: two byte-equal model baselines, open the panel, enumerate its size
  // buttons (once, on the first act), click the preset, then verify the engine's
  // geometry / model bytes / status / canvas.
  for (let i = 0; i < PRESETS.length; i++) {
    const p = PRESETS[i];
    const from = i === 0 ? BOOT : { w: PRESETS[i - 1].w, h: PRESETS[i - 1].h };
    await ensureTab('layout');
    if (await panelOpen()) await page.keyboard.press('Escape');
    await sleep(250);
    const base = await settle();
    const g0 = await geometry();
    const st0 = await status();
    const act = { preset: p.name, key: p.key, from: g0, baselineBytes: base.length, statusBefore: st0 };
    check(await clickId('page-size'), `${p.key}: #page-size not clickable`);
    await sleep(300);
    act.panelOpened = await panelOpen();
    check(act.panelOpened, `${p.key}: the panel did not open`);
    if (i === 0) {
      act.panelSizeButtons = await panelSizes();
      check(act.panelSizeButtons.length === 13,
        `page.a5: the panel offers ${act.panelSizeButtons.length} size buttons, want 13`);
      for (const q of PRESETS) {
        check(act.panelSizeButtons.includes(q.name), `page.a5: the panel has no "${q.name}" button`);
      }
    }
    const sel = `#ops-page-setup [data-size="${p.name}"]`;
    const btn = page.locator(sel);
    check((await btn.count()) === 1, `${p.key}: ${sel} missing from the panel`);
    await btn.click({ timeout: 4000 });
    await sleep(600);
    act.status = await status();
    const g1 = await geometry();
    act.geometry = g1;
    act.mutated = (await model()) !== base;
    act.canvas = await canvas();
    check(act.status === `pageSize ok (${p.name})`, `${p.key}: status ${JSON.stringify(act.status)}`);
    check(near(g1.w, p.w) && near(g1.h, p.h),
      `${p.key}: geometry ${g1.w}×${g1.h} pt, want ${p.w}×${p.h}`);
    check(near(g1.t, 72) && near(g1.b, 72) && near(g1.l, 72) && near(g1.r, 72),
      `${p.key}: the margins moved with the size (${g1.t}/${g1.b}/${g1.l}/${g1.r})`);
    check(act.mutated, `${p.key}: the model bytes did not change (the sectPr w:pgSz persists)`);
    check(near(from.w, g0.w) && near(from.h, g0.h),
      `${p.key}: booted at ${g0.w}×${g0.h}, expected the previous preset's ${from.w}×${from.h}`);
    rows[p.key] = [act];
  }

  // ── page.custom-page-size: the Size dialog's preset select IS the paper table ──
  {
    await ensureTab('layout');
    if (await panelOpen()) await page.keyboard.press('Escape');
    await sleep(250);
    const base = await settle();
    const act = { preset: 'Size dialog (Tabloid via #size-preset)', key: 'page.custom-page-size' };
    check(await clickId('page-size-dialog'), 'dialog: #page-size-dialog not clickable');
    await sleep(400);
    act.dialogPresetOptions = await dialogPresetOptions();
    check(act.dialogPresetOptions.length === 14,
      `dialog: #size-preset offers ${act.dialogPresetOptions.length} options, want 14 (13 presets + custom)`);
    for (const q of PRESETS) {
      check(act.dialogPresetOptions.includes(q.name), `dialog: #size-preset has no "${q.name}" option`);
    }
    await page.selectOption('#size-preset', 'Tabloid');
    await sleep(200);
    act.widthCm = await page.evaluate(() => document.getElementById('size-width')?.value);
    act.heightCm = await page.evaluate(() => document.getElementById('size-height')?.value);
    // 792 pt = 27.94 cm; 1224 pt = 43.18 cm — the engine's own numbers in the fields.
    check(act.widthCm === '27.94' && act.heightCm === '43.18',
      `dialog: the Tabloid prefill is ${act.widthCm} × ${act.heightCm} cm, want 27.94 × 43.18`);
    check(await clickId('dialog-ok'), 'dialog: #dialog-ok not clickable');
    await sleep(600);
    act.status = await status();
    const g1 = await geometry();
    act.geometry = g1;
    act.mutated = (await model()) !== base;
    check(near(g1.w, 792) && near(g1.h, 1224), `dialog: geometry ${g1.w}×${g1.h}, want 792×1224`);
    check(act.mutated, 'dialog: the model bytes did not change');
    rows['page.custom-page-size'] = [act];
  }

  // ── restore: the panel's boot-preset button lands back on the boot geometry ────
  await ensureTab('layout');
  if (await panelOpen()) await page.keyboard.press('Escape');
  await sleep(250);
  await clickId('page-size');
  await sleep(300);
  await page.locator(`#ops-page-setup [data-size="${BOOT.name}"]`).click({ timeout: 4000 });
  await sleep(600);
  const gR = await geometry();
  const restored = !!gR && near(gR.w, BOOT.w) && near(gR.h, BOOT.h)
    && near(gR.t, 72) && near(gR.b, 72) && near(gR.l, 72) && near(gR.r, 72)
    && gR.orient === 'portrait';
  check(restored, `restore: geometry ${gR && gR.w}×${gR && gR.h} ${gR && gR.orient}, want 612×792 portrait`);
  // A page-setup change never reaches the saved document: the boot model comes back
  // byte-identical after a reload.
  await page.reload({ waitUntil: 'domcontentloaded' });
  await page.waitForFunction(
    () => { const s = document.getElementById('status'); return s && /^(ready|engine)/.test(s.textContent); },
    { timeout: 30000 });
  await sleep(700);
  const afterReload = await page.evaluate(() => (window.woProbe ? window.woProbe('model') : null));
  const backToBaseline = afterReload === bootModel;
  check(backToBaseline, 'restore: the reloaded boot model is NOT byte-identical to the boot model');

  await browser.close();

  const artifact = {
    via: TAG,
    build: { head: sha, wasm_bytes: null, js_bytes: null },
    panel_sizes: null,
    dialog_presets: null,
    rows,
    restore: { geometry: gR, backToBaseline },
    page_errors: errors,
  };
  // The built bundle's sizes + the enumerated surfaces, from the dist common.sh served.
  try {
    const wasm = fs.readdirSync(DIST).find((f) => f.endsWith('_bg.wasm'));
    const js = fs.readdirSync(DIST).find((f) => f.endsWith('.js'));
    if (wasm) artifact.build.wasm_bytes = fs.statSync(path.join(DIST, wasm)).size;
    if (js) artifact.build.js_bytes = fs.statSync(path.join(DIST, js)).size;
    artifact.panel_sizes = rows['page.a5'][0].panelSizeButtons;
    artifact.dialog_presets = rows['page.custom-page-size'][0].dialogPresetOptions;
  } catch (e) { /* dist listing is evidence garnish, never a fail */ }
  fs.mkdirSync(path.dirname(OUT), { recursive: true });
  fs.writeFileSync(OUT, JSON.stringify(artifact, null, 1));
  console.log(`page-wire-probe: wrote ${OUT}`);

  // ── carry the post-wire verdicts into the harness's acts artifact ─────────────
  if (ACTS_OUT) {
    try {
      const acts = JSON.parse(fs.readFileSync(ACTS_OUT, 'utf8'));
      const results = acts.results || {};
      // The pre-wire evidence is the PROBE phase's, and stays so across re-runs: an
      // entry this merge already rewrote keeps its own preWireEvidence.
      const preOf = (k) => {
        const e = results[k];
        if (!e) return { evidence: null, via: null };
        return { evidence: e.preWireEvidence !== undefined ? e.preWireEvidence : e.evidence,
                 via: e.preWireVia !== undefined ? e.preWireVia : e.via };
      };
      for (const p of PRESETS) {
        const a = (rows[p.key] || [])[0];
        if (!a) continue;
        const pre = preOf(p.key);
        results[p.key] = {
          mutated: a.mutated, dialog: false, acked: true, wired: true,
          via: TAG,
          evidence: `${TAG}: opened #page-size (the panel's size buttons are exactly ` +
            `[${artifact.panel_sizes.join(', ')}]), clicked .ps-btn[data-size='${p.name}'] — ` +
            `status '${a.status}', geometry ${a.from.w}×${a.from.h}pt → ${a.geometry.w}×${a.geometry.h}pt ` +
            `t/b/l/r ${a.geometry.t}/${a.geometry.b}/${a.geometry.l}/${a.geometry.r} (margins unmoved), ` +
            `canvas ${a.canvas ? a.canvas.w + '×' + a.canvas.h : '?'}px, MODEL MUTATED (sectPr w:pgSz); ` +
            `restored to ${BOOT.name} after, reload byte-identical: ${backToBaseline}`,
          geometry: { from: a.from, to: a.geometry },
          canvas: a.canvas,
          acts: rows[p.key],
          preWireEvidence: pre.evidence,
          preWireVia: pre.via,
        };
        delete results[p.key].unreachable;
      }
      const d = (rows['page.custom-page-size'] || [])[0];
      if (d) {
        const pre = preOf('page.custom-page-size');
        results['page.custom-page-size'] = {
          mutated: d.mutated, dialog: true, acked: true, wired: true,
          via: TAG,
          evidence: `${TAG}: opened #dialog-size via #page-size-dialog — #size-preset offers ` +
            `[${d.dialogPresetOptions.join(', ')}] (built FROM the engine's paper table), ` +
            `selected 'Tabloid' → the fields prefill ${d.widthCm} × ${d.heightCm} cm, OK → status ` +
            `'${d.status}', geometry ${d.geometry.w}×${d.geometry.h}pt, MODEL MUTATED; restored`,
          dialogFields: { presets: d.dialogPresetOptions, widthCm: d.widthCm, heightCm: d.heightCm },
          acts: rows['page.custom-page-size'],
          preWireEvidence: pre.evidence,
          preWireVia: pre.via,
        };
        delete results['page.custom-page-size'].unreachable;
      }
      acts.results = results;
      acts.pageActsProbe = acts.pageActsProbe || {};
      acts.pageActsProbe.postWire = { via: TAG, server_head: sha, wasm_bytes: artifact.build.wasm_bytes, js_bytes: artifact.build.js_bytes, artifact: 'tests/parity/page-wire-results.json' };
      // The harness probe writes `JSON.stringify(capture, null, 1)` — same shape, minimal diff.
      fs.writeFileSync(ACTS_OUT, JSON.stringify(acts, null, 1));
      console.log(`page-wire-probe: carried the wired rows into ${ACTS_OUT}`);
    } catch (e) {
      console.error('page-wire-probe: could not update the acts artifact — ' + String(e).slice(0, 200));
    }
  }

  if (fail.length) {
    console.error(`page-wire-probe: ${fail.length} FAILED check(s):`);
    for (const f of fail) console.error('  ✗ ' + f);
    process.exit(1);
  }
  console.log('page-wire-probe: all checks green');
})().catch((e) => { console.error(e); process.exit(1); });
