// Gate probe for #redo (Home > Clipboard). The engine decides, through woProbe('model'): the
// typed edit is on the page, each #undo really removes text from the model, each #redo really
// puts it back byte-exact, and a redo after a fresh edit is discarded by the engine (the
// redo stack clears on a new mutation — the model shows the edit, not the resurrected old
// one). Exit code is the gate result.
const { chromium } = require('@playwright/test');
const url = process.argv[2];

(async () => {
  const browser = await chromium.launch();
  const page = await browser.newPage({ viewport: { width: 1600, height: 1000 } });
  const errors = [];
  page.on('pageerror', (e) => errors.push(e.message));
  page.on('console', (m) => m.type() === 'error' && errors.push(m.text()));
  await page.goto(url, { waitUntil: 'networkidle' });
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'ready', null, { timeout: 30000 });

  let failed = 0;
  const check = (name, ok, detail = '') => {
    if (!ok) failed++;
    console.log(`${ok ? 'PASS' : 'FAIL'} redo: ${name}${detail ? ' — ' + detail : ''}`);
  };

  const status = () => page.textContent('#status');
  const textOf = () =>
    page.evaluate(() => JSON.parse(window.woProbe('model')).blocks.map((b) => (b.runs || []).map((r) => r.text).join('')).join('|'));
  // Click and wait until the MODEL moved (consecutive undo/redo clicks repeat the status
  // string "undo ok"/"redo ok" — the engine's model is the change signal, not the status).
  const clickModel = async (sel, prevText) => {
    await page.click(sel);
    await page.waitForFunction(
      (p) => {
        const m = JSON.parse(window.woProbe('model'));
        const t = m.blocks.map((b) => (b.runs || []).map((r) => r.text).join('')).join('|');
        return t !== p;
      },
      prevText,
      { timeout: 8000 },
    );
    return status();
  };
  const clickStatus = async (sel) => {
    const prev = await status();
    await page.click(sel);
    await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, prev, { timeout: 8000 });
    return status();
  };

  // ── 1. the edit ───────────────────────────────────────────────────────────────────────────
  await page.click('[role=tab]#tab-home');
  await page.locator('.page canvas').first().click({ position: { x: 120, y: 120 } });
  await page.keyboard.type('redo me');
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'insert ok', null, { timeout: 8000 });
  check('typed the probe line', (await status()) === 'insert ok', await status());
  const full = await textOf();
  check('the model holds the whole line', full === 'redo me', JSON.stringify(full));

  // ── 2. undo really removes text from the model ────────────────────────────────────────────
  const su = await clickStatus('#undo');
  check('undo answers "undo ok"', su === 'undo ok', su);
  check('the first undo removed a char from the model', (await textOf()).length === full.length - 1, JSON.stringify(await textOf()));
  const s2 = await clickModel('#undo', await textOf());
  check('the second undo answers "undo ok" too', s2 === 'undo ok', s2);
  check('two undos removed two chars', (await textOf()).length === full.length - 2, JSON.stringify(await textOf()));

  // ── 3. redo puts it back, byte-exact ──────────────────────────────────────────────────────
  const sr = await clickModel('#redo', await textOf());
  check('redo answers "redo ok"', sr === 'redo ok', sr);
  const r1 = await textOf();
  check('the first redo restored a char', r1.length === full.length - 1, JSON.stringify(r1));
  const sr2 = await clickModel('#redo', r1);
  check('the second redo answers "redo ok" too', sr2 === 'redo ok', sr2);
  check('the model is byte-exact back to the typed line', (await textOf()) === full, JSON.stringify(await textOf()));

  // ── 4. a fresh edit discards the redo stack (the engine's contract) ───────────────────────
  // One undo, then type over: the redo stack must not resurrect the undone text afterwards.
  await clickModel('#undo', full);
  const afterUndo = await textOf();
  check('one undo removed the trailing char', afterUndo.length === full.length - 1, JSON.stringify(afterUndo));
  await page.keyboard.type('Z');
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'insert ok', null, { timeout: 8000 });
  const edited = await textOf();
  check('the fresh edit is in the model', edited === 'redo m' + 'Z', JSON.stringify(edited));
  const st = await clickStatus('#redo');
  check('the stale redo still answers "redo ok" (the engine no-ops)', st === 'redo ok', st);
  check('the stale redo resurrects nothing (the redo stack was cleared)', (await textOf()) === edited, JSON.stringify(await textOf()));

  check('no page errors', errors.length === 0, errors.slice(0, 3).join(' | '));
  await browser.close();
  process.exit(failed === 0 ? 0 : 1);
})().catch((e) => {
  console.log(`FAIL redo: probe crashed — ${e.message}`);
  process.exit(1);
});
