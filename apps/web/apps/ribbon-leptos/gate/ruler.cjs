// Gate probe for RULER: the horizontal ruler above page 1 — as wide as the page, margin bands
// and ticks, the caret paragraph's indent markers as data-left-px / data-first-px, the 150 ms
// poll following edits, and the SELECTION surviving the ruler's relayout. Exit code is the gate
// result; every check asserts something (a known gap prints XFAIL with the measurement).
const { chromium } = require('@playwright/test');
const url = process.argv[2];

(async () => {
  const browser = await chromium.launch();
  const ctx = await browser.newContext({ viewport: { width: 1600, height: 1000 } });
  const page = await ctx.newPage();
  const errors = [];
  page.on('pageerror', (e) => errors.push(e.message));
  page.on('console', (m) => m.type() === 'error' && errors.push(m.text()));
  await page.goto(url, { waitUntil: 'networkidle' });
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'ready');

  let failed = 0;
  const check = (name, ok, detail) => {
    console.log(`${ok ? 'PASS' : 'FAIL'} ruler: ${name}${detail ? ' — ' + detail : ''}`);
    if (!ok) failed++;
  };
  // KNOWN GAP, visible: printed as XFAIL, never silent. WO_RUN_XFAILS=1 turns it into a hard check.
  const xfail = (name, ok, detail) => {
    if (ok || process.env.WO_RUN_XFAILS) return check(name, ok, detail);
    console.log(`XFAIL ruler: ${name}${detail ? ' — ' + detail : ''}`);
  };
  const status = () => page.textContent('#status');
  // Click a ribbon control and wait for the status line to answer.
  const clickStatus = async (sel) => {
    const prev = await status();
    await page.click(sel);
    await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, prev);
    return status();
  };
  // Everything the ruler exposes, in one evaluate (no Playwright locator API on attributes).
  const ruler = () => page.evaluate(() => {
    const r = document.querySelector('#ops-ruler');
    if (!r) return null;
    const b = r.getBoundingClientRect();
    return {
      shown: r.classList.contains('shown'),
      display: getComputedStyle(r).display,
      width: b.width,
      bottom: b.bottom,
      left: r.getAttribute('data-left-px'),
      first: r.getAttribute('data-first-px'),
      ticks: r.querySelectorAll('.rl-tick').length,
      nums: r.querySelectorAll('.rl-num').length,
      bands: r.querySelectorAll('.rl-band').length,
      marks: r.querySelectorAll('.rl-mark').length,
    };
  });
  const SHOWN = 'toggleRuler ok (shown — markers follow the caret; dragging is not implemented)';
  const HIDDEN = 'toggleRuler ok (hidden)';
  // Drag-select between two client points (mousedown anchors, moves extend, mouseup ends).
  const dragSelect = async (from, to) => {
    await page.mouse.move(from.x, from.y);
    await page.mouse.down();
    const steps = 6;
    for (let i = 1; i <= steps; i++) {
      await page.mouse.move(from.x + ((to.x - from.x) * i) / steps, from.y + ((to.y - from.y) * i) / steps);
      await page.waitForTimeout(25);
    }
    await page.mouse.up();
  };

  // ── 1. show: View > Show > Ruler ──
  await page.getByRole('tab', { name: 'View' }).click();
  await page.waitForTimeout(100);
  const s1 = await clickStatus('#ruler');
  check('show status exact', s1 === SHOWN, s1);
  await page.waitForSelector('#ops-ruler.shown', { state: 'visible' });
  const r1 = await ruler();
  const pageBox = await page.locator('.page').first().boundingBox();
  check('#ops-ruler visible', r1.shown && r1.display !== 'none' && r1.width > 0, JSON.stringify(r1).slice(0, 120));
  check('#ops-ruler as wide as page 1 (±2 px)', Math.abs(r1.width - pageBox.width) <= 2, `${r1.width} vs ${pageBox.width} px`);
  check('#ops-ruler sits above page 1', r1.bottom <= pageBox.y + 1, `ruler bottom ${r1.bottom} <= page top ${pageBox.y}`);
  check('checkbox shows the real state (aria-pressed true)', await page.evaluate(() => document.querySelector('#ruler')?.getAttribute('aria-pressed')) === 'true');
  check('margin bands, ticks, numbers and both markers exist',
    r1.bands === 2 && r1.ticks >= 48 && r1.nums >= 5 && r1.marks === 2,
    `bands=${r1.bands} ticks=${r1.ticks} nums=${r1.nums} marks=${r1.marks}`);

  // ── 2. markers follow the caret: type 'abc' → both at the text edge, the page margin ──
  // The ruler reports page pixels: body text starts at the margin (96 px on A4 with 1 in
  // margins — the page-setup gate's number), not at 0. The caret is the witness: Home puts it
  // on the first glyph, End back after the last.
  await page.locator('.page').first().click();
  await page.keyboard.type('abc');
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'insert ok');
  // the 150 ms poll re-reads the caret after the edit
  await page.waitForTimeout(400);
  const pageLeft = (await page.locator('.page').first().boundingBox()).x;
  const caretX = async () => (await page.evaluate(() => document.querySelector('.page .caret').getBoundingClientRect().x)) - pageLeft;
  await page.keyboard.press('Home');
  await page.waitForTimeout(250);
  const textEdge = await caretX(); // the caret on the first glyph = the text edge, give or take the overlay's own width
  await page.keyboard.press('End');
  await page.waitForTimeout(250);
  const r2 = await ruler();
  const left = Number(r2.left);
  const first = Number(r2.first);
  check('data-left-px sits at the text edge after typing abc (page margin, 96)', Math.abs(left - textEdge) <= 2 && Math.abs(left - 96) <= 2, `data-left-px=${r2.left} caret-on-first-glyph=${textEdge.toFixed(1)}`);
  check('data-first-px sits at the text edge after typing abc', Math.abs(first - textEdge) <= 2 && Math.abs(first - 96) <= 2, `data-first-px=${r2.first}`);
  // What is DRAWN must match what is reported: the marker x comes from the engine as page px
  // already, so a ruler that adds the margin again paints it 96 px too far right (zero-width
  // triangles with symmetric borders: the centre is the position). Measured from inside the
  // ruler's own 1 px border — the page's border, which the margin is inside of too.
  const drawn = (cls) => page.evaluate((c) => {
    const r0 = document.querySelector('#ops-ruler');
    const rl = r0.getBoundingClientRect().left + parseFloat(getComputedStyle(r0).borderLeftWidth);
    return [...document.querySelectorAll(`#ops-ruler .${c}`)].map((m) => {
      const r = m.getBoundingClientRect();
      return Math.round((r.left + r.width / 2 - rl) * 10) / 10;
    });
  }, cls);
  check('the drawn left-indent marker sits at data-left-px', (await drawn('rl-mark-left')).every((x) => Math.abs(x - left) <= 2), `drawn=${(await drawn('rl-mark-left')).join(',')} data=${left}`);
  check('the drawn first-line marker sits at data-first-px', (await drawn('rl-mark-first')).every((x) => Math.abs(x - first) <= 2), `drawn=${(await drawn('rl-mark-first')).join(',')} data=${first}`);

  // ── 3. indent moves the left marker (the engine's list-level indent; LIST-RENDER renders it) ──
  const before = Number((await ruler()).left);
  await page.getByRole('tab', { name: 'Home' }).click();
  await page.waitForTimeout(100);
  const sInd = await clickStatus('#indent');
  check('indent status', sInd === 'indent ok', sInd);
  await page.waitForTimeout(400); // the poll re-lays-out when the view rev bumps
  const after = Number((await ruler()).left);
  check('indent moves data-left-px right by one level (96 → 144)', Math.abs(before - 96) <= 2 && Math.abs(after - 144) <= 2,
    `data-left-px ${before} → ${after} — the marker reads lines[].x, the text edge`);
  check('the drawn left-indent marker moved with it', (await drawn('rl-mark-left')).every((x) => Math.abs(x - after) <= 2), `drawn=${(await drawn('rl-mark-left')).join(',')} data=${after}`);

  // ── 4. the selection survives the poll's relayout ──
  // Back to the View tab? No — the drag is on the page; the tab does not matter. The caret sits
  // at the end of 'abc'; dragging left across the text selects it.
  const caret = await page.evaluate(() => {
    const r = document.querySelector('.page .caret').getBoundingClientRect();
    return { x: r.x, y: r.y, h: r.height };
  });
  const mid = { x: caret.x + 1, y: caret.y + caret.h / 2 };
  await dragSelect(mid, { x: caret.x - 22, y: caret.y + caret.h / 2 });
  await page.waitForTimeout(400); // two-plus poll ticks with the selection live
  const sel = await page.evaluate(() => window.woProbe('selected'));
  check('drag-select picks abc', sel === 'abc', JSON.stringify(sel));
  check('selection still abc 400 ms later (relayout must not clear it)',
    (await page.evaluate(() => window.woProbe('selected'))) === 'abc',
    await page.evaluate(() => window.woProbe('selected')));

  // ── 5. hide ──
  await page.getByRole('tab', { name: 'View' }).click();
  await page.waitForTimeout(100);
  const s2 = await clickStatus('#ruler');
  check('hide status exact', s2 === HIDDEN, s2);
  const r5 = await ruler();
  check('#ops-ruler hidden', !r5.shown && r5.display === 'none', `display=${r5.display}`);
  check('checkbox shows the real state (aria-pressed false)', await page.evaluate(() => document.querySelector('#ruler')?.getAttribute('aria-pressed')) === 'false');

  // ── 6. no page errors ──
  check('no page errors', errors.length === 0, errors.join(' | '));

  console.log(failed ? `MODULE: ${failed} FAILED` : 'MODULE OK');
  process.exitCode = failed ? 1 : 0;
  await browser.close();
})().catch((e) => {
  console.log(`FAIL ruler: probe crashed — ${e.message}`);
  process.exitCode = 1;
});
