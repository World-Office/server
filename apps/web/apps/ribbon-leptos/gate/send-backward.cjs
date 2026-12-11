// Gate probe for the Layout tab's SEND BACKWARD control (#send-backward, command
// sendBackward → engine op send-backward). The z-order is a PIXEL claim, same mechanic as
// the bring-forward probe, with this verb as the subject: a stack of rects deep enough that
// the layout clamps the last two onto the SAME rect, the front one selected with the Draw
// select tool — its selection ring (2F6FED) only paints while it is in front. send-backward
// must swap the paint order: the ring disappears (the identical twin paints over it) and the
// model's tree order moves the selected shape back one entry. The already-at-the-back shape
// is the honest boundary: a further send-backward answers ok and moves nothing. Exit code is
// the gate result.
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
    console.log(`${ok ? 'PASS' : 'FAIL'} send-backward: ${name}${detail ? ' — ' + detail : ''}`);
  };

  const status = () => page.textContent('#status');
  const model = () => page.evaluate(() => JSON.parse(window.woProbe('model')));
  const clickStatus = async (sel) => {
    const prev = await status();
    await page.click(sel);
    await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, prev, { timeout: 8000 });
    return status();
  };
  const ringPx = () =>
    page.evaluate(() => {
      const c = document.querySelector('.page canvas');
      const d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data;
      let n = 0;
      for (let i = 0; i < d.length; i += 4)
        if (Math.abs(d[i] - 47) < 25 && Math.abs(d[i + 1] - 111) < 25 && Math.abs(d[i + 2] - 237) < 25) n++;
      return n;
    });

  // ── 1. the stack (see bring-forward.cjs: the last two rects clamp onto each other)
  await page.evaluate(() => window.woSetEditMode(true));
  await page.waitForTimeout(300);
  await page.locator('.page').first().click();
  await page.click('[role=tab]#tab-insert');
  await page.waitForSelector('#insert-shape');
  const N = 12;
  for (let i = 0; i < N; i++) {
    await page.click('#insert-shape');
    await page.waitForFunction(
      (n) => JSON.parse(window.woProbe('model')).shapes.length === n,
      i + 1,
      { timeout: 8000 },
    );
  }
  const m0 = await model();
  check(`${N} rects in the tree`, (m0.shapes || []).length === N, `shapes ${(m0.shapes || []).length}`);
  const EMU = 9525;
  const rectOf = (s) => {
    const w = s.width_emu / EMU;
    const h = s.height_emu / EMU;
    const off = (s.float && s.float.offset_y) || 0;
    const y = Math.min(96 + off / EMU, 96 + 930.67 - h);
    return { x: 96, y: Math.max(96, y), w, h };
  };
  const rTop = rectOf(m0.shapes[N - 1]);
  const rPrev = rectOf(m0.shapes[N - 2]);
  check(
    'the last two rects coincide (the overlap the z-order needs)',
    Math.abs(rTop.y - rPrev.y) < 0.5 && Math.abs(rTop.x - rPrev.x) < 0.5,
    `top ${JSON.stringify(rTop)} prev ${JSON.stringify(rPrev)}`,
  );

  // ── 2. the FRONT shape of the overlap is selected (the tool hit-tests topmost)
  await page.click('[role=tab]#tab-draw');
  await page.waitForSelector('#draw-select');
  const st = await clickStatus('#draw-select');
  check('the select tool arms', st === 'select tool on (click a shape to select it)', st);
  await page.locator('.page canvas').first().click({
    position: { x: Math.round(rTop.x + rTop.w / 2), y: Math.round(rTop.y + rTop.h / 2) },
  });
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'shape selected', null, { timeout: 8000 });
  const selAt = (mm) => mm.shapes.map((s, i) => (s.selected ? i : -1)).filter((i) => i >= 0);
  check('the hit selected the FRONT shape', JSON.stringify(selAt(await model())) === JSON.stringify([N - 1]), `selected at ${JSON.stringify(selAt(await model()))}`);
  const frontPx = await ringPx();
  check('the ring paints over the twin (the selected shape is in front)', frontPx >= 300, `ring px ${frontPx}`);

  // ── 3. THE VERB: send-backward puts the selected shape BEHIND its identical twin
  await page.click('[role=tab]#tab-layout');
  await page.waitForSelector('#send-backward');
  const stBack = await clickStatus('#send-backward');
  check(
    'send-backward answers its honest ok',
    stBack === 'sendBackward ok (moved the selected shape backward in the z-order)',
    stBack,
  );
  const mBack = await model();
  check(
    'the tree order follows (the selected shape moved one entry back)',
    JSON.stringify(selAt(mBack)) === JSON.stringify([N - 2]),
    `selected at ${JSON.stringify(selAt(mBack))}`,
  );
  await page.waitForFunction(
    (front) => {
      const c = document.querySelector('.page canvas');
      const d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data;
      let n = 0;
      for (let i = 0; i < d.length; i += 4)
        if (Math.abs(d[i] - 47) < 25 && Math.abs(d[i + 1] - 111) < 25 && Math.abs(d[i + 2] - 237) < 25) n++;
      return n < front / 10;
    },
    Math.max(frontPx, 1),
    { timeout: 8000 },
  ).catch(() => {});
  const ringBack = await ringPx();
  check(
    'the ring is COVERED (the identical twin now paints over it — the pixel claim)',
    ringBack < Math.max(frontPx / 10, 5),
    `ring px ${ringBack} (was ${frontPx})`,
  );

  // ── 4. the mirror return trip: bring-forward swaps the paint order back
  const stFwd = await clickStatus('#bring-forward');
  check(
    'bring-forward (the mirror verb) answers ok',
    stFwd === 'bringForward ok (moved the selected shape forward in the z-order)',
    stFwd,
  );
  await page.waitForFunction(
    () => {
      const c = document.querySelector('.page canvas');
      const d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data;
      let n = 0;
      for (let i = 0; i < d.length; i += 4)
        if (Math.abs(d[i] - 47) < 25 && Math.abs(d[i + 1] - 111) < 25 && Math.abs(d[i + 2] - 237) < 25) n++;
      return n >= 300;
    },
    null,
    { timeout: 8000 },
  ).catch(() => {});
  const ringFwd = await ringPx();
  check('the ring is back on top (the paint order swapped back)', ringFwd >= 300, `ring px ${ringFwd}`);

  // ── 5. the boundary: the BACKMOST shape of the tree is honest — a further send-backward
  //       answers ok and moves nothing (its ring, unshared, stays fully visible).
  await page.click('[role=tab]#tab-draw');
  await page.waitForSelector('#draw-select');
  await page.locator('.page canvas').first().click({ position: { x: 500, y: 60 } }); // a miss
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'no shape at that point', null, { timeout: 8000 });
  const rFirst = rectOf((await model()).shapes[0]);
  await page.locator('.page canvas').first().click({
    position: { x: Math.round(rFirst.x + rFirst.w / 2), y: Math.round(rFirst.y + rFirst.h / 2) },
  });
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'shape selected', null, { timeout: 8000 });
  check('the first shape of the tree is selected', JSON.stringify(selAt(await model())) === JSON.stringify([0]), `selected at ${JSON.stringify(selAt(await model()))}`);
  const ringFirst = await ringPx();
  check('its ring paints (nothing shares its rect)', ringFirst >= 300, `ring px ${ringFirst}`);
  await page.click('[role=tab]#tab-layout');
  await page.waitForSelector('#send-backward');
  const stEdge = await clickStatus('#send-backward');
  const mEdge = await model();
  check(
    'send-backward on the already-backmost shape answers ok without moving the tree',
    stEdge.startsWith('sendBackward ok') && JSON.stringify(selAt(mEdge)) === JSON.stringify([0]),
    `${stEdge}; selected at ${JSON.stringify(selAt(mEdge))}`,
  );
  const ringEdge = await ringPx();
  check('the ring stayed (nothing paints over it — the z never moved)', ringEdge >= 300, `ring px ${ringEdge}`);

  check('no page errors', errors.length === 0, errors.join('; '));
  console.log(`MODULE ${failed === 0 ? 'OK' : `FAILED ${failed} CHECKS`}`);
  await browser.close();
  process.exit(failed > 0 ? 1 : 0);
})().catch((e) => {
  console.log(`FAIL send-backward: probe crashed — ${e.message.split('\n')[0]}`);
  console.log((e.stack || '').split('\n').slice(1, 3).join('\n'));
  process.exit(2);
});
