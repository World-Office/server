// Flow "itable" — Insert › Table, driving a real browser like the other flows. A person puts
// the caret at the end of a paragraph, opens the Insert tab, picks 3 × 3 from the Table
// button's size picker — and an EMPTY 3 × 3 table sits right where the caret was, the caret is
// in its first cell and typing lands there; the page lays the table out as a grid (three
// columns beside each other, three rows below each other, visible borders); and the table is
// in the file Save produces and comes back on re-opening it. Every check asserts on the model
// (wo_model / wo_caret) and on the DOM as the browser lays it out (getBoundingClientRect,
// getComputedStyle), never on a status string.
const path = require('path');
const L = require('./lib.cjs');

// The Insert tab of the tab strip (a `.tab` like File / Home / View).
const insertTab = (page) => page.locator('.tabs .tab', { hasText: /^Insert$/ });

// What the page paints for the cells of table `T`: every cell's box, its borders, and the
// table's own box against the page's.
const grid = (page, T) =>
  page.$eval(`.page > [data-block="${T}"]`, (table) => {
    const box = (el) => {
      const r = el.getBoundingClientRect();
      return { l: r.left, t: r.top, r: r.right, b: r.bottom, w: r.width, h: r.height };
    };
    const rows = [...table.querySelectorAll('tr')].map((tr) =>
      [...tr.querySelectorAll('td')].map((td) => {
        const cs = getComputedStyle(td);
        return {
          ...box(td),
          border: [cs.borderTopStyle, cs.borderTopWidth, cs.borderLeftStyle, cs.borderLeftWidth, cs.borderTopColor],
          text: td.textContent.replace(/\u200B/g, ''),
        };
      }),
    );
    const page = document.querySelector('.page');
    const cs = getComputedStyle(page);
    const pr = page.getBoundingClientRect();
    return {
      tag: table.tagName,
      display: getComputedStyle(table).display,
      rows,
      table: box(table),
      // The page's content box: its padding is the margin the text flows in.
      content: { l: pr.left + parseFloat(cs.paddingLeft), r: pr.right - parseFloat(cs.paddingRight) },
    };
  });

const beside = (a, b) => Math.abs(a.t - b.t) <= 1 && a.r <= b.l + 1 && a.l < b.l;
const below = (a, b) => Math.abs(a.l - b.l) <= 1 && a.b <= b.t + 1 && a.t < b.t;
const bordered = (c) => c.border[0] === 'solid' && c.border[1] === '1px' && c.border[2] === 'solid' && c.border[3] === '1px' && c.border[4] !== 'rgba(0, 0, 0, 0)' && c.border[4] !== 'transparent';

// An empty 3 × 3 table in the model: three rows of three one-cell-spanning cells, each one
// paragraph, with `cell(r, c)` the text of cell (r, c).
const isGrid = (t, rows, cols, cell = () => '') =>
  !!t && t.kind === 'table' && t.rows.length === rows
  && t.rows.every((r, ri) => r.cells.length === cols && r.cells.every((c, ci) => c.column_span === 1 && c.row_span === 1
    && c.paragraphs.length === 1 && L.paraText(c.paragraphs[0]) === cell(ri, ci)));

