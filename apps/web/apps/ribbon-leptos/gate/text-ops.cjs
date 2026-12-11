// Gate probe for PARA-TEXT: Home > Paragraph > Change Case ▾, Multilevel List ▾ and Text
// Direction ▾ (ops/para_text.rs on engine structure ops). Text truth comes from the engine's
// own selected-text probe, pixel truth from the page raster: the ink changes with the case and
// returns through a round trip, the text moves 24 px per list level, and an "rtl" paragraph
// really does still render left-to-right (the status says so). Exit code is the gate result.
const { chromium } = require('@playwright/test');
const url = process.argv[2];

(async () => {
  const browser = await chromium.launch();
  const page = await browser.newPage({ viewport: { width: 1600, height: 1000 } });
  const errors = [];
  page.on('pageerror', (e) => errors.push(e.message));
  page.on('console', (m) => m.type() === 'error' && errors.push(m.text()));

  let failed = 0;
  const check = (name, ok, detail) => {
    console.log(`${ok ? 'PASS' : 'FAIL'} text-ops: ${name}${detail ? ' — ' + detail : ''}`);
    if (!ok) failed++;
  };

  const boot = async () => {
    await page.goto(url, { waitUntil: 'networkidle' });
    await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'ready');
    await page.locator('.page').first().click();
  };
  const status = () => page.textContent('#status');
  const clickStatus = async (sel) => {
    const prev = await status();
    await page.click(sel);
    await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, prev);
    return status();
  };
  const type = async (text) => {
    await page.keyboard.type(text);
    await page.waitForFunction(() => document.querySelector('#status').textContent === 'insert ok');
  };
  const selectAll = async () => {
    await page.keyboard.press('Control+a');
    await page.waitForFunction(() => window.woProbe('selected').length > 0);
    return page.evaluate(() => window.woProbe('selected'));
  };
  const collapse = () => page.keyboard.press('ArrowRight');
  const panel = () => page.evaluate(() => {
    const p = document.querySelector('#ops-para-text');
    return p ? [getComputedStyle(p).display, p.dataset.mode] : null;
  });
  // Dark-ink px per column in the first text band (rows 90..115 of the page canvas).
  const inkColumns = () =>
    page.evaluate(() => {
      const c = document.querySelector('.page canvas');
      const d = c.getContext('2d').getImageData(0, 90, c.width, 25).data;
      const out = new Array(c.width).fill(0);
      for (let i = 0; i < d.length; i += 4) {
        if (d[i] < 100 && d[i + 1] < 100 && d[i + 2] < 100) out[(i / 4) % c.width | 0]++;
      }
      return out;
    });
  const sameInk = (a, b) => a.length === b.length && a.every((n, i) => n === b[i]);
  // The first ink column at or right of `from` on the list line (its ink rows found in
  // x 96..296, rows 96..168). Level L (1-based) puts the text at 96 + 24·L and the marker at
  // 96 + 24·(L−1) — the layout's own geometry — so the text is sought right of the marker.
  const inkX = (from) =>
    page.evaluate((from) => {
      const c = document.querySelector('.page canvas');
      const ctx = c.getContext('2d');
      const d = ctx.getImageData(96, 96, 200, 72).data;
      const w = 200;
      const dark = (x, y) => { const i = (y * w + x) * 4; return d[i] < 100 && d[i + 1] < 100 && d[i + 2] < 100; };
      let y0 = -1; let y1 = -1;
      for (let y = 0; y < 72; y++) {
        let inky = false;
        for (let x = 0; x < w && !inky; x++) inky = dark(x, y);
        if (inky && y0 < 0) y0 = y;
        if (inky) y1 = y;
      }
      if (y0 < 0) return null;
      const h = y1 - y0 + 4;
      const full = ctx.getImageData(from, 96 + y0 - 2, c.width - from, h).data;
      const fw = c.width - from;
      for (let x = 0; x < fw; x++) {
        for (let y = 0; y < h; y++) {
          const i = (y * fw + x) * 4;
          if (full[i] < 100 && full[i + 1] < 100 && full[i + 2] < 100) return from + x;
        }
      }
      return null;
    }, from);
  const textX = (level) => inkX(96 + 24 * level - 2);
  const markerX = (level) => inkX(96 + 24 * (level - 1) - 2);

  // ── 1. Change case on a selection: every kind, status names the kind and the char count
  await boot();
  await type('hello world');
  const ink0 = await inkColumns();
  check('select all reads hello world', (await selectAll()) === 'hello world');
  check('case panel opens', (await clickStatus('#change-case')) === 'changeCase ok (pick a case)' && JSON.stringify(await panel()) === JSON.stringify(['block', 'case']), JSON.stringify(await panel()));
  // `closest()` answers Ok(None) for "not inside" — the closer used to test `is_err()`.
  // #status is pointer-events:none (index.html) — the status BAR is the real outside surface.
  await page.click('#statusbar');
  check('a click outside closes the panel', (await panel())[0] === 'none', JSON.stringify(await panel()));
  // (A re-open repeats the status, so wait for the panel, not a status change.)
  await page.click('#change-case');
  await page.waitForSelector('#ops-para-text.open');
  const pick = (sel) => clickStatus(`#ops-para-text ${sel}`);
  check('UPPERCASE status', (await pick('[data-case="upper"]')) === 'changeCase ok (UPPERCASE — 11 chars)', await status());
  check('panel closes after a pick', (await panel())[0] === 'none', JSON.stringify(await panel()));
  check('the selection reads HELLO WORLD', (await selectAll()) === 'HELLO WORLD', await page.evaluate(() => window.woProbe('selected')));
  const inkUpper = await inkColumns();
  check('the ink changed with the case', !sameInk(ink0, inkUpper));
  // The selection from the read above is still there: lowercase over it.
  await clickStatus('#change-case');
  check('lowercase status', (await pick('[data-case="lower"]')) === 'changeCase ok (lowercase — 11 chars)', await status());
  check('round trip reads hello world', (await selectAll()) === 'hello world');
  const inkLower = await inkColumns();
  check('the ink is back to the original', sameInk(ink0, inkLower));
  await collapse();
  await selectAll();
  await clickStatus('#change-case');
  check('tOGGLE cASE status', (await pick('[data-case="toggle"]')) === 'changeCase ok (tOGGLE cASE — 11 chars)', await status());
  const toggled = await selectAll();
  check('tOGGLE cASE of hello world reads HELLO WORLD', toggled === 'HELLO WORLD', toggled);
  await collapse();
  await selectAll();
  await clickStatus('#change-case');
  check('lowercase again status', (await pick('[data-case="lower"]')) === 'changeCase ok (lowercase — 11 chars)', await status());
  await collapse();
  // Caret at the end of the line, no selection → the word to the left
  await page.keyboard.press('End');
  await page.waitForFunction(() => document.querySelector('#status').textContent === 'key End ok');
  check('no selection now', (await page.evaluate(() => window.woProbe('selected'))) === '');
  await clickStatus('#change-case');
  check('sENTENCE cASE on the word status', (await pick('[data-case="sentence"]')) === 'changeCase ok (sENTENCE cASE — word)', await status());
  check('reads hello World', (await selectAll()) === 'hello World');
  await collapse();
  await selectAll();
  await clickStatus('#change-case');
  check('Capitalize Each Word status', (await pick('[data-case="title"]')) === 'changeCase ok (Capitalize Each Word — 11 chars)', await status());
  check('reads Hello World', (await selectAll()) === 'Hello World');
  await collapse();

  // ── 2. Multilevel list on a bullet paragraph: the text moves 24 px per level
  await boot();
  await type('item');
  check('bullet list status', (await clickStatus('#bullet-list')) === 'bulletList ok');
  const x1 = await textX(1);
  check('level 1 text starts at ≈ 120 px', x1 !== null && Math.abs(x1 - 120) <= 6, String(x1));
  const m1 = await markerX(1);
  check('level 1 marker at ≈ 96 px', m1 !== null && Math.abs(m1 - 96) <= 4, String(m1));
  check('list panel opens', (await clickStatus('#multilevel-list')) === 'multilevelList ok (pick a level)' && JSON.stringify(await panel()) === JSON.stringify(['block', 'list']), JSON.stringify(await panel()));
  check('Demote status', (await pick('[data-list="demote"]')) === 'multilevelList ok (level 2)', await status());
  const x2 = await textX(2);
  check('level 2 text starts ≈ 24 px further right', x1 !== null && x2 !== null && Math.abs(x2 - x1 - 24) <= 3, `${x1} → ${x2}`);
  const m2 = await markerX(2);
  check('level 2 marker moved ≈ 24 px too', m1 !== null && m2 !== null && Math.abs(m2 - m1 - 24) <= 4, `${m1} → ${m2}`);
  await clickStatus('#multilevel-list');
  check('Promote status', (await pick('[data-list="promote"]')) === 'multilevelList ok (level 1)', await status());
  const xBack = await textX(1);
  check('back at level 1', xBack === x1, `${xBack}`);
  await clickStatus('#multilevel-list');
  check('Level 4 status', (await pick('[data-list="4"]')) === 'multilevelList ok (level 4)', await status());
  const x4 = await textX(4);
  check('level 4 text starts ≈ 72 px further right', x1 !== null && x4 !== null && Math.abs(x4 - x1 - 72) <= 3, `${x1} → ${x4}`);
  await clickStatus('#multilevel-list');
  check('Promote from level 4 → level 3', (await pick('[data-list="promote"]')) === 'multilevelList ok (level 3)', await status());
  const x3 = await textX(3);
  check('level 3 text starts ≈ 48 px further right', x1 !== null && x3 !== null && Math.abs(x3 - x1 - 48) <= 3, `${x1} → ${x3}`);

  // ── 3. Text direction: stored, and honestly reported as not yet laid out
  const sel = async (dir) => {
    const prev = await status();
    await page.selectOption('#text-direction', dir);
    await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, prev);
    return status();
  };
  check('rtl status is exact and honest', (await sel('rtl')) === 'setTextDirection ok (rtl — stored; text is still laid out left-to-right)', await status());
  const xRtl = await textX(3);
  const mRtl = await markerX(3);
  check('the text really did not move', xRtl === x3 && mRtl === (await markerX(3)), `${x3} → ${xRtl}`);
  check('ltr status', (await sel('ltr')) === 'setTextDirection ok (ltr)', await status());

  // ── 4. A paragraph that is not a list refuses to be demoted
  await boot();
  await type('plain');
  await clickStatus('#multilevel-list');
  check('not a list → honest failure', (await pick('[data-list="demote"]')) === 'multilevelList failed — the paragraph is not a list', await status());

  // ── 5. No page errors
  check('no page errors', errors.length === 0, errors.join('; '));

  console.log(`MODULE ${failed === 0 ? 'OK' : `FAILED ${failed} CHECKS`}`);
  await browser.close();
  process.exit(failed > 0 ? 1 : 0);
})().catch((e) => {
  console.log(`FAIL text-ops: probe crashed — ${e.message.split('\n')[0]}`);
  process.exit(2);
});
