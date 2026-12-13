// Flow 1 — "write a letter" (the done gate in server/AGENTS.md): open the blank new-document
// template, type a heading and a sentence, bold the heading with the keyboard, keep writing, fix
// a typo with Backspace, undo and redo, save, and re-open the saved file. Asserts on the document
// (the model, and the file the Save button produces) and on the DOM. Caret correctness is proven
// the way a user feels it: the NEXT keystroke lands where it belongs.
const L = require('./lib.cjs');

L.run('letter', '?doc=letter.docx', async (ctx, check) => {
  const { page } = ctx;
  let m = await L.model(ctx);
  check(
    'a new document from the template opens as one empty paragraph',
    JSON.stringify(L.bodyParas(m)) === '[""]',
    JSON.stringify(L.bodyParas(m)),
  );
  check('the DOM shows that paragraph', JSON.stringify(await L.domBodyParas(page)) === '[""]');

  await L.placeCaret(page, 0, 0);
  await L.type(page, 'Dear Ms. Smith,');
  await L.press(page, 'Enter');
  await L.type(page, 'Thank you for your letter of 1 March.');
  m = await L.model(ctx);
  const letter = ['Dear Ms. Smith,', 'Thank you for your letter of 1 March.'];
  check('heading and sentence are two paragraphs in the document', JSON.stringify(L.bodyParas(m)) === JSON.stringify(letter), JSON.stringify(L.bodyParas(m)));
  check('the DOM shows the same two paragraphs', JSON.stringify(await L.domBodyParas(page)) === JSON.stringify(letter), JSON.stringify(await L.domBodyParas(page)));

  // Bold the heading the way a user does: go to the top, select the line, Ctrl+B.
  await L.press(page, 'Control+Home');
  await L.press(page, 'Shift+End');
  const line = await L.domSel(page);
  check('Shift+End selects the heading line', line.text === 'Dear Ms. Smith,' && !line.collapsed, JSON.stringify(line));
  await L.press(page, 'Control+b');
  m = await L.model(ctx);
  const runs = m.blocks[0].runs.map((r) => [r.text, r.bold]);
  const typed = (p) => p.runs.filter((r) => r.text.length > 0).map((r) => [r.text, r.bold]);
  check('Ctrl+B bolds the heading in the document', runs.length > 0 && m.blocks[0].runs.filter((r) => r.text.length > 0).every((r) => r.bold === true), JSON.stringify(runs));
  check('Ctrl+B bolds the heading in the DOM', await page.$eval('.page > [data-block="0"]', (e) => e.innerHTML.includes('font-weight:bold')));
  const sel = await L.domSel(page);
  check('the selection stays on the heading after Ctrl+B', sel.text === 'Dear Ms. Smith,', JSON.stringify(sel));

  // Keep writing at the end of the letter.
  await L.press(page, 'Control+End');
  await L.type(page, ' I will come on Tuesday.');
  m = await L.model(ctx);
  check('the next sentence lands after the first one', L.bodyParas(m)[1] === `${letter[1]} I will come on Tuesday.`, JSON.stringify(L.bodyParas(m)));

  // Typo fix, then a change of mind: Backspace, undo, redo, undo — and the next keystroke
  // must land right after the restored '.'.
  const p1 = async () => (await L.bodyParas(await L.model(ctx)))[1];
  await L.press(page, 'Backspace');
  check('Backspace drops the full stop', (await p1()).endsWith('Tuesday'), await p1());
  await L.press(page, 'Control+z');
  check('undo brings the full stop back', (await p1()).endsWith('Tuesday.'), await p1());
  await L.press(page, 'Control+Shift+z');
  check('redo drops it again', (await p1()).endsWith('Tuesday'), await p1());
  await L.press(page, 'Control+z');
  await L.type(page, '!');
  const after = await p1();
  check('after undo the next keystroke lands after the restored text', after.endsWith('Tuesday.!'), after);
  check('the DOM shows that keystroke too', (await L.domBodyParas(page))[1] === after);

  // Undo and redo must bring the caret back to where the undone / redone edit happened —
  // mid-paragraph, where a caret clamped to the paragraph end is visible. Keyboard and toolbar
  // button are separate code paths; the next keystroke proves where the caret is.
  const s1 = after;
  const s2 = 'Thank you very for your letter of 1 March. I will come on Tuesday.!';
  await L.placeCaret(page, 1, 10);
  await L.press(page, 'Delete');
  check('Delete removes the character under the caret', (await p1()) === 'Thank you or your letter of 1 March. I will come on Tuesday.!', await p1());
  await L.press(page, 'Control+z');
  await L.type(page, 'very ');
  check('after undo (keyboard) the next keystroke lands where the edit was undone', (await p1()) === s2, await p1());

  await L.placeCaret(page, 1, 10);
  await L.press(page, 'Delete');
  await L.press(page, 'Control+z');
  await L.press(page, 'Control+Shift+z');
  await L.type(page, 'v');
  check('after redo (keyboard) the next keystroke lands where the edit was redone', (await p1()) === s2, await p1());

  await L.placeCaret(page, 1, 10);
  await L.press(page, 'Delete');
  await page.click('header button:has-text("Undo")');
  await L.press(page, 'Delete');
  check('after undo (toolbar) the next keystroke lands where the edit was undone', (await p1()) === 'Thank you ery for your letter of 1 March. I will come on Tuesday.!', await p1());
  await L.press(page, 'Control+z');
  await page.click('header button:has-text("Redo")');
  await L.type(page, 'v');
  check('after redo (toolbar) the next keystroke lands where the edit was redone', (await p1()) === s2, await p1());

  // Save with the real button and re-open the downloaded file.
  const saved = await L.saveAndReopen(ctx, 'letter-saved.docx');
  m = await L.model(ctx);
  const expected = [letter[0], s2];
  check('the saved file is a Word document', saved.length > 1000 && saved[0] === 0x50 && saved[1] === 0x4b, `${saved.length} B`);
  check('the saved file re-opens with the whole letter', JSON.stringify(L.bodyParas(m)) === JSON.stringify(expected), JSON.stringify(L.bodyParas(m)));
  check('the heading is still bold in the saved file', m.blocks[0].runs.filter((r) => r.text.length > 0).every((r) => r.bold === true), JSON.stringify(typed(m.blocks[0])));
  check('the DOM shows the re-opened letter', JSON.stringify(await L.domBodyParas(page)) === JSON.stringify(expected), JSON.stringify(await L.domBodyParas(page)));

  await L.press(page, 'Control+z');
  m = await L.model(ctx);
  check('undo right after re-opening leaves the document untouched', JSON.stringify(L.bodyParas(m)) === JSON.stringify(expected), JSON.stringify(L.bodyParas(m)));
});
