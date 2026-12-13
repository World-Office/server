// Flow "styles" — the Home tab's Styles gallery, driving a real browser like the other flows.
// A person picks Heading 1 from the gallery and the paragraph BECOMES a heading — in the
// document (w:pStyle) and on the page, with the look the document's OWN styles.xml gives
// Heading 1 (weight, size, colour, the space before it) — then picks Normal and it is body
// text again; the gallery marks the style at the caret; the headings demo.docx ships with are
// marked too; and the style survives Save → reopen. Every check asserts on the model
// (wo_model: the paragraph's style_id) and on the DOM as the browser paints it
// (getComputedStyle, getBoundingClientRect), never on a status string. The expected look is
// read from the demo.docx styles.xml the page was opened with, so the page is judged against
// the document's own definition, not a number typed here.
const fs = require('fs');
const path = require('path');
const L = require('./lib.cjs');

// What the page paints for paragraph `block`: its style attribute and the computed look of
// its first text run (font size, weight, slant, colour, family), the paragraph's alignment
// and the space before / after it, and its height.
const paint = (page, block) =>
  page.$eval(`.page > [data-block="${block}"]`, (p) => {
    const cs = getComputedStyle(p);
    const span = p.querySelector('span:not(.marker)') || p;
    const rs = getComputedStyle(span);
    return {
      style: p.getAttribute('data-style'),
      fontSize: rs.fontSize,
      fontWeight: rs.fontWeight,
      fontStyle: rs.fontStyle,
      color: rs.color,
      fontFamily: rs.fontFamily,
      textAlign: cs.textAlign,
      marginTop: cs.marginTop,
      marginBottom: cs.marginBottom,
      height: Math.round(p.getBoundingClientRect().height),
    };
  });

// The gallery's five tiles: their names, that they are visible, their icon, and which one
// is pressed.
const gallery = (page) =>
  page.evaluate(() => {
    const g = [...document.querySelectorAll('[role="group"]')].find((e) => e.getAttribute('aria-label') === 'Styles');
    if (!g) return { there: false };
    const cap = g.querySelector('.caption');
    const tiles = [...g.querySelectorAll('button.stile')].map((b) => {
      const svg = b.querySelector('svg');
      const r = svg ? svg.getBoundingClientRect() : null;
      return {
        name: b.getAttribute('aria-label'),
        pressed: b.getAttribute('aria-pressed'),
        visible: b.getClientRects().length > 0 && b.getBoundingClientRect().width > 0,
        icon: r ? Math.round(r.width) : 0,
        currentColor: svg ? (svg.outerHTML.includes('currentColor') ? 1 : 0) : 0,
        text: (b.querySelector('.lbl') || b).textContent.trim(),
      };
    });
    const gr = g.getBoundingClientRect();
    const parent = g.parentElement.getBoundingClientRect();
    return {
      there: true,
      visible: g.getClientRects().length > 0,
      caption: cap ? cap.textContent.trim() : '',
      insidePanel: gr.right <= parent.right + 1,
      tiles,
      names: tiles.map((t) => t.name),
    };
  });

const pressed = (page, name) =>
  page.$eval(`button.stile[aria-label="${name}"]`, (b) => b.getAttribute('aria-pressed'));

// A style definition in a styles.xml, as the page should paint it: size (half-points → pt),
// bold, colour, the space before / after (twips). `null` for a style the part does not define.
function styleDef(xml, id) {
  const m = (xml || '').match(new RegExp(`<w:style[^>]*w:styleId="${id}"[^>]*>([\\s\\S]*?)</w:style>`));
  if (!m) return null;
  const body = m[1];
  const sz = body.match(/<w:sz w:val="(\d+)"/);
  const color = body.match(/<w:color w:val="([0-9A-Fa-f]{6})"/);
  const before = body.match(/<w:spacing[^>]*w:before="(\d+)"/);
  const after = body.match(/<w:spacing[^>]*w:after="(\d+)"/);
  return {
    id,
    sizePt: sz ? Number(sz[1]) / 2 : null,
    bold: /<w:b\s*\/>|<w:b w:val="(1|true|on)"/.test(body),
    color: color ? color[1].toUpperCase() : null,
    beforeTw: before ? Number(before[1]) : null,
    afterTw: after ? Number(after[1]) : null,
  };
}

