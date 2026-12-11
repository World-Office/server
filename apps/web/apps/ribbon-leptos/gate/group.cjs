// Gate probe for L1-04: RibbonGroup + control kinds
// Tests: two-row group structure, button/select/color-picker rendering, toggle behavior
const { chromium } = require('@playwright/test');
const url = process.argv[2];

(async () => {
  const browser = await chromium.launch();
  const page = await browser.newPage({ viewport: { width: 1600, height: 1000 } });
  const errors = [];
  page.on('pageerror', (e) => errors.push(e.message));
  page.on('console', (m) => m.type() === 'error' && errors.push(m.text()));
  await page.goto(url, { waitUntil: 'networkidle' });

  const count = (sel) => page.locator(sel).count();
  const text = (sel) => page.locator(sel).textContent();
  const get_attr = (sel, attr) => page.locator(sel).getAttribute(attr);
  const bounding_box = (sel) => page.locator(sel).boundingBox();

  const check = async (name, ok, detail) => {
    console.log(`${ok ? 'PASS' : 'FAIL'} ${name}${detail ? ' — ' + detail : ''}`);
    if (!ok) process.exitCode = 1;
  };

  // (1) Font group structure
  await check('font group exists', (await count('.group[data-group="font"]')) === 1);
  
  // Check row-top contains large controls
  const fontGroup = page.locator('.group[data-group="font"]');
  const rowTop = fontGroup.locator('.elset > .row-top');
  await check('font group has row-top', (await rowTop.count()) === 1);
  
  const rowBottom = fontGroup.locator('.elset > .row-bottom');
  await check('font group has row-bottom', (await rowBottom.count()) === 1);

  // row-top should have font-family, font-size, increase-font-size, decrease-font-size
  await check('row-top has font-family', (await rowTop.locator('#font-family').count()) === 1);
  await check('row-top has font-size', (await rowTop.locator('#font-size').count()) === 1);
  await check('row-top has increase-font-size', (await rowTop.locator('#increase-font-size').count()) === 1);
  await check('row-top has decrease-font-size', (await rowTop.locator('#decrease-font-size').count()) === 1);

  // row-top should NOT have bold, italic, underline, text-color
  await check('row-top no bold', (await rowTop.locator('#bold').count()) === 0);
  await check('row-top no italic', (await rowTop.locator('#italic').count()) === 0);
  await check('row-top no underline', (await rowTop.locator('#underline').count()) === 0);
  await check('row-top no text-color', (await rowTop.locator('#text-color').count()) === 0);

  // Top-row buttons (steppers, lists, indent…) are 24×24 too; selects/combos fill the row height
  const topButtons = rowTop.locator('.btn[data-kind=button]');
  const topButtonCount = await topButtons.count();
  let topSquare = true;
  for (let i = 0; i < topButtonCount; i++) {
    const box = await topButtons.nth(i).boundingBox();
    if (box.width !== 24 || box.height !== 24) { topSquare = false; break; }
  }
  await check('all row-top buttons are 24×24', topSquare, `${topButtonCount} buttons`);

  // row-bottom should have bold, italic, underline, text-color
  await check('row-bottom has bold', (await rowBottom.locator('#bold').count()) === 1);
  await check('row-bottom has italic', (await rowBottom.locator('#italic').count()) === 1);
  await check('row-bottom has underline', (await rowBottom.locator('#underline').count()) === 1);
  await check('row-bottom has text-color', (await rowBottom.locator('#text-color').count()) === 1);

  // Check order: bold before italic before underline
  const boldBox = await rowBottom.locator('#bold').boundingBox();
  const italicBox = await rowBottom.locator('#italic').boundingBox();
  const underlineBox = await rowBottom.locator('#underline').boundingBox();
  await check('bold before italic', boldBox.x < italicBox.x);
  await check('italic before underline', italicBox.x < underlineBox.x);

  // ONLYOffice ribbon buttons are uniform 24×24 (CSS keys off data-kind; the spec has no size field)
  const bottomButtons = rowBottom.locator('.btn[data-kind=button]');
  const bottomButtonCount = await bottomButtons.count();
  let bottomSquare = true;
  for (let i = 0; i < bottomButtonCount; i++) {
    const box = await bottomButtons.nth(i).boundingBox();
    if (box.width !== 24 || box.height !== 24) { bottomSquare = false; break; }
  }
  await check('all row-bottom buttons are 24×24', bottomSquare, `${bottomButtonCount} buttons`);

  // (2) Clipboard group
  await check('clipboard group exists', (await count('.group[data-group="clipboard"]')) === 1);
  const clipboardGroup = page.locator('.group[data-group="clipboard"]');
  
  // Check group-label is last child
  const clipboardChildren = await clipboardGroup.locator('> *').count();
  const lastChild = clipboardGroup.locator('> *:last-child');
  await check('clipboard group-label is last child', (await lastChild.getAttribute('class'))?.includes('group-label'));
  await check('clipboard label text', (await clipboardGroup.locator('.group-label').textContent()) === 'Clipboard');

  // cut, copy, paste, copy-style are uniform 24×24 buttons
  for (const id of ['cut', 'copy', 'paste', 'copy-style']) {
    const box = await page.locator(`#${id}`).boundingBox();
    await check(`${id} is 24×24`, box.width === 24 && box.height === 24, `${box.width}×${box.height}`);
  }

  // Order: cut before copy before copy-style
  const cutX = (await page.locator('#cut').boundingBox()).x;
  const copyX = (await page.locator('#copy').boundingBox()).x;
  const copyStyleX = (await page.locator('#copy-style').boundingBox()).x;
  await check('cut before copy', cutX < copyX);
  await check('copy before copy-style', copyX < copyStyleX);

  // (3) Button attributes and toggle behavior
  // #bold attributes
  await check('#bold has data-kind=button', (await page.locator('#bold').getAttribute('data-kind')) === 'button');
  await check('#bold has data-command=bold', (await page.locator('#bold').getAttribute('data-command')) === 'bold');
  await check('#bold has aria-label=Bold', (await page.locator('#bold').getAttribute('aria-label')) === 'Bold');
  await check('#bold has title with shortcut', (await page.locator('#bold').getAttribute('title')) === 'Bold (Ctrl+B)');
  await check('#bold has aria-pressed=false initially', (await page.locator('#bold').getAttribute('aria-pressed')) === 'false');

  // #cut has no aria-pressed
  await check('#cut has no aria-pressed', (await page.locator('#cut').getAttribute('aria-pressed')) === null);

  // Click bold - should toggle to true
  await page.locator('#bold').click();
  await check('#bold aria-pressed=true after click', (await page.locator('#bold').getAttribute('aria-pressed')) === 'true');

  // Click bold again - should toggle back to false
  await page.locator('#bold').click();
  await check('#bold aria-pressed=false after second click', (await page.locator('#bold').getAttribute('aria-pressed')) === 'false');

  // Click italic while bold is false - italic should be true
  await page.locator('#italic').click();
  await check('#italic aria-pressed=true after click', (await page.locator('#italic').getAttribute('aria-pressed')) === 'true');
  await check('#bold aria-pressed=false when italic clicked', (await page.locator('#bold').getAttribute('aria-pressed')) === 'false');

  // Check exactly one aria-pressed=true exists
  // Counted among the two toggles under test only: other buttons (e.g. align-left) legitimately
  // read pressed because they mirror the document's state.
  const pressedCount = await page.locator('#bold[aria-pressed="true"], #italic[aria-pressed="true"]').count();
  await check('exactly one of bold/italic pressed', pressedCount === 1);

  // Bold and italic are INDEPENDENT document toggles (pressed mirrors the engine's run
  // formatting): with italic on, clicking bold presses both — the text is bold AND italic.
  await page.locator('#bold').click();
  await check('#bold aria-pressed=true when clicked', (await page.locator('#bold').getAttribute('aria-pressed')) === 'true');
  await check('#italic stays pressed when bold clicked (document state)', (await page.locator('#italic').getAttribute('aria-pressed')) === 'true');
  const pressedBoth = await page.locator('#bold[aria-pressed="true"], #italic[aria-pressed="true"]').count();
  await check('exactly bold+italic pressed', pressedBoth === 2, `count=${pressedBoth}`);
  await page.locator('#italic').click();
  await check('#italic toggles off (second click) while bold stays', (await page.locator('#italic').getAttribute('aria-pressed')) === 'false'
    && (await page.locator('#bold').getAttribute('aria-pressed')) === 'true');

  // (4) Select and ColorPicker
  // #font-family is a NATIVE <select> (platform popup, keyboard, a11y for free) — the caption
  // is its accessible name, the "caret" is the platform's own
  await check('#font-family has data-kind=select', (await page.locator('#font-family').getAttribute('data-kind')) === 'select');
  await check('#font-family in row-top', (await rowTop.locator('#font-family').count()) === 1);
  await check('#font-family is a native <select>', await page.locator('#font-family').evaluate((el) => el.tagName) === 'SELECT');
  await check('#font-family accessible name is Font', (await page.locator('#font-family').getAttribute('aria-label')) === 'Font');
  await check('#font-family has options', await page.locator('#font-family option').count() > 1);
  
  const fontFamilyBox = await page.locator('#font-family').boundingBox();
  await check('#font-family height 22-26', fontFamilyBox.height >= 22 && fontFamilyBox.height <= 26, `height=${fontFamilyBox.height}`);

  // #font-size is select
  await check('#font-size has data-kind=select', (await page.locator('#font-size').getAttribute('data-kind')) === 'select');
  await check('#font-size is a native <select>', await page.locator('#font-size').evaluate((el) => el.tagName) === 'SELECT');
  // The accessible name must be the word-ribbon.ts label verbatim: "Font size" (lowercase s).
  await check('#font-size accessible name is "Font size" (TS label)', (await page.locator('#font-size').getAttribute('aria-label')) === 'Font size');
  await check('#font-size has options', await page.locator('#font-size option').count() > 1);

  // #text-color is color-picker with color-bar
  await check('#text-color has data-kind=color-picker', (await page.locator('#text-color').getAttribute('data-kind')) === 'color-picker');
  await check('#text-color in row-bottom', (await rowBottom.locator('#text-color').count()) === 1);
  await check('#text-color has .color-bar', (await page.locator('#text-color .color-bar').count()) === 1);

  // (5) General checks
  // All buttons have non-empty aria-label, data-command, data-kind
  const allButtons = page.locator('.btn');
  const buttonCount = await allButtons.count();
  let allValid = true;
  for (let i = 0; i < buttonCount; i++) {
    const btn = allButtons.nth(i);
    const ariaLabel = await btn.getAttribute('aria-label');
    const dataCommand = await btn.getAttribute('data-command');
    const dataKind = await btn.getAttribute('data-kind');
    if (!ariaLabel || !dataCommand || !dataKind) {
      allValid = false;
      break;
    }
  }
  await check('all buttons have aria-label, data-command, data-kind', allValid);

  // All buttons are inside .group .elset .row
  for (let i = 0; i < buttonCount; i++) {
    const btn = allButtons.nth(i);
    const parentClasses = await btn.locator('..').getAttribute('class');
    if (!parentClasses || !parentClasses.includes('row')) {
      allValid = false;
      break;
    }
  }
  await check('all buttons inside .group .elset .row', allValid);

  // row-bottom buttons share same y (±6px)
  const boldBoxFull = await page.locator('#bold').boundingBox();
  const italicBoxFull = await page.locator('#italic').boundingBox();
  const underlineBoxFull = await page.locator('#underline').boundingBox();
  const textColorBox = await page.locator('#text-color').boundingBox();
  
  const boldY = boldBoxFull.y;
  const italicY = italicBoxFull.y;
  const underlineY = underlineBoxFull.y;
  const textColorY = textColorBox.y;
  
  await check('bold and italic same y (±6)', Math.abs(boldY - italicY) <= 6, `diff=${Math.abs(boldY - italicY)}`);
  await check('italic and underline same y (±6)', Math.abs(italicY - underlineY) <= 6, `diff=${Math.abs(italicY - underlineY)}`);
  await check('underline and text-color same y (±6)', Math.abs(underlineY - textColorY) <= 6, `diff=${Math.abs(underlineY - textColorY)}`);

  // row-top y < row-bottom y
  const fontFamilyY = (await page.locator('#font-family').boundingBox()).y;
  await check('row-top y < row-bottom y', fontFamilyY < boldY, `top=${fontFamilyY}, bottom=${boldY}`);

  // Buttons contain no .caption (except select controls which are handled separately)
  // Check that button kind controls don't have .caption
  const buttonControls = page.locator('.btn[data-kind="button"] .caption');
  await check('button controls have no .caption', (await buttonControls.count()) === 0);

  // Group count >= 2
  await check('at least 2 groups', (await count('.group')) >= 2, `count=${await count('.group')}`);

  // ── shape GROUP effect (P-EFFECT-SHAPES): the Layout tab's #group control binds the
  //    selected shapes into one group shape. Two rects go in (multi-selected through the
  //    Draw select tool's Shift-click), one `group` shape with the members' indices comes
  //    out, its box spans the union — and the page loses the white gap between the rects
  //    (the group box paints across it, with the selection ring on top). The engine state
  //    is read through window.woProbe('model'), the paint through the canvas pixels.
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
  const probeModel = () => page.evaluate(() => JSON.parse(window.woProbe('model')));
  const probeStatus = () => page.textContent('#status');
  const clickSt = async (sel) => {
    const prev = await probeStatus();
    await page.click(sel);
    await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, prev, { timeout: 8000 });
    return probeStatus();
  };
  const EMU = 9525;
  const rectOf = (s) => {
    const w = s.width_emu / EMU;
    const h = s.height_emu / EMU;
    const off = (s.float && s.float.offset_y) || 0;
    const y = Math.min(96 + off / EMU, 96 + 930.67 - h);
    return { x: 96, y: Math.max(96, y), w, h };
  };
  const gapInkRow = (y) =>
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
  const ringInk = () =>
    page.evaluate(() => {
      const c = document.querySelector('.page canvas');
      const d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data;
      let n = 0;
      for (let i = 0; i < d.length; i += 4)
        if (Math.abs(d[i] - 47) < 25 && Math.abs(d[i + 1] - 111) < 25 && Math.abs(d[i + 2] - 237) < 25) n++;
      return n;
    });

  let m = await probeModel();
  const r0 = rectOf(m.shapes[0]);
  const r1 = rectOf(m.shapes[1]);
  await check('two stacked rects with a gap (no overlap)', r1.y > r0.y + r0.h && r1.y - (r0.y + r0.h) > 10, `rect0 ${JSON.stringify(r0)} rect1 ${JSON.stringify(r1)}`);
  const gapY = Math.round(r0.y + r0.h + (r1.y - (r0.y + r0.h)) / 2);
  await check('the gap row is white before the group', (await gapInkRow(gapY)) < 5, `ink px in row ${gapY}: ${await gapInkRow(gapY)}`);

  // Multi-select through the select tool: a plain click takes shape 0, Shift-click adds 1.
  await page.click('[role=tab]#tab-draw');
  await page.waitForSelector('#draw-select');
  const stArm = await clickSt('#draw-select');
  await check('the select tool arms', stArm === 'select tool on (click a shape to select it)', stArm);
  await page.locator('.page canvas').first().click({ position: { x: Math.round(r0.x + r0.w / 2), y: Math.round(r0.y + r0.h / 2) } });
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'shape selected', null, { timeout: 8000 });
  await page.keyboard.down('Shift');
  await page.locator('.page canvas').first().click({ position: { x: Math.round(r1.x + r1.w / 2), y: Math.round(r1.y + r1.h / 2) } });
  await page.keyboard.up('Shift');
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === '2 shapes selected', null, { timeout: 8000 });
  const selCount = (mm) => mm.shapes.filter((s) => s.selected).length;
  await check('two shapes selected (the model carries both)', selCount(await probeModel()) === 2, `selected ${selCount(await probeModel())}`);

  // The group control: two selected shapes become ONE group spanning the union.
  await page.click('[role=tab]#tab-layout');
  await page.waitForSelector('#group');
  const stGroup = await clickSt('#group');
  await check('group answers its honest ok', stGroup === 'groupObjects ok (grouped the selected shapes into one unit)', stGroup);
  m = await probeModel();
  const g = (m.shapes || [])[0] || {};
  await check('the tree lost one shape (two became one group)', (m.shapes || []).length === 1, `shapes ${(m.shapes || []).length}`);
  await check(
    "the model carries the group (shape_type group, the members' indices, selected)",
    g.shape_type === 'group' && JSON.stringify(g.members) === '[0,1]' && g.selected === true,
    JSON.stringify({ shape_type: g.shape_type, members: g.members, selected: g.selected }),
  );
  const unionH = Math.round(Math.max(r0.y + r0.h, r1.y + r1.h) - Math.min(r0.y, r1.y));
  await check(
    'the group box spans the union (the extents grew by the gap)',
    Math.abs(g.width_emu / EMU - 120) < 2 && Math.abs(g.height_emu / EMU - unionH) < 2,
    `group ${(g.width_emu / EMU).toFixed(1)}x${(g.height_emu / EMU).toFixed(1)} px, union 120x${unionH} px`,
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
  const gapAfter = await gapInkRow(gapY);
  await check('the gap is GONE from the page (the group box paints across it — the pixel claim)', gapAfter > 100, `ink px in the former gap row ${gapY}: ${gapAfter}`);
  await check('the group is selected on the page (the ring paints)', (await ringInk()) >= 300, `ring px ${await ringInk()}`);

  // One selected shape groups nothing — the honest no-op: ok, and the tree stays.
  await page.click('[role=tab]#tab-draw');
  await page.waitForSelector('#draw-select');
  await page.locator('.page canvas').first().click({ position: { x: 500, y: 60 } }); // a miss
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'no shape at that point', null, { timeout: 8000 });
  const before = JSON.stringify(await probeModel());
  await page.click('[role=tab]#tab-layout');
  await page.waitForSelector('#group');
  const stNoop = await clickSt('#group');
  await check(
    'group with one selected shape answers ok without changing the tree',
    stNoop.startsWith('groupObjects ok') && JSON.stringify(await probeModel()) === before,
    `${stNoop}; tree unchanged ${JSON.stringify(await probeModel()) === before}`,
  );

  // No page errors
  await check('no page errors', errors.length === 0, errors.join(' | '));

  await browser.close();
  
  if (process.exitCode === 1) {
    console.log('\nGROUP FAILED');
  } else {
    console.log('\nGROUP OK');
  }
})().catch((e) => { console.error('PROBE CRASHED', e.message); process.exit(1); });
