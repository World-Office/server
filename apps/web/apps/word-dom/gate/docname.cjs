// Flow "docname" — the document tab names the document a person opened, not the URL machinery.
// The demo comparison page sends `?doc=` + encodeURIComponent('/demo/files/letter.docx'): the
// tab must read "letter.docx" and that same document must open. A plain ?doc=letter.docx shows
// the same name. Asserts on the DOM (the tab) and the document (the model) — never on #status.
const L = require('./lib.cjs');

L.run('docname', '?doc=%2Fletter.docx', async (ctx, check) => {
  const { page } = ctx;
  await page.waitForSelector('.page > p[data-block]', { timeout: 20000 });

  // What the tab reads, exactly — the span inside .doc-tab carries only the name.
  const tab = () => page.$eval('.doc-tab span', (e) => e.textContent.trim());

  // ── the tab names the file, not the escapes ─────────────────────────────────────────────────
  const encoded = await tab();
  check('the tab shows letter.docx for a percent-encoded path', encoded === 'letter.docx', encoded);

  // ── and the document behind that path opens: the blank template, one empty paragraph ─────────
  const m = await L.model(ctx);
  check(
    'the document opens from that path',
    JSON.stringify(L.bodyParas(m)) === '[""]',
    JSON.stringify(L.bodyParas(m)),
  );

  // ── the plain, unencoded name behaves the same ───────────────────────────────────────────────
  await page.goto(ctx.url + '?doc=letter.docx', { waitUntil: 'load' });
  await page.waitForSelector('.page > p[data-block]', { timeout: 20000 });
  const plain = await tab();
  const m2 = await L.model(ctx);
  check(
    'a plain ?doc=letter.docx shows the same name',
    plain === 'letter.docx' && plain === encoded && JSON.stringify(L.bodyParas(m2)) === '[""]',
    JSON.stringify({ plain, encoded, paras: L.bodyParas(m2) }),
  );
});
