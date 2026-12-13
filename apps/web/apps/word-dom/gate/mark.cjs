// Flow 5 — "mark with the mouse" (AGENTS.md done gate): the browser's own selection, driven by a
// REAL pointer — mouse down, several moves, release — and by double-click, triple-click,
// Shift+Click and Ctrl+A, never by a programmatically placed Range. After every edit the flow
// asserts on the DOM selection AND on the model (wo_model): typing replaces exactly the dragged
// text, Ctrl+B bolds exactly the dragged range and nothing else, Undo restores the text and its
// formatting. Every check on the document and the DOM, never on #status.
//
// Measured browser facts this flow leans on (legion's Chromium, Playwright 1.65):
//   • selection.toString() separates block paragraphs the way innerText does — with "\n\n"
//     here — so a selection's expected text is the paragraph slices joined with that measured
//     separator (SEP); a triple-click may carry the same separator as a trailing boundary.
const L = require('./lib.cjs');

// The browser's own separator between block paragraphs in selection.toString() (measured: this
// Chromium exports selections like innerText — one newline for the block, one for the margin).
const SEP = '\n\n';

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

// `bold` per character of paragraph i, expanded from the model's runs — the exact footprint of a
// format edit, independent of how the runs happen to be split.
const charBold = (m, i) => m.blocks[i].runs.flatMap((r) => r.text.split('').map(() => r.bold === true));

// Both endpoints of a pointer gesture as viewport points, measured in ONE pass: bring the
// paragraphs into view first (a gesture must never scroll mid-stroke), then read each model
// offset as a collapsed Range over the paragraph's own text nodes — the same mapping the
// editor's caret uses.
async function targets(page, from, to) {
  return page.evaluate(({ from, to }) => {
    const p = (block) => document.querySelector(`.page > [data-block="${block}"]`);
    for (const [block] of [from, to]) {
      const el = p(block);
      if (!el) return null;
      const r = el.getBoundingClientRect();
      if (r.top < 0 || r.bottom > innerHeight) el.scrollIntoView({ block: 'center' });
    }
    const point = ([block, offset]) => {
      const tw = document.createTreeWalker(p(block), NodeFilter.SHOW_TEXT);
      let n;
      let seen = 0;
      while ((n = tw.nextNode())) {
        if (n.parentElement.classList.contains('marker')) continue;
        const plain = n.data.replace(/\u200B/g, '');
        if (seen + plain.length >= offset) {
          const domOff = offset - seen + (n.data[0] === '\u200B' ? 1 : 0);
          const r = document.createRange();
          r.setStart(n, domOff);
          r.collapse(true);
          const b = r.getBoundingClientRect();
          return { x: b.left + 1, y: b.top + b.height / 2 };
        }
        seen += plain.length;
      }
      return null;
    };
    const a = point(from);
    const b = point(to);
    if (!a || !b) return null;
    const ok = (q) => q.y > 0 && q.y < innerHeight;
    return { a, b, ok: ok(a) && ok(b) };
  }, { from, to });
}

// Drag like a person: press at `from`, several moves along the way, release at `to`.
async function drag(page, from, to) {
  const t = await targets(page, from, to);
  if (!t || !t.ok) throw new Error(`drag: endpoints out of view: ${JSON.stringify(t)}`);
  const { a, b } = t;
  const steps = 8;
  await page.mouse.move(a.x, a.y);
  await page.mouse.down();
  for (let i = 1; i <= steps; i++) {
    await page.mouse.move(a.x + ((b.x - a.x) * i) / steps, a.y + ((b.y - a.y) * i) / steps);
  }
  await page.mouse.up();
}

// Click at a model offset with a real mouse press — no selection left behind.
async function clickAtPoint(page, block, offset) {
  const t = await targets(page, [block, offset], [block, offset]);
  if (!t || !t.ok) throw new Error(`click: point out of view: ${JSON.stringify(t)}`);
  await page.mouse.click(t.a.x, t.a.y);
}

