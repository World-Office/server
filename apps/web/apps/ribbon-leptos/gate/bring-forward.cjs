// Gate probe for the Layout tab's BRING FORWARD control (#bring-forward, command bringForward
// → engine op bring-forward). The z-order is a PIXEL claim: the shape tree paints in tree
// order ("a later entry draws in front of an earlier one"), so the probe stacks enough
// default rects to fill past the content box — the layout clamps their y, two of them land
// on the SAME rect — selects the front one with the Draw tab's select tool and reads the
// selection ring's ink (2F6FED, only the raster of the FRONT shape can show it): in front
// the ring paints over the identical rect behind it, sent backward the identical rect paints
// over the ring. bring-forward must swap that paint order back — pixels AND the model's tree
// order (the selected shape's index) move together. Exit code is the gate result.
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
    console.log(`${ok ? 'PASS' : 'FAIL'} bring-forward: ${name}${detail ? ' — ' + detail : ''}`);
  };

  const status = () => page.textContent('#status');
  const model = () => page.evaluate(() => JSON.parse(window.woProbe('model')));
  const clickStatus = async (sel) => {
    const prev = await status();
    await page.click(sel);
    await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, prev, { timeout: 8000 });
    return status();
  };
  // The selection ring's ink (2F6FED): the selected shape's raster carries it, and it is
  // only visible while that shape paints IN FRONT of whatever shares its rect.
  const ringPx = () =>
    page.evaluate(() => {
      const c = document.querySelector('.page canvas');
      const d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data;
      let n = 0;
      for (let i = 0; i < d.length; i += 4)
        if (Math.abs(d[i] - 47) < 25 && Math.abs(d[i + 1] - 111) < 25 && Math.abs(d[i + 2] - 237) < 25) n++;
      return n;
    });

  // ── 1. the setup: a stack of rects deep enough that the layout CLAMPS the last two onto
  //       the same rect (insert stacks each new shape 80 px + a 0.3 cm gap below the tree's
  //       bottom; past the content box every further rect lands on the same clamped rect).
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
  let m = await model();
  check(`${N} rects in the tree`, (m.shapes || []).length === N, `shapes ${(m.shapes || []).length}`);
  // The layout's placement rule (layout::shape_rect): content origin (96,96), A4 content
  // box 601.33×930.67 px, y clamped into the content box. The probe mirrors it to find the
  // click point and to prove the overlap is real — the pixel assertions below are the truth,
  // this is the pointer.
  const EMU = 9525;
  const rectOf = (s) => {
    const w = s.width_emu / EMU;
    const h = s.height_emu / EMU;
    const off = (s.float && s.float.offset_y) || 0;
    const y = Math.min(96 + off / EMU, 96 + 930.67 - h);
    return { x: 96, y: Math.max(96, y), w, h };
  };
  const rTop = rectOf(m.shapes[N - 1]);
  const rPrev = rectOf(m.shapes[N - 2]);
  check(
    'the last two rects coincide (clamped onto each other — the overlap the z-order needs)',
    Math.abs(rTop.x - rPrev.x) < 0.5 && Math.abs(rTop.y - rPrev.y) < 0.5 && Math.abs(rTop.w - rPrev.w) < 0.5 && Math.abs(rTop.h - rPrev.h) < 0.5,
    `top ${JSON.stringify(rTop)} prev ${JSON.stringify(rPrev)}`,
  );

  // ── 2. select the FRONT shape of the overlap (the Draw select tool hit-tests topmost)
  await page.click('[role=tab]#tab-draw');
  await page.waitForSelector('#draw-select');
  const st = await clickStatus('#draw-select');
  check('the select tool arms', st === 'select tool on (click a shape to select it)', st);
  await page.locator('.page canvas').first().click({
    position: { x: Math.round(rTop.x + rTop.w / 2), y: Math.round(rTop.y + rTop.h / 2) },
  });
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'shape selected', null, { timeout: 8000 });
  const selAt = (mm) => mm.shapes.map((s, i) => (s.selected ? i : -1)).filter((i) => i >= 0);
  m = await model();
  check('the hit selected the FRONT shape of the stack', JSON.stringify(selAt(m)) === JSON.stringify([N - 1]), `selected at ${JSON.stringify(selAt(m))}`);
  const frontPx = await ringPx();
  check(
    'the ring paints (the selected shape is in FRONT of its twin)',
    frontPx >= 300,
    `ring px ${frontPx}`,
  );

  // ── 3. the setup verb, one step back: the identical twin paints OVER the ring
  await page.click('[role=tab]#tab-layout');
  await page.waitForSelector('#send-backward');
  const stBack = await clickStatus('#send-backward');
  check(
    'send-backward answers its honest ok',
    stBack === 'sendBackward ok (moved the selected shape backward in the z-order)',
    stBack,
  );
  m = await model();
  check(
    'the tree order moved with it (the selected shape is no longer the last entry)',
    JSON.stringify(selAt(m)) === JSON.stringify([N - 2]),
    `selected at ${JSON.stringify(selAt(m))}`,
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
    'the ring is COVERED (the selected shape now paints BEHIND its twin — the pixel the z-order moves)',
    ringBack < Math.max(frontPx / 10, 5),
    `ring px ${ringBack} (was ${frontPx})`,
  );

  // ── 4. THE VERB: bring-forward brings the selected shape back in front of its twin
  const stFwd = await clickStatus('#bring-forward');
  check(
    'bring-forward answers its honest ok',
    stFwd === 'bringForward ok (moved the selected shape forward in the z-order)',
    stFwd,
  );
  m = await model();
  check(
    'the tree order follows (the selected shape is the last entry again)',
    JSON.stringify(selAt(m)) === JSON.stringify([N - 1]),
    `selected at ${JSON.stringify(selAt(m))}`,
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
  check(
    'the ring is back ON TOP (bring-forward swapped the paint order — the pixel claim)',
    ringFwd >= 300,
    `ring px ${ringFwd} (covered: ${ringBack}, front: ${frontPx})`,
  );

  // ── 5. nothing selected: the select tool's miss clears the selection and the verb keeps
  //       its honest no-op Ok — the tree does not move. (The tool is still armed from
  //       section 2 — the miss click runs first, THEN the tool disarms.)
  await page.locator('.page canvas').first().click({ position: { x: 500, y: 60 } }); // a miss
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'no shape at that point', null, { timeout: 8000 });
  await page.click('[role=tab]#tab-draw');
  await page.waitForSelector('#draw-select');
  await clickStatus('#draw-select'); // disarm
  await page.click('[role=tab]#tab-layout');
  await page.waitForSelector('#bring-forward');
  m = await model();
  check('the miss cleared the selection', selAt(m).length === 0, `selected at ${JSON.stringify(selAt(m))}`);
  const before = JSON.stringify(m.shapes.map((s) => s.selected));
  const stNoop = await clickStatus('#bring-forward');
  const after = JSON.stringify((await model()).shapes.map((s) => s.selected));
  check(
    'bring-forward with nothing selected answers ok without moving the tree',
    stNoop.startsWith('bringForward ok') && after === before,
    `${stNoop}; tree before ${before} after ${after}`,
  );

  check('no page errors', errors.length === 0, errors.join('; '));
  console.log(`MODULE ${failed === 0 ? 'OK' : `FAILED ${failed} CHECKS`}`);
  await browser.close();
  process.exit(failed > 0 ? 1 : 0);
})().catch((e) => {
  console.log(`FAIL bring-forward: probe crashed — ${e.message.split('\n')[0]}`);
  console.log((e.stack || '').split('\n').slice(1, 3).join('\n'));
  process.exit(2);
});
