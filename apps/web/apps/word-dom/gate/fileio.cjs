// Flow "fileio" — open and save on the document store. The contract is the repository's own:
// GET /api/documents/<id>/contents returns the document's bytes, PUT /api/documents/<id>/contents
// writes them (core/crates/wo-docserver editor_docs.rs; services/storage-service). This flow
// serves that contract itself: a small Node http server on its OWN port — a second origin, so the
// browser's CORS preflight is part of the proof — that serves a .docx on GET and stores what it
// receives on PUT, then serves the stored bytes. The checks read what the store received (the
// method, the path, the headers, the bytes — unzipped) and what the editor shows on reopening
// (the model and the DOM). A plain file URL (`?doc=letter.docx`) must still download on Save.
const fs = require('fs');
const http = require('http');
const path = require('path');
const L = require('./lib.cjs');

// The paragraphs of a .docx's word/document.xml as plain text — the gate's own reading of a file
// (the editor's is wo_model) — so a check can compare what the store holds with what the editor
// shows. Plain text only (no tables, no fields): enough for the documents this flow writes.
function xmlParas(buf) {
  const xml = L.zipEntry(buf, 'word/document.xml') || '';
  const body = xml.slice(xml.indexOf('<w:body>'));
  return body
    .split('</w:p>')
    .slice(0, -1)
    .map((seg) => {
      let text = '';
      for (const m of seg.matchAll(/<w:t(?:\s[^>]*)?>([^<]*)<\/w:t>/g)) text += m[1];
      return text.replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&quot;/g, '"').replace(/&amp;/g, '&');
    });
}

// The store: GET /api/documents/<id>/contents serves the bytes it holds, PUT stores them (the
// docserver answers `{"ok":true,"size":N}`), then GET serves the stored bytes. `tokenFor` makes
// an id need `Authorization: Bearer <token>` (DOCSERVER_AUTH_ENABLED), `refusePut` makes it
// answer a PUT with [status, body] (the 409 lock mismatch, the 403 of a protected document).
// `log` is every real request (the preflight is not a request for the document).
function startStore() {
  return new Promise((resolve, reject) => {
    const docs = new Map();
    const tokenFor = new Map();
    const refusePut = new Map();
    const log = [];
    const served = [];
    const putWaiters = [];
    const cors = {
      'Access-Control-Allow-Origin': '*',
      'Access-Control-Allow-Methods': 'GET, PUT, OPTIONS',
      'Access-Control-Allow-Headers': 'Authorization, Content-Type',
      'Access-Control-Max-Age': '600',
    };
    const server = http.createServer((req, res) => {
      const chunks = [];
      req.on('data', (c) => chunks.push(c));
      req.on('end', () => {
        const body = Buffer.concat(chunks);
        const { pathname } = new URL(req.url, 'http://store');
        const reply = (status, headers, payload) => {
          res.writeHead(status, { ...cors, ...headers });
          res.end(payload);
        };
        if (req.method === 'OPTIONS') {
          reply(204, {}, null);
          return;
        }
        const m = /^\/api\/documents\/([^/]+)\/contents$/.exec(pathname);
        if (!m) {
          reply(404, { 'Content-Type': 'text/plain' }, 'not found');
          return;
        }
        const id = m[1];
        const entry = { method: req.method, path: pathname, id, authorization: req.headers.authorization || null, body };
        log.push(entry);
        const authorized = () => !tokenFor.has(id) || req.headers.authorization === `Bearer ${tokenFor.get(id)}`;
        if (req.method === 'GET') {
          if (!docs.has(id) || !authorized()) {
            reply(docs.has(id) ? 401 : 404, { 'Content-Type': 'text/plain' }, 'no');
            return;
          }
          served.push(docs.get(id));
          reply(
            200,
            {
              'Content-Type': 'application/vnd.openxmlformats-officedocument.wordprocessingml.document',
              'X-WOPI-ItemVersion': String(Date.now()),
            },
            docs.get(id),
          );
          return;
        }
        if (req.method === 'PUT') {
          if (!docs.has(id) || !authorized()) {
            reply(docs.has(id) ? 401 : 404, { 'Content-Type': 'text/plain' }, 'no');
            return;
          }
          if (refusePut.has(id)) {
            const [status, payload] = refusePut.get(id);
            reply(status, { 'Content-Type': 'application/json' }, payload);
          } else {
            docs.set(id, body);
            reply(200, { 'Content-Type': 'application/json' }, JSON.stringify({ ok: true, size: body.length }));
          }
          for (const w of putWaiters.splice(0)) w(entry);
          return;
        }
        reply(405, { 'Content-Type': 'text/plain' }, 'method not allowed');
      });
    });
    server.on('error', reject);
    server.listen(0, '127.0.0.1', () => {
      const url = `http://127.0.0.1:${server.address().port}`;
      resolve({
        url,
        docs,
        tokenFor,
        refusePut,
        log,
        served,
        contents: (id) => `${url}/api/documents/${id}/contents`,
        // Resolves with the log entry of the next PUT the store receives.
        nextPut: () =>
          new Promise((res, rej) => {
            const t = setTimeout(() => rej(new Error('the store received no PUT')), 15000);
            putWaiters.push((entry) => {
              clearTimeout(t);
              res(entry);
            });
          }),
        close: () => new Promise((r) => server.close(r)),
      });
    });
  });
}

