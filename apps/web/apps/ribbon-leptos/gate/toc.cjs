// Gate probe for TOC: the References tab's reference commands (ops/toc.rs over the toc
// family's engine ops). What the MODEL says decides: insertToc lands a ` TOC ` complex
// field whose cached result is the collected heading text (a block paragraph after the
// caret's — the container is never a heading), updateToc re-collects it after the document
// changed, addTocText appends a line, Mark Entry puts an invisible ` XE ` mark at the
// caret, insertIndex lands an ` INDEX ` field and updateIndex compiles the marks into it,
// and the Table of Figures NUMBERS the captions' ` SEQ ` fields ("Figure 1") and lists
// them. Refusals are honest (no TOC / no index yet, a blank or malformed value). The panel
// is one panel per command (Table of Contents / Add Text / Mark Entry / Table of Figures
// modes); updateToc / insertIndex / updateIndex run at once. Exit code is the gate result;
// every check asserts.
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
    console.log(`${ok ? 'PASS' : 'FAIL'} toc: ${name}${detail ? ' — ' + detail : ''}`);
    if (!ok) failed++;
  };

  const status = () => page.textContent('#status');
  const model = async () => JSON.parse(await page.evaluate((w) => window.woProbe(w), 'model'));
  const shown = () =>
    page.evaluate(() => getComputedStyle(document.querySelector('#ops-toc')).display !== 'none');
  // Click a control and wait until #status changed from `prev`; answers the new status.
  const clickStatus = async (sel) => {
    const prev = await status();
    await page.click(sel);
    await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, prev);
    return status();
  };
  // References-tab commands: the TOC family lives there.
  const openPanel = async (sel) => {
    await page.click('[role=tab]#tab-references');
    await page.click(sel);
    await page.waitForSelector('#ops-toc.open');
    return status();
  };
  const submit = async (text) => {
    await page.fill('#toc-value', text);
    const prev = await status();
    await page.press('#toc-value', 'Enter');
    await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, prev);
    return status();
  };
  // The first marker names of a paragraph's runs, in run order (Begin/…/End).
  const markers = (para) =>
    (para?.runs ?? [])
      .map((r) => (r.field == null ? null : typeof r.field === 'string' ? r.field : Object.keys(r.field)[0]))
      .filter((f) => f != null);
  // The plain text of a paragraph (marker runs carry none).
  const paraText = (para) => (para?.runs ?? []).map((r) => r.text ?? '').join('');
  // Ink on page 0: dark pixels over the whole page (the typed text, plus whatever a
  // reference field renders after a refresh).
  const ink = () =>
    page.evaluate(() => {
      const c = document.querySelector('.page canvas');
      const d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data;
      let n = 0;
      for (let i = 0; i < d.length; i += 4) if (d[i] < 128 && d[i + 1] < 128) n++;
      return n;
    });

  // ── 1. The document: two headings — "Alpha" (H1) and "Beta" (H2)
  await page.locator('.page').first().click();
  await page.keyboard.type('Alpha');
  await page.click('[role=tab]#tab-home');
  await page.click('#heading1');
  await page.waitForFunction(
    () => {
      const m = JSON.parse(window.woProbe('model'));
      return m.blocks[0]?.properties?.outline_level === 1;
    },
    undefined,
    { timeout: 5000 },
  );
  check('heading1 makes paragraph 1 a level-1 heading', true);
  await page.keyboard.press('Enter');
  await page.keyboard.type('Beta');
  await page.click('#heading2');
  await page.waitForFunction(
    () => {
      const m = JSON.parse(window.woProbe('model'));
      return m.blocks[1]?.properties?.outline_level === 2;
    },
    undefined,
    { timeout: 5000 },
  );
  check('heading2 makes paragraph 2 a level-2 heading', true);

  // ── 2. Honesty first: updating what is not there is refused, nothing lands
  await page.click('[role=tab]#tab-references');
  let s = await clickStatus('#update-toc');
  check(
    'updateToc without a TOC is refused',
    s === 'updateToc failed — there is no table of contents to update',
    s,
  );
  s = await clickStatus('#update-index');
  check(
    'updateIndex without an index is refused',
    s === 'updateIndex failed — there is no index to update',
    s,
  );
  let m = await model();
  check('the refusals changed nothing', m.blocks.length === 2, `blocks ${m.blocks.length}`);

  // ── 3. insertToc opens the one panel; a malformed range is refused, the panel stays
  s = await openPanel('#insert-toc');
  check(
    'the TOC button opens the panel',
    s === 'insertToc ok (pick the heading levels, then Apply)' &&
      (await shown()) &&
      (await page.textContent('.toc-title')) === 'Table of Contents',
    s,
  );
  await page.keyboard.press('Escape');
  check('Escape closes the panel', !(await shown()));
  await openPanel('#insert-toc');
  s = await submit('abc');
  check(
    'a malformed heading range is refused',
    s === 'insertToc failed — the heading levels look like "1-3" (two numbers, low first)',
    s,
  );
  check('the panel stays open after a refusal', await shown());

  // ── 4. "1-3" inserts the TOC: a block paragraph after the caret's ("Beta"), whose TOC
  // field's cached result is the collected heading text, sub-levels indented
  const inkBefore = await ink();
  s = await submit('1-3');
  check(
    'the TOC lands with an exact status',
    s === 'insertToc ok (table of contents, headings 1-3)',
    s,
  );
  check('the panel closed after the insert', !(await shown()));
  m = await model();
  check('one block was added (the table)', m.blocks.length === 3, `blocks ${m.blocks.length}`);
  const toc = m.blocks[2];
  check(
    'the table container is never a heading',
    toc.properties.outline_level == null,
    JSON.stringify(toc.properties?.outline_level),
  );
  check(
    'the model shows the complex field (begin/instruction/separate/end)',
    JSON.stringify(markers(toc)) === JSON.stringify(['Begin', 'Instruction', 'Separate', 'End']),
    JSON.stringify(markers(toc)),
  );
  check(
    'the instruction collects 1-3',
    toc.fields[0]?.instruction === ' TOC \\o "1-3" \\h ',
    JSON.stringify(toc.fields[0]?.instruction),
  );
  check(
    'the cached result is the collected heading text',
    toc.fields[0]?.cached_result === 'Alpha\n  Beta',
    JSON.stringify(toc.fields[0]?.cached_result),
  );
  check('the field is a TOC', toc.fields[0]?.kind === 'Toc', toc.fields[0]?.kind);
  check(
    'the caret paragraph ("Beta") keeps its level',
    m.blocks[1].properties.outline_level === 2,
    JSON.stringify(m.blocks[1].properties?.outline_level),
  );
  const inkAfter = await ink();
  check('the table draws on the page (ink grew)', inkAfter > inkBefore + 20, `before ${inkBefore}, after ${inkAfter}`);

  // ── 5. The caret is still at the end of "Beta": a new heading appears, updateToc
  // re-collects — the refresh is REAL, not a fake ok
  await page.keyboard.press('Enter');
  await page.keyboard.type('Gamma');
  m = await model();
  check(
    'the new paragraph inherited the heading level',
    m.blocks[2].properties.outline_level === 2 && paraText(m.blocks[2]) === 'Gamma',
    JSON.stringify([m.blocks[2].properties?.outline_level, paraText(m.blocks[2])]),
  );
  s = await clickStatus('#update-toc');
  check(
    'updateToc answers exactly',
    s === 'updateToc ok (the table of contents is current)',
    s,
  );
  m = await model();
  check(
    'the update re-collected the new heading',
    m.blocks[3].fields[0]?.cached_result === 'Alpha\n  Beta\n  Gamma',
    JSON.stringify(m.blocks[3].fields[0]?.cached_result),
  );

  // ── 6. addTocText appends a line (blank refused, panel stays); the TOC field carries it
  s = await openPanel('#add-toc-text');
  check(
    'Add Text opens the panel in its mode',
    s === 'addTocText ok (type the text to add)' &&
      (await page.textContent('.toc-title')) === 'Add Text to the Table of Contents',
    s,
  );
  s = await submit('   ');
  check(
    'a blank text is refused',
    s === 'addTocText failed — type the text to add to the table of contents',
    s,
  );
  check('the panel stays open after the refusal', await shown());
  s = await submit('Appendix');
  check(
    'the text lands with an exact status',
    s === 'addTocText ok (added "Appendix" to the table of contents)',
    s,
  );
  check('the panel closed after the add', !(await shown()));
  m = await model();
  check(
    'the TOC carries the added line',
    m.blocks[3].fields[0]?.cached_result === 'Alpha\n  Beta\n  Gamma\nAppendix',
    JSON.stringify(m.blocks[3].fields[0]?.cached_result),
  );

  // ── 7. Mark Entry: an invisible XE mark at the caret (the caret is at the end of
  // "Gamma"); a blank term is refused
  s = await openPanel('#mark-index-entry');
  check(
    'Mark Entry opens the panel in its mode',
    s === 'insertIndexEntry ok (type the term to mark)' &&
      (await page.textContent('.toc-title')) === 'Mark Index Entry',
    s,
  );
  s = await submit('  ');
  check(
    'a blank term is refused',
    s === 'insertIndexEntry failed — type a term to mark for the index (or select it first)',
    s,
  );
  s = await submit('Rust');
  check(
    'the mark lands with an exact status',
    s === 'insertIndexEntry ok ("Rust" marked for the index)',
    s,
  );
  check('the panel closed after the mark', !(await shown()));
  m = await model();
  const gamma = m.blocks[2];
  check(
    'the XE instruction is in the model',
    (gamma.runs ?? []).some((r) => r.field?.Instruction === ' XE "Rust" '),
    JSON.stringify(gamma.runs?.filter((r) => r.field)),
  );
  check(
    'the mark is invisible (no separate, no result, text untouched)',
    !markers(gamma).includes('Separate') && paraText(gamma) === 'Gamma',
    JSON.stringify([markers(gamma), paraText(gamma)]),
  );

  // ── 8. insertIndex lands the INDEX field (placeholder) after the caret's block;
  // updateIndex compiles the marks into it
  s = await clickStatus('#insert-index');
  check('insertIndex answers exactly', s === 'insertIndex ok (index field at the caret)', s);
  m = await model();
  const index = m.blocks[3];
  check(
    'the INDEX is a complex field with the placeholder',
    index.fields[0]?.instruction === ' INDEX ' &&
      index.fields[0]?.cached_result === 'No index entries found.',
    JSON.stringify(index.fields[0]),
  );
  s = await clickStatus('#update-index');
  check('updateIndex answers exactly', s === 'updateIndex ok (the index is current)', s);
  m = await model();
  check(
    'the compiled index groups the term under its letter',
    m.blocks[3].fields[0]?.cached_result === 'R\nRust',
    JSON.stringify(m.blocks[3].fields[0]?.cached_result),
  );

  // ── 9. The table of figures numbers the captions: a caption with a SEQ field becomes
  // "Figure 1" and the ` TOC \c ` field lists the numbered line
  await page.keyboard.press('Enter');
  await page.keyboard.type('Figure ');
  await page.click('[role=tab]#tab-layout');
  await page.click('#insert-field');
  await page.waitForSelector('#ops-fields.open');
  await page.fill('#field-value', 'SEQ Figure');
  const prev = await status();
  await page.press('#field-value', 'Enter');
  await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, prev);
  s = await status();
  check('the SEQ caption field lands', s === 'insertField ok (field "SEQ FIGURE")', s);
  await page.click('[role=tab]#tab-references');
  s = await openPanel('#insert-table-of-figures');
  check(
    'Table of Figures opens the panel in its mode',
    s === 'insertTableOfFigures ok (type the caption label)' &&
      (await page.textContent('.toc-title')) === 'Table of Figures',
    s,
  );
  s = await submit('Figure');
  check(
    'the table of figures lands with an exact status',
    s === 'insertTableOfFigures ok (table of figures — Figure)',
    s,
  );
  m = await model();
  const caption = m.blocks[3];
  check(
    'the caption is numbered ("Figure 1")',
    paraText(caption) === 'Figure 1' &&
      caption.fields[0]?.kind === 'Seq' &&
      caption.fields[0]?.cached_result === '1',
    JSON.stringify([paraText(caption), caption.fields[0]?.cached_result]),
  );
  const figures = m.blocks[4];
  check(
    'the table of figures is a TOC over the caption label',
    figures.fields[0]?.instruction === ' TOC \\c "Figure" \\h ' &&
      figures.fields[0]?.kind === 'Toc',
    JSON.stringify(figures.fields[0]),
  );
  check(
    'it lists the numbered caption line',
    figures.fields[0]?.cached_result === 'Figure 1',
    JSON.stringify(figures.fields[0]?.cached_result),
  );

  // ── 10. A click outside closes the panel; typing still works
  await openPanel('#insert-toc');
  await page.locator('.page').first().click();
  check('a click outside closes the panel', !(await shown()));
  const before = await status();
  await page.keyboard.type(' tail');
  await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, before);
  check('typing works after the references', (await status()) === 'insert ok', await status());

  // ── 11. No page errors
  check('no page errors', errors.length === 0, errors.join('; '));

  console.log(`MODULE ${failed === 0 ? 'OK' : `FAILED ${failed} CHECKS`}`);
  await browser.close();
  process.exit(failed > 0 ? 1 : 0);
})().catch((e) => {
  console.log(`FAIL toc: probe crashed — ${e.message.split('\n')[0]}`);
  console.log((e.stack || '').split('\n').slice(1, 3).join('\n'));
  process.exit(2);
});