L.run('itable', '?doc=demo.docx', async (ctx, check) => {
  const { page } = ctx;
  await page.waitForTimeout(200);
  const before = await L.model(ctx);
  // A plain body paragraph near the end of demo.docx (its table is block 10), with text, so
  // the caret is at its END and the table must land between it and the paragraph after it.
  const AT = before.blocks.findIndex((b, i) => i > 10 && b.kind === 'paragraph' && L.paraText(b).length > 10 && !b.style_id);
  const AFTER = AT + 1;
  const T = AT + 1; // the new table's block index
  const atText = L.paraText(before.blocks[AT]);
  const afterText = L.paraText(before.blocks[AFTER]);

  // ── the Insert tab: a Table button that opens a size picker ──────────────────────────────
  await L.placeCaret(page, AT, atText.length);
  await page.waitForTimeout(100);
  await insertTab(page).click();
  await page.waitForTimeout(100);
  const tab = await page.evaluate(() => {
    const tabs = [...document.querySelectorAll('.tabs .tab')];
    const t = tabs.find((e) => e.textContent.trim() === 'Insert');
    if (!t) return { there: false, names: tabs.map((e) => e.textContent.trim()) };
    const tr = t.getBoundingClientRect();
    const others = tabs.filter((e) => e !== t).map((e) => e.getBoundingClientRect());
    return {
      there: true,
      names: tabs.map((e) => e.textContent.trim()),
      visible: tr.width > 0 && tr.height > 0,
      focusable: t.tabIndex >= 0,
      selected: t.getAttribute('aria-pressed') === 'true' || t.getAttribute('aria-selected') === 'true',
      inRow: others.every((o) => Math.abs(o.top - tr.top) <= 1 && (o.right <= tr.left + 1 || o.left >= tr.right - 1)),
      name: (t.getAttribute('aria-label') || t.textContent || '').trim(),
    };
  });
  const btn = await page.evaluate(() => {
    const g = [...document.querySelectorAll('[role="group"]')].find((e) => e.getAttribute('aria-label') === 'Tables');
    const b = g && g.querySelector('button[aria-label="Table"]');
    if (!b) return { there: false };
    const svg = b.querySelector('svg');
    const r = svg ? svg.getBoundingClientRect() : null;
    const gr = g.getBoundingClientRect();
    const br = b.getBoundingClientRect();
    const cap = g.querySelector('.caption');
    return {
      there: true,
      visible: b.getClientRects().length > 0 && br.width > 0,
      icon: r ? [Math.round(r.width), Math.round(r.height)] : null,
      currentColor: svg ? svg.outerHTML.includes('currentColor') : false,
      label: (b.querySelector('.lbl') || b).textContent.trim(),
      caption: cap ? cap.textContent.trim() : '',
      insidePanel: gr.right <= g.parentElement.getBoundingClientRect().right + 1,
    };
  });
  // Opening the picker must not move the caret out of the document.
  await page.getByRole('button', { name: 'Table', exact: true }).click();
  await page.waitForTimeout(150);
  const caretKept = await L.call(ctx, 'wo_caret');
  const picker = await page.evaluate(() => {
    const p = document.querySelector('.tpick');
    if (!p) return { there: false };
    const r = p.getBoundingClientRect();
    const b = document.querySelector('button[aria-label="Table"]').getBoundingClientRect();
    const cells = [...p.querySelectorAll('[role="gridcell"]')];
    const cr = cells[0].getBoundingClientRect();
    return {
      there: true,
      visible: r.width > 0 && r.height > 0 && getComputedStyle(p).visibility !== 'hidden',
      rows: new Set(cells.map((c) => c.getAttribute('aria-rowindex'))).size,
      cols: new Set(cells.map((c) => c.getAttribute('aria-colindex'))).size,
      cell: [Math.round(cr.width), Math.round(cr.height)],
      underButton: r.top >= b.bottom - 1 && Math.abs(r.left - b.left) <= 2,
      has33: !!p.querySelector('[aria-label="3 × 3 table"]'),
      caption: (p.querySelector('.tcap') || p).textContent.trim(),
    };
  });
  // Hovering the 3 × 3 cell lights the 3 × 3 corner up and the caption names the size.
  await page.hover('.tpick [aria-label="3 × 3 table"]');
  await page.waitForTimeout(100);
  const hover = await page.evaluate(() => ({
    lit: document.querySelectorAll('.tpick [role="gridcell"].lit').length,
    caption: (document.querySelector('.tpick .tcap') || {}).textContent.trim(),
  }));
  check(
    'the Insert tab has a Table button with a size picker',
    tab.there && tab.visible && tab.focusable && tab.selected && tab.inRow && tab.name === 'Insert'
      && tab.names.includes('File') && tab.names.includes('Home') && tab.names.includes('View')
      && btn.there && btn.visible && btn.icon && btn.icon[0] >= 16 && btn.icon[0] <= 20 && btn.icon[1] >= 16 && btn.icon[1] <= 20
      && btn.currentColor && btn.label === 'Table' && btn.caption === 'Tables' && btn.insidePanel
      && picker.there && picker.visible && picker.rows >= 3 && picker.cols >= 3 && picker.cell[0] >= 10 && picker.cell[1] >= 10
      && picker.underButton && picker.has33 && hover.lit === 9 && hover.caption === '3 × 3 Table'
      && caretKept === `${AT}:${atText.length}`,
    JSON.stringify({ tab, btn, picker, hover, caretKept }),
  );

  // ── pick 3 × 3: an empty table lands where the caret was ─────────────────────────────────
  await page.click('.tpick [aria-label="3 × 3 table"]');
  await page.waitForTimeout(150);
  let m = await L.model(ctx);
  const t = m.blocks[T];
  const pickerGone = await page.evaluate(() => !document.querySelector('.tpick'));
  const domTds = await L.domCells(page, T);
  const parasAround = await page.$$eval(`.page > [data-block="${AT}"], .page > [data-block="${T + 1}"]`, (els) =>
    els.map((e) => [e.tagName, e.getAttribute('data-block'), e.textContent.replace(/\u200B/g, '')]),
  );
  check(
    'inserting a 3x3 table at the caret puts an empty table with three rows and three columns into the document',
    m.blocks.length === before.blocks.length + 1 && isGrid(t, 3, 3)
      && L.paraText(m.blocks[AT]) === atText && L.paraText(m.blocks[T + 1]) === afterText
      && pickerGone
      && domTds.length === 9 && domTds.every((x) => x === '')
      && JSON.stringify(parasAround) === JSON.stringify([['P', String(AT), atText], ['P', String(T + 1), afterText]]),
    JSON.stringify({ blocks: m.blocks.length, kind: t && t.kind, rows: t && t.rows.length, domTds, parasAround, pickerGone }),
  );

  // ── the caret is in the first cell: typing lands there ────────────────────────────────────
  const where = await L.call(ctx, 'wo_caret');
  const focused = await page.evaluate(() => document.activeElement && document.activeElement.classList.contains('page'));
  const selInCell = await page.evaluate(() => {
    const n = getSelection().getRangeAt(0).startContainer;
    const td = n.parentElement && n.parentElement.closest('td');
    return td ? td.getAttribute('data-cell') : null;
  });
  await L.type(page, 'Cell one');
  await page.waitForTimeout(100);
  m = await L.model(ctx);
  const typed = L.cellParas(m, T, 0, 0);
  check(
    'typing right after the insert lands in the first cell of the new table',
    where === `${T}:0:0:0:0` && focused && selInCell === '0:0'
      && JSON.stringify(typed) === JSON.stringify(['Cell one']) && isGrid(m.blocks[T], 3, 3, (r, c) => (r === 0 && c === 0 ? 'Cell one' : ''))
      && L.paraText(m.blocks[AT]) === atText && L.paraText(m.blocks[T + 1]) === afterText
      && JSON.stringify(await L.domCellParas(page, T, 0, 0)) === JSON.stringify(['Cell one'])
      && (await L.call(ctx, 'wo_caret')) === `${T}:0:0:0:8`,
    JSON.stringify({ where, focused, selInCell, typed, caret: await L.call(ctx, 'wo_caret') }),
  );

  // ── the layout: three columns beside each other, three rows below each other ──────────────
  const g = await grid(page, T);
  const [r0, r1, r2] = g.rows;
  const columns = g.rows.length === 3 && g.rows.every((r) => r.length === 3)
    && below(r0[0], r1[0]) && below(r1[0], r2[0]) && below(r0[1], r1[1]) && below(r1[1], r2[1]) && below(r0[2], r1[2]) && below(r1[2], r2[2])
    && beside(r0[0], r0[1]) && beside(r0[1], r0[2]) && beside(r1[0], r1[1]) && beside(r1[1], r1[2]) && beside(r2[0], r2[1]) && beside(r2[1], r2[2])
    && r0.every((c) => Math.abs(c.t - r0[0].t) <= 1) && r1.every((c) => Math.abs(c.t - r1[0].t) <= 1) && r2.every((c) => Math.abs(c.t - r2[0].t) <= 1)
    && [0, 1, 2].every((c) => Math.abs(r0[c].l - r1[c].l) <= 1 && Math.abs(r1[c].l - r2[c].l) <= 1);
  const sized = g.rows.flat().every((c) => c.w >= 30 && c.h >= 14);
  const borders = g.rows.flat().every(bordered);
  const neighbours = await page.evaluate(({ AT, T }) => {
    const box = (sel) => document.querySelector(sel).getBoundingClientRect();
    const above = box(`.page > [data-block="${AT}"]`);
    const below = box(`.page > [data-block="${T + 1}"]`);
    const t = box(`.page > [data-block="${T}"]`);
    return { aboveBottom: above.bottom, tableTop: t.top, tableBottom: t.bottom, belowTop: below.top };
  }, { AT, T });
  check(
    'the page lays the new table out as three columns beside each other and three rows below each other',
    g.tag === 'TABLE' && g.display === 'table' && columns && sized && borders
      && g.table.l >= g.content.l - 1 && g.table.r <= g.content.r + 1
      && neighbours.aboveBottom <= neighbours.tableTop + 1 && neighbours.tableBottom <= neighbours.belowTop + 1,
    JSON.stringify({ g, neighbours }),
  );

  // ── Undo / Redo (not in the manifest): the table goes as one edit and comes back ─────────
  for (let i = 0; i < 8; i++) await L.press(page, 'Control+z');
  await L.press(page, 'Control+z');
  await page.waitForTimeout(150);
  m = await L.model(ctx);
  const undone = m.blocks.length === before.blocks.length && L.bodyParas(m).join('\n') === L.bodyParas(before).join('\n')
    && (await L.call(ctx, 'wo_caret')) === `${AT}:${atText.length}`;
  // The page had one table before (demo.docx's own): the new one is gone, not just moved.
  const tableGone = (await page.$$('.page > table[data-block]')).length === 1
    && (await page.$$('.page > [data-block]')).length === before.blocks.length;
  for (let i = 0; i < 9; i++) await L.press(page, 'Control+Shift+z');
  await page.waitForTimeout(150);
  m = await L.model(ctx);
  const redone = m.blocks.length === before.blocks.length + 1 && isGrid(m.blocks[T], 3, 3, (r, c) => (r === 0 && c === 0 ? 'Cell one' : ''))
    && JSON.stringify(await L.domCells(page, T)) === JSON.stringify(['Cell one', '', '', '', '', '', '', '', '']);
  check('Undo removes the table and puts the caret back where it was, Redo brings the table and its text back', undone && tableGone && redone, JSON.stringify({ undone, tableGone, redone }));

  // ── Save → reopen: the table is in the file and comes back ───────────────────────────────
  const saved = await L.saveAndReopen(ctx, 'itable-saved.docx');
  await page.waitForTimeout(200);
  m = await L.model(ctx);
  const documentXml = L.zipEntry(saved, 'word/document.xml') || '';
  const typedAt = documentXml.indexOf('Cell one');
  const tblStart = typedAt > 0 ? documentXml.lastIndexOf('<w:tbl>', typedAt) : -1;
  const ours = tblStart >= 0 ? documentXml.slice(tblStart, documentXml.indexOf('</w:tbl>', tblStart) + 8) : '';
  const reopenedDom = await page.evaluate((T) => {
    const table = document.querySelector(`.page > [data-block="${T}"]`);
    if (!table) return null;
    const tds = [...table.querySelectorAll('td')];
    const cs = getComputedStyle(tds[0]);
    return {
      tds: tds.length,
      rows: table.querySelectorAll('tr').length,
      border: cs.borderTopStyle + ' ' + cs.borderTopWidth,
      first: tds[0].textContent.replace(/\u200B/g, ''),
      beside: (() => { const a = tds[0].getBoundingClientRect(), b = tds[1].getBoundingClientRect(); return Math.abs(a.top - b.top) <= 1 && a.right <= b.left + 1; })(),
    };
  }, T);
  const demoT = before.blocks.findIndex((b) => b.kind === 'table');
  const demoGrid = (md) => md.blocks[demoT].rows.map((r) => r.cells.map((c) => c.paragraphs.map(L.paraText).join('|')).join(' / '));
  check(
    'the inserted table survives Save and reopening the downloaded document',
    m.blocks.length === before.blocks.length + 1 && isGrid(m.blocks[T], 3, 3, (r, c) => (r === 0 && c === 0 ? 'Cell one' : ''))
      && L.bodyParas(m).join('\n') === L.bodyParas(before).join('\n') && JSON.stringify(demoGrid(m)) === JSON.stringify(demoGrid(before))
      && ours.includes('<w:tblGrid><w:gridCol') && (ours.match(/<w:tr>/g) || []).length === 3 && (ours.match(/<w:tc>/g) || []).length === 9
      && ours.includes('<w:tblBorders>') && ours.includes('<w:tcW w:w="') && ours.includes('>Cell one<')
      && !!reopenedDom && reopenedDom.tds === 9 && reopenedDom.rows === 3 && reopenedDom.first === 'Cell one'
      && reopenedDom.border === 'solid 1px' && reopenedDom.beside,
    JSON.stringify({ blocks: m.blocks.length, ours: ours.slice(0, 300), reopenedDom }),
  );
});
