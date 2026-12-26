#!/usr/bin/env node
// Gate probe for X1-WIRE: the L1 rows THIS change wires, each driven through its own
// affordance on the LOCAL dist and judged on the census verdict classes (census/census/
// census-l1-acts.json — X1-MEASURE's artifact; a quoted status or a model diff, never a
// body-class-only claim):
//
//   file.find-ctrl-f  — the census noop (the combo ran, nothing listened). NOW: Control+f
//                       pressed through the #ime-bridge keydown surface dispatches
//                       ops::find_replace's `find` (the Home tab button's own op) — the ONE
//                       shell's Find dialog opens (#dialog-search) and #status quotes
//                       `find ok (n of N)`.
//   ctx.undo          — the census unshipped row (OO's textUndo; the menu shipped no row).
//                       NOW: the text ctx menu's Undo row dispatches the ENGINE's undo op —
//                       a Ctrl+B step reverts: #status `undo ok`, woProbe('model') back
//                       BYTE-IDENTICAL to the pre-bold baseline.
//   ctx.redo          — the twin unshipped row. NOW: the Redo row re-applies — #status
//                       `redo ok`, woProbe('model') back BYTE-IDENTICAL to the bolded state.
//
// THE BOOT (the l1-acts lane): ?doc=rich-fixture.docx → #status ^(ready|engine) →
// woSetEditMode(true) → the '.page canvas' click at (120,220) seeds typing (real keys — the
// ctx rows need the typed run the bold lands on).
// Zero page errors is part of the verdict. The browser-evaluate callbacks carry no
// node-only identifiers (they are JSON-serialized into the page).
//
// Usage: node apps/web/apps/ribbon-leptos/gate/l1-wire.cjs [baseUrl]
//        (no url: serves THIS worktree's dist/ itself, on a picked port — the S-WIRE
//        lesson: a prod URL cannot prove a new handler, only the local build can)
// Env:   PLAYWRIGHT_BROWSERS_PATH / NODE_PATH per the campaign default.
const fs = require('fs');
const path = require('path');
const net = require('net');
const { spawn } = require('child_process');

const CRATE = path.resolve(__dirname, '..');
const DIST = path.join(CRATE, 'dist');
const FIXTURE = path.join(CRATE, 'tests', 'fixture', 'rich-fixture.docx');
const SEED_TEXT = 'L1 wire probe alpha bravo charlie delta. Echo foxtrot golf hotel india.';
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

