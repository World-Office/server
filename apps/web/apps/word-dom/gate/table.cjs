// Flow 3 — "edit a table cell" (AGENTS.md done gate): the real demo document and its 6×3 table.
// Click into cells with the mouse, type, type over a selected word, bold, Enter and Backspace
// inside a cell — every check on the document (wo_model) and the DOM, never on #status.
const L = require('./lib.cjs');

const T = 10; // the table's block index in demo.docx
const GRID = [
  ['Format', 'Richtung', 'Vertrag'],
  ['Format', 'Richtung', 'Vertrag'],
  ['DOCX', 'lesen + schreiben', 'F-1xx'],
  ['XLSX', 'lesen + schreiben', 'F-2xx'],
  ['PPTX', 'lesen + schreiben', 'F-3xx'],
  ['PDF', 'Export', 'F-403'],
];
const gridOf = (m) => m.blocks[T].rows.map((r) => r.cells.map((c) => c.paragraphs.map(L.paraText).join('|')));
const boldIn = (m, r, c) => m.blocks[T].rows[r].cells[c].paragraphs[0].runs.filter((x) => x.text).map((x) => [x.text, x.bold]);

async function flow(ctx, check) {
  const { page } = ctx;
  let m = await L.model(ctx);
  const opened = L.bodyParas(m);
  check('the demo document opens with its table', m.blocks.length === 15 && m.blocks[T].kind === 'table' && JSON.stringify(gridOf(m)) === JSON.stringify(GRID), JSON.stringify(gridOf(m)).slice(0, 160));
  check('the DOM shows every cell', JSON.stringify(await L.domCells(page, T)) === JSON.stringify(GRID.flat()), JSON.stringify(await L.domCells(page, T)).slice(0, 160));

  // Click into a cell with the mouse and keep typing.
  await L.clickAt(page, 0, 'lesen + schreiben'.length, { cell: [T, 3, 1] });
  await L.type(page, ' und drucken');
  m = await L.model(ctx);
  check('a click puts the caret in the cell and typing lands there', gridOf(m)[3][1] === 'lesen + schreiben und drucken', gridOf(m)[3][1]);
  check('the DOM shows the typed cell', (await L.domCells(page, T))[3 * 3 + 1] === 'lesen + schreiben und drucken');

  // Typing over a selected word inside a cell.
  await L.clickAt(page, 0, 2, { cell: [T, 5, 1], double: true });
  const sel = (await L.domSel(page)).text;
  check('double-click selects "Export" in the cell', sel.trim() === 'Export', JSON.stringify(sel));
  await L.type(page, 'Druck');
  m = await L.model(ctx);
  check('typing over the selected word replaces it', gridOf(m)[5][1] === 'Druck', gridOf(m)[5][1]);
  for (let i = 0; i < 'Druck'.length + 1; i++) await L.press(page, 'Control+z');
  m = await L.model(ctx);
  check('undo brings "Export" and its selection back', gridOf(m)[5][1] === 'Export' && (await L.domSel(page)).text === sel, `${gridOf(m)[5][1]} ${JSON.stringify(await L.domSel(page))}`);
  await L.type(page, 'Druck');

  // Bold inside a cell: Home, Shift+End, Ctrl+B.
  await L.clickAt(page, 0, 2, { cell: [T, 2, 0] });
  await L.press(page, 'Home');
  await L.press(page, 'Shift+End');
  await L.press(page, 'Control+b');
  m = await L.model(ctx);
  check('Ctrl+B bolds inside the cell', boldIn(m, 2, 0).length > 0 && boldIn(m, 2, 0).every(([, bold]) => bold === true), JSON.stringify(boldIn(m, 2, 0)));
  check('the DOM shows the bold cell', await page.$eval(`.page > [data-block="${T}"] [data-cell="2:0"]`, (e) => e.innerHTML.includes('font-weight:bold')));

  // Enter inside a cell adds a paragraph to that cell; undo brings the caret back to the split.
  await L.clickAt(page, 0, 1, { cell: [T, 4, 2] });
  await L.press(page, 'Enter');
  m = await L.model(ctx);
  check('Enter inside a cell splits the cell paragraph, not the document', m.blocks.length === 15 && JSON.stringify(L.cellParas(m, T, 4, 2)) === JSON.stringify(['F', '-3xx']), JSON.stringify(L.cellParas(m, T, 4, 2)));
  check('the DOM shows both cell paragraphs', JSON.stringify(await L.domCellParas(page, T, 4, 2)) === JSON.stringify(['F', '-3xx']), JSON.stringify(await L.domCellParas(page, T, 4, 2)));
  await L.press(page, 'Control+z');
  m = await L.model(ctx);
  await L.type(page, 'X');
  m = await L.model(ctx);
  check('after undo the caret is back at the split point inside the cell', JSON.stringify(L.cellParas(m, T, 4, 2)) === JSON.stringify(['FX-3xx']), JSON.stringify(L.cellParas(m, T, 4, 2)));
  await L.press(page, 'Control+z');

  // Backspace at the start of a cell paragraph joins it with the one before, inside the cell.
  await L.press(page, 'Enter');
  await L.press(page, 'Backspace');
  m = await L.model(ctx);
  check('Backspace at the start of the second cell paragraph joins them', JSON.stringify(L.cellParas(m, T, 4, 2)) === JSON.stringify(['F-3xx']), JSON.stringify(L.cellParas(m, T, 4, 2)));

  // Everything else is as it was.
  const expected = GRID.map((row, r) => row.map((t, c) => (r === 3 && c === 1 ? 'lesen + schreiben und drucken' : r === 5 && c === 1 ? 'Druck' : t)));
  m = await L.model(ctx);
  check('the other cells are untouched', JSON.stringify(gridOf(m)) === JSON.stringify(expected), JSON.stringify(gridOf(m)).slice(0, 200));
  check('and the paragraphs outside the table too', JSON.stringify(L.bodyParas(m)) === JSON.stringify(opened), JSON.stringify(L.bodyParas(m)).slice(0, 160));

  // Save, then re-open the downloaded file.
  await L.saveAndReopen(ctx, 'table-saved.docx');
  m = await L.model(ctx);
  check('the saved document re-opens with the cell edits', m.blocks.length === 15 && JSON.stringify(gridOf(m)) === JSON.stringify(expected), JSON.stringify(gridOf(m)).slice(0, 200));
  check('bold survives the save', boldIn(m, 2, 0).every(([, bold]) => bold === true), JSON.stringify(boldIn(m, 2, 0)));
  check('and the rest of the document is still there', JSON.stringify(L.bodyParas(m)) === JSON.stringify(opened), JSON.stringify(L.bodyParas(m)).slice(0, 160));
}

L.run('table', '?doc=demo.docx', flow);
