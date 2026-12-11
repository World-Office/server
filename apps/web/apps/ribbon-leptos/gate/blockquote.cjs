// Gate probe for #blockquote (Home > Styles, command `blockquote` → the engine's
// `blockquote` structure op). The whole chain decides: the paragraph gains Word's quote shape
// in the model (indent_left 720 twips, spacing 120/120 — woProbe('model')), the LAYOUT moves
// the line right by the indent (line.x 96 → 144 px read through woProbe('layout')), the
// CANVAS follows (the first glyph column is read off the page), and the shape survives the
// save/reload round trip (w:ind + w:spacing). Exit code is the gate result.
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
    console.log(`${ok ? 'PASS' : 'FAIL'} blockquote: ${name}${detail ? ' — ' + detail : ''}`);
  };

  const status = () => page.textContent('#status');
  const probe = (w) => page.evaluate((x) => window.woProbe(x), w);
  const props = () =>
    page.evaluate(() => {
      const p = JSON.parse(window.woProbe('model')).blocks[0].properties ?? {};
      return { ind: p.indent_left ?? null, before: p.spacing_before ?? null, after: p.spacing_after ?? null };
    });
  const lineX = () => page.evaluate(() => JSON.parse(window.woProbe('layout'))[0].paragraphs[0].lines[0].x);
  // The leftmost inked pixel column of the line band — where the drawn text really starts.
  const firstInkCol = () =>
    page.evaluate(() => {
      const c = document.querySelector('.page canvas');
      const d = c.getContext('2d').getImageData(0, 90, 500, 60).data;
      for (let x = 0; x < 500; x++)
        for (let y = 0; y < 60; y++) {
          const i = (y * 500 + x) * 4;
          if (d[i] < 200 && d[i + 1] < 200) return x;
        }
      return -1;
    });
  const clickStatus = async (sel) => {
    const prev = await status();
    await page.click(sel);
    await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, prev, { timeout: 8000 });
    return status();
  };

  // ── 1. the plain line ─────────────────────────────────────────────────────────────────────
  await page.click('[role=tab]#tab-home');
  await page.locator('.page canvas').first().click({ position: { x: 120, y: 120 } });
  await page.keyboard.type('quote me');
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'insert ok', null, { timeout: 8000 });
  check('typed the probe line', (await status()) === 'insert ok', await status());
  const p0 = await props();
  check('a plain paragraph has no quote shape', p0.ind === null && p0.before === null, JSON.stringify(p0));
  const x0 = await lineX();
  const ink0 = await firstInkCol();

  // ── 2. the control writes the quote shape into the engine ─────────────────────────────────
  const st = await clickStatus('#blockquote');
  check('the control answers "blockquote ok"', st === 'blockquote ok', st);
  const p1 = await props();
  check('the model gains the quote indent (720 twips = 0.5 in)', p1.ind === 720, JSON.stringify(p1));
  check('the model gains the quote spacing (120/120)', p1.before === 120 && p1.after === 120, JSON.stringify(p1));

  // ── 3. the layout and the canvas really move ──────────────────────────────────────────────
  const x1 = await lineX();
  check('the layout moves the line right by the indent (48 px)', Math.abs(x1 - x0 - 48) < 0.5, `line.x ${x0} → ${x1}`);
  const ink1 = await firstInkCol();
  check('the drawn text really sits at the indented column', Math.abs(ink1 - ink0 - 48) <= 2, `first ink column ${ink0} → ${ink1}`);

  // ── 4. the quote shape survives the save/reload round trip ────────────────────────────────
  const rt = JSON.parse(await probe('list-roundtrip'));
  const rp = rt.blocks[0]?.properties ?? {};
  check('the indent survives save/reload', rp.indent_left === 720, JSON.stringify(rp.indent_left));
  check('the spacing survives save/reload', rp.spacing_before === 120 && rp.spacing_after === 120, JSON.stringify([rp.spacing_before, rp.spacing_after]));

  check('no page errors', errors.length === 0, errors.slice(0, 3).join(' | '));
  await browser.close();
  process.exit(failed === 0 ? 0 : 1);
})().catch((e) => {
  console.log(`FAIL blockquote: probe crashed — ${e.message}`);
  process.exit(1);
});
