// Flow richpaste — "paste rich text" (task paste-rich): HTML copied from a web page and from
// Word lands at the caret with its bold, links, headings and lists as native document
// formatting — model (wo_model) and DOM — and one Ctrl+Z takes a whole paste back.
// Every check reads the document and the DOM, never #status.
const L = require('./lib.cjs');

// A selection copied from a web page: what Chrome puts on the clipboard (a fragment with its
// formatting as elements; the plain text is the same text without).
const WEB_SNIPPET = '<b>Bold</b> and <a href="https://example.com/">a link</a>.';
const WEB_SNIPPET_TEXT = 'Bold and a link.';

// A heading, a paragraph and a list copied from a page, between Chrome's fragment markers.
const WEB_PAGE =
  '<!--StartFragment--><h2>Notes from the web</h2>\n<p>A paragraph copied from a page.</p>\n<ul><li><b>first</b> item</li><li>second item</li></ul><!--EndFragment-->';
const WEB_PAGE_TEXT = 'Notes from the web\nA paragraph copied from a page.\nfirst item\nsecond item';

// What Word puts on the clipboard ("HTML Format"): a whole document with unquoted attributes,
// revealed conditional comments, <o:p> placeholders, lists as styled paragraphs whose kind is
// in the @list rules of its stylesheet, and a span-styled paragraph with a link.
const WORD = [
  '<html xmlns:o="urn:schemas-microsoft-com:office:office" xmlns:w="urn:schemas-microsoft-com:office:word">',
  '<head><meta http-equiv=Content-Type content="text/html; charset=utf-8"><meta name=ProgId content=Word.Document><meta name=Generator content="Microsoft Word 15">',
  '<style>',
  '@list l0:level1\n\t{mso-level-start-at:1;\n\tmso-level-number-format:bullet;\n\tmso-level-text:\\F0B7;}',
  '@list l1:level1\n\t{mso-level-start-at:1;\n\tmso-level-number-format:decimal;\n\tmso-level-text:"%1.";}',
  'p.MsoNormal, li.MsoNormal, div.MsoNormal\n\t{margin:0cm;font-size:11pt;font-family:"Calibri",sans-serif;}',
  '</style></head>',
  '<body lang=EN-GB style=\'tab-interval:.5in\'><div class=WordSection1>',
  '<p class=MsoNormal><b>Bold</b> and <i>italic</i><o:p></o:p></p>',
  "<p class=MsoListParagraph style='margin-top:0cm;margin-right:0cm;margin-bottom:0cm;margin-left:36.0pt;text-indent:-18.0pt;mso-list:l0 level1 lfo1'><![if !supportLists]><span style='font-family:Symbol;mso-fareast-font-family:Symbol;mso-bidi-font-family:Symbol'><span style='mso-list:Ignore'>·<span style='font:7.0pt \"Times New Roman\"'>&nbsp;&nbsp;&nbsp;</span></span></span><![endif]>Bullet item<o:p></o:p></p>",
  "<p class=MsoListParagraph style='margin-left:36.0pt;text-indent:-18.0pt;mso-list:l1 level1 lfo2'><![if !supportLists]><span style='mso-list:Ignore'>1.<span style='font:7.0pt \"Times New Roman\"'>&nbsp;&nbsp;&nbsp;</span></span><![endif]>Numbered item<o:p></o:p></p>",
  '<p class=MsoNormal><span style=\'font-family:"Calibri",sans-serif;color:#1F497D\'>Third</span> <a href="https://example.com/page">page</a> para<o:p></o:p></p>',
  '</div></body></html>',
].join('\n');
const WORD_TEXT = 'Bold and italic\nBullet item\nNumbered item\nThird page para';

const paraText = (p) => p.runs.map((r) => r.text).join('');
const textRuns = (p) => p.runs.filter((r) => r.text.length > 0);
// What a person sees of the document: every paragraph's text and its mark (style, list,
// alignment) — an emptied run, which undoing any insertion leaves behind, is not part of it.
const seen = (blocks) =>
  JSON.stringify(
    blocks.map((b) =>
      b.kind === 'paragraph'
        ? [paraText(b), b.style_id ?? null, b.properties.num_id ?? null, b.properties.ilvl ?? null, b.properties.alignment ?? null]
        : [b.kind],
    ),
  );