// The look the page should paint for a definition: points and twips as CSS px at 96 dpi,
// compared as numbers (Chrome prints 6.66667px for 5 pt).
const px = (pt) => (pt * 4) / 3;
const cssPx = (v) => parseFloat(v);
const near = (a, b) => Math.abs(a - b) < 0.01;
const rgb = (hex) => `rgb(${parseInt(hex.slice(0, 2), 16)}, ${parseInt(hex.slice(2, 4), 16)}, ${parseInt(hex.slice(4, 6), 16)})`;
const looksLike = (p, def) =>
  (!def.sizePt || near(cssPx(p.fontSize), px(def.sizePt)))
  && p.fontWeight === (def.bold ? '700' : '400')
  && (!def.color || p.color === rgb(def.color))
  && (def.beforeTw === null || near(cssPx(p.marginTop), px(def.beforeTw / 20)))
  && (def.afterTw === null || near(cssPx(p.marginBottom), px(def.afterTw / 20)));

const sameLook = (a, b) =>
  a.fontSize === b.fontSize && a.fontWeight === b.fontWeight && a.fontStyle === b.fontStyle
  && a.color === b.color && a.fontFamily === b.fontFamily && a.textAlign === b.textAlign
  && a.marginTop === b.marginTop && a.marginBottom === b.marginBottom;

const tile = (page, name) => page.getByRole('button', { name, exact: true }).click();

const styleInModel = (m, i) => m.blocks[i].style_id || null;

