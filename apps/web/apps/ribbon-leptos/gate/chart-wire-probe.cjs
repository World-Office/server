#!/usr/bin/env node
/**
 * chart-wire-probe.cjs — X-CHART-WIRE targeted re-probe.
 *
 * The chart OBJECT PLANE on the BUILT editor (run through gate/common.sh, which trunk-builds
 * THIS worktree and serves dist/ on a private local port — never prod; the S-WIRE lesson):
 *
 *   chart.insert-chart   — the real Insert ▸ Chart control puts a REAL chart on the page:
 *                          woProbe('layout') gains pages[0].charts[0] (rect, title, gallery
 *                          type, EMU extent, selected), woProbe('model') gains body.charts[0],
 *                          the page's PIXELS mutate (the raster wo_chart painted), the status
 *                          is verbatim — and the Chart Design tab APPEARS (Word's fresh-insert
 *                          selection drives ctx.chartSelected).
 *   chart.tab-surface    — the Chart Design tab carries the specced controls (the ids the
 *                          contract test sweeps) and its commands run on the live chart.
 *   chart.select-flip    — the canvas click gesture: a click on the chart's painted rect
 *                          selects it ("chart selected"), a click on the text lets it go
 *                          ("click ok" — the caret lands) and the tab flips OFF, a click on
 *                          the chart again flips it back ON.
 *   chart.chartSelected-hook — woSetChartSelected (the host hook, the gate's flip path)
 *                          shows/hides the tab.
 *
 * The verdict is the ENGINE's, never the status line's: the layout/model JSON must carry the
 * exact object and the pixels must move. Two equal baselines before every act; ONE real user
 * action per step; page errors are a FAIL. Restore: a final reload verified byte-identical to
 * the boot model (a chart is a live-session object — the recorded c:chart round-trip gap).
 *
 * Usage (through the gate helper, which passes the base URL as argv[1]):
 *   bash apps/web/apps/ribbon-leptos/gate/common.sh apps/web/apps/ribbon-leptos/gate/chart-wire-probe.cjs
 * Env: WO_CHART_WIRE_OUT  output path (default <repo>/tests/parity/chart-wire-results.json)
 */
const fs = require('fs');
const path = require('path');
const { execSync } = require('child_process');
const { chromium } = require('@playwright/test');

const url = process.argv[2];
if (!url) { console.error('chart-wire-probe: no base URL (argv[1]) — run me through gate/common.sh'); process.exit(2); }
// The re-probe is only truth on a LOCAL build: a prod URL cannot prove a new handler (prod
// serves the previous wasm until the next deploy).
if (!/^http:\/\/(127\.0\.0\.1|localhost)(:|\/)/.test(url)) {
  console.error(`chart-wire-probe: base URL ${url} is not a local build — refusing to write a false claim`);
  process.exit(2);
}
const ROOT = execSync('git rev-parse --show-toplevel').toString().trim();
const OUT = process.env.WO_CHART_WIRE_OUT || path.join(ROOT, 'tests/parity/chart-wire-results.json');
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const TAG = 'wo-chart-plane X-CHART-WIRE (local build)';
const sha = execSync('git describe --always --dirty --abbrev=9', { cwd: ROOT }).toString().trim();