(async () => {
  // ── the local dist: served here on a PICKED port unless a base url was given ──
  let base = process.argv[2] || '';
  let srv = null;
  if (!base) {
    if (!fs.existsSync(path.join(DIST, 'index.html'))) {
      console.error('l1-wire: no dist/index.html — build first (trunk build --release)');
      process.exit(2);
    }
    const fixtureName = path.basename(FIXTURE);
    if (fs.existsSync(FIXTURE)) fs.copyFileSync(FIXTURE, path.join(DIST, fixtureName));
    const port = parseInt(process.env.WO_L1_PORT || '0', 10) || await new Promise((res) => {
      const s = net.createServer();
      s.listen(0, '127.0.0.1', () => { const p = s.address().port; s.close(() => res(p)); });
    });
    srv = spawn('/usr/bin/python3', ['-m', 'http.server', String(port), '--bind', '127.0.0.1', '--directory', DIST], { stdio: 'ignore' });
    base = 'http://127.0.0.1:' + port + '/';
    for (let i = 0; i < 40; i++) {
      await sleep(250);
      if (await new Promise((res) => { const rq = require('http').get(base, (r) => { r.resume(); res(r.statusCode === 200); }); rq.on('error', () => res(false)); })) break;
    }
  }
  base = base.replace(/\/?$/, '/');
  const FIX_URL = base + '?doc=' + path.basename(FIXTURE);
  console.log('l1-wire: serving ' + DIST + ' at ' + base);

  const { chromium } = require('@playwright/test');
  const browser = await chromium.launch();
  const page = await browser.newPage({ viewport: { width: 1600, height: 1400 } });
  const errors = [];
  page.on('pageerror', (e) => errors.push(String(e).slice(0, 160)));
  let failed = 0;
  const act = (row, ok, why) => {
    if (!ok) failed++;
    console.log(`${ok ? 'ACT-OK' : 'ACT-FAIL'} ${row} — ${why}`);
  };
  try {
    // ── reads ──
    const modelStr = () => page.evaluate(() => (window.woProbe ? window.woProbe('model') : null));
    const status = () => page.evaluate(() => (document.getElementById('status') || {}).textContent || '');
    const settle = async () => {
      let s = await status();
      for (let i = 0; i < 8; i++) { await sleep(250); const s2 = await status(); if (s2 === s) return s; s = s2; }
      return s;
    };
    // THE BOOT: status ^(ready|engine) → edit mode → the canvas click seeds typing.
    const boot = async () => {
      await page.goto(FIX_URL, { waitUntil: 'domcontentloaded', timeout: 45000 });
      await page.waitForFunction(() => { const s = document.getElementById('status'); return s && /^(ready|engine)/.test(s.textContent); }, { timeout: 45000 });
      await page.evaluate(() => window.woSetEditMode(true));
      await sleep(500);
      await page.locator('.page canvas').first().click({ position: { x: 120, y: 220 } });
      await sleep(250);
      await page.keyboard.type(SEED_TEXT, { delay: 3 });
      await page.waitForFunction(() => /^insert ok/.test((document.getElementById('status') || {}).textContent || ''), null, { timeout: 10000 });
      await sleep(600);
      await settle();
    };
    // The caret's canvas point (the ctx2 lane): a real right-click there opens the text menu.
    const ctxClick = async (cmd) => {
      const box = await page.locator('.page canvas').first().boundingBox();
      const X = Math.round(box.x + 150), Y = Math.round(box.y + 230);
      await page.mouse.click(X, Y, { button: 'right' });
      let opened = true;
      try { await page.waitForSelector('#ctx-menu.open', { timeout: 2500, state: 'visible' }); } catch (e) { opened = false; }
      if (!opened) return { opened: false, clicked: false };
      const loc = page.locator('#ctx-menu button.ctx-item[data-ctx="' + cmd + '"]');
      const there = (await loc.count()) && (await loc.first().isVisible().catch(() => false));
      if (!there) return { opened: true, clicked: false };
      await loc.first().click({ timeout: 4000 });
      await sleep(600);
      return { opened: true, clicked: true };
    };

    // ── row 1: file.find-ctrl-f — Control+f through #ime-bridge opens the Find dialog ──
    {
      await boot();
      const m0 = await modelStr();
      await page.keyboard.press('Control+f');
      await sleep(700);
      const s1 = await settle();
      const dlg = await page.evaluate(() => {
        const el = document.getElementById('dialog-search');
        const title = document.getElementById('dialog-title');
        return { open: !!el && el.getBoundingClientRect().width > 0, title: title ? title.textContent : '' };
      });
      const m1 = await modelStr();
      const ok = /^find ok \(/.test(s1) && dlg.open && dlg.title === 'Find' && m1 === m0;
      act('file.find-ctrl-f', ok,
        `key Control+f (the #ime-bridge surface) — status '${s1}' (was 'insert ok'); ` +
        `dialog-search ${dlg.open ? 'OPEN' : 'not open'} (title '${dlg.title}'); ` +
        `woProbe('model') ${m1 === m0 ? 'BYTE-IDENTICAL across the op (' + m0.length + ' B — a panel open, not a mutation)' : 'MUTATED?!'}`);
    }

    // ── rows 2+3: ctx.undo / ctx.redo — the menu rows on the ENGINE's own ops ──
    {
      await boot();
      const baseline = await modelStr();
      await page.keyboard.press('Control+a'); await sleep(250);
      await page.keyboard.press('Control+b'); await sleep(700);
      const sBold = await settle();
      const bolded = await modelStr();
      const boldLanded = bolded !== baseline && /key b ok/.test(sBold);
      if (!boldLanded) {
        act('ctx.undo', false, `the seed step failed — bold: status '${sBold}', model ${bolded === baseline ? 'BYTE-IDENTICAL (the step did not land)' : 'changed'}`);
        act('ctx.redo', false, 'skipped — the undo/redo subject never seeded');
      } else {
        const u = await ctxClick('undo');
        const sUndo = await settle();
        const afterUndo = await modelStr();
        const undone = afterUndo === baseline;
        act('ctx.undo', u.opened && u.clicked && undone && sUndo === 'undo ok',
          `seed text → Ctrl+A, Ctrl+b (status '${sBold}'); ctx-menu [undo] (real right-click${u.opened ? (u.clicked ? ', row clicked' : ', ROW MISSING') : ', menu did not open'}) — ` +
          `status '${sUndo}'; woProbe('model') ${undone ? 'back BYTE-IDENTICAL to the pre-bold baseline (' + baseline.length + ' B)' : 'NOT reverted (' + afterUndo.length + ' B vs ' + baseline.length + ' B)'}`);
        const r = await ctxClick('redo');
        const sRedo = await settle();
        const afterRedo = await modelStr();
        const redone = afterRedo === bolded;
        act('ctx.redo', r.opened && r.clicked && redone && sRedo === 'redo ok',
          `after the undo — ctx-menu [redo] (real right-click${r.opened ? (r.clicked ? ', row clicked' : ', ROW MISSING') : ', menu did not open'}) — ` +
          `status '${sRedo}'; woProbe('model') ${redone ? 'back BYTE-IDENTICAL to the bolded state (' + bolded.length + ' B; ' + (bolded.length - baseline.length) + ' B delta re-applied)' : 'NOT re-applied (' + afterRedo.length + ' B vs ' + bolded.length + ' B)'}`);
      }
    }

    if (errors.length) console.log('NOTE page errors: ' + errors.join(' | '));
    const okN = failed === 0 && errors.length === 0;
    console.log(`l1-wire: ${3 - failed} wired rows acting, ${failed} failed, ${errors.length} page errors`);
    console.log(okN ? 'MODULE OK' : 'MODULE: FAILED');
    process.exitCode = okN ? 0 : 1;
  } finally {
    await browser.close();
    if (srv) { try { process.kill(-srv.pid, 'SIGTERM'); } catch (e) { try { srv.kill('SIGTERM'); } catch (e2) { /* gone */ } } }
  }
})().catch((e) => { console.error('PROBE CRASHED', e.stack || e.message); process.exit(2); });
