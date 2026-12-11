// Gate probe for #outdent (Home > Paragraph, the engine's `outdent` structure op). The engine's
// indent model is the LIST LEVEL (ilvl), so the probe drives the real chain: the plain paragraph
// first (the measured honest no-op — no level to remove), then as a bullet paragraph (#bullet-list)
// indented (#indent → ilvl 1) and outdented — the model's ilvl steps 1 → 0 (woProbe('model')), and
// the LAYOUT follows: the marker glyph flips ◦ → •, the marker's x steps back and the text line
// moves left (all read through woProbe('layout')). Exit code is the gate result.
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
    console.log(`${ok ? 'PASS' : 'FAIL'} outdent: ${name}${detail ? ' — ' + detail : ''}`);
  };

  const status = () => page.textContent('#status');
  const level = () =>
    page.evaluate(() => {
      const p = JSON.parse(window.woProbe('model')).blocks[0].properties ?? {};
      return { ilvl: p.ilvl ?? null, num: p.num_id ?? null };
    });
  const laidOut = () =>
    page.evaluate(() => {
      const p = JSON.parse(window.woProbe('layout'))[0].paragraphs[0];
      return { marker: p.listMarker ?? null, mx: Math.round(p.markerX), lx: Math.round(p.lines[0].x) };
    });
  const clickStatus = async (sel) => {
    const prev = await status();
    await page.click(sel);
    await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, prev, { timeout: 8000 });
    return status();
  };

  // ── 1. the plain-paragraph edge: the measured honest no-op ────────────────────────────────
  await page.click('[role=tab]#tab-home');
  await page.locator('.page canvas').first().click({ position: { x: 120, y: 120 } });
  await page.keyboard.type('item one');
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'insert ok', null, { timeout: 8000 });
  check('typed the line', (await status()) === 'insert ok', await status());
  const lvPlain = await level();
  const oPlain = await laidOut();
  check('the fresh paragraph carries no list at all', lvPlain.ilvl === null && lvPlain.num === null, JSON.stringify(lvPlain));
  const sp = await clickStatus('#outdent');
  check('outdent on plain text answers "outdent ok"', sp === 'outdent ok', sp);
  const lvAfter = await level();
  const oAfter = await laidOut();
  check(
    'the level saturates at 0 (the measured contract: outdent writes the level it stepped to)',
    lvAfter.ilvl === 0 && lvAfter.num === null,
    JSON.stringify(lvAfter),
  );
  check(
    'no list appears and nothing moves in the layout (measured no-op)',
    oAfter.marker === oPlain.marker && oAfter.lx === oPlain.lx && oAfter.mx === oPlain.mx,
    `${JSON.stringify(oPlain)} → ${JSON.stringify(oAfter)}`,
  );

  // ── 2. the same paragraph as a level-0 bullet ─────────────────────────────────────────────
  const sb = await clickStatus('#bullet-list');
  check('the bullet list answers "bulletList ok"', sb === 'bulletList ok', sb);
  const l0 = await level();
  const o0 = await laidOut();
  check('the paragraph is a level-0 bullet (num 1)', l0.ilvl === 0 && l0.num === 1, JSON.stringify(l0));
  check('the layout paints the level-0 marker', o0.marker === '•', JSON.stringify(o0));

  // ── 3. indent steps the level up (the outdent's counterpart, the setup it undoes) ─────────
  const si = await clickStatus('#indent');
  check('indent answers "indent ok"', si === 'indent ok', si);
  const l1 = await level();
  const o1 = await laidOut();
  check('indent steps ilvl to 1', l1.ilvl === 1, JSON.stringify(l1));
  check('the layout paints the level-1 marker (◦) further right', o1.marker === '◦' && o1.mx > o0.mx, JSON.stringify(o1));

  // ── 4. the outdent steps the level back down ──────────────────────────────────────────────
  const so = await clickStatus('#outdent');
  check('the control answers "outdent ok"', so === 'outdent ok', so);
  const l2 = await level();
  const o2 = await laidOut();
  check('outdent steps ilvl back to 0', l2.ilvl === 0, JSON.stringify(l2));
  check('the marker flips back to •', o2.marker === '•', JSON.stringify(o2));
  check('the marker steps back to its level-0 x', o2.mx === o0.mx, `markerX ${o1.mx} → ${o2.mx} (level-0 ${o0.mx})`);
  check('the text line moves back with it', o2.lx === o0.lx, `line.x ${o1.lx} → ${o2.lx} (level-0 ${o0.lx})`);
  console.log(
    'NOTE outdent: the engine models indent depth as the LIST LEVEL (ilvl) — `indent` on a ' +
      'plain paragraph turns it into a bullet at level 1, and outdent removes one level ' +
      '(saturating at 0). The step-down chain is proven above; the plain-text no-op is the ' +
      'level model\'s honest edge, asserted in step 1.',
  );

  check('no page errors', errors.length === 0, errors.slice(0, 3).join(' | '));
  await browser.close();
  process.exit(failed === 0 ? 0 : 1);
})().catch((e) => {
  console.log(`FAIL outdent: probe crashed — ${e.message}`);
  process.exit(1);
});
