// Flow "gui" — the page furniture a person sees first: the toolbar sits on the top edge of the
// window, the document scrolls underneath it and the window itself never scrolls, at every window
// size. Then the application window itself: a document tab with the file name, a ribbon with
// File / Home / View (groups with captions, every button an icon + a name a person understands),
// and a status bar with the word count and a working zoom control. Nothing here reads a status
// string: it measures where the chrome is on screen, and asserts on the document.
const fs = require('fs');
const path = require('path');
const L = require('./lib.cjs');

// Where the chrome is, in CSS pixels from the top-left of the window.
const chrome = (page) =>
  page.evaluate(() => {
    const header = document.querySelector('header');
    const pages = document.querySelector('#pages');
    const root = document.scrollingElement;
    return {
      headerTop: Math.round(header.getBoundingClientRect().top),
      headerHeight: Math.round(header.getBoundingClientRect().height),
      pagesTop: Math.round(pages.getBoundingClientRect().top),
      windowScrolls: root.scrollHeight > root.clientHeight,
      scrollY: Math.round(window.scrollY),
      pagesScrolls: pages.scrollHeight > pages.clientHeight,
    };
  });

// Every attribute a check needs from one button: its accessible name and its icon's size.
const chromeButtons = (page) =>
  page.evaluate(() =>
    [...document.querySelectorAll('header button, #statusbar button')].map((b) => {
      const name = (b.getAttribute('aria-label') || b.textContent || '').trim();
      const svg = b.querySelector('svg');
      const r = svg ? svg.getBoundingClientRect() : null;
      return {
        name,
        hasIcon: !!svg,
        w: r ? Math.round(r.width) : 0,
        h: r ? Math.round(r.height) : 0,
        currentColor: svg ? (svg.outerHTML.includes('currentColor') ? 1 : 0) : 0,
        visible: !!(b.offsetParent || b.getClientRects().length),
      };
    }),
  );

// The word count a person should see: whitespace-separated words over EVERY paragraph of the
// document — top-level and in table cells.
const modelWords = (md) => {
  let words = 0;
  const count = (t) => t.split(/\s+/).filter((w) => w.length).length;
  const para = (p) => count(p.runs.map((r) => r.text).join(''));
  for (const b of md.blocks) {
    if (b.kind === 'paragraph') words += para(b);
    if (b.kind === 'table')
      for (const row of b.rows) for (const c of row.cells) words += c.paragraphs.reduce((n, p) => n + para(p), 0);
  }
  return words;
};

// Run formatting over a paragraph, as the model reports it: [[text, bold, italic, underline], …]
const styled = (md, i) =>
  md.blocks[i].runs.filter((r) => r.text.length > 0).map((r) => [r.text, r.bold === true, r.italic === true, !!r.underline]);

