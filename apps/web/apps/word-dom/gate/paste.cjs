// Flow 4 — "paste from the web" (AGENTS.md done gate): text copied elsewhere lands where the
// caret is, as paragraphs, replaces a selection, lands inside a table cell and is undoable; bold
// and links from a web page are kept. Every check on the document (wo_model) and the DOM.
const L = require('./lib.cjs');

async function flow(ctx, check) {
  const { page } = ctx;
  await L.type(page, 'Notes from the web:');
  let m = await L.model(ctx);
  const before = L.bodyParas(m);
  check('the letter starts with a line', JSON.stringify(before) === JSON.stringify(['Notes from the web:']), JSON.stringify(before));

  // Three lines copied from somewhere else arrive as three paragraphs.
  await L.paste(ctx, { text: 'first line\nsecond line\nthird line' });
  m = await L.model(ctx);
  // Pasting at the end of a line continues that line, as in Word; the line breaks start the
  // paragraphs after it.
  const pasted = ['Notes from the web:first line', 'second line', 'third line'];
  check('a multi-line paste lands at the caret as paragraphs', JSON.stringify(L.bodyParas(m)) === JSON.stringify(pasted), JSON.stringify(L.bodyParas(m)));
  check('the DOM shows the pasted paragraphs', JSON.stringify(await L.domBodyParas(page)) === JSON.stringify(pasted), JSON.stringify(await L.domBodyParas(page)));

  // A paste over a selection replaces it.
  await L.clickAt(page, 2, 3, { double: true });
  const sel = (await L.domSel(page)).text;
  // The expectation is pinned to the exact selection: Word's double-click selects the word.
  // The browser owns the word boundary: Windows Chrome 147 also takes the trailing space, legion's
  // Linux Chromium (Playwright 1.65) does not — both mean "the word third is selected".
  check('double-click selects the word “third”', sel === 'third' || sel === 'third ', JSON.stringify(sel));
  await L.paste(ctx, { text: 'replaced' });
  m = await L.model(ctx);
  const afterReplace = [...pasted];
  afterReplace[2] = pasted[2].replace(sel, 'replaced');
  check('a paste over a selection replaces it', JSON.stringify(L.bodyParas(m)) === JSON.stringify(afterReplace), JSON.stringify(L.bodyParas(m)));

  // Undo takes every pasted character back.
  let steps = 0;
  while (steps < 200 && JSON.stringify(L.bodyParas(await L.model(ctx))) !== JSON.stringify(before)) {
    await L.press(page, 'Control+z');
    steps++;
  }
  m = await L.model(ctx);
  check('undo takes the pasted text back completely', JSON.stringify(L.bodyParas(m)) === JSON.stringify(before), `${steps} undo steps — ${JSON.stringify(L.bodyParas(m))}`);

  // A snippet copied from a web page: text, bold and a link.
  await L.press(page, 'End');
  await L.press(page, 'Enter');
  await L.paste(ctx, {
    text: 'Bold and a link.',
    html: '<b>Bold</b> and <a href="https://example.com/">a link</a>.',
  });
  m = await L.model(ctx);
  const runs = m.blocks[1].runs.map((r) => [r.text, r.bold]);
  check('the text of a web snippet arrives', JSON.stringify(L.bodyParas(m)) === JSON.stringify(['Notes from the web:', 'Bold and a link.']), JSON.stringify(L.bodyParas(m)));
  check('the DOM shows it', JSON.stringify(await L.domBodyParas(page)) === JSON.stringify(['Notes from the web:', 'Bold and a link.']), JSON.stringify(await L.domBodyParas(page)));
  check('bold from the web page is kept', m.blocks[1].runs.some((r) => r.text.trim() && r.bold === true), JSON.stringify(runs));
  // A link is a run's hyperlink_rid resolved through the body's relationships (since paste-rich); the
  // address no longer sits in the block itself.
  const linkRun = m.blocks[1].runs.find((r) => r.text === 'a link');
  const linkRel = linkRun && (m.hyperlink_rels || []).find((r) => r.id === linkRun.hyperlink_rid);
  check('the link from the web page is kept', !!linkRel && linkRel.target === 'https://example.com/' && linkRel.target_mode === 'External', JSON.stringify({ linkRun, linkRel }).slice(0, 220));

  // A paste inside a table cell lands in the cell, as paragraphs.
  await page.goto(`${ctx.url}?doc=demo.docx`, { waitUntil: 'load' });
  await page.waitForSelector('.page > [data-block="10"] td', { timeout: 20000 });
  await L.clickAt(page, 0, 5, { cell: [10, 2, 2] });
  await L.paste(ctx, { text: '\nextra' });
  m = await L.model(ctx);
  check('a paste inside a table cell lands in the cell, as paragraphs', JSON.stringify(L.cellParas(m, 10, 2, 2)) === JSON.stringify(['F-1xx', 'extra']), JSON.stringify(L.cellParas(m, 10, 2, 2)));
  check('and nowhere else', m.blocks.length === 15 && L.cellParas(m, 10, 2, 1)[0] === 'lesen + schreiben' && L.bodyParas(m)[0] === 'Willkommen bei World Office', JSON.stringify(L.bodyParas(m)).slice(0, 120));
}

L.run('paste', '?doc=letter.docx', flow);
