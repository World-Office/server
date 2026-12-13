// Flow "layout" — the Layout tab: Margins (Normal, Wide), Orientation (Portrait, Landscape)
// and Size (A4, Letter), driving a real browser like the other flows. A person picks a
// choice and the PAGE follows — its width, its height and the margins the text flows in
// change as Word lays them out (96 dpi: 1440 twips to the inch, 96 px to the inch, so a
// twip is 1/15 px; A4 is 794 × 1123 px, Letter 816 × 1056 px, Normal margins 96 px, Wide
// 192 px) — and the document follows: w:pgSz / w:pgMar in the model, and in the file the
// Save button produces, re-opened. Every check asserts on the DOM as the browser paints it
// (getBoundingClientRect, getComputedStyle) and on the model (wo_model), never on a status
// string.
const L = require('./lib.cjs');

// The Layout tab of the tab strip (a `.tab` like Insert).
const layoutTab = (page) => page.locator('.tabs .tab', { hasText: /^Layout$/ });

// Word's numbers, in twips: the papers in portrait, the margin presets.
const PAPERS = { A4: [11906, 16838], Letter: [12240, 15840] };
const MARGINS = { Normal: 1440, Wide: 2880 };
const px = (twips) => twips / 15; // 96 dpi
const near = (a, b, tol = 1) => a !== null && Math.abs(a - b) <= tol;

// The first sheet as the browser paints it: its box, its padding (the margins the text
// flows in), where the text starts, and the host's width (the contenteditable, centred).
const sheet = (page) =>
  page.evaluate(() => {
    const s = document.querySelector('.page.sheet');
    const r = s.getBoundingClientRect();
    const cs = getComputedStyle(s);
    const p = document.querySelector('.page > [data-block="0"]');
    const span = p && p.querySelector('span:not(.marker)');
    return {
      w: r.width,
      h: r.height,
      padL: parseFloat(cs.paddingLeft),
      padT: parseFloat(cs.paddingTop),
      padR: parseFloat(cs.paddingRight),
      padB: parseFloat(cs.paddingBottom),
      textLeft: span ? span.getBoundingClientRect().left - r.left : null,
      style: s.getAttribute('style'),
      hostW: document.querySelector('.page').getBoundingClientRect().width,
    };
  });

// The page geometry the model carries: w:pgSz and w:pgMar of the body's sectPr, in twips.
const geometry = (md) => {
  const raw = md.raw_sect_pr || '';
  const sz = (raw.match(/<w:pgSz[^>]*>/) || [''])[0];
  const mar = (raw.match(/<w:pgMar[^>]*>/) || [''])[0];
  const num = (s, a) => {
    const m = s.match(new RegExp(`w:${a}="(-?\\d+)"`));
    return m ? Number(m[1]) : null;
  };
  const orient = (sz.match(/w:orient="(\w+)"/) || [])[1] || null;
  return {
    w: num(sz, 'w'),
    h: num(sz, 'h'),
    orient,
    top: num(mar, 'top'),
    bottom: num(mar, 'bottom'),
    left: num(mar, 'left'),
    right: num(mar, 'right'),
    header: num(mar, 'header'),
    footer: num(mar, 'footer'),
  };
};

