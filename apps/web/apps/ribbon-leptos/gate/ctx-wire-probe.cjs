#!/usr/bin/env node
/**
 * ctx-wire-probe.cjs — X-CTX-WIRE targeted re-probe (wo-ctx-menus).
 *
 * The sibling of the harness's census/census-ctx-acts.cjs (X-CTX-PROBE), scoped to the
 * context-menu rows this change WIRES into ribbon-leptos src/ribbon/context_menu.rs — the
 * ledger rows whose command the ribbon bus already carries (OO captions in quotes):
 *
 *   alignLeft ("Align left") / alignCenter ("Align center") / alignRight ("Align right")
 *     — the Home tab's paragraph alignment (engine format ops; Ctrl+L's twin)
 *   sendBackward ("Send backward") / bringForward ("Bring forward")
 *     — the Layout tab's Arrange controls (ops::shapes → the engine's z-order ops)
 *
 * Each is measured with a REAL right-click on the BUILT editor — run through
 * apps/web/apps/ribbon-leptos/gate/common.sh, which trunk-builds the worktree and serves
 * dist/ on a private 127.0.0.1 port — and the live `[data-ctx=<command>]` button is clicked.
 * The verdict is the engine's, never the status line's: `woProbe('model')` must change AND
 * carry the exact effect (the caret paragraph's `properties.alignment`; the selected shape's
 * index in the shape tree). The artifact is
 *
 *   tests/parity/ctx-wire-results.json
 *     [{ command, label, wired, acted, mutated, dialog, base_url, evidence, … }]
 *
 * base_url is the LOCAL port common.sh served THIS worktree's dist/ on — the proof that the
 * handler measured is this build's (prod serves the previous wasm until the next deploy; a
 * prod URL here would be a false claim — the S-WIRE lesson). The probe REFUSES a non-local URL.
 *
 * THE X-CTX-PROBE DISCIPLINE (kept): seed real prose with real keys; settle two byte-equal
 * model baselines ~700 ms apart with an identical chrome fingerprint (caret and `.sel`
 * overlays excluded — input state, not surfaces) before every action; ONE real user action per
 * item (the right-click, then the item click); the menu is read live (it must ship the item,
 * with its OO caption); page errors are a FAIL. No blind undo — the census measured Ctrl+Z
 * after a ctx-menu engine mutation as destructive (it pops nothing and eats a seed character):
 * the document is restored the honest way, a final reload verified byte-identical to the
 * pre-run boot model (typed text does not persist a reload — measured by the census).
 *
 * The z-order rows need a SELECTED shape: two real `#insert-shape` clicks build the tree, the
 * Draw tab's select tool is armed, and the real right-click itself is the hit-test that selects
 * the shape under the cursor (the editor's select-tool mousedown) — the OO gesture, not a
 * synthetic selection.
 *
 * Usage (through the gate helper, which passes the base URL as argv[1]):
 *   bash apps/web/apps/ribbon-leptos/gate/common.sh apps/web/apps/ribbon-leptos/gate/ctx-wire-probe.cjs
 * Env: WO_CTX_WIRE_OUT  output path (default <repo>/tests/parity/ctx-wire-results.json)
 * Exit code 0 iff every wired item acted (mutated || dialog) with its exact effect, and the
 * document was restored.
 */
const fs = require('fs');
const path = require('path');
const { execSync } = require('child_process');
const { chromium } = require('@playwright/test');

const url = process.argv[2];
if (!url) { console.error('ctx-wire-probe: no base URL (argv[1]) — run me through gate/common.sh'); process.exit(2); }
// The re-probe is only truth on a LOCAL build: a prod URL cannot prove a new handler (prod
// serves the previous wasm until the next deploy).
if (!/^http:\/\/(127\.0\.0\.1|localhost)(:|\/)/.test(url)) {
  console.error(`ctx-wire-probe: base URL ${url} is not a local build — refusing to write a false claim`);
  process.exit(2);
}
const ROOT = execSync('git rev-parse --show-toplevel').toString().trim();
const OUT = process.env.WO_CTX_WIRE_OUT || path.join(ROOT, 'tests/parity/ctx-wire-results.json');
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const TAG = 'wo-ctx-menus X-CTX-WIRE re-probe (worktree build)';
const SEED_TEXT = 'Ctx wire probe alpha bravo charlie. Delta echo foxtrot golf.';
// The build the measurement ran on: `<base sha>` (+ "-dirty" when the worktree carried
// uncommitted changes on top of it — honest about what was built).
const sha = execSync('git describe --always --dirty --abbrev=9', { cwd: ROOT }).toString().trim();

