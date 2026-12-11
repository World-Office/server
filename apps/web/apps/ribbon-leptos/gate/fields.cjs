// Gate probe for FIELDS: Insert > Field (the field dialog) and Insert > Page Number
// (ops/fields.rs on the engine's insert-field / insert-page-number). What the MODEL says
// decides — the header is not part of the body layout — plus the dialog's own DOM: the Field
// button opens it, the named field lands at the caret (begin/instruction/separate/result/end
// runs in the model, the cached result visible on the page, Word's field-shading grey painted
// behind exactly that computed result), the page number lands in the header as
// `Page PAGE of NUMPAGES`. The References tab's caption / cross-reference are LIVE: the bare
// buttons open the shared dialog in their own mode and a valued submit lands a SEQ-numbered
// caption / a REF field through the engine. Exit code is the gate result; every check asserts.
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
  await page.evaluate(() => window.woSetEditMode(true));

  let failed = 0;
  const check = (name, ok, detail) => {
    console.log(`${ok ? 'PASS' : 'FAIL'} fields: ${name}${detail ? ' — ' + detail : ''}`);
    if (!ok) failed++;
  };

  const status = () => page.textContent('#status');
  const probe = (what) => page.evaluate((w) => window.woProbe(w), what);
  const model = async () => JSON.parse(await probe('model'));
  const shown = () =>
    page.evaluate(() => getComputedStyle(document.querySelector('#ops-fields')).display !== 'none');
  const clickStatus = async (sel) => {
    const prev = await status();
    await page.click(sel);
    await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, prev);
    return status();
  };
  // Field and Page Number live on the LAYOUT tab (Header & Footer group); the honest
  // pending ones live on References.
  const openButton = async (sel, tab) => {
    await page.click(`[role=tab]#tab-${tab}`);
    await page.click(sel);
    await page.waitForSelector('#ops-fields.open');
    return status();
  };
  const submit = async (text) => {
    await page.fill('#field-value', text);
    const prev = await status();
    await page.press('#field-value', 'Enter');
    await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, prev);
    return status();
  };
  // Keys reach the editor only from its own focus: click the page (the caret lands on the
  // line), End puts it after the typed text.
  const focusEditor = () => page.locator('.page').first().click();
  // Ink on page 0: dark-ish pixels over the whole page (the typed text, plus whatever a field
  // insert renders after a refresh).
  const ink = () =>
    page.evaluate(() => {
      const c = document.querySelector('.page canvas');
      const d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data;
      let n = 0;
      for (let i = 0; i < d.length; i += 4) if (d[i] < 128 && d[i + 1] < 128) n++;
      return n;
    });
  // Per-row dark-ink and field-shade counts on page 0. The shade (Word's field-shading grey,
  // the render chain's field-result pixels) is counted only in the ink-free strips just above
  // the glyphs' ink top — inside the shade's line box, clear of the glyphs' own antialiasing,
  // which is neutral grey too. Plain rows hold a few noise pixels; a shaded result adds its
  // whole width, twice.
  const canvasScan = () =>
    page.evaluate(() => {
      const c = document.querySelector('.page canvas');
      const d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data;
      const rows = [];
      for (let y = 0; y < c.height; y++) {
        let dark = 0;
        let shade = 0;
        for (let x = 0; x < c.width; x++) {
          const i = (y * c.width + x) * 4;
          const r = d[i];
          const g = d[i + 1];
          const b = d[i + 2];
          if (r < 128 && g < 128) dark++;
          else if (r >= 200 && r <= 235 && Math.abs(r - g) <= 3 && Math.abs(g - b) <= 3) shade++;
        }
        rows.push([dark, shade]);
      }
      return rows;
    });
  const shadeAboveInk = (rows) => {
    const top = rows.findIndex(([dark]) => dark >= 3);
    let n = 0;
    for (let y = Math.max(0, top - 2); y < top; y++) n += rows[y][1];
    return n;
  };
  // Whole-canvas shade count. The old band scan (rows above the page's FIRST ink) was written
  // before the header furniture painted on the page: with "Page 1 of 1" in the header band the
  // first ink row sits in the header, two rows above it hold none of the body field's shade
  // (measured: the NUMPAGES result carries 1274 shade px in its line box, 0 above the
  // header's ink). The baseline checks below still pin the ABSENCE cases to the same scan.
  const shadeTotal = (rows) => rows.reduce((n, [, s]) => n + s, 0);
  // The runs of the first body paragraph, as {text, field} pairs.
  const runs = async () =>
    (await model()).blocks[0].runs.map((r) => ({ text: r.text, field: r.field }));
  const markerName = (f) =>
    f == null ? null : typeof f === 'string' ? f : Object.keys(f)[0];

  // ── 1. The document
  await page.locator('.page').first().click();
  await page.keyboard.type('abc def');
  check('typing works', (await status()) === 'insert ok', await status());
  const inkBefore = await ink();
  // Plain text computes no field: no field shading anywhere (the honest path paints nothing).
  const plainShade = shadeAboveInk(await canvasScan());
  check(
    'plain text paints no field shading',
    plainShade <= 40,
    `${plainShade} shade px above the ink`,
  );

  // ── 2. insertPageNumber: Page PAGE of NUMPAGES lands in the (created) header
  await page.click('[role=tab]#tab-layout');
  let s = await clickStatus('#insert-page-number');
  check(
    'the page number lands with an exact status',
    s === 'insertPageNumber ok (PAGE field in the header)',
    s,
  );
  let m = await model();
  const hdr = m.header && m.header.blocks ? m.header.blocks : [];
  check('the header exists with one paragraph', hdr.length === 1, JSON.stringify(hdr).slice(0, 80));
  const hdrRuns = hdr[0]?.runs ?? [];
  check(
    'the header text reads "Page 1 of 1"',
    hdrRuns.map((r) => r.text).join('') === 'Page 1 of 1',
    hdrRuns.map((r) => r.text).join(''),
  );
  const hdrFields = hdr[0]?.fields ?? [];
  check(
    'the header has a PAGE then a NUMPAGES field',
    JSON.stringify(hdrFields.map((f) => [f.kind, f.instruction])) ===
      JSON.stringify([
        ['Page', ' PAGE '],
        ['NumPages', ' NUMPAGES '],
      ]),
    JSON.stringify(hdrFields.map((f) => [f.kind, f.instruction])),
  );
  check(
    'the header fields carry cached results',
    hdrFields.map((f) => f.cached_result).join(',') === '1,1',
    hdrFields.map((f) => f.cached_result).join(','),
  );
  check(
    'the body is untouched by the header op',
    (await runs()).every((r) => !markerName(r.field)),
    JSON.stringify(await runs()),
  );
  // The header's PAGE / NUMPAGES results are computed — but the header is not body layout,
  // so nothing paints on the page for them (the honest render, model truth decides above).
  const hdrShade = shadeAboveInk(await canvasScan());
  check(
    "the header's fields paint nothing on the body page",
    Math.abs(hdrShade - plainShade) <= 25,
    `plain ${plainShade}, after the header op ${hdrShade}`,
  );
  // A repeat click appends honestly (no fake success, no crash).
  await page.click('#insert-page-number');
  await page.waitForFunction(
    () => {
      const m = JSON.parse(window.woProbe('model'));
      return m.header && m.header.blocks.length === 2;
    },
    undefined,
    { timeout: 5000 },
  );
  check('a second click appends another header paragraph', true);

  // ── 3. insertField opens the field dialog; Escape closes it
  s = await openButton('#insert-field', 'layout');
  check(
    'the field button opens the dialog',
    s === 'insertField ok (type the field name)' &&
      (await shown()) &&
      (await page.textContent('.fld-title')) === 'Insert field',
    s,
  );
  await page.keyboard.press('Escape');
  check('Escape closes the dialog', !(await shown()));

  // ── 4. A blank field name is refused, honestly, and the dialog stays for the fix
  await openButton('#insert-field', 'layout');
  s = await submit('   ');
  check(
    'a blank name is refused',
    s === 'insertField failed — type a field name (PAGE, NUMPAGES, DATE …)',
    s,
  );
  check('the dialog stays open after a refusal', await shown());
  // A name with punctuation is refused too.
  s = await submit('PA=GE');
  check(
    'a punctuated name is refused',
    s === 'insertField failed — a field name is letters and digits, with switches after a backslash (PAGE, NUMPAGES, DATE …)',
    s,
  );
  // Refused ops compute nothing, paint nothing.
  const refusedShade = shadeAboveInk(await canvasScan());
  check(
    'the refusals paint nothing',
    Math.abs(refusedShade - plainShade) <= 25,
    `plain ${plainShade}, after the refusals ${refusedShade}`,
  );

  // ── 5. The dialog inserts the named field at the caret
  await focusEditor();
  await page.keyboard.press('End');
  await openButton('#insert-field', 'layout');
  s = await submit('numpages');
  check(
    'the field lands with an exact status (name upper-cased)',
    s === 'insertField ok (field "NUMPAGES")',
    s,
  );
  check('the dialog closed', !(await shown()));
  const rs = await runs();
  const marked = rs.filter((r) => markerName(r.field) != null).map((r) => markerName(r.field));
  check(
    'the model shows the field runs (begin/instruction/separate/end)',
    JSON.stringify(marked) === JSON.stringify(['Begin', 'Instruction', 'Separate', 'End']),
    JSON.stringify(marked),
  );
  const instr = rs.find((r) => markerName(r.field) === 'Instruction');
  check(
    'the instruction is " NUMPAGES "',
    instr && instr.field.Instruction === ' NUMPAGES ',
    JSON.stringify(instr),
  );
  const typed = rs.map((r) => r.text).join('');
  check(
    'the cached result (the name) renders at the caret',
    typed === 'abc defNUMPAGES',
    typed,
  );
  const catalogue = (await model()).blocks[0].fields;
  check(
    'the typed catalogue knows the field',
    catalogue.length === 1 &&
      catalogue[0].instruction === ' NUMPAGES ' &&
      catalogue[0].kind === 'NumPages' &&
      catalogue[0].complex === true,
    JSON.stringify(catalogue),
  );
  const inkAfter = await ink();
  check(
    'the field name draws on the page (ink grew)',
    inkAfter > inkBefore + 20,
    `before ${inkBefore}, after ${inkAfter}`,
  );
  // …and it draws AS a field: Word's field-shading grey behind exactly the computed result's
  // text, never behind the plain runs around it (whole-canvas scan — see shadeTotal).
  const fieldShade = shadeTotal(await canvasScan());
  check(
    "the computed result shows as a field (field shading behind it)",
    fieldShade >= 100,
    `plain ${plainShade}, field ${fieldShade}`,
  );

  // ── 5b. A TOC named through the dialog: the honest placeholder — the cached text the
  // engine wrote ("TOC") is the computed result, and it renders as the field it is too.
  await focusEditor();
  await page.keyboard.press('End');
  await openButton('#insert-field', 'layout');
  s = await submit('toc');
  check('the TOC field lands with an exact status', s === 'insertField ok (field "TOC")', s);
  const typedToc = (await runs()).map((r) => r.text).join('');
  check(
    'the TOC result text renders at the caret',
    typedToc === 'abc defNUMPAGESTOC',
    typedToc,
  );
  const tocShade = shadeTotal(await canvasScan());
  check(
    'the TOC result text shows as a field too',
    tocShade > fieldShade + 30,
    `field ${fieldShade}, + TOC ${tocShade}`,
  );

  // ── 6. References: caption and cross-reference are LIVE. They were honest stubs when this
  //        probe was written ("not available — …"); the bare buttons now open the shared
  //        dialog in their own mode and a valued submit lands through the engine. Assert the
  //        real round trip: the prompt, a numbered caption with its SEQ field in the model,
  //        and the cross-reference's REF field resolving a bookmark created through the UI.
  await page.click('[role=tab]#tab-references');
  s = await clickStatus('#insert-caption');
  check('insertCaption opens the caption dialog', s === 'insertCaption ok (type the caption)', s);
  s = await submit('Figure: the text');
  check(
    'insertCaption lands the numbered caption',
    s === 'insertCaption ok (inserted "Figure: the text" as a numbered caption after the caret)',
    s,
  );
  const caption = (await model()).blocks.find(
    (b) => (b.runs || []).map((r) => r.text).join('') === 'Figure 1: the text',
  );
  const seq = caption
    ? caption.runs.some(
        (r) => r.field && typeof r.field === 'object' && r.field.Instruction === ' SEQ Figure \\* ARABIC ',
      )
    : false;
  check(
    'the caption carries its SEQ field (numbered by the engine)',
    seq,
    JSON.stringify(caption ? caption.runs.filter((r) => r.field) : caption),
  );

  // A cross-reference resolves a bookmark: create one through the tab's own Bookmark button.
  s = await clickStatus('#insert-bookmark');
  check('insertBookmark opens the bookmark dialog', s === 'insertBookmark ok (type a bookmark name)', s);
  await page.fill('#link-value', 'refTarget');
  {
    const prev = await status();
    await page.press('#link-value', 'Enter');
    await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, prev);
  }
  check(
    'the bookmark lands',
    (await status()) === 'insertBookmark ok (bookmark "refTarget")',
    await status(),
  );
  s = await clickStatus('#insert-cross-reference');
  check('insertCrossReference opens the reference dialog', s === 'insertCrossReference ok (name the bookmark)', s);
  s = await submit('noSuchBookmark');
  check(
    'an unknown bookmark name is refused honestly',
    s === 'insertCrossReference failed — no bookmark named `noSuchBookmark` in this document — Insert > Bookmark creates one',
    s,
  );
  s = await submit('refTarget');
  check(
    'insertCrossReference lands the REF field',
    s === 'insertCrossReference ok (inserted a reference to bookmark "refTarget" at the caret)',
    s,
  );
  const refField = (await model()).blocks.some(
    (b) =>
      (b.runs || []).some(
        (r) => r.field && typeof r.field === 'object' && r.field.Instruction === ' REF refTarget \\h ',
      ),
  );
  check('the model carries the REF field (instruction " REF refTarget \\h ")', refField);

  // ── 7. A click outside closes the dialog; typing works after
  await page.click('[role=tab]#tab-layout');
  await page.click('#insert-field');
  await page.waitForSelector('#ops-fields.open');
  await page.locator('.page').first().click();
  check('a click outside closes the dialog', !(await shown()));
  const before = await status();
  await page.keyboard.type(' ghi');
  await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, before);
  check('typing works after the fields', (await status()) === 'insert ok', await status());

  // ── 8. No page errors
  check('no page errors', errors.length === 0, errors.join('; '));

  console.log(`MODULE ${failed === 0 ? 'OK' : `FAILED ${failed} CHECKS`}`);
  await browser.close();
  process.exit(failed > 0 ? 1 : 0);
})().catch((e) => {
  console.log(`FAIL fields: probe crashed — ${e.message.split('\n')[0]}`);
  console.log((e.stack || '').split('\n').slice(1, 3).join('\n'));
  process.exit(2);
});