// The Layout tab's three groups: visible, with their caption underneath, and their buttons
// — each an icon (16–20 px, currentColor) with a name, and which ones show pressed.
const groups = (page) =>
  page.evaluate(() =>
    ['Margins', 'Orientation', 'Size'].map((name) => {
      const g = [...document.querySelectorAll('#panel-layout [role="group"]')].find((e) => e.getAttribute('aria-label') === name);
      if (!g) return { name, there: false };
      const cap = g.querySelector('.caption');
      const btns = g.querySelector('.btns');
      const buttons = [...g.querySelectorAll('button')].map((b) => {
        const svg = b.querySelector('svg');
        const r = svg && svg.getBoundingClientRect();
        return {
          name: b.getAttribute('aria-label'),
          visible: b.getClientRects().length > 0 && b.getBoundingClientRect().width > 0,
          icon: r ? [Math.round(r.width), Math.round(r.height)] : null,
          currentColor: svg ? (svg.outerHTML.includes('currentColor') ? 1 : 0) : 0,
          pressed: b.getAttribute('aria-pressed'),
        };
      });
      const cr = cap && cap.getBoundingClientRect();
      const br = btns && btns.getBoundingClientRect();
      return {
        name,
        there: true,
        visible: g.getClientRects().length > 0,
        caption: cap ? cap.textContent.trim() : '',
        captionBelow: !!(cr && br) && cr.top >= br.bottom - 2,
        buttons,
      };
    }),
  );

const pressed = (page, name) => page.locator(`#panel-layout button[aria-label="${name}"]`).getAttribute('aria-pressed');
const pick = (page, name) => page.locator(`#panel-layout button[aria-label="${name}"]`).click();

const layoutPressed = async (page, margins, orientation, size) => {
  const names = [
    ['Normal', margins === 'Normal'],
    ['Wide', margins === 'Wide'],
    ['Portrait', orientation === 'Portrait'],
    ['Landscape', orientation === 'Landscape'],
    ['A4', size === 'A4'],
    ['Letter', size === 'Letter'],
  ];
  const got = {};
  for (const [name, want] of names) got[name] = await pressed(page, name);
  return names.every(([name, want]) => got[name] === (want ? 'true' : 'false')) ? got : null;
};

// Does the painted sheet follow a geometry: the box (width/height, the min-height is the
// page's height while the text is short), the four paddings, the host's width, and where
// the text starts.
const follows = (s, g) =>
  near(s.w, px(g.w)) && near(s.h, px(g.h)) && near(s.hostW, px(g.w))
  && near(s.padL, px(g.left)) && near(s.padR, px(g.right)) && near(s.padT, px(g.top)) && near(s.padB, px(g.bottom))
  && near(s.textLeft, px(g.left));

const expected = (paper, orientation, margin) => {
  const [pw, ph] = PAPERS[paper];
  return orientation === 'Landscape'
    ? { w: ph, h: pw, orient: 'landscape', top: MARGINS[margin], bottom: MARGINS[margin], left: MARGINS[margin], right: MARGINS[margin] }
    : { w: pw, h: ph, orient: 'portrait', top: MARGINS[margin], bottom: MARGINS[margin], left: MARGINS[margin], right: MARGINS[margin] };
};
const sameGeometry = (g, e) => ['w', 'h', 'top', 'bottom', 'left', 'right'].every((k) => g[k] === e[k]);