(async () => {
  const browser = await chromium.launch();
  const page = await browser.newPage({ viewport: { width: 1600, height: 1000 } });
  const errors = [];
  page.on('pageerror', (e) => errors.push(e.message.slice(0, 160)));
  await page.goto(url, { waitUntil: 'domcontentloaded', timeout: 45000 });
  await page.waitForFunction(
    () => { const s = document.getElementById('status'); return s && /^(ready|engine)/.test(s.textContent); },
    { timeout: 30000 });
  await page.evaluate(() => window.woSetEditMode(true));
  await sleep(700);
  const canvas = page.locator('.page canvas').first();
  await canvas.click({ position: { x: 120, y: 220 } });
  await sleep(300);
  await page.keyboard.type('Quarterly report.', { delay: 5 });
  await page.waitForFunction(() => /^insert ok/.test(document.getElementById('status')?.textContent || ''), null, { timeout: 8000 });
  await sleep(900);

  const model = () => page.evaluate(() => (window.woProbe ? window.woProbe('model') : null));
  const layout = () => page.evaluate(() => (window.woProbe ? window.woProbe('layout') : null));
  const status = async () => {
    let s = await page.evaluate(() => { const el = document.getElementById('status'); return el ? el.textContent : ''; });
    for (let i = 0; i < 5; i++) { await sleep(350); const s2 = await page.evaluate(() => document.getElementById('status').textContent); if (s2 === s) return s; s = s2; }
    return s;
  };
  const settleLayout = async () => {
    let l1 = await layout();
    for (let i = 0; i < 4; i++) { await sleep(700); const l2 = await layout(); if (l1 === l2) return l1; l1 = l2; }
    return l1;
  };
  const pagePng = () => page.locator('.page canvas').first().screenshot();
  const ensureTab = async (tab) => {
    const cur = await page.evaluate(() => (document.querySelector('section[role=tabpanel]') || {}).getAttribute('data-tab'));
    if (cur !== tab) { await page.locator('#tab-' + tab).click(); await sleep(450); }
  };
  const clickId = async (id) => { const loc = page.locator('#' + id); if (!(await loc.count())) return false; try { await loc.click({ timeout: 4000 }); } catch (e) { return false; } return true; };
  const tabPresent = () => page.evaluate(() => {
    const t = document.getElementById('tab-chart-design');
    return !!t && t.offsetParent !== null;
  });
  const chartControls = () => page.evaluate(() => {
    const panel = document.querySelector('section[role=tabpanel][data-tab=chart-design]');
    if (!panel) return null;
    return [...panel.querySelectorAll('button[data-kind], button[id]')].map((b) => b.id).filter(Boolean);
  });
  const chartsOf = (layoutJson) => {
    const v = JSON.parse(layoutJson);
    const pages = Array.isArray(v) ? v : [];
    return (pages[0] && pages[0].charts) || [];
  };
  const chartOfModel = (m) => {
    try { const v = JSON.parse(m); return (v.charts || [])[0] || null; } catch (e) { return null; }
  };

  const rows = {};
  const fail = [];
  const check = (ok, msg) => { if (!ok) fail.push(msg); return ok; };

  // ── baselines ───────────────────────────────────────────────────────────────
  const bootModel = await settleLayout() && await model();
  const bootLayout = await settleLayout();
  const bootPng = await pagePng();
  check(chartsOf(bootLayout).length === 0, 'baseline: the boot layout already carries a chart');
  check(!chartOfModel(bootModel), 'baseline: the boot model already carries a chart');
  check(!(await tabPresent()), 'baseline: Chart Design is visible without a chart');

  // ── 1. chart.insert-chart ───────────────────────────────────────────────────
  await ensureTab('insert');
  const insertControl = await page.evaluate(() => {
    const b = document.getElementById('insert-chart');
    return b ? b.id + ':' + (b.getAttribute('aria-label') || b.textContent || '').trim() : null;
  });
  check(!!insertControl, 'insert: #insert-chart not found on the Insert tab');
  check(await clickId('insert-chart'), 'insert: #insert-chart not clickable');
  await sleep(700);
  const statusInsert = await status();
  await sleep(700);
  const layoutAfter = await settleLayout();
  const modelAfter = await model();
  const afterPng = await pagePng();
  const cs = chartsOf(layoutAfter);
  const mc = chartOfModel(modelAfter);
  const painted = !bootPng.equals(afterPng);
  const tabAfterInsert = await tabPresent();
  check(cs.length === 1, `insert: layout carries ${cs.length} charts, wanted 1`);
  if (cs.length === 1) {
    const c = cs[0];
    check(c.selected === true, `insert: the fresh chart is not selected (${JSON.stringify(c.selected)})`);
    check(c.type === 'column', `insert: type ${c.type}, wanted column`);
    check(c.title === 'Chart', `insert: title ${JSON.stringify(c.title)}`);
    check(c.width > 400 && c.height > 250, `insert: extent ${c.width}x${c.height} px`);
    check(c.x >= 0 && c.y >= 0 && c.widthEmu > 0 && c.heightEmu > 0, `insert: rect ${c.x},${c.y} ${c.widthEmu}/${c.heightEmu} EMU`);
  }
  check(!!mc, 'insert: the model carries no chart');
  if (mc) check(mc.chartType === 'column' && mc.selected === true, `insert: model chart ${mc.chartType}/${mc.selected}`);
  check(painted, 'insert: the page pixels did not change — nothing painted');
  check(/insertChart ok/.test(statusInsert), `insert: status ${JSON.stringify(statusInsert)}`);
  check(tabAfterInsert, 'insert: the Chart Design tab did not appear (fresh-insert selection)');
  rows['chart.insert-chart'] = [{
    act: 'Insert ▸ Chart (#insert-chart) on the typed line',
    control: [insertControl],
    status: statusInsert,
    layout_chart: cs[0] || null,
    model_chart: mc ? { title: mc.title, chartType: mc.chartType, selected: mc.selected, series: (mc.series || []).length } : null,
    painted, mutated: !!mc,
    tabAppeared: tabAfterInsert,
  }];

  // ── 2. chart.tab-surface ────────────────────────────────────────────────────
  await ensureTab('chart-design');
  const controls = await chartControls();
  const want = ['chart-elements', 'edit-chart-data', 'update-chart-data', 'chart-type',
    'chart-advanced-settings', 'chart-wrapping', 'chart-3d-rotation', 'chart-width', 'chart-height'];
  const missing = want.filter((w) => !(controls || []).includes(w));
  check(!missing.length, `tab-surface: Chart Design is missing ${missing.join(', ')} (has ${(controls || []).join(', ')})`);
  // Two of the wired commands run through their REAL controls: the 3-D rotation and the
  // advanced panel — the status is verbatim and the layout keeps the (still selected) chart.
  check(await clickId('chart-3d-rotation'), 'tab-surface: #chart-3d-rotation not clickable');
  await sleep(700);
  const statusRot = await status();
  await sleep(600);
  const csRot = chartsOf(await settleLayout());
  check(/chart3DRotation ok/.test(statusRot), `tab-surface: 3d-rotation status ${JSON.stringify(statusRot)}`);
  check(csRot.length === 1 && csRot[0].selected, 'tab-surface: the rotation op lost the chart or its selection');
  const pngRot = await pagePng();
  const rotatedPainted = !afterPng.equals(pngRot);
  check(rotatedPainted, 'tab-surface: the 3-D view did not repaint the chart');
  check(await clickId('chart-advanced-settings'), 'tab-surface: #chart-advanced-settings not clickable');
  await sleep(700);
  const statusAdv = await status();
  await sleep(600);
  const csAdv = chartsOf(await settleLayout());
  check(/chartAdvancedSettings ok/.test(statusAdv), `tab-surface: advanced status ${JSON.stringify(statusAdv)}`);
  check(csAdv.length === 1 && csAdv[0].selected, 'tab-surface: the advanced op lost the chart or its selection');
  rows['chart.tab-surface'] = [{
    act: 'Chart Design tab: #chart-3d-rotation + #chart-advanced-settings on the live chart',
    controls, missing,
    rotation: { status: statusRot, painted: rotatedPainted, selected: (csRot[0] || {}).selected === true },
    advanced: { status: statusAdv, selected: (csAdv[0] || {}).selected === true },
  }];

  // ── 3. chart.select-flip ────────────────────────────────────────────────────
  // The click gesture: the chart's rect comes from the layout the app rendered.
  const cur = chartsOf(await layout())[0] || csAdv[0];
  const cx = Math.round(cur.x + cur.width / 2);
  const cy = Math.round(cur.y + cur.height / 2);
  // (a) a click on the chart's painted rect selects it — the tab is there, status verbatim.
  await canvas.click({ position: { x: cx, y: cy } });
  await sleep(600);
  const statusHit = await status();
  const hitTab = await tabPresent();
  const csHit = chartsOf(await settleLayout());
  check(/chart selected/.test(statusHit), `select-flip: hit status ${JSON.stringify(statusHit)}`);
  check(hitTab, 'select-flip: the tab did not stay/appear on the chart click');
  check(csHit.length === 1 && csHit[0].selected === true, 'select-flip: the engine did not record the selection');
  // (b) a click on the text lets the chart go — the caret lands ("click ok"), the tab flips OFF.
  await canvas.click({ position: { x: 120, y: 220 } });
  await sleep(600);
  const statusMiss = await status();
  const missTab = await tabPresent();
  const csMiss = chartsOf(await settleLayout());
  check(/click ok|missed the text/.test(statusMiss), `select-flip: miss status ${JSON.stringify(statusMiss)}`);
  check(!missTab, 'select-flip: the Chart Design tab stayed after the text click');
  check(csMiss.length === 1 && csMiss[0].selected === false, 'select-flip: the engine did not clear the selection');
  // (c) a click on the chart again flips it back ON.
  await canvas.click({ position: { x: cx, y: cy } });
  await sleep(600);
  const statusRe = await status();
  const reTab = await tabPresent();
  check(/chart selected/.test(statusRe) && reTab, `select-flip: re-select ${JSON.stringify(statusRe)} tab=${reTab}`);
  rows['chart.select-flip'] = [{
    act: `canvas clicks: chart rect (${cx},${cy}) → text (120,220) → chart rect`,
    hit: { status: statusHit, tab: hitTab, selected: (csHit[0] || {}).selected === true },
    miss: { status: statusMiss, tab: missTab, selected: (csMiss[0] || {}).selected === false },
    reselect: { status: statusRe, tab: reTab },
  }];

  // ── 4. chart.chartSelected-hook ─────────────────────────────────────────────
  await page.evaluate(() => window.woSetChartSelected(false));
  await sleep(400);
  const hookOff = await tabPresent();
  await page.evaluate(() => window.woSetChartSelected(true));
  await sleep(400);
  const hookOn = await tabPresent();
  check(!hookOff, 'hook: woSetChartSelected(false) left the tab visible');
  check(hookOn, 'hook: woSetChartSelected(true) did not show the tab');
  rows['chart.chartSelected-hook'] = [{
    act: 'woSetChartSelected(false) then (true) — the host hook the gate flips',
    off: hookOff, on: hookOn,
  }];

  // ── restore: reload is byte-identical to the boot model ─────────────────────
  await page.reload({ waitUntil: 'domcontentloaded' });
  await page.waitForFunction(
    () => { const s = document.getElementById('status'); return s && /^(ready|engine)/.test(s.textContent); },
    { timeout: 30000 });
  await sleep(900);
  const bootModel2 = await model();
  const restored = bootModel2 === bootModel;
  check(restored, 'restore: the reload is not byte-identical to the boot model');

  const artifact = {
    probe: 'apps/web/apps/ribbon-leptos/gate/chart-wire-probe.cjs',
    via: TAG,
    build: { sha, base_url: url },
    rows,
    restore: { reloadByteIdentical: restored },
    page_errors: errors,
    ok: fail.length === 0 && errors.length === 0,
    fail,
  };
  fs.mkdirSync(path.dirname(OUT), { recursive: true });
  fs.writeFileSync(OUT, JSON.stringify(artifact, null, 1));
  console.log(`chart-wire-probe: ${fail.length} fail(s), ${errors.length} page error(s) → ${OUT}`);
  for (const f of fail) console.log('  FAIL ' + f);
  await browser.close();
  process.exit(artifact.ok ? 0 : 1);
})().catch((e) => { console.error('chart-wire-probe:', e); process.exit(1); });
