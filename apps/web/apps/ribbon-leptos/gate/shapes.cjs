// Gate probe for SHAPES: the shapes family (ops/shapes.rs on the engine's insert-image /
// insert-equation). What the MODEL holds and what the PAINTER draws decide: a pasted data URL
// lands as a `DocxImage` block after the caret paragraph at its native size and the page
// canvas shows its pixels (the renderer's image pass); a typed equation lands as OMML (a math
// marker run the serializer re-emits bare) on its own paragraph, drawn as its linear text; a
// bare Shape click really inserts a 120×80 px rect the rasterizer paints; and the typed text
// box / WordArt land as a bordered / 36-pt bold paragraph in the model. Exit code is the
// gate result; every check asserts.
const { chromium } = require('@playwright/test');
const zlib = require('zlib');
const url = process.argv[2];

// A solid-colour RGB PNG (filter 0 per row, no interlace) — no image dependency in the probe.
function png(w, h, [r, g, b]) {
  const chunk = (type, data) => {
    const len = Buffer.alloc(4);
    len.writeUInt32BE(data.length);
    const td = Buffer.concat([Buffer.from(type, 'ascii'), data]);
    const crc = Buffer.alloc(4);
    crc.writeUInt32BE(zlib.crc32(td) >>> 0);
    return Buffer.concat([len, td, crc]);
  };
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(w, 0);
  ihdr.writeUInt32BE(h, 4);
  ihdr[8] = 8; // bit depth
  ihdr[9] = 2; // colour type: truecolour RGB
  const row = Buffer.alloc(1 + w * 3);
  for (let x = 0; x < w; x++) {
    row[1 + x * 3] = r;
    row[2 + x * 3] = g;
    row[3 + x * 3] = b;
  }
  const raw = Buffer.concat(Array.from({ length: h }, () => row));
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk('IHDR', ihdr),
    chunk('IDAT', zlib.deflateSync(raw)),
    chunk('IEND', Buffer.alloc(0)),
  ]);
}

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
    console.log(`${ok ? 'PASS' : 'FAIL'} shapes: ${name}${detail ? ' — ' + detail : ''}`);
    if (!ok) failed++;
  };

  const status = () => page.textContent('#status');
  const probe = (what) => page.evaluate((w) => window.woProbe(w), what);
  const model = async () => JSON.parse(await probe('model'));
  const shown = () =>
    page.evaluate(() => getComputedStyle(document.querySelector('#ops-shapes')).display !== 'none');
  const mode = () => page.evaluate(() => document.querySelector('#ops-shapes').dataset.mode);
  // Every family control is a plain button on the Insert tab.
  const TAB_INSERT = '[role=tab]#tab-insert';
  const clickStatus = async (sel) => {
    const prev = await status();
    await page.click(TAB_INSERT);
    await page.click(sel);
    await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, prev);
    return status();
  };
  // A re-open repeats the status — wait for the panel, not a status change.
  const openPanel = async (sel) => {
    await page.click(TAB_INSERT);
    await page.click(sel);
    await page.waitForSelector('#ops-shapes.open');
    return status();
  };
  // Type into the panel's input and submit with Enter; the status changes or the probe fails.
  const submit = async (text) => {
    await page.fill('#shapes-value', text);
    const prev = await status();
    await page.press('#shapes-value', 'Enter');
    await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, prev);
    return status();
  };
  // The first page's red pixels (the picture) — count and bounding box, in canvas px.
  const redInk = () =>
    page.evaluate(() => {
      const c = document.querySelector('.page canvas');
      const d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data;
      const box = { n: 0, minX: 1e9, maxX: -1, minY: 1e9, maxY: -1 };
      for (let y = 0; y < c.height; y++) {
        for (let x = 0; x < c.width; x++) {
          const i = (y * c.width + x) * 4;
          // NEAR-PURE red only: the picture is (255,0,0). The WordArt type is C00000 and its
          // anti-aliased blends (up to ~r202 while g stays < 40) must not count — the scan is
          // the picture's own ink, not "anything reddish".
          if (d[i] >= 240 && d[i + 1] < 40 && d[i + 2] < 40) {
            box.n++;
            box.minX = Math.min(box.minX, x);
            box.maxX = Math.max(box.maxX, x);
            box.minY = Math.min(box.minY, y);
            box.maxY = Math.max(box.maxY, y);
          }
        }
      }
      return box;
    });
  // Black ink (text) inside a canvas rectangle.
  const blackIn = (x0, y0, x1, y1) =>
    page.evaluate(
      ([x0, y0, x1, y1]) => {
        const c = document.querySelector('.page canvas');
        const d = c.getContext('2d').getImageData(x0, y0, x1 - x0, y1 - y0).data;
        let n = 0;
        for (let i = 0; i < d.length; i += 4) if (d[i] < 128 && d[i + 1] < 128 && d[i + 2] < 128) n++;
        return n;
      },
      [x0, y0, x1, y1],
    );

  const RED = png(60, 40, [255, 0, 0]);
  const dataUrl = `data:image/png;base64,${RED.toString('base64')}`;
  const noPicture = 'the picture needs its bytes (a data URL or base64 PNG, JPEG, GIF or BMP)';

  // ── 1. The document: one typed line, no red anywhere
  await page.evaluate(() => window.woSetEditMode(true));
  await page.waitForTimeout(300);
  await page.locator('.page').first().click();
  await page.keyboard.type('abc');
  check('typing works', (await status()) === 'insert ok', await status());
  let red = await redInk();
  check('no picture on the page yet', red.n === 0, `red px ${red.n}`);

  // ── 2. The floating objects are ALIVE (the shape rasterizer landed): a bare Shape click
  //       really inserts a 120×80 px accent-blue rect — exact status, the MODEL carries it,
  //       the page paints its fill; Text Box / Text Art are pick-a prompts whose panel takes
  //       the text and lands it in the model.
  let m = await model();
  check(
    'one paragraph in the model, no shapes yet',
    m.blocks.length === 1 && (m.shapes || []).length === 0,
    `blocks ${m.blocks.length}, shapes ${(m.shapes || []).length}`,
  );
  let s = await clickStatus('#insert-shape');
  check('Shape inserts with an exact status', s === 'insertShape ok (inserted a rect on the page)', s);
  check('the shape button opens no panel', !(await shown()));
  m = await model();
  const sh = (m.shapes || [])[0] || {};
  check(
    'the model carries the rect (120×80 px, fill 2E74B5, selected, square wrap)',
    sh.shape_type === 'rect' &&
      sh.width_emu === 120 * 9525 &&
      sh.height_emu === 80 * 9525 &&
      sh.fill === '2E74B5' &&
      sh.selected === true &&
      sh.wrap_mode === 'square',
    JSON.stringify(sh),
  );
  await page.waitForTimeout(300);
  const bluePx = await page.evaluate(() => {
    const c = document.querySelector('.page canvas');
    const d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data;
    let n = 0;
    for (let i = 0; i < d.length; i += 4)
      if (Math.abs(d[i] - 46) < 30 && Math.abs(d[i + 1] - 116) < 30 && Math.abs(d[i + 2] - 181) < 30) n++;
    return n;
  });
  check('the rect is painted (2E74B5 ink on the page)', bluePx >= 2000, `blue px ${bluePx}`);

  s = await openPanel('#insert-text-box');
  check(
    'Text Box opens the panel with its prompt',
    s === "textBox ok (type the text box's text)" && (await mode()) === 'textBox',
    s,
  );
  s = await submit('Hello box');
  check(
    'the text box lands with an exact status',
    s === 'textBox ok (inserted "Hello box" as a framed paragraph after the caret)',
    s,
  );
  check('the panel closed after the insert', !(await shown()));
  m = await model();
  const box = m.blocks[1] || {};
  check(
    'the text box is a bordered paragraph after the caret',
    m.blocks.length === 2 &&
      box.kind === 'paragraph' &&
      box.runs?.[0]?.text === 'Hello box' &&
      !!box.properties?.borders?.top &&
      !!box.properties?.borders?.bottom,
    JSON.stringify(box.properties?.borders || box).slice(0, 200),
  );

  s = await openPanel('#insert-text-art');
  check(
    'Text Art opens the panel with its prompt',
    s === 'textArt ok (type the WordArt text)' && (await mode()) === 'textArt',
    s,
  );
  s = await submit('Big art');
  check(
    'the WordArt lands with an exact status',
    s === 'textArt ok (inserted "Big art" as 36-pt bold type after the caret)',
    s,
  );
  check('the panel closed after the insert', !(await shown()));
  m = await model();
  const art = (m.blocks[1] || {}).runs?.[0] || {};
  check(
    'the WordArt is 36-pt bold red type (it takes block 1 — every insert lands at the caret block+1 — pushing the text box to block 2)',
    m.blocks.length === 3 &&
      art.text === 'Big art' &&
      art.bold === true &&
      art.font_size === 72 &&
      art.color === 'C00000' &&
      (m.blocks[2] || {}).runs?.[0]?.text === 'Hello box',
    JSON.stringify(art),
  );

  // ── 3. The picture button opens the panel in image mode; Escape closes it
  s = await openPanel('#insert-image');
  check(
    'the picture button opens the panel',
    s === 'image ok (paste the picture as a data URL or base64 PNG, JPEG, GIF or BMP)' &&
      (await shown()) &&
      (await mode()) === 'image',
    s,
  );
  await page.keyboard.press('Escape');
  check('Escape closes the panel', !(await shown()));

  // ── 4. What is not a picture is refused, by name, and the panel stays for the fix
  await openPanel('#insert-image');
  s = await submit('   ');
  check('a blank is refused', s === `image failed — ${noPicture}`, s);
  check('the panel stays open after the refusal', await shown());
  s = await submit('data:image/png;base64,@@@@');
  check(
    'a non-base64 payload is refused',
    s === 'image failed — the picture is not base64 data (paste a data URL or base64 bytes)',
    s,
  );
  s = await submit(Buffer.from('not a picture at all').toString('base64'));
  check(
    'bytes that are no picture are refused',
    s === 'image failed — the picture format is not supported (PNG, JPEG, GIF or BMP)',
    s,
  );
  check('the panel still open', await shown());
  m = await model();
  check('the refusals changed nothing', m.blocks.length === 3, `blocks ${m.blocks.length}`);

  // ── 5. The picture: a DocxImage block after the caret paragraph, its pixels on the page
  s = await submit(dataUrl);
  check('the picture lands with an exact status', s === 'image ok (inserted a 60×40 px picture after the caret)', s);
  check('the panel closed', !(await shown()));
  m = await model();
  check('the picture is block 1, after the caret (text box and text art shift to blocks 3 and 2)', m.blocks.length === 4 && m.blocks[1].kind === 'image', `blocks ${m.blocks.length}, kinds ${m.blocks.map((b) => b.kind)}`);
  check(
    'the model carries the native extent (60×40 px at 9525 EMU/px) and the bytes',
    m.blocks[1]?.width_emu === 571500 &&
      m.blocks[1]?.height_emu === 381000 &&
      m.blocks[1]?.wrap_mode === 'inline' &&
      m.blocks[1]?.bytes?.length === RED.length,
    `${m.blocks[1]?.width_emu}×${m.blocks[1]?.height_emu} EMU, ${m.blocks[1]?.bytes?.length} B`,
  );
  await page.waitForFunction(
    () => {
      const c = document.querySelector('.page canvas');
      const d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data;
      let n = 0;
      for (let i = 0; i < d.length; i += 4) if (d[i] > 200 && d[i + 1] < 80 && d[i + 2] < 80) n++;
      return n > 2000;
    },
    null,
    { timeout: 5000 },
  ).catch(() => {});
  red = await redInk();
  check('the picture is painted (image pass)', red.n >= 2000, `red px ${red.n}`);
  check(
    'at the content origin, at its native size',
    Math.abs(red.minX - 96) <= 1 && Math.abs(red.maxX - red.minX - 60) <= 1 && Math.abs(red.maxY - red.minY - 40) <= 1,
    `x ${red.minX}..${red.maxX}, y ${red.minY}..${red.maxY}`,
  );
  check('below the typed line', red.minY > 100, `y ${red.minY}`);
  const imageTop = red.minY;

  // ── 6. The equation button re-opens the panel in equation mode
  s = await openPanel('#insert-equation');
  check(
    'the equation button opens the panel as an equation',
    s === 'equation ok (type the equation in its linear form, e.g. E=mc^2)' && (await mode()) === 'equation',
    s,
  );
  s = await submit('   ');
  check(
    'a blank equation is refused',
    s === 'equation failed — type the equation (its linear form, e.g. E=mc^2)',
    s,
  );
  check('the panel stays open after the refusal', await shown());
  s = await submit('  E=mc^2  ');
  check(
    'the equation lands with an exact status',
    s === 'equation ok (inserted "E=mc^2" as OMML — shown in its linear form)',
    s,
  );
  check('the panel closed', !(await shown()));
  m = await model();
  check('the equation is block 1 (the picture shifts to block 2, text art and text box to 3 and 4)', m.blocks.length === 5 && m.blocks[1].kind === 'paragraph' && m.blocks[2].kind === 'image', `kinds ${m.blocks.map((b) => b.kind)}`);
  const run = m.blocks[1]?.runs?.[0] || {};
  check('the run carries the OMML (verbatim m:oMathPara + linear text)', run.text === 'E=mc^2' && run.math?.linear_text === 'E=mc^2' && run.math?.display === true && run.math?.verbatim === '<m:oMathPara><m:oMath><m:r><m:t xml:space="preserve">E=mc^2</m:t></m:r></m:oMath></m:oMathPara>', JSON.stringify(run.math));
  // The equation's linear text is drawn as a line of its own — above the picture, which
  // moves down by that line.
  await page.waitForTimeout(200);
  red = await redInk();
  check('the picture moved down by the equation line', red.minY >= imageTop + 14, `y ${imageTop} → ${red.minY}`);
  const ink = await blackIn(90, imageTop - 2, 300, red.minY);
  check('the equation text is drawn above the picture', ink > 20, `black px ${ink} in y ${imageTop - 2}..${red.minY}`);
  check('the picture is still there', red.n >= 2000, `red px ${red.n}`);

  // ── 7. A click outside closes the panel; typing works after
  await openPanel('#insert-image');
  check('the panel opens again in image mode', (await mode()) === 'image', await mode());
  await page.locator('.page').first().click();
  check('a click outside closes the panel', !(await shown()));
  const before = await status();
  await page.keyboard.type(' def');
  await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, before);
  check('typing works after the shapes', (await status()) === 'insert ok', await status());

  // ── 8. insert-smart-art: three labelled boxes + one group binding them (P-EFFECT-SHAPES)
  //       The model gains 4 shapes (the boxes carry their "Step N" text and alternate the
  //       accent fills, the group is selected and lists the members' indices); the page
  //       paints the diagram band — the union box the group raster draws (the group paints
  //       last, over its members).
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
  // The diagram lands below the tree's current bottom (the section-2 rect: off_y 300000 +
  // 762000 EMU tall) → top y = 96 + 1062000/9525 ≈ 207.5, the boxes 21 px tall → row 215.
  const artRowY = 215;
  const beforeArt = await inkRow(artRowY);
  s = await clickStatus('#insert-smart-art');
  check(
    'SmartArt inserts with an exact status',
    s === 'insertSmartArt ok (inserted a process diagram as a group of shapes)',
    s,
  );
  m = await model();
  const arts = m.shapes || [];
  const groupIdx = arts.findIndex((sh) => sh.shape_type === 'group' && sh.selected);
  check(
    'the model gained 3 labelled boxes + 1 selected group binding them',
    arts.length === 5 &&
      groupIdx === 4 &&
      JSON.stringify(arts[4].members) === '[1,2,3]' &&
      arts[1].shape_type === 'roundRect' &&
      (arts[1].text?.[0]?.runs?.[0]?.text) === 'Step 1' &&
      (arts[2].text?.[0]?.runs?.[0]?.text) === 'Step 2' &&
      (arts[3].text?.[0]?.runs?.[0]?.text) === 'Step 3',
    JSON.stringify(arts.map((sh) => ({ t: sh.shape_type, sel: sh.selected, members: sh.members, text: sh.text?.[0]?.runs?.[0]?.text }))),
  );
  check(
    'the boxes alternate the accent fills (2E74B5 / 8FAADC)',
    arts[1].fill === '2E74B5' && arts[2].fill === '8FAADC' && arts[3].fill === '2E74B5',
    JSON.stringify(arts.map((sh) => sh.fill)),
  );
  const artRow = await inkRow(artRowY);
  check(
    'the diagram paints (ink across the band it occupies)',
    beforeArt < 5 && artRow > 100,
    `ink px in the diagram row ${artRowY}: ${beforeArt} -> ${artRow}`,
  );

  // ── 9. draw-eraser: the eraser REMOVES the selected shape from the tree and the page.
  //       The select tool picks the section-2 rect; one eraser click later the model has
  //       one shape fewer and the page row that rect owned is white.
  await page.click('[role=tab]#tab-draw');
  await page.waitForSelector('#draw-select');
  await page.click('#draw-select'); // arm (it was off)
  await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, s);
  await page.locator('.page canvas').first().click({ position: { x: 500, y: 60 } }); // clear any selection
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'no shape at that point', null, { timeout: 8000 });
  await page.locator('.page canvas').first().click({ position: { x: 156, y: 167 } }); // the rect (96..216 × 127.5..207.5)
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'shape selected', null, { timeout: 8000 });
  const eraseRowY = 160; // inside the selected rect's band
  const inkBefore = await inkRow(eraseRowY);
  const prev = await status();
  await page.locator('#draw-eraser').click({ timeout: 8000 });
  await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, prev, { timeout: 8000 });
  s = await status();
  check(
    'the eraser answers its honest ok',
    s === 'drawEraser ok (erased the selected shapes)',
    s,
  );
  m = await model();
  const left = m.shapes || [];
  check(
    'the erased shape is gone from the tree (the diagram remains)',
    left.length === 4 && left[0].shape_type === 'roundRect' && left[3].shape_type === 'group' && left.filter((sh) => sh.selected).length === 0,
    `shapes ${left.length}, first ${left[0]?.shape_type}, last ${left[3]?.shape_type}`,
  );
  await page.waitForFunction(
    (y) => {
      const c = document.querySelector('.page canvas');
      const d = c.getContext('2d').getImageData(90, y, c.width - 90, 1).data;
      let n = 0;
      for (let i = 0; i < d.length; i += 4)
        if (d[i + 2] > d[i + 1] && d[i + 2] > 120 && d[i] < 120) n++;
      return n < 10;
    },
    eraseRowY,
    { timeout: 8000 },
  ).catch(() => {});
  const inkAfter = await inkRow(eraseRowY);
  check(
    "the page lost the erased rect's ink (the eraser really erased — the pixel claim)",
    inkBefore >= 40 && inkAfter < 10,
    `ink px in the erased rect's row ${eraseRowY}: ${inkBefore} -> ${inkAfter}`,
  );

  // ── 10. No page errors
  check('no page errors', errors.length === 0, errors.join('; '));

  console.log(`MODULE ${failed === 0 ? 'OK' : `FAILED ${failed} CHECKS`}`);
  await browser.close();
  process.exit(failed > 0 ? 1 : 0);
})().catch((e) => {
  console.log(`FAIL shapes: probe crashed — ${e.message}`);
  process.exit(2);
});