L.run('layout', '?doc=letter.docx', async (ctx, check) => {
  const { page } = ctx;
  await page.waitForTimeout(200);
  let m = await L.model(ctx);
  const g0 = geometry(m);
  // A sentence to see the margins move.
  await L.placeCaret(page, 0, 0);
  await L.type(page, 'The page follows the Layout tab.');
  // The blank template is a Letter page at Normal margins in Word's portrait spelling (no
  // w:orient): the page shows its paper — 816 × 1056 px — and, until the Layout tab writes
  // the setup, the page's own default margins (the look the template always had).
  const s0 = await sheet(page);
  check(
    'the page shows the opened document as Word lays it out (extra, not in the manifest)',
    sameGeometry(g0, expected('Letter', 'Portrait', 'Normal')) && g0.orient === null && g0.header === 720
      && near(s0.w, 816) && near(s0.h, 1056) && near(s0.hostW, 816) && near(s0.textLeft, 120, 1) && near(s0.padT, 96, 1),
    JSON.stringify({ g0, s0 }),
  );
  await layoutTab(page).click();
  await page.waitForTimeout(120);

  // ── the tab's furniture ───────────────────────────────────────────────────────────────────
  const gs = await groups(page);
  const names = { Margins: ['Normal', 'Wide'], Orientation: ['Portrait', 'Landscape'], Size: ['A4', 'Letter'] };
  const bad = gs.filter(
    (x) => !x.there || !x.visible || x.caption !== x.name || !x.captionBelow
      || JSON.stringify(x.buttons.map((b) => b.name)) !== JSON.stringify(names[x.name])
      || x.buttons.some((b) => !b.visible || !b.icon || b.icon[0] < 16 || b.icon[0] > 20 || b.icon[1] < 16 || b.icon[1] > 20 || !b.currentColor),
  );
  const fits = await page.evaluate(() => {
    const r = document.querySelector('.ribbon');
    const h = document.querySelector('header');
    const root = document.scrollingElement;
    return { ribbon: [r.scrollWidth, r.clientWidth], header: [h.scrollWidth, h.clientWidth], pageWide: root.scrollWidth > root.clientWidth, win: window.innerWidth };
  });
  const shown = await layoutPressed(page, 'Normal', 'Portrait', 'Letter');
  check(
    'the Layout tab has Margins, Orientation and Size',
    bad.length === 0 && fits.ribbon[0] <= fits.ribbon[1] && fits.header[0] <= fits.header[1] && !fits.pageWide && !!shown,
    JSON.stringify({ gs, fits, shown }),
  );

  // ── Orientation: Landscape turns the page sideways, Portrait turns it back ───────────────
  await pick(page, 'Landscape');
  await page.waitForTimeout(120);
  let s = await sheet(page);
  m = await L.model(ctx);
  let g = geometry(m);
  const landscape = follows(s, expected('Letter', 'Landscape', 'Normal')) && sameGeometry(g, expected('Letter', 'Landscape', 'Normal')) && g.orient === 'landscape'
    && s.w > s.h && (await layoutPressed(page, 'Normal', 'Landscape', 'Letter')) && L.bodyParas(m)[0] === 'The page follows the Layout tab.';
  const sideways = s;
  await pick(page, 'Portrait');
  await page.waitForTimeout(120);
  s = await sheet(page);
  m = await L.model(ctx);
  g = geometry(m);
  const portrait = follows(s, expected('Letter', 'Portrait', 'Normal')) && sameGeometry(g, expected('Letter', 'Portrait', 'Normal')) && g.orient === 'portrait'
    && (await layoutPressed(page, 'Normal', 'Portrait', 'Letter'));
  check(
    'Landscape turns the page sideways and Portrait turns it back',
    landscape && portrait && sideways.w > 1000 && Math.abs(sideways.w - s.h) < 1 && Math.abs(sideways.h - s.w) < 1,
    JSON.stringify({ sideways, after: s, landscape, portrait }),
  );

  // ── Margins: Wide moves the text inward, Normal puts it back ──────────────────────────────
  const normal = await sheet(page);
  await pick(page, 'Wide');
  await page.waitForTimeout(120);
  s = await sheet(page);
  m = await L.model(ctx);
  g = geometry(m);
  const wide = follows(s, expected('Letter', 'Portrait', 'Wide')) && sameGeometry(g, expected('Letter', 'Portrait', 'Wide'))
    && s.textLeft > normal.textLeft + 90 && (await layoutPressed(page, 'Wide', 'Portrait', 'Letter'));
  const wideS = s;
  await pick(page, 'Normal');
  await page.waitForTimeout(120);
  s = await sheet(page);
  m = await L.model(ctx);
  g = geometry(m);
  const back = follows(s, expected('Letter', 'Portrait', 'Normal')) && sameGeometry(g, expected('Letter', 'Portrait', 'Normal'))
    && Math.abs(s.textLeft - normal.textLeft) < 0.5 && (await layoutPressed(page, 'Normal', 'Portrait', 'Letter'));
  check(
    'Wide margins move the text inward and Normal margins put it back',
    wide && back && near(wideS.textLeft - normal.textLeft, 96),
    JSON.stringify({ normal, wide: wideS, back: s, wideOk: wide, backOk: back }),
  );

  // ── Size: Letter is 11 inches tall, A4 puts it back ──────────────────────────────────────
  await pick(page, 'A4');
  await page.waitForTimeout(120);
  s = await sheet(page);
  m = await L.model(ctx);
  g = geometry(m);
  const a4 = follows(s, expected('A4', 'Portrait', 'Normal')) && sameGeometry(g, expected('A4', 'Portrait', 'Normal'))
    && Math.round(s.h) === 1123 && Math.round(s.w) === 794 && (await layoutPressed(page, 'Normal', 'Portrait', 'A4'));
  const a4S = s;
  await pick(page, 'Letter');
  await page.waitForTimeout(120);
  s = await sheet(page);
  m = await L.model(ctx);
  g = geometry(m);
  const letter = follows(s, expected('Letter', 'Portrait', 'Normal')) && sameGeometry(g, expected('Letter', 'Portrait', 'Normal'))
    && Math.round(s.h) === 1056 && Math.round(s.w) === 816 && (await layoutPressed(page, 'Normal', 'Portrait', 'Letter'));
  check(
    'Letter makes the page 11 inches tall (1056 px at 96 dpi) and A4 puts it back',
    letter && a4 && a4S.h > s.h && near(a4S.h, (29.7 / 2.54) * 96, 1),
    JSON.stringify({ a4: a4S, letter: s, a4Ok: a4, letterOk: letter }),
  );

  // ── Undo / Redo turn the page back and forth (extra, not in the manifest) ─────────────────
  await pick(page, 'A4');
  await page.waitForTimeout(120);
  await page.getByRole('button', { name: 'Undo' }).click();
  await page.waitForTimeout(120);
  s = await sheet(page);
  m = await L.model(ctx);
  const undone = Math.round(s.h) === 1056 && sameGeometry(geometry(m), expected('Letter', 'Portrait', 'Normal'));
  await page.getByRole('button', { name: 'Redo' }).click();
  await page.waitForTimeout(120);
  s = await sheet(page);
  m = await L.model(ctx);
  const redone = Math.round(s.h) === 1123 && sameGeometry(geometry(m), expected('A4', 'Portrait', 'Normal'));
  check('Undo turns the page back and Redo turns it again (extra, not in the manifest)', undone && redone, JSON.stringify({ undone, redone }));

  // ── the layout survives Save and reopening ────────────────────────────────────────────────
  await pick(page, 'Wide');
  await pick(page, 'Landscape');
  await pick(page, 'Letter');
  await page.waitForTimeout(120);
  const bytes = await L.saveAndReopen(ctx, 'layout-save.docx');
  await page.waitForTimeout(200);
  const xml = L.zipEntry(bytes, 'word/document.xml');
  const inFile =
    /<w:pgSz w:w="15840" w:h="12240" w:orient="landscape"\/>/.test(xml)
    && /<w:pgMar w:top="2880" w:right="2880" w:bottom="2880" w:left="2880" w:header="720" w:footer="720" w:gutter="0"\/>/.test(xml)
    && />The page follows the Layout tab\.</.test(xml);
  m = await L.model(ctx);
  g = geometry(m);
  s = await sheet(page);
  await layoutTab(page).click();
  await page.waitForTimeout(120);
  const reopenedPressed = await layoutPressed(page, 'Wide', 'Landscape', 'Letter');
  check(
    'the layout survives Save and reopening the downloaded document',
    inFile && sameGeometry(g, expected('Letter', 'Landscape', 'Wide')) && follows(s, expected('Letter', 'Landscape', 'Wide'))
    && !!reopenedPressed && L.bodyParas(m)[0] === 'The page follows the Layout tab.',
    JSON.stringify({ g, s, inFile, reopenedPressed }),
  );
});