// Shift+Click at a model offset: the Shift key is REALLY held while the pointer moves to the
// point and presses and releases there (see the measured facts in the header).
async function shiftClickAtPoint(page, block, offset) {
  const t = await targets(page, [block, offset], [block, offset]);
  if (!t || !t.ok) throw new Error(`shift+click: point out of view: ${JSON.stringify(t)}`);
  await page.keyboard.down('Shift');
  await page.mouse.move(t.a.x, t.a.y);
  await page.mouse.down();
  await page.mouse.up();
  await page.keyboard.up('Shift');
}

async function flow(ctx, check) {
  const { page } = ctx;
  let m = await L.model(ctx);
  check(
    'the fixture opens with its eight plain paragraphs',
    JSON.stringify(L.bodyParas(m)) === JSON.stringify(ORIGINAL) &&
      JSON.stringify(await L.domBodyParas(page)) === JSON.stringify(ORIGINAL),
    JSON.stringify(L.bodyParas(m)),
  );

  // A drag inside one paragraph: press before "chapter", release after it.
  await drag(page, [1, 6], [1, 13]);
  const sel1 = await L.domSel(page);
  check('a drag inside a paragraph selects exactly that text', sel1.text === ORIGINAL[1].slice(6, 13) && !sel1.collapsed, JSON.stringify(sel1.text));

  // A drag across the paragraph border, downwards: from "rich" in the intro line to mid-"footer"
  // in the next line. The selection runs from the press to the release point.
  await drag(page, [4, 4], [5, 13]);
  const sel2 = await L.domSel(page);
  const want2 = `${ORIGINAL[4].slice(4)}${SEP}${ORIGINAL[5].slice(0, 13)}`;
  check(
    'a drag that ends in the next paragraph selects from the press to the release point',
    sel2.text === want2,
    `${JSON.stringify(sel2.text)} — expected ${JSON.stringify(want2)}`,
  );

  // The same across paragraphs, upwards: press in the TOC line, release back in the footer line.
  await drag(page, [6, 14], [5, 10]);
  const sel3 = await L.domSel(page);
  const want3 = `${ORIGINAL[5].slice(10)}${SEP}${ORIGINAL[6].slice(0, 14)}`;
  check(
    'a drag upwards across paragraphs selects the text in between',
    sel3.text === want3,
    `${JSON.stringify(sel3.text)} — expected ${JSON.stringify(want3)}`,
  );

  // Typing over a dragged selection replaces exactly the dragged text — in the model and in the
  // DOM, and nowhere else.
  await drag(page, [2, 6], [2, 13]);
  const sel4 = await L.domSel(page);
  await L.type(page, 'two');
  m = await L.model(ctx);
  const now = await L.domBodyParas(page);
  const untouched = [0, 1, 3, 4, 5, 6, 7].every((i) => now[i] === ORIGINAL[i]);
  check(
    'typing replaces exactly the dragged selection',
    sel4.text === ORIGINAL[2].slice(6, 13) && text(m, 2) === 'First two' && now[2] === 'First two' && untouched,
    `${JSON.stringify(sel4.text)} → model ${JSON.stringify(text(m, 2))}, dom ${JSON.stringify(now[2])}, rest ${untouched}`,
  );

  // Double-click selects one word. The boundary is the browser's: Windows Chrome also takes the
  // trailing space (paste.cjs precedent), legion's Chromium does not.
  await L.clickAt(page, 0, 6, { double: true });
  const sel5 = await L.domSel(page);
  check('double-click selects one word', sel5.text === 'beta' || sel5.text === 'beta ', JSON.stringify(sel5));

  // Triple-click selects the whole paragraph: the paragraph's own text, possibly with the
  // element-boundary newline(s) the browser adds when it ends the selection at the <p>
  // (one there, two on this Chromium). The raw value is in the detail.
  const t6 = await targets(page, [3, 5], [3, 5]);
  if (!t6 || !t6.ok) throw new Error(`triple-click: point out of view: ${JSON.stringify(t6)}`);
  await page.mouse.click(t6.a.x, t6.a.y, { clickCount: 3 });
  const sel6 = await L.domSel(page);
  check(
    'triple-click selects the whole paragraph',
    sel6.text === ORIGINAL[3] || sel6.text === `${ORIGINAL[3]}\n` || sel6.text === `${ORIGINAL[3]}${SEP}`,
    JSON.stringify(sel6.text),
  );

  // Shift+Click extends the selection from the anchor into the next paragraph.
  await clickAtPoint(page, 5, 2);
  await shiftClickAtPoint(page, 6, 20);
  const sel7 = await L.domSel(page);
  const want7 = `${ORIGINAL[5].slice(2)}${SEP}${ORIGINAL[6].slice(0, 20)}`;
  check(
    'Shift+Click extends the selection into the next paragraph',
    sel7.text === want7,
    `${JSON.stringify(sel7.text)} — expected ${JSON.stringify(want7)}`,
  );

  // Ctrl+A selects the whole document body: the eight paragraphs as the user sees them, from the
  // first to the last character and nothing more.
  await L.press(page, 'Control+a');
  const sel8 = await L.domSel(page);
  const want8 = [ORIGINAL[0], ORIGINAL[1], 'First two', ...ORIGINAL.slice(3)].join(SEP);
  check(
    'Ctrl+A selects the whole document body',
    sel8.text === want8 && !sel8.collapsed,
    `${sel8.text === want8 ? 'exact' : `${JSON.stringify(sel8.text.slice(0, 80))}… expected ${JSON.stringify(want8.slice(0, 80))}…`}`,
  );

  // Ctrl+B over a dragged range: exactly that range becomes bold, in the model per character and
  // in the DOM as one bold span — nothing before it, after it, or in another paragraph. (The
  // press must not land on the Ctrl+A selection: collapse with a click away from it first.)
  await clickAtPoint(page, 0, 0);
  await drag(page, [4, 4], [4, 16]);
  const sel9 = await L.domSel(page);
  await L.press(page, 'Control+b');
  m = await L.model(ctx);
  const wantBolds = ORIGINAL[4].split('').map((_, i) => i >= 4 && i < 16);
  const domBold = await page.$eval('[data-block="4"]', (el) =>
    [...el.querySelectorAll('span')]
      .filter((s) => s.style.fontWeight === 'bold')
      .map((s) => s.textContent),
  );
  const otherBold = m.blocks.flatMap((b, i) =>
    b.kind === 'paragraph' && i !== 4
      ? b.runs.filter((r) => r.bold === true).map((r) => [i, r.text])
      : [],
  );
  check(
    'Ctrl+B bolds exactly the dragged selection and nothing else',
    sel9.text === 'rich fixture' &&
      text(m, 4) === ORIGINAL[4] &&
      JSON.stringify(charBold(m, 4)) === JSON.stringify(wantBolds) &&
      JSON.stringify(domBold) === JSON.stringify(['rich fixture']) &&
      otherBold.length === 0,
    `${JSON.stringify(sel9.text)} runs ${JSON.stringify(m.blocks[4].runs.map((r) => [r.text, r.bold]))} dom ${JSON.stringify(domBold)} other ${JSON.stringify(otherBold)}`,
  );

  // Undo first takes the bold back — the formatting is exactly as before and the dragged
  // selection comes back with it — then the typed-over text of the earlier drag, down to the
  // selection that drag had made.
  await L.press(page, 'Control+z');
  m = await L.model(ctx);
  const noBold = ORIGINAL[4].split('').map(() => false);
  const fmtBack =
    text(m, 4) === ORIGINAL[4] && JSON.stringify(charBold(m, 4)) === JSON.stringify(noBold);
  const selBack = (await L.domSel(page)).text === 'rich fixture';
  for (let i = 0; i < 4; i++) await L.press(page, 'Control+z');
  m = await L.model(ctx);
  const textBack = text(m, 2) === ORIGINAL[2] && (await L.domSel(page)).text === 'chapter';
  check(
    "Undo restores the dragged selection's text and formatting",
    fmtBack && selBack && textBack,
    `formatting ${fmtBack}, selection ${selBack}, text ${textBack} — ${JSON.stringify(text(m, 2))} ${JSON.stringify(await L.domSel(page))}`,
  );
}

L.run('mark', '?doc=rich-fixture.docx', flow);
