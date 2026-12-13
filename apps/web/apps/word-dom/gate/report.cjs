// Flow 2 — "edit a report" (AGENTS.md done gate): open the real rich fixture, click into it with
// the mouse, type, type over a double-clicked word, bold and italicise a line with the keyboard
// and the toolbar, split a line and undo that, and check the rest of the report is untouched —
// every check on the document (wo_model) and the DOM, never on #status.
const L = require('./lib.cjs');

const ORIGINAL = [
  'alpha beta gamma',
  'First chapter',
  'First chapter',
  'Second chapter',
  'The rich fixture carries the states the parity sweep measures:',
  'a running footer for remove-footer,',
  'a field table of contents for update-toc,',
  'and an anchored comment for resolve and delete.',
];
const text = (m, i) => m.blocks[i].runs.map((r) => r.text).join('');
const styled = (m, i) => m.blocks[i].runs.filter((r) => r.text.length > 0).map((r) => [r.text, r.bold, r.italic]);
const domLine = (page, i) => page.$eval(`.page > [data-block="${i}"]`, (e) => e.innerHTML);

async function flow(ctx, check) {
  const { page } = ctx;
  let m = await L.model(ctx);
  check('the report opens with its eight paragraphs', JSON.stringify(L.bodyParas(m)) === JSON.stringify(ORIGINAL), JSON.stringify(L.bodyParas(m)));
  check('the DOM shows the report', JSON.stringify(await L.domBodyParas(page)) === JSON.stringify(ORIGINAL), JSON.stringify(await L.domBodyParas(page)));

  // A real mouse click at the end of the intro sentence; typing lands there.
  await L.clickAt(page, 4, ORIGINAL[4].length);
  await L.type(page, ' Edited by me.');
  m = await L.model(ctx);
  check('a click puts the caret where the user clicked and typing lands there', text(m, 4) === `${ORIGINAL[4]} Edited by me.`, text(m, 4));
  check('the DOM shows the typed text', (await L.domBodyParas(page))[4] === `${ORIGINAL[4]} Edited by me.`);

  // Double-click selects a word; typing replaces it.
  await L.clickAt(page, 0, 12, { double: true });
  check('double-click selects the word "gamma"', (await L.domSel(page)).text === 'gamma', JSON.stringify(await L.domSel(page)));
  await L.type(page, 'delta');
  m = await L.model(ctx);
  check('typing over the selected word replaces it', text(m, 0) === 'alpha beta delta', text(m, 0));
  check('the DOM shows the replaced word', (await L.domBodyParas(page))[0] === 'alpha beta delta');
  for (let i = 0; i < 'delta'.length + 1; i++) await L.press(page, 'Control+z');
  m = await L.model(ctx);
  // Six undo steps: five letters, then the replacement itself.
  check('undo brings "gamma" back', text(m, 0) === ORIGINAL[0], text(m, 0));
  check('undo brings the selection back and stops there', (await L.domSel(page)).text === 'gamma' && text(m, 4) === `${ORIGINAL[4]} Edited by me.`, `${JSON.stringify(await L.domSel(page))} ${text(m, 4)}`);
  await L.press(page, 'ArrowRight');

  // Backspace over a selected word deletes exactly the selection, not one more character.
  await L.clickAt(page, 3, 3, { double: true });
  const second = (await L.domSel(page)).text;
  check('double-click selects "Second"', second.trim() === 'Second', JSON.stringify(second));
  await L.press(page, 'Backspace');
  m = await L.model(ctx);
  check('Backspace deletes exactly what was selected', text(m, 3) === ORIGINAL[3].replace(second, ''), text(m, 3));
  await L.press(page, 'Control+z');
  m = await L.model(ctx);
  check('undo brings the word back and selects it', text(m, 3) === ORIGINAL[3] && (await L.domSel(page)).text === second, `${text(m, 3)} ${JSON.stringify(await L.domSel(page))}`);

  // Bold a whole line with the keyboard, then italicise it with the toolbar button: the
  // selection must survive both.
  await L.clickAt(page, 5, ORIGINAL[5].length);
  await L.press(page, 'Home');
  await L.press(page, 'Shift+End');
  await L.press(page, 'Control+b');
  m = await L.model(ctx);
  check('Ctrl+B bolds the line', styled(m, 5).length > 0 && styled(m, 5).every(([, bold]) => bold === true), JSON.stringify(styled(m, 5)));
  check('the DOM shows the bold line', (await domLine(page, 5)).includes('font-weight:bold'));
  await page.click('header button:has-text("I")');
  m = await L.model(ctx);
  check('the toolbar Italic button italicises the selected line', styled(m, 5).length > 0 && styled(m, 5).every(([, , italic]) => italic === true), JSON.stringify(styled(m, 5)));
  check('the DOM shows the italic line', (await domLine(page, 5)).includes('font-style:italic'));
  check('the selection survives the toolbar click', (await L.domSel(page)).text === ORIGINAL[5], JSON.stringify(await L.domSel(page)));

  // Enter in the middle of a line, then undo: eight paragraphs again, caret back at the split.
  await L.clickAt(page, 6, 13);
  await L.press(page, 'Enter');
  m = await L.model(ctx);
  check('Enter splits the line where the caret is', m.blocks.length === 9 && text(m, 6) === 'a field table' && text(m, 7) === ' of contents for update-toc,', JSON.stringify(L.bodyParas(m).slice(5, 9)));
  await L.press(page, 'Control+z');
  m = await L.model(ctx);
  check('undo joins the line again', m.blocks.length === 8 && text(m, 6) === ORIGINAL[6], JSON.stringify(L.bodyParas(m).slice(6, 8)));
  await L.type(page, 'X');
  m = await L.model(ctx);
  check('after undoing the split the caret is back at the split point', text(m, 6) === 'a field tableX of contents for update-toc,', text(m, 6));
  await L.press(page, 'Control+z');

  // Editing must leave the rest of the report alone.
  m = await L.model(ctx);
  const others = [0, 1, 2, 3, 7].map((i) => text(m, i));
  check('editing leaves the other paragraphs untouched', JSON.stringify(others) === JSON.stringify([0, 1, 2, 3, 7].map((i) => ORIGINAL[i])), JSON.stringify(others));

  // Save, then re-open the downloaded file: the edits persist, the rest survives.
  const bytes = await L.saveAndReopen(ctx, 'report-saved.docx');
  m = await L.model(ctx);
  const saved = L.bodyParas(m);
  check('the saved report re-opens with the edits', m.blocks.length === 8 && text(m, 4) === `${ORIGINAL[4]} Edited by me.`, JSON.stringify(saved));
  check('bold and italic survive the save', styled(m, 5).every(([, bold, italic]) => bold === true && italic === true), JSON.stringify(styled(m, 5)));
  check('and the untouched paragraphs are still there', [0, 1, 2, 3, 6, 7].every((i) => text(m, i) === ORIGINAL[i]) && text(m, 5) === ORIGINAL[5], JSON.stringify(saved));
  check('the saved file still carries its footer, comments and styles', ['word/footer1.xml', 'word/comments.xml', 'word/styles.xml'].every((n) => bytes.includes(Buffer.from(n))), `${bytes.length} B`);
}

L.run('report', '?doc=rich-fixture.docx', flow);
