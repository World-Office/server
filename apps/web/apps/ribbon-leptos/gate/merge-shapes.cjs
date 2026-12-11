// Gate probe for the Layout tab's MERGE SHAPES control (#merge-shapes, command mergeShapes
// → engine op merge-shapes). The setup: two default rects stacked with a white gap between
// them, BOTH selected — the Draw select tool's plain click takes the first shape, a
// Shift-click adds the second (the engine's `draw-select x,y add` toggle: the model shows
// two selected shapes, the editor answers "2 shapes selected"). The merge must REPLACE the
// selection with ONE shape spanning the union box (the first member's identity, empty
// members): the model loses one shape and gains the union extents, and the page loses the
// white gap — the row that crossed the gap is rect ink afterwards. That pixel is the claim:
// a merge that only renamed the model would leave the gap white. The single-shape no-op is
// asserted too (ok, tree unchanged). Exit code is the gate result.
const { chromium } = require('@playwright/test');
const url = process.argv[2];

(async () => {
  const browser = await chromium.launch();
  const page = await browser.newPage({ viewport: { width: 1600, height: 1200 } });
  const errors = [];
  page.on('pageerror', (e) => errors.push(e.message));
  page.on('console', (m) => m.type() === 'error' && errors.push(m.text()));
  await page.goto(url, { waitUntil: 'networkidle' });
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'ready', null, { timeout: 30000 });

  let failed = 0;
  const check = (name, ok, detail = '') => {
    if (!ok) failed++;
    console.log(`${ok ? 'PASS' : 'FAIL'} merge-shapes: ${name}${detail ? ' — ' + detail : ''}`);
  };

  const status = () => page.textContent('#status');
  const model = () => page.evaluate(() => JSON.parse(window.woProbe('model')));
  const clickStatus = async (sel) => {
    const prev = await status();
    await page.click(sel);
    await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, prev, { timeout: 8000 });
    return status();
  };
  // The shapes' ink (fill 2E74B5 + line 1F4E79): blue-family pixels on the page.
  const inkRow = (y) =>
    page.evaluate(
      (yy) => {
        const c = document.querySelector('.page canvas');
        const d = c.getContext('2d').getImageData(90, yy, c.width - 90, 1).data;
        let n = 0;
        for (let i = 0; i < d.length; i += 4)
          if (d[i + 2] > d[i + 1] && d[i + 2] > 120 && d[i] < 120) n++;
        return n;
      },
      y,
    );

  // ── 1. two rects with a white gap (the insert stack: 80 px + a 0.3 cm gap)
  await page.evaluate(() => window.woSetEditMode(true));
  await page.waitForTimeout(300);
  await page.locator('.page').first().click();
  await page.click('[role=tab]#tab-insert');
  await page.waitForSelector('#insert-shape');
  for (let i = 0; i < 2; i++) {
    await page.click('#insert-shape');
    await page.waitForFunction(
      (n) => JSON.parse(window.woProbe('model')).shapes.length === n,
      i + 1,
      { timeout: 8000 },
    );
  }
  const m0 = await model();
  const EMU = 9525;
  const rectOf = (s) => {
    const w = s.width_emu / EMU;
    const h = s.height_emu / EMU;
    const off = (s.float && s.float.offset_y) || 0;
    const y = Math.min(96 + off / EMU, 96 + 930.67 - h);
    return { x: 96, y: Math.max(96, y), w, h };
  };
  const r0 = rectOf(m0.shapes[0]);
  const r1 = rectOf(m0.shapes[1]);
  check(
    'two stacked rects with a gap (no overlap)',
    r1.y > r0.y + r0.h && r1.y - (r0.y + r0.h) > 10,
    `rect0 ${JSON.stringify(r0)} rect1 ${JSON.stringify(r1)}`,
  );
  const gapY = Math.round(r0.y + r0.h + (r1.y - (r0.y + r0.h)) / 2);
  check('the gap row is white (no ink between the rects)', (await inkRow(gapY)) < 5, `ink px in row ${gapY}: ${await inkRow(gapY)}`);

  // ── 2. the multi-select: a plain click takes shape 0, the Shift-click adds shape 1
  await page.click('[role=tab]#tab-draw');
  await page.waitForSelector('#draw-select');
  const st = await clickStatus('#draw-select');
  check('the select tool arms', st === 'select tool on (click a shape to select it)', st);
  await page.locator('.page canvas').first().click({
    position: { x: Math.round(r0.x + r0.w / 2), y: Math.round(r0.y + r0.h / 2) },
  });
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'shape selected', null, { timeout: 8000 });
  await page.keyboard.down('Shift');
  await page.locator('.page canvas').first().click({
    position: { x: Math.round(r1.x + r1.w / 2), y: Math.round(r1.y + r1.h / 2) },
  });
  await page.keyboard.up('Shift');
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === '2 shapes selected', null, { timeout: 8000 });
  const selCount = (mm) => mm.shapes.filter((s) => s.selected).length;
  check('the Shift-click joined it (two shapes selected — the model)', selCount(await model()) === 2, `selected ${selCount(await model())}`);

  // ── 3. THE VERB: merge-shapes replaces the selection with one union-box shape
  await page.click('[role=tab]#tab-layout');
  await page.waitForSelector('#merge-shapes');
  const stMerge = await clickStatus('#merge-shapes');
  check(
    'merge-shapes answers its honest ok',
    stMerge === 'mergeShapes ok (merged the selected shapes into one shape)',
    stMerge,
  );
  const m1 = await model();
  const merged = (m1.shapes || [])[0] || {};
  check(
    'the model lost one shape (two became one)',
    (m1.shapes || []).length === 1,
    `shapes ${(m1.shapes || []).length}`,
  );
  check(
    "the merged shape keeps the first member's identity (rect, accent fill, no members) and is selected",
    merged.shape_type === 'rect' && merged.fill === '2E74B5' && !merged.members?.length && merged.selected === true,
    JSON.stringify(merged),
  );
  const unionW = Math.round(Math.max(r0.x + r0.w, r1.x + r1.w) - Math.min(r0.x, r1.x));
  const unionH = Math.round(Math.max(r0.y + r0.h, r1.y + r1.h) - Math.min(r0.y, r1.y));
  check(
    'the merged box spans the union (the extents grew by the gap)',
    Math.abs(merged.width_emu / EMU - unionW) < 2 && Math.abs(merged.height_emu / EMU - unionH) < 2,
    `merged ${(merged.width_emu / EMU).toFixed(1)}×${(merged.height_emu / EMU).toFixed(1)} px, union ${unionW}×${unionH} px`,
  );
  await page.waitForFunction(
    (y) => {
      const c = document.querySelector('.page canvas');
      const d = c.getContext('2d').getImageData(90, y, c.width - 90, 1).data;
      let n = 0;
      for (let i = 0; i < d.length; i += 4)
        if (d[i + 2] > d[i + 1] && d[i + 2] > 120 && d[i] < 120) n++;
      return n > 100;
    },
    gapY,
    { timeout: 8000 },
  ).catch(() => {});
  const gapInk = await inkRow(gapY);
  check(
    'the gap is GONE from the page (the union box paints across it — the pixel claim)',
    gapInk > 100,
    `ink px in the former gap row ${gapY}: ${gapInk}`,
  );

  // ── 4. the boundary: one selected shape is nobody's merge — honest ok, tree unchanged
  await page.click('[role=tab]#tab-draw');
  await page.waitForSelector('#draw-select');
  await page.locator('.page canvas').first().click({ position: { x: 500, y: 60 } }); // a miss
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'no shape at that point', null, { timeout: 8000 });
  await page.locator('.page canvas').first().click({
    position: { x: Math.round(r0.x + r0.w / 2), y: Math.round(r0.y + r0.h / 2) },
  });
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'shape selected', null, { timeout: 8000 });
  await page.click('[role=tab]#tab-layout');
  await page.waitForSelector('#merge-shapes');
  const before = JSON.stringify(await model());
  const stNoop = await clickStatus('#merge-shapes');
  const after = JSON.stringify(await model());
  check(
    'merge-shapes with one selected shape answers ok without changing the tree',
    stNoop.startsWith('mergeShapes ok') && after === before,
    `${stNoop}; tree unchanged ${before === after}`,
  );

  check('no page errors', errors.length === 0, errors.join('; '));
  console.log(`MODULE ${failed === 0 ? 'OK' : `FAILED ${failed} CHECKS`}`);
  await browser.close();
  process.exit(failed > 0 ? 1 : 0);
})().catch((e) => {
  console.log(`FAIL merge-shapes: probe crashed — ${e.message.split('\n')[0]}`);
  console.log((e.stack || '').split('\n').slice(1, 3).join('\n'));
  process.exit(2);
});