L.run('gui', '?doc=demo.docx', async (ctx, check) => {
  const { page } = ctx;
  await page.waitForTimeout(200);
  let c = await chrome(page);
  check('the toolbar sits on the top edge of the window', c.headerTop === 0, JSON.stringify(c));
  check('the document area starts right below the toolbar', c.pagesTop === c.headerHeight, JSON.stringify(c));
  check('opening a document does not scroll the window', c.scrollY === 0 && !c.windowScrolls, JSON.stringify(c));
  check('the document area scrolls on its own', c.pagesScrolls, JSON.stringify(c));
  await page.evaluate(() => {
    const p = document.querySelector('#pages');
    p.scrollTop = p.scrollHeight;
  });
  await page.waitForTimeout(100);
  c = await chrome(page);
  check('scrolling the document leaves the toolbar where it is', c.headerTop === 0 && !c.windowScrolls, JSON.stringify(c));
  await page.setViewportSize({ width: 1920, height: 1080 });
  await page.waitForTimeout(150);
  c = await chrome(page);
  check('the toolbar is on top at 1920x1080 too', c.headerTop === 0 && c.scrollY === 0, JSON.stringify(c));

  // Back to the standard window for the application-window checks.
  await page.setViewportSize({ width: 1280, height: 900 });
  await page.waitForTimeout(150);

  // ── the document tab ────────────────────────────────────────────────────────────────────────
  const docTab = await page.evaluate(() => {
    const t = document.querySelector('.doc-tab');
    const tabs = document.querySelector('[role="tablist"]');
    if (!t || !tabs) return { there: false };
    const tr = t.getBoundingClientRect();
    const rr = tabs.getBoundingClientRect();
    return {
      there: true,
      name: t.textContent.trim(),
      visible: tr.width > 0 && tr.height > 0,
      aboveRibbon: tr.bottom <= rr.top + 1,
    };
  });
  const fileName = await page.evaluate(() => new URL(window.location.href).searchParams.get('doc') || '');
  check(
    "the document's file name is shown in a tab above the ribbon",
    docTab.there && docTab.visible && docTab.aboveRibbon && docTab.name === fileName,
    JSON.stringify({ docTab, fileName }),
  );

  // ── ribbon tabs, and none of them empty ─────────────────────────────────────────────────────
  const panelButtons = async (panelId) =>
    page
      .$eval(`#${panelId}`, (p) => [...p.querySelectorAll('button')].filter((b) => b.offsetParent || b.getClientRects().length).length)
      .catch(() => -1);
  const tabNames = await page.$$eval('[role="tablist"] [role="tab"]', (ts) => ts.map((t) => t.textContent.trim()));
  // The strip may grow (Insert came with campaign p2): every tab must open a panel with
  // something to click, and the three this check was written for must still lead it.
  const panelButtonsByTab = {};
  for (const name of tabNames) {
    await page.getByRole('tab', { name, exact: true }).click();
    panelButtonsByTab[name] = await panelButtons(`panel-${name.toLowerCase()}`);
  }
  const lead = ['File', 'Home', 'View'].map((n) => tabNames.indexOf(n));
  check(
    'the ribbon shows File, Home and View among its tabs, and no tab is empty',
    lead.every((i) => i >= 0) && lead[0] < lead[1] && lead[1] < lead[2]
      && Object.values(panelButtonsByTab).every((n) => n > 0),
    JSON.stringify({ tabNames, ...panelButtonsByTab }),
  );

  // ── Home: Clipboard, Font, Paragraph — captions UNDER their buttons ─────────────────────────
  await page.getByRole('tab', { name: 'Home', exact: true }).click();
  const groups = await page.evaluate(() =>
    ['Clipboard', 'Font', 'Paragraph'].map((g) => {
      const el = [...document.querySelectorAll('[role="group"]')].find((e) => e.getAttribute('aria-label') === g);
      if (!el) return { g, there: false };
      const caption = el.querySelector('.caption');
      const cr = caption ? caption.getBoundingClientRect() : null;
      const btn = el.querySelector('button');
      const br = btn ? btn.getBoundingClientRect() : null;
      return {
        g,
        there: true,
        visible: el.getClientRects().length > 0,
        caption: caption ? caption.textContent.trim() : '',
        captionBelow: cr && br ? cr.top >= br.bottom - 2 : false,
      };
    }),
  );
  check(
    'the Home tab shows the Clipboard, Font and Paragraph groups',
    groups.every((g) => g.there && g.visible && g.caption === g.g && g.captionBelow),
    JSON.stringify(groups),
  );

  // ── View: Zoom — and back to Home ────────────────────────────────────────────────────────────
  await page.getByRole('tab', { name: 'View', exact: true }).click();
  const zoomGroup = await page.evaluate(() => {
    const el = [...document.querySelectorAll('[role="group"]')].find((e) => e.getAttribute('aria-label') === 'Zoom');
    return { there: !!el, visible: !!el && el.getClientRects().length > 0 };
  });
  await page.getByRole('tab', { name: 'Home', exact: true }).click();
  const zoomGoneHomeBack = await page.evaluate(() => {
    const zoom = [...document.querySelectorAll('[role="group"]')].find((e) => e.getAttribute('aria-label') === 'Zoom');
    const clip = [...document.querySelectorAll('[role="group"]')].find((e) => e.getAttribute('aria-label') === 'Clipboard');
    return { zoomThere: !!zoom, clipVisible: !!clip && clip.getClientRects().length > 0 };
  });
  check(
    'the View tab shows the Zoom group and switches back to Home',
    zoomGroup.there && zoomGroup.visible && !zoomGoneHomeBack.zoomThere && zoomGoneHomeBack.clipVisible,
    JSON.stringify({ zoomGroup, zoomGoneHomeBack }),
  );

  // ── every button: an icon 16–20 px and a name a person understands — on every tab ────────────
  const collect = async () => (await chromeButtons(page)).filter((b) => b.visible);
  await page.getByRole('tab', { name: 'File', exact: true }).click();
  const fileBtns = await collect();
  await page.getByRole('tab', { name: 'Home', exact: true }).click();
  const homeBtns = await collect();
  await page.getByRole('tab', { name: 'View', exact: true }).click();
  const viewBtns = await collect();
  await page.getByRole('tab', { name: 'Home', exact: true }).click();
  const buttons = [...fileBtns, ...homeBtns, ...viewBtns];
  const bad = buttons.filter(
    (b) => !b.hasIcon || b.w < 16 || b.w > 20 || b.h < 16 || b.h > 20 || b.name.length < 3 || !/[a-z]/i.test(b.name) || !b.currentColor,
  );
  check(
    'every ribbon button carries an icon and a name a person understands',
    buttons.length >= 14 && new Set(buttons.map((b) => b.name)).size >= 12 && bad.length === 0,
    JSON.stringify({ count: buttons.length, names: [...new Set(buttons.map((b) => b.name))], bad }),
  );

  // ── the ribbon fits 1280 px ──────────────────────────────────────────────────────────────────
  const fits = await page.evaluate(() => {
    const r = document.querySelector('.ribbon');
    const h = document.querySelector('header');
    const t = document.querySelector('[role="tablist"]');
    const root = document.scrollingElement;
    return {
      ribbon: r ? [r.scrollWidth, r.clientWidth] : null,
      header: h ? [h.scrollWidth, h.clientWidth] : null,
      tabs: t ? [t.scrollWidth, t.clientWidth] : null,
      pageWide: root.scrollWidth > root.clientWidth,
      win: window.innerWidth,
    };
  });
  const noOverflow = (p) => p && p[0] <= p[1];
  check(
    'the ribbon fits a 1280-pixel window without scrolling',
    fits.win === 1280 && noOverflow(fits.ribbon) && noOverflow(fits.header) && noOverflow(fits.tabs) && !fits.pageWide,
    JSON.stringify(fits),
  );

  // ── the five commands act on the document, from the ribbon ───────────────────────────────────
  await L.placeCaret(page, 0, 0);
  await L.type(page, 'Alpha beta. ');
  await L.press(page, 'Control+Home');
  await L.press(page, 'Shift+End');
  const line = (await L.domSel(page)).text;
  const all = (md, k) => styled(md, 0).length > 0 && styled(md, 0).every((r) => r[k]);
  const none = (md, k) => styled(md, 0).every((r) => !r[k]);
  await page.getByRole('button', { name: 'Bold' }).click();
  let m = await L.model(ctx);
  const bolded = all(m, 1);
  await page.getByRole('button', { name: 'Undo' }).click();
  m = await L.model(ctx);
  const unbolded = none(m, 1);
  const textKept = L.bodyParas(m)[0] === line;
  await page.getByRole('button', { name: 'Redo' }).click();
  m = await L.model(ctx);
  const rebolded = all(m, 1);
  await page.getByRole('button', { name: 'Italic' }).click();
  m = await L.model(ctx);
  const italicised = all(m, 2);
  await page.getByRole('button', { name: 'Underline' }).click();
  m = await L.model(ctx);
  const underlined = all(m, 3);
  check(
    'Undo, Redo, Bold, Italic and Underline act on the document from the ribbon',
    bolded && unbolded && textKept && rebolded && italicised && underlined,
    JSON.stringify({ bolded, unbolded, textKept, rebolded, italicised, underlined }),
  );

  // Extra (not in the manifest): the Paragraph buttons act too — alignment is real.
  await page.getByRole('button', { name: 'Align centre' }).click();
  m = await L.model(ctx);
  const centered =
    m.blocks[0].properties && m.blocks[0].properties.alignment === 'Center'
    && (await page.$eval('.page > [data-block="0"]', (e) => e.style.textAlign === 'center'));
  await page.getByRole('button', { name: 'Align left' }).click();
  check('Align centre and Align left act on the paragraph', !!centered, JSON.stringify({ centered }));

  // Extra (not in the manifest): the Clipboard buttons copy and paste the document text.
  await ctx.context.grantPermissions(['clipboard-read', 'clipboard-write'], { origin: ctx.url });
  await L.press(page, 'Control+Home');
  await L.press(page, 'Shift+End');
  await page.getByRole('button', { name: 'Copy' }).click();
  await page.waitForTimeout(150);
  const copied = await page.evaluate(() => navigator.clipboard.readText());
  await L.press(page, 'Control+Home');
  await L.press(page, 'Enter'); // an empty first paragraph to paste into
  await L.press(page, 'Control+Home');
  await page.getByRole('button', { name: 'Paste' }).click();
  await page.waitForTimeout(200);
  m = await L.model(ctx);
  const pasted = L.bodyParas(m)[0] === copied;
  check(
    'Copy and Paste move the document text through the clipboard',
    copied === line && pasted,
    JSON.stringify({ copied, pasted, para0: L.bodyParas(m)[0] }),
  );

  // ── Save downloads the document, and it round-trips ──────────────────────────────────────────
  const [download] = await Promise.all([
    page.waitForEvent('download'),
    page.getByRole('button', { name: 'Save' }).first().click(),
  ]);
  const suggested = download.suggestedFilename();
  const file = path.join(L.DIST, 'gui-save.docx');
  await download.saveAs(file);
  check('Save downloads the document as .docx from the ribbon', /\.docx$/.test(suggested) && fs.existsSync(file), suggested);
  await page.goto(`${ctx.url}?doc=gui-save.docx`, { waitUntil: 'load' });
  await page.waitForSelector('.page > p[data-block]', { timeout: 20000 });
  await page.waitForTimeout(200);
  m = await L.model(ctx);
  const reopened = L.bodyParas(m)[0] === line;
  check('the downloaded file re-opens with the same text', reopened, JSON.stringify({ expected: line, got: L.bodyParas(m)[0] }));

  // ── status bar: the word count ───────────────────────────────────────────────────────────────
  m = await L.model(ctx);
  const expectedWords = modelWords(m);
  const shown = await page.evaluate(() => {
    const el = document.querySelector('#word-count');
    return el ? el.textContent : '';
  });
  const shownWords = parseInt(shown, 10);
  check(
    'the status bar shows the number of words in the document',
    Number.isInteger(shownWords) && shownWords === expectedWords && /\d/.test(shown),
    JSON.stringify({ shown, shownWords, expectedWords }),
  );

  // ── the zoom control scales the page ─────────────────────────────────────────────────────────
  await page.getByRole('tab', { name: 'View', exact: true }).click();
  const pageWidth = () => page.$eval('.page', (e) => Math.round(e.getBoundingClientRect().width));
  const w100 = await pageWidth();
  await page.getByRole('slider').fill('150');
  await page.waitForTimeout(100);
  const zoomShown = await page.evaluate(() => {
    const el = document.querySelector('#zoom-value');
    return el ? el.textContent.trim() : '';
  });
  const w150 = await pageWidth();
  await page.getByRole('slider').fill('100');
  await page.waitForTimeout(100);
  const wBack = await pageWidth();
  check(
    'the zoom control scales the page',
    Math.abs(w100 - 794) <= 3 && Math.abs(w150 - 794 * 1.5) <= 4 && zoomShown.includes('150') && Math.abs(wBack - 794) <= 3,
    JSON.stringify({ w100, w150, wBack, zoomShown }),
  );
});