const statusText = (page) => page.$eval('#status', (e) => e.textContent.trim());

(async () => {
  // The blank "new document" template is the document in the store (common.sh puts it in dist/).
  const seed = fs.readFileSync(path.join(L.DIST, 'letter.docx'));
  const store = await startStore();
  const ID = 'letter.docx';
  store.docs.set(ID, seed);
  const DOC = store.contents(ID);
  const TYPED = 'Saved to the document store, then reopened.';

  await L.run('fileio', `?doc=${DOC}`, async (ctx, check) => {
    const { page } = ctx;
    await page.waitForSelector('.page > p[data-block]', { timeout: 20000 });
    let downloads = 0;
    page.on('download', () => downloads++);

    // ── opened from the store ───────────────────────────────────────────────────────────────────
    let m = await L.model(ctx);
    const tab = await page.$eval('.doc-tab span', (e) => e.textContent.trim());
    const gets = () => store.log.filter((r) => r.method === 'GET');
    check(
      'a document opened from a document store URL (?doc=<store>/api/documents/<id>/contents) loads and shows its name in the document tab',
      tab === ID
        && JSON.stringify(L.bodyParas(m)) === JSON.stringify(xmlParas(seed))
        && JSON.stringify(await L.domBodyParas(page)) === JSON.stringify(xmlParas(seed))
        && gets().length === 1
        && gets()[0].path === `/api/documents/${ID}/contents`,
      JSON.stringify({ tab, model: L.bodyParas(m), gets: gets().map((g) => g.path) }),
    );

    // ── Save sends the changed document back to that same URL ──────────────────────────────────
    await L.placeCaret(page, 0, 0);
    await L.type(page, TYPED);
    m = await L.model(ctx);
    const before = L.bodyParas(m);
    const puts = () => store.log.filter((r) => r.method === 'PUT');
    const downloadsBefore = downloads;
    const putArrived = store.nextPut();
    await page.click('header button:has-text("Save")');
    const put = await putArrived;
    // The outcome is reported in the status bar: wait for the report, then read it.
    await page
      .waitForFunction(() => /saved/i.test(document.querySelector('#status').textContent), null, { timeout: 10000 })
      .catch(() => {});
    const status = await statusText(page);
    check(
      'Save sends the changed document back to that same URL and reports success',
      put.method === 'PUT'
        && put.path === `/api/documents/${ID}/contents`
        && put.path === gets()[0].path
        && L.zipEntryNames(put.body).includes('word/document.xml')
        && JSON.stringify(xmlParas(put.body)) === JSON.stringify(before)
        && before[0] === TYPED
        && /^saved\b/i.test(status)
        && !/fail|error|http/i.test(status)
        && puts().length === 1
        && downloads === downloadsBefore,
      JSON.stringify({ method: put.method, path: put.path, bytes: put.body.length, status, paras: xmlParas(put.body) }),
    );

    // ── reopening the document from the store shows the edit ───────────────────────────────────
    await page.goto(`${ctx.url}?doc=${DOC}`, { waitUntil: 'load' });
    await page.waitForSelector('.page > p[data-block]', { timeout: 20000 });
    m = await L.model(ctx);
    const dom = await L.domBodyParas(page);
    const secondGet = gets()[1];
    check(
      'reopening the document from the store shows the edit',
      JSON.stringify(L.bodyParas(m)) === JSON.stringify(before)
        && JSON.stringify(dom) === JSON.stringify(before)
        && gets().length === 2
        && secondGet
        && secondGet.path === put.path
        && store.served[1].equals(put.body),
      JSON.stringify({ model: L.bodyParas(m), dom, gets: gets().map((g) => g.path) }),
    );

    // ── a plain file URL still downloads on Save ────────────────────────────────────────────────
    const requestsBefore = store.log.length;
    await page.goto(`${ctx.url}?doc=letter.docx`, { waitUntil: 'load' });
    await page.waitForSelector('.page > p[data-block]', { timeout: 20000 });
    await L.placeCaret(page, 0, 0);
    await L.type(page, TYPED);
    const [download] = await Promise.all([
      page.waitForEvent('download'),
      page.click('header button:has-text("Save")'),
    ]);
    const file = path.join(L.DIST, 'fileio-plain.docx');
    await download.saveAs(file);
    const bytes = fs.readFileSync(file);
    const plainTab = await page.$eval('.doc-tab span', (e) => e.textContent.trim());
    check(
      'a document opened from a plain file URL still downloads on Save, as before',
      /\.docx$/.test(download.suggestedFilename())
        && bytes.length > 1000
        && bytes[0] === 0x50
        && bytes[1] === 0x4b
        && JSON.stringify(xmlParas(bytes)) === JSON.stringify(before)
        && plainTab === 'letter.docx'
        && store.log.length === requestsBefore,
      JSON.stringify({ name: download.suggestedFilename(), bytes: bytes.length, storeRequests: store.log.length - requestsBefore }),
    );
    await page.goto(`${ctx.url}?doc=fileio-plain.docx`, { waitUntil: 'load' });
    await page.waitForSelector('.page > p[data-block]', { timeout: 20000 });
    const reopened = await L.domBodyParas(page);
    check('the downloaded file re-opens with the typed text', JSON.stringify(reopened) === JSON.stringify(before), JSON.stringify(reopened));

    // ── the token: `?token=` is the bearer token, on open and on save (not in the manifest) ──────
    const TOK_ID = 'secret-report.docx';
    const TOKEN = 'fileio-bearer-7f3a';
    store.docs.set(TOK_ID, seed);
    store.tokenFor.set(TOK_ID, TOKEN);
    await page.goto(`${ctx.url}?doc=${store.contents(TOK_ID)}&token=${TOKEN}`, { waitUntil: 'load' });
    await page.waitForSelector('.page > p[data-block]', { timeout: 20000 });
    const tokenGet = gets().find((g) => g.id === TOK_ID);
    await L.placeCaret(page, 0, 0);
    await L.type(page, 'Opened with a token.');
    const put2Arrived = store.nextPut();
    await page.click('header button:has-text("Save")');
    const put2 = await put2Arrived;
    await page
      .waitForFunction(() => /saved/i.test(document.querySelector('#status').textContent), null, { timeout: 10000 })
      .catch(() => {});
    check(
      'the token query parameter is sent as the bearer token on open and on save',
      !!tokenGet
        && tokenGet.authorization === `Bearer ${TOKEN}`
        && put2.method === 'PUT'
        && put2.path === `/api/documents/${TOK_ID}/contents`
        && put2.authorization === `Bearer ${TOKEN}`
        && JSON.stringify(xmlParas(put2.body)) === JSON.stringify(['Opened with a token.'])
        && /^saved\b/i.test(await statusText(page)),
      JSON.stringify({ get: tokenGet && { path: tokenGet.path, authorization: tokenGet.authorization }, put: { method: put2.method, path: put2.path, authorization: put2.authorization } }),
    );

    // ── a save the store refuses is reported as refused (not in the manifest) ────────────────────
    // On its own page: the browser logs the store's 409 as a console error, which is the store's
    // doing, not the editor's.
    const LOCK_ID = 'locked-minutes.docx';
    store.docs.set(LOCK_ID, seed);
    store.refusePut.set(LOCK_ID, [409, JSON.stringify({ error: 'lock mismatch' })]);
    const page2 = await ctx.browser.newPage();
    const downloads2 = [];
    page2.on('download', (d) => downloads2.push(d));
    await page2.goto(`${ctx.url}?doc=${store.contents(LOCK_ID)}`, { waitUntil: 'load' });
    await page2.waitForSelector('.page > p[data-block]', { timeout: 20000 });
    await L.placeCaret(page2, 0, 0);
    await L.type(page2, 'This save is refused.');
    const put3Arrived = store.nextPut();
    await page2.click('header button:has-text("Save")');
    const put3 = await put3Arrived;
    await page2
      .waitForFunction(() => /save/i.test(document.querySelector('#status').textContent), null, { timeout: 10000 })
      .catch(() => {});
    const status3 = await statusText(page2);
    check(
      'a save the store refuses is reported as refused, and downloads nothing',
      put3.method === 'PUT'
        && put3.path === `/api/documents/${LOCK_ID}/contents`
        && /409/.test(status3)
        && !/saved/i.test(status3)
        && downloads2.length === 0,
      JSON.stringify({ method: put3.method, path: put3.path, status: status3 }),
    );
    await page2.close();
  });
  await store.close();
})().catch((e) => {
  console.log(`FAIL fileio: the store could not start — ${e.message.split('\n')[0]}`);
  process.exitCode = 1;
});
