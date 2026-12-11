// Gate probe for the Layout tab's WRAPPING control (#wrapping, command wrapping → engine op
// set-wrap). The pixel claim the line breaker can prove: a FLOATING image (the panel takes
// "float left <data-url>" — insert-image's float syntax) with `square` wrap pushes the
// following paragraph's lines beside it (line.x jumps past the image's right edge, and the
// page strip under the image carries no text ink), and the Wrapping control must be able to
// change that: a bare click opens the panel (a bare click has no mode to apply), the typed
// mode dispatches set-wrap — `none` releases the lines (they run full width, text ink back
// in the strip), `square` re-wraps them, a bogus mode is refused by name. No shape is ever
// selected, so the no-selection arm targets every floating image — exactly the arm the
// engine documents. Exit code is the gate result.
const { chromium } = require('@playwright/test');
const zlib = require('zlib');
const url = process.argv[2];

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
  ihdr[8] = 8;
  ihdr[9] = 2;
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
  const page = await browser.newPage({ viewport: { width: 1600, height: 1200 } });
  const errors = [];
  page.on('pageerror', (e) => errors.push(e.message));
  page.on('console', (m) => m.type() === 'error' && errors.push(m.text()));
  await page.goto(url, { waitUntil: 'networkidle' });
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'ready', null, { timeout: 30000 });

  let failed = 0;
  const check = (name, ok, detail = '') => {
    if (!ok) failed++;
    console.log(`${ok ? 'PASS' : 'FAIL'} wrapping: ${name}${detail ? ' — ' + detail : ''}`);
  };

  const status = () => page.textContent('#status');
  const model = () => page.evaluate(() => JSON.parse(window.woProbe('model')));
  const layout = () => page.evaluate(() => JSON.parse(window.woProbe('layout')));
  const shown = () =>
    page.evaluate(() => getComputedStyle(document.querySelector('#ops-shapes')).display !== 'none');
  const mode = () => page.evaluate(() => document.querySelector('#ops-shapes').dataset.mode);
  // Type into the panel's input and submit with Enter; the status changes or the probe fails.
  const submit = async (text) => {
    await page.fill('#shapes-value', text);
    const prev = await status();
    await page.press('#shapes-value', 'Enter');
    await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, prev, { timeout: 8000 });
    return status();
  };
  // Text ink (dark glyphs) inside a canvas strip.
  const blackIn = (x0, y0, x1, y1) =>
    page.evaluate(
      ([a, b, c2, d]) => {
        const c = document.querySelector('.page canvas');
        const d2 = c.getContext('2d').getImageData(a, b, c2 - a, d - b).data;
        let n = 0;
        for (let i = 0; i < d2.length; i += 4)
          if (d2[i] < 128 && d2[i + 1] < 128 && d2[i + 2] < 128) n++;
        return n;
      },
      [x0, y0, x1, y1],
    );
  const redInk = () =>
    page.evaluate(() => {
      const c = document.querySelector('.page canvas');
      const d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data;
      let n = 0;
      for (let i = 0; i < d.length; i += 4)
        if (d[i] >= 240 && d[i + 1] < 40 && d[i + 2] < 40) n++;
      return n;
    });
  // The last laid-out paragraph's line x values (the paragraph typed AFTER the float).
  const lastParaXs = async () => {
    const pg = (await layout())[0];
    const p = pg.paragraphs[pg.paragraphs.length - 1];
    return p.lines.map((l) => ({ x: l.x, y: l.y }));
  };

  // ── 1. the document: a short paragraph, a second long one, then the float between them
  await page.evaluate(() => window.woSetEditMode(true));
  await page.waitForTimeout(300);
  await page.locator('.page').first().click();
  await page.keyboard.type('the float goes after this line');
  await page.keyboard.press('Enter');
  await page.keyboard.type('wrapping prose '.repeat(28));
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'insert ok', null, { timeout: 8000 });
  // The caret back to the FIRST paragraph so the image lands between the two.
  await page.locator('.page').first().click({ position: { x: 120, y: 100 } });
  await page.click('[role=tab]#tab-insert');
  await page.waitForSelector('#insert-image');
  await page.click('#insert-image');
  await page.waitForSelector('#ops-shapes.open');
  const RED = png(60, 40, [255, 0, 0]);
  const dataUrl = `data:image/png;base64,${RED.toString('base64')}`;
  const st = await submit(`float left ${dataUrl}`);
  check(
    'the floating image lands with an exact status',
    st === 'image ok (inserted a 60×40 px picture after the caret)',
    st,
  );
  const m0 = await model();
  const imgAt = (mm) => mm.blocks.findIndex((b) => b.kind === 'image' && b.float);
  const at = imgAt(m0);
  check(
    'the model carries a FLOATING image (float left) with square wrap',
    at === 1 && m0.blocks[at].float?.align === 'left' && m0.blocks[at].wrap_mode === 'square',
    `block ${at}: ${JSON.stringify({ float: m0.blocks[at]?.float, wrap: m0.blocks[at]?.wrap_mode })}`,
  );
  const reds = await redInk();
  check('the float paints (red ink on the page)', reds >= 2000, `red px ${reds}`);

  // ── 2. square wrap: the following paragraph's lines bend beside the image
  const xs0 = await lastParaXs();
  const beside = xs0.filter((l) => l.x > 150);
  const full = xs0.filter((l) => l.x < 120);
  check(
    'square wrap: some of its lines start past the image (x > 150) and some run full width (x < 120)',
    beside.length >= 1 && full.length >= 1,
    `lines ${JSON.stringify(xs0.map((l) => Math.round(l.x)))}`,
  );
  const bandY = Math.round(beside[0].y);
  const stripSquare = await blackIn(100, bandY - 2, 152, bandY + 14);
  check(
    'the strip under the image carries no text ink while square (the lines bent away)',
    stripSquare < 5,
    `black px in x 100..152 at y ${bandY}: ${stripSquare}`,
  );

  // ── 3. THE VERB: a bare Wrapping click opens the panel (a bare click has no mode yet)
  await page.click('[role=tab]#tab-layout');
  await page.waitForSelector('#wrapping');
  const prev = await status();
  await page.click('#wrapping');
  await page.waitForSelector('#ops-shapes.open');
  const stOpen = await status();
  check(
    'the bare click opens the panel with its pick-a prompt',
    stOpen.startsWith('wrapping ok (type the wrap mode:') && (await mode()) === 'wrapping',
    `${stOpen} mode=${await mode()}`,
  );
  check('the status changed from the op answer to the prompt', stOpen !== prev, prev);

  // ── 4. the typed `none` releases the lines (the no-selection arm targets floating images)
  const stNone = await submit('none');
  check(
    'the typed mode answers its honest ok',
    stNone === 'wrapping ok (text none-wraps the selected shape or floating image)',
    stNone,
  );
  check('the panel closed after the apply', !(await shown()));
  const m1 = await model();
  check('the model carries wrap none on the floating image', m1.blocks[at].wrap_mode === 'none', m1.blocks[at].wrap_mode);
  await page.waitForFunction(
    () => {
      const pg = JSON.parse(window.woProbe('layout'))[0];
      const p = pg.paragraphs[pg.paragraphs.length - 1];
      return p.lines.every((l) => l.x < 120);
    },
    null,
    { timeout: 8000 },
  ).catch(() => {});
  const xs1 = await lastParaXs();
  check(
    'none wrap: every line runs full width again (the breaker released them)',
    xs1.every((l) => l.x < 120),
    `lines ${JSON.stringify(xs1.map((l) => Math.round(l.x)))}`,
  );
  const stripNone = await blackIn(100, bandY - 2, 152, bandY + 14);
  check(
    'text ink is back in the strip under the image (the pixel the wrap mode moves)',
    stripNone > 20,
    `black px in x 100..152 at y ${bandY}: ${stripNone} (was ${stripSquare})`,
  );

  // ── 5. `square` re-wraps: the control can go back
  await page.click('#wrapping');
  await page.waitForSelector('#ops-shapes.open');
  const stSquare = await submit('square');
  check(
    'square applies again',
    stSquare === 'wrapping ok (text square-wraps the selected shape or floating image)',
    stSquare,
  );
  await page.waitForFunction(
    () => {
      const pg = JSON.parse(window.woProbe('layout'))[0];
      const p = pg.paragraphs[pg.paragraphs.length - 1];
      return p.lines.some((l) => l.x > 150);
    },
    null,
    { timeout: 8000 },
  ).catch(() => {});
  const xs2 = await lastParaXs();
  check(
    'square wrap restored: lines bend beside the image again',
    xs2.some((l) => l.x > 150) && xs2.some((l) => l.x < 120),
    `lines ${JSON.stringify(xs2.map((l) => Math.round(l.x)))}`,
  );
  const stripBack = await blackIn(100, bandY - 2, 152, bandY + 14);
  check('the strip is text-free again (the pixel went back)', stripBack < 5, `black px ${stripBack}`);

  // ── 6. a bogus mode is refused by name and the panel stays for the fix
  await page.click('#wrapping');
  await page.waitForSelector('#ops-shapes.open');
  const stBad = await submit('bogus');
  check(
    'a bogus mode is refused honestly',
    stBad === 'wrapping failed — wrap a shape with a mode the line breaker honours: inline, square, tight, through, top-and-bottom or none; not `bogus`',
    stBad,
  );
  check('the panel stays open after the refusal', await shown());
  await page.keyboard.press('Escape');
  check('Escape closes the panel', !(await shown()));
  const mEnd = await model();
  check('the refusals changed nothing (still square)', mEnd.blocks[at].wrap_mode === 'square', mEnd.blocks[at].wrap_mode);

  check('no page errors', errors.length === 0, errors.join('; '));
  console.log(`MODULE ${failed === 0 ? 'OK' : `FAILED ${failed} CHECKS`}`);
  await browser.close();
  process.exit(failed > 0 ? 1 : 0);
})().catch((e) => {
  console.log(`FAIL wrapping: probe crashed — ${e.message.split('\n')[0]}`);
  console.log((e.stack || '').split('\n').slice(1, 3).join('\n'));
  process.exit(2);
});