// The wired rows (context_menu.rs ITEMS, X-CTX-WIRE block) with the exact effect each must
// leave in the model: the align trio writes the caret paragraph's `properties.alignment`
// (align.cjs: Left / Center / Right); the z-order pair moves the selected shape's index in
// the shape tree (bring-forward.cjs). `prep` seeds what the row needs to be ABLE to act.
const WIRED = [
  { command: 'alignLeft', label: 'Align left', family: 'align', want: 'Left' },
  { command: 'alignCenter', label: 'Align center', family: 'align', want: 'Center' },
  { command: 'alignRight', label: 'Align right', family: 'align', want: 'Right' },
  { command: 'sendBackward', label: 'Send backward', family: 'zorder', wantIndex: 0 },
  { command: 'bringForward', label: 'Bring forward', family: 'zorder', wantIndex: 1 },
];
// The content origin and the stack rule of layout::shape_rect (mirrored from
// bring-forward.cjs) — the pointer to the click point; the model is the truth.
const EMU = 9525;
const rectOf = (s) => {
  const w = s.width_emu / EMU;
  const h = s.height_emu / EMU;
  const off = (s.float && s.float.offset_y) || 0;
  const y = Math.min(96 + off / EMU, 96 + 930.67 - h);
  return { x: 96, y: Math.max(96, y), w, h };
};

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
  const canvas = page.locator('.page canvas').first();
  await canvas.click({ position: { x: 120, y: 220 } });
  await sleep(300);
  await page.keyboard.type(SEED_TEXT, { delay: 5 });
  await page.waitForFunction(() => /^insert ok/.test(document.getElementById('status')?.textContent || ''), null, { timeout: 8000 });
  await sleep(900);

  const model = () => page.evaluate(() => (window.woProbe ? window.woProbe('model') : null));
  const status = () => page.evaluate(() => { const s = document.getElementById('status'); return s ? s.textContent : ''; });
  // Status can update twice (the pending text, then the promise's final text) — poll until it
  // holds still for two reads (the census's statusSettled).
  const statusSettled = async () => {
    let s = await status();
    for (let i = 0; i < 5; i++) { await sleep(350); const s2 = await status(); if (s2 === s) return s; s = s2; }
    return s;
  };
  const alignOf = async () => {
    const m = JSON.parse(await model());
    return m.blocks?.[0]?.properties?.alignment ?? null;
  };
  const shapes = async () => JSON.parse(await model()).shapes || [];
  const selAt = async () => (await shapes()).map((s, i) => (s.selected ? i : -1)).filter((i) => i >= 0);
  const menuOpen = () => page.evaluate(() => { const el = document.getElementById('ctx-menu'); return !!(el && el.classList.contains('open')); });
  const menuItems = () => page.evaluate(() =>
    [...document.querySelectorAll('#ctx-menu button.ctx-item')].map((b) => ({ ctx: b.getAttribute('data-ctx'), label: (b.textContent || '').trim() })));
  // The X-CTX-PROBE chrome fingerprint, verbatim: every visible element's tag#id.class@rect,
  // caret/.sel/blink overlays excluded.
  const chrome = () => page.evaluate(() => {
    const vis = [];
    for (const e of document.querySelectorAll('body *')) {
      if (e.id === 'ime-bridge' || e.id === 'ime-out') continue;
      const cls = typeof e.className === 'string' ? e.className : '';
      if (/\bcaret\b|\bsel\b|sel-|blink/i.test(cls + ' ' + e.id)) continue;
      const r = e.getBoundingClientRect();
      if (!r.width || !r.height) continue;
      const st = getComputedStyle(e);
      if (st.visibility === 'hidden' || st.display === 'none') continue;
      vis.push(e.tagName + '#' + (e.id || '') + '.' + cls + '@' +
        Math.round(r.x) + ',' + Math.round(r.y) + ',' + Math.round(r.width) + 'x' + Math.round(r.height));
    }
    return vis.join('|');
  });
  const settle = async () => {
    for (let i = 0; i < 4; i++) {
      const m1 = await model(); const c1 = await chrome();
      await sleep(700);
      if (m1 === (await model()) && c1 === (await chrome())) return { m1, c1 };
      await sleep(600);
    }
    return { m1: await model(), c1: await chrome() };
  };
  // The ONE user action: a trusted right-click at a page point (client coordinates). Returns
  // whether the menu opened and the status the mousedown left behind (the caret placement /
  // the select tool's hit-test — the evidence that the right-click seeded the row's target).
  const rightClick = async (px, py) => {
    const box = await canvas.boundingBox();
    const X = Math.round(box.x + px), Y = Math.round(box.y + py);
    const errBefore = errors.length;
    await page.mouse.click(X, Y, { button: 'right' });
    let opened = true;
    try { await page.waitForSelector('#ctx-menu.open', { timeout: 2500, state: 'visible' }); } catch (e) { opened = false; }
    return { opened, openPath: opened ? `page.mouse.click(button:'right') at page (${Math.round(px)},${Math.round(py)})` : 'menu did NOT open', X, Y, statusAfterMousedown: await status(), errBefore };
  };
  const clickItem = async (command) => {
    const btn = page.locator('#ctx-menu button.ctx-item[data-ctx="' + command + '"]');
    if (!(await btn.count())) return false;
    await btn.click();
    return true;
  };
  const closeMenu = async () => { if (await menuOpen()) { await page.keyboard.press('Escape'); await sleep(200); } };
  const insertShapes = async (n) => {
    await page.click('[role=tab]#tab-insert');
    await page.waitForSelector('#insert-shape');
    for (let i = 0; i < n; i++) {
      await page.click('#insert-shape');
      await page.waitForFunction((k) => (JSON.parse(window.woProbe('model')).shapes || []).length === k, i + 1, { timeout: 8000 });
    }
  };
  const armSelectTool = async () => {
    await page.click('[role=tab]#tab-draw');
    await page.waitForSelector('#draw-select');
    await page.click('#draw-select');
    await page.waitForFunction(() => /select tool on/.test(document.getElementById('status')?.textContent || ''), null, { timeout: 8000 });
  };

  let failed = 0;
  const fail = (msg) => { failed++; console.log('FAIL ' + msg); };
  const results = [];

  // ── the live menu must ship every wired row, with its OO caption ───────────────────────
  const live = await menuItems();
  console.log(`menu ships ${live.length} items: ${live.map((i) => i.ctx).join(', ')}`);
  for (const w of WIRED) {
    const it = live.find((i) => i.ctx === w.command);
    if (!it) fail(`${w.command}: #ctx-menu ships no [data-ctx=${w.command}] item`);
    else if (it.label !== w.label) fail(`${w.command}: caption ${JSON.stringify(it.label)} ≠ OO ${JSON.stringify(w.label)}`);
  }

  // ── prep for the z-order rows: a two-shape tree, the select tool armed ─────────────────
  // (after the align rows: their caret must stay in the seeded paragraph).
  let zPrepared = false;
  const prepareZOrder = async () => {
    if (zPrepared) return;
    await insertShapes(2);
    const sel = await selAt();
    if (JSON.stringify(sel) !== '[1]') fail(`z-order prep: the freshly inserted shape must be the selection — selected at ${JSON.stringify(sel)}`);
    await armSelectTool();
    zPrepared = true;
  };

  for (const w of WIRED) {
    console.log(`\n== ${w.command} ("${w.label}") — family: ${w.family}`);
    let prepNote = '';
    let target = null;
    if (w.family === 'align') {
      // The caret in the seeded paragraph: a real left click on the seed line.
      await canvas.click({ position: { x: 130, y: 240 } });
      await sleep(300);
      if (!/^click ok/.test(await status())) fail(`${w.command} prep: the caret click did not land (${JSON.stringify(await status())})`);
      target = { px: 150, py: 230 }; // over the seed prose: the right-click places the caret in that paragraph
      prepNote = 'caret in the seeded paragraph (canvas click), no alignment set yet';
    } else {
      await prepareZOrder();
      const sel = await selAt();
      if (sel.length !== 1) fail(`${w.command} prep: exactly one shape must be selected — selected at ${JSON.stringify(sel)}`);
      const r = rectOf((await shapes())[sel[0]]);
      target = { px: r.x + r.w / 2, py: r.y + r.h / 2 }; // the selected shape's centre: the right-click hit-tests it
      prepNote = `2 real #insert-shape clicks, Draw select tool armed, shape ${sel[0]} selected; right-click at its centre (${Math.round(target.px)},${Math.round(target.py)}) is the hit-test`;
    }

    const { m1, c1 } = await settle();
    const s1 = await status();
    const errBefore = errors.length;

    // ---- ONE trusted right-click, then the live item ----
    const { opened, openPath, statusAfterMousedown } = await rightClick(target.px, target.py);
    if (!opened) { fail(`${w.command}: the right-click did not open #ctx-menu`); }
    const items = await menuItems();
    const clicked = opened ? await clickItem(w.command) : false;
    if (!clicked) fail(`${w.command}: the menu opened but shipped no [data-ctx=${w.command}] — live: ${items.map((i) => i.ctx).join(',')}`);
    await sleep(750); // reflow settle (scheduleReflow debounce)
    const s2 = await statusSettled();
    const m2 = await model(); const c2 = await chrome();
    const errDelta = errors.length - errBefore;

    // ---- verdict: the engine's, with the exact effect ----
    const mutated = m2 !== m1;
    const dialog = !mutated && c2 !== c1;
    const acted = mutated || dialog;
    let effect; let effectOk = false;
    if (w.family === 'align') {
      effect = `caret paragraph properties.alignment ${JSON.stringify(await alignOf())} (want ${JSON.stringify(w.want)})`;
      effectOk = (await alignOf()) === w.want;
    } else {
      const sel = await selAt();
      effect = `selected shape at tree index ${JSON.stringify(sel)} (want [${w.wantIndex}]) of ${(await shapes()).length}`;
      effectOk = sel.length === 1 && sel[0] === w.wantIndex;
    }
    if (!acted) fail(`${w.command} is wired but did not act on re-probe (model byte-unchanged, chrome unchanged)`);
    if (acted && !effectOk) fail(`${w.command} acted but left the wrong effect — ${effect}`);
    if (errDelta > 0) fail(`${w.command}: page error(s) during dispatch: ${errors.slice(errors.length - errDelta).join(' | ')}`);
    const evidence = acted
      ? `${TAG}: ${openPath}; the mousedown left status ${JSON.stringify(statusAfterMousedown)}; [data-ctx=${w.command}] ("${w.label}") ${mutated ? 'mutated the model' : 'changed the visible surface (no model mutation)'} — ${effect}; status ${JSON.stringify(s2)} [prep: ${prepNote}]`
      : `${TAG}: ${openPath}; [data-ctx=${w.command}] ("${w.label}") did NOT act — model byte-unchanged, chrome unchanged, status ${JSON.stringify(s1)} → ${JSON.stringify(s2)} [prep: ${prepNote}]`;
    console.log(`   mutated=${mutated} dialog=${dialog} effectOk=${effectOk} status=${JSON.stringify(s2)}`);
    console.log('   ' + evidence);
    await closeMenu();

    results.push({
      command: w.command,
      label: w.label,
      wired: true,
      acted,
      mutated,
      dialog,
      effect,
      effectOk,
      evidence: evidence.slice(0, 480),
      status: s2.slice(0, 120),
      prep: prepNote,
    });
  }

  // ---- the exact restore: a reload boots the document fresh from the server (the census
  // measured: typed text does not persist a reload, and Ctrl+Z after a ctx-menu engine
  // mutation is destructive) — verified byte-identical to the pre-run boot model. ----
  await page.goto(url, { waitUntil: 'domcontentloaded', timeout: 45000 });
  await page.waitForFunction(
    () => { const s = document.getElementById('status'); return s && /^(ready|engine)/.test(s.textContent); },
    { timeout: 30000 });
  await sleep(700);
  const restored = (await model()) === bootModel;
  if (!restored) fail('the reload did not restore the boot model byte-identically');
  if (errors.length) { fail(`page errors: ${errors.join(' | ')}`); }
  await browser.close();

  // The artifact is a top-level ARRAY of rows — the deploy-time truth the gate and the harness
  // ledger read ({command, wired, acted, dialog, base_url, evidence} + provenance).
  const NOTE = 'Deploy-time truth: measured on the worktree build served on a private 127.0.0.1 port, NOT prod. Prod serves the previous build until the next deploy; the harness ledger (census/census/census-ctx-acts.json + build.py) promotes these ctx rows only after that deploy re-measures them on prod — this artifact does NOT claim the ledger moved. acted = woProbe(model) changed (mutated) with the exact effect named in `effect`, or the visible chrome changed (dialog); the status line is reported, never trusted.';
  const capturedAt = new Date().toISOString();
  const artifact = results.map((r) => ({
    command: r.command,
    label: r.label,
    wired: r.wired,
    acted: r.acted,
    mutated: r.mutated,
    dialog: r.dialog,
    effect: r.effect,
    effectOk: r.effectOk,
    evidence: r.evidence,
    status: r.status,
    prep: r.prep,
    base_url: url,
    via: TAG,
    build: sha,
    menu_items: live.length,
    restored,
    capturedAt,
    note: NOTE,
  }));
  fs.mkdirSync(path.dirname(OUT), { recursive: true });
  fs.writeFileSync(OUT, JSON.stringify(artifact, null, 1) + '\n');
  const acting = results.filter((r) => r.acted).length;
  console.log(`\nctx-wire-probe: ${acting}/${results.length} wired items act (mutated ${results.filter((r) => r.mutated).length}, dialog ${results.filter((r) => r.dialog).length}); page errors: ${errors.length}; restored: ${restored}; artifact ${path.relative(ROOT, OUT)}`);
  process.exit(failed ? 1 : 0);
})().catch((e) => { console.error('CTX WIRE PROBE FAIL', String(e && e.stack || e).slice(0, 600)); process.exit(1); });