// What the page shows for every run of a paragraph: [text, fontWeight, fontStyle, textDecorationLine, colour].
const domRuns = (page, block) =>
  page.$$eval(`.page > p[data-block="${block}"] > span:not(.marker)`, (els) =>
    els.map((e) => {
      const s = getComputedStyle(e);
      return [e.textContent, s.fontWeight, s.fontStyle, s.textDecorationLine, s.color];
    }),
  );

async function flow(ctx, check) {
  const { page } = ctx;
  // ── a web snippet: bold and a link ──────────────────────────────────────────────────────
  await L.type(page, 'Rich paste:');
  await L.press(page, 'Enter');
  await L.paste(ctx, { text: WEB_SNIPPET_TEXT, html: WEB_SNIPPET });
  let m = await L.model(ctx);
  let runs = textRuns(m.blocks[1]);
  let dom = await domRuns(page, 1);
  const boldKept =
    paraText(m.blocks[1]) === WEB_SNIPPET_TEXT &&
    runs.some((r) => r.text === 'Bold' && r.bold === true) &&
    !runs.some((r) => r.text !== 'Bold' && (r.bold || r.italic)) &&
    dom.some((d) => d[0] === 'Bold' && (d[1] === 'bold' || d[1] === '700')) &&
    dom.filter((d) => d[0] !== 'Bold').every((d) => d[1] === '400');
  check('pasting bold text from a web page keeps it bold', boldKept, `${JSON.stringify(runs.map((r) => [r.text, r.bold]))} DOM ${JSON.stringify(dom)}`);

  const link = runs.find((r) => r.text === 'a link');
  const rel = link && m.hyperlink_rels.find((r) => r.id === link.hyperlink_rid);
  const anchors = await page.$$eval('.page > p[data-block="1"] a', (els) =>
    els.map((e) => [e.textContent, e.getAttribute('href'), getComputedStyle(e).textDecorationLine, getComputedStyle(e).color]),
  );
  const linkKept =
    !!link && !!rel && rel.target === 'https://example.com/' && rel.target_mode === 'External' &&
    anchors.length === 1 && anchors[0][0] === 'a link' && anchors[0][1] === 'https://example.com/' &&
    anchors[0][2] === 'underline' && anchors[0][3] === 'rgb(5, 99, 193)';
  check('pasting a link from a web page keeps it as a link', linkKept, `${JSON.stringify(link && [link.text, link.hyperlink_rid])} rel ${JSON.stringify(rel)} DOM ${JSON.stringify(anchors)}`);

  // ── a heading and a list from a page, then one Undo ─────────────────────────────────────
  await L.press(page, 'End');
  await L.press(page, 'Enter');
  const before = seen((await L.model(ctx)).blocks);
  const domBefore = JSON.stringify(await L.domBodyParas(page));
  await L.paste(ctx, { text: WEB_PAGE_TEXT, html: WEB_PAGE });
  m = await L.model(ctx);
  const blocks = m.blocks;
  const paras = L.bodyParas(m);
  const wanted = ['Rich paste:', WEB_SNIPPET_TEXT, 'Notes from the web', 'A paragraph copied from a page.', 'first item', 'second item'];
  const heading = blocks[2];
  const items = [blocks[4], blocks[5]];
  const listId = items[0].properties.num_id;
  const domPara = await page.$$eval('.page > p[data-block]', (els) =>
    els.map((e) => {
      const s = getComputedStyle(e);
      return [
        e.getAttribute('data-style'),
        s.fontWeight,
        parseFloat(s.fontSize),
        e.getAttribute('data-list'),
        e.getAttribute('data-marker'),
        e.getAttribute('data-level'),
        getComputedStyle(e, '::before').content,
        // Where the text starts: a list paragraph indents with padding and a negative
        // text-indent, so its box stays where it was and its text moves.
        Math.round((e.querySelector('span:not(.marker)') || e).getBoundingClientRect().left - e.closest('.page').getBoundingClientRect().left),
      ];
    }),
  );
  const bodySize = domPara[0][2];
  const headingAndListKept =
    JSON.stringify(paras) === JSON.stringify(wanted) &&
    heading.style_id === 'Heading2' && heading.properties.num_id == null &&
    blocks[3].style_id == null && blocks[3].properties.num_id == null &&
    listId != null && listId > 0 && items[1].properties.num_id === listId &&
    items.every((p) => p.properties.ilvl === 0) &&
    items[0].runs.some((r) => r.text === 'first' && r.bold === true) &&
    // The DOM: the heading shows as a bold heading, the items carry a bullet marker and the
    // list indent, the paragraph between them is a plain paragraph.
    domPara[2][0] === 'Heading2' && (domPara[2][1] === 'bold' || domPara[2][1] === '700') && domPara[2][2] > bodySize &&
    domPara[3][0] == null && domPara[3][3] == null && domPara[3][6] === 'none' &&
    [4, 5].every((i) => domPara[i][3] === 'bullet' && domPara[i][4] === '•' && domPara[i][5] === '0' && domPara[i][6] === '"•"' && domPara[i][7] > domPara[3][7]) &&
    (await L.domBodyParas(page)).join('|') === wanted.join('|');
  check(
    'pasting a heading and a list from a web page keeps the heading and the list items',
    headingAndListKept,
    `${JSON.stringify(paras)} heading ${heading.style_id} items ${JSON.stringify(items.map((p) => [p.properties.num_id, p.properties.ilvl]))} DOM ${JSON.stringify(domPara.slice(2))}`,
  );

  // ONE Ctrl+Z takes the whole paste — heading, paragraph and both items — back.
  await L.press(page, 'Control+z');
  m = await L.model(ctx);
  const undone = seen(m.blocks) === before && JSON.stringify(await L.domBodyParas(page)) === domBefore;
  check('an HTML paste is one Undo step', undone, `${L.bodyParas(m).length} paragraphs after one undo — ${JSON.stringify(L.bodyParas(m))} DOM ${JSON.stringify(await L.domBodyParas(page))}`);

  // ── Word's HTML ──────────────────────────────────────────────────────────────────────────
  await page.goto(`${ctx.url}?doc=letter.docx`, { waitUntil: 'load' });
  await page.waitForSelector('.page > p[data-block]', { timeout: 20000 });
  await L.type(page, 'From Word:');
  await L.press(page, 'Enter');
  await L.paste(ctx, { text: WORD_TEXT, html: WORD });
  m = await L.model(ctx);
  const word = m.blocks.slice(1, 5);
  const wordDom = [1, 2, 3, 4].map((b) => null);
  for (const b of [1, 2, 3, 4]) wordDom[b - 1] = await domRuns(page, b);
  const wordParas = word.map(paraText);
  const wordKept =
    JSON.stringify(wordParas) === JSON.stringify(WORD_TEXT.split('\n')) &&
    L.bodyParas(m).length === 5 &&
    word.every((p) => p.style_id == null) &&
    word[0].runs.some((r) => r.text === 'Bold' && r.bold === true) &&
    word[0].runs.some((r) => r.text === 'italic' && r.italic === true) &&
    word[0].runs.some((r) => r.text === ' and ' && !r.bold && !r.italic) &&
    // The list paragraphs Word wrote are lists here; the marker glyphs are not text.
    word[1].properties.num_id != null && word[2].properties.num_id != null && word[3].properties.num_id == null &&
    !wordParas.join('').includes('·') && !wordParas.join('').includes('1.') &&
    wordDom[0].some((d) => d[0] === 'Bold' && (d[1] === 'bold' || d[1] === '700') && d[2] === 'normal') &&
    wordDom[0].some((d) => d[0] === 'italic' && d[2] === 'italic') &&
    wordDom[0].some((d) => d[0] === ' and ' && d[1] === '400' && d[2] === 'normal') &&
    (await L.domBodyParas(page)).join('|') === ['From Word:', ...WORD_TEXT.split('\n')].join('|');
  check(
    'pasting from Word (HTML with Office classes) keeps bold, italic and the paragraphs',
    wordKept,
    `${JSON.stringify(wordParas)} lists ${JSON.stringify(word.map((p) => p.properties.num_id))} DOM ${JSON.stringify(wordDom[0])}`,
  );
}

L.run('richpaste', '?doc=letter.docx', flow);