L.run('styles', '?doc=demo.docx', async (ctx, check) => {
  const { page } = ctx;
  await page.waitForTimeout(200);
  const demo = fs.readFileSync(path.join(L.DIST, 'demo.docx'));
  const stylesXml = L.zipEntry(demo, 'word/styles.xml');
  const H1 = styleDef(stylesXml, 'Heading1');
  const H2 = styleDef(stylesXml, 'Heading2');
  let m = await L.model(ctx);

  // ── the gallery's furniture on the Home tab ───────────────────────────────────────────────
  const g = await gallery(page);
  const badTiles = g.tiles.filter((t) => !t.visible || t.icon < 16 || t.icon > 20 || !t.currentColor || t.text !== t.name);
  check(
    'the Home tab has a Styles gallery showing Normal, Heading 1, Heading 2, Title and Quote',
    g.there && g.visible && g.caption === 'Styles' && g.insidePanel
      && JSON.stringify(g.names) === JSON.stringify(['Normal', 'Heading 1', 'Heading 2', 'Title', 'Quote'])
      && badTiles.length === 0,
    JSON.stringify(g),
  );

  // The document's own definitions drive every look check below.
  check(
    'demo.docx defines its Heading 1 and Heading 2, and the page shows them from the file',
    !!H1 && !!H2 && H1.sizePt === 18 && H1.bold && H1.color === '17324F' && H2.sizePt === 14
      && styleInModel(m, 0) === 'Heading1' && styleInModel(m, 12) === 'Heading1'
      && looksLike(await paint(page, 0), H1) && looksLike(await paint(page, 12), H1)
      && looksLike(await paint(page, 4), H2),
    JSON.stringify({ H1, H2, p0: await paint(page, 0), p4: await paint(page, 4) }),
  );

  // A plain body paragraph of demo.docx to style: text, no style, no list, plain runs.
  const target = m.blocks.findIndex(
    (b, i) => i > 0 && b.kind === 'paragraph' && !b.style_id && L.paraText(b).length > 20
      && !(b.properties && b.properties.num_id) && b.runs.every((r) => !r.bold && !r.italic && !r.color && !r.font_size),
  );
  const reference = m.blocks.findIndex(
    (b, i) => i !== target && i > 0 && b.kind === 'paragraph' && !b.style_id && L.paraText(b).length > 20
      && !(b.properties && b.properties.num_id) && b.runs.every((r) => !r.bold && !r.italic && !r.color && !r.font_size),
  );
  const body = await paint(page, reference);
  const before = await paint(page, target);
  const targetBlock = m.blocks[target];

  // ── Heading 1: the document's style, and the page's look ──────────────────────────────────
  await L.placeCaret(page, target, 3);
  await page.waitForTimeout(100);
  await tile(page, 'Heading 1');
  await page.waitForTimeout(150);
  m = await L.model(ctx);
  let p = await paint(page, target);
  const h1Pressed = await pressed(page, 'Heading 1');
  const normalPressed = await pressed(page, 'Normal');
  const headingApplied =
    styleInModel(m, target) === 'Heading1' && p.style === 'Heading1'
    && looksLike(p, H1) && p.height > before.height && h1Pressed === 'true' && normalPressed === 'false'
    && L.paraText(m.blocks[target]) === L.paraText(targetBlock);
  check(
    "applying Heading 1 changes the paragraph's style in the document and its look in the page",
    headingApplied && before.style === null && before.fontWeight === '400',
    JSON.stringify({ target, before, p, H1, h1Pressed, normalPressed, model: styleInModel(m, target) }),
  );

  // ── Normal: body text again ──────────────────────────────────────────────────────────────
  await tile(page, 'Normal');
  await page.waitForTimeout(150);
  m = await L.model(ctx);
  p = await paint(page, target);
  const normalApplied =
    styleInModel(m, target) === null && p.style === null && sameLook(p, body) && p.height === before.height
    && (await pressed(page, 'Normal')) === 'true' && (await pressed(page, 'Heading 1')) === 'false'
    && L.paraText(m.blocks[target]) === L.paraText(targetBlock);
  check('applying Normal returns the paragraph to body text', normalApplied, JSON.stringify({ p, body, model: styleInModel(m, target) }));

  // ── the gallery marks the style at the caret ──────────────────────────────────────────────
  await L.placeCaret(page, target, 5);
  await page.waitForTimeout(100);
  const inBody = { normal: await pressed(page, 'Normal'), h1: await pressed(page, 'Heading 1') };
  await tile(page, 'Heading 1');
  await page.waitForTimeout(150);
  m = await L.model(ctx);
  const styledH1 = styleInModel(m, target) === 'Heading1' && looksLike(await paint(page, target), H1);
  await L.placeCaret(page, reference, 2);
  await page.waitForTimeout(100);
  const inBodyAfter = { normal: await pressed(page, 'Normal'), h1: await pressed(page, 'Heading 1') };
  await L.placeCaret(page, target, 1);
  await page.waitForTimeout(100);
  const inHeading = { normal: await pressed(page, 'Normal'), h1: await pressed(page, 'Heading 1'), h2: await pressed(page, 'Heading 2') };
  check(
    'with the caret in a Heading 1 paragraph the gallery marks Heading 1 as current, and in body text Normal',
    inBody.normal === 'true' && inBody.h1 === 'false' && styledH1
      && inBodyAfter.normal === 'true' && inBodyAfter.h1 === 'false'
      && inHeading.normal === 'false' && inHeading.h1 === 'true' && inHeading.h2 === 'false',
    JSON.stringify({ inBody, inBodyAfter, inHeading, styledH1 }),
  );

  // ── demo.docx's own headings are marked, with the caret in one ────────────────────────────
  const headings = [0, 12];
  const marked = [];
  for (const b of headings) {
    await L.placeCaret(page, b, 4);
    await page.waitForTimeout(100);
    marked.push({
      b,
      model: styleInModel(m, b),
      style: (await paint(page, b)).style,
      h1: await pressed(page, 'Heading 1'),
      normal: await pressed(page, 'Normal'),
    });
  }
  // The document's Heading 2 paragraphs mark Heading 2 (not in the manifest).
  await L.placeCaret(page, 4, 3);
  await page.waitForTimeout(100);
  const h2Marked = (await pressed(page, 'Heading 2')) === 'true' && (await pressed(page, 'Heading 1')) === 'false';
  check(
    'the headings of demo.docx are marked Heading 1 in the gallery when the caret is in one',
    marked.every((x) => x.model === 'Heading1' && x.style === 'Heading1' && x.h1 === 'true' && x.normal === 'false') && h2Marked,
    JSON.stringify({ marked, h2Marked }),
  );

  // ── Undo / Redo (not in the manifest): the previous style comes back, then the new one ─────
  await L.placeCaret(page, reference, 2);
  await page.waitForTimeout(100);
  await tile(page, 'Heading 2');
  await page.waitForTimeout(150);
  m = await L.model(ctx);
  const h2Applied = styleInModel(m, reference) === 'Heading2' && looksLike(await paint(page, reference), H2);
  await L.press(page, 'Control+z');
  await page.waitForTimeout(150);
  m = await L.model(ctx);
  const undone = styleInModel(m, reference) === null && sameLook(await paint(page, reference), body);
  await L.press(page, 'Control+Shift+z');
  await page.waitForTimeout(150);
  m = await L.model(ctx);
  const redone = styleInModel(m, reference) === 'Heading2' && looksLike(await paint(page, reference), H2);
  await tile(page, 'Normal');
  await page.waitForTimeout(150);
  m = await L.model(ctx);
  check(
    'Undo brings the previous style back and Redo applies Heading 2 again, with the look demo.docx gives it',
    h2Applied && undone && redone && styleInModel(m, reference) === null,
    JSON.stringify({ h2Applied, undone, redone }),
  );

  // ── Quote, which demo.docx does not define (not in the manifest): set, shown as body text ──
  await tile(page, 'Quote');
  await page.waitForTimeout(150);
  m = await L.model(ctx);
  const quote = await paint(page, reference);
  const quoteApplied = styleInModel(m, reference) === 'Quote' && quote.style === 'Quote' && sameLook(quote, body)
    && (await pressed(page, 'Quote')) === 'true' && (await pressed(page, 'Normal')) === 'false';
  check(
    'applying Quote, which demo.docx does not define, sets the style and shows the paragraph as body text',
    quoteApplied,
    JSON.stringify({ quote, body }),
  );

  // ── Save → reopen: the applied style is in the file and comes back ────────────────────────
  // Two paragraphs: the plain one (no w:pPr of its own), and demo.docx's centred empty line
  // typed into — a paragraph whose verbatim w:pPr must keep its alignment and gain the style.
  await L.placeCaret(page, target, 2);
  await page.waitForTimeout(100);
  await tile(page, 'Heading 1');
  await page.waitForTimeout(150);
  await L.placeCaret(page, 2, 0);
  await L.type(page, 'Centred line');
  await page.waitForTimeout(100);
  await tile(page, 'Heading 1');
  await page.waitForTimeout(150);
  const saved = await L.saveAndReopen(ctx, 'styles-heading.docx');
  await page.waitForTimeout(200);
  m = await L.model(ctx);
  const reopenedH1 = styleDef(L.zipEntry(saved, 'word/styles.xml'), 'Heading1');
  const documentXml = L.zipEntry(saved, 'word/document.xml') || '';
  const pStyles = documentXml.match(/<w:pStyle w:val="Heading1"\/>/g) || [];
  // The centred line's own w:pPr kept its w:jc and gained the style first, as Word writes it.
  const keptPpr = documentXml.includes('<w:pPr><w:pStyle w:val="Heading1"/><w:jc w:val="center"/></w:pPr>');
  const reopened = await paint(page, target);
  const reopenedCentred = await paint(page, 2);
  await L.placeCaret(page, target, 2);
  await page.waitForTimeout(100);
  const reopenedMarked = await pressed(page, 'Heading 1');
  check(
    'an applied style survives Save and reopening the downloaded document',
    !!reopenedH1 && styleInModel(m, target) === 'Heading1' && pStyles.length === 4 && keptPpr
      && styleInModel(m, 2) === 'Heading1' && reopenedCentred.textAlign === 'center' && looksLike(reopenedCentred, reopenedH1)
      && reopened.style === 'Heading1' && looksLike(reopened, reopenedH1) && reopenedMarked === 'true'
      && L.paraText(m.blocks[target]) === L.paraText(targetBlock),
    JSON.stringify({ reopenedH1, pStyles: pStyles.length, keptPpr, reopened, reopenedCentred, model: styleInModel(m, target), reopenedMarked }),
  );
});
