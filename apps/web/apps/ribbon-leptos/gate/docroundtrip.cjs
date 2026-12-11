// E2E gate probe: the WASM editor as a REAL docserver client — native wasm b2b, end to end.
//
// The gate script (docroundtrip.sh) boots a real wo-docserver binary on a free port with the
// trunk-built ribbon dist as its EDITOR_UI_DIR, creates a document via POST /api/documents/new,
// snapshots its pre-edit bytes (GET /api/documents/{id}/contents), then hands us:
//   argv[1] = the editor URL  http://127.0.0.1:PORT/word/?doc_id=<id>   (SERVED BY THE DOCSERVER)
//   argv[2] = the docserver document id
//   argv[3] = path of the pre-edit contents snapshot
//
// What we assert, in order (exit 0 iff ALL pass):
//   1. the docserver-served wasm editor boots from the document id: #status becomes `ready`
//      (a `doc load failed — …` note is a loud FAIL — the docclient GET did not return bytes);
//   2. the engine actually opened the fetched bytes (woProbe lines >= 1);
//   3. typing at the caret inserts (`insert ok` — the document is editable);
//   4. File > Save (#file-save → saveFile) PUTs through the docclient and the LANDED status is
//      exactly `saveFile ok (saved to docserver)` — the docserver accepted the PUT;
//   5. GET /api/documents/{id}/contents again (through the browser, same origin as the editor)
//      returns bytes that DIFFER from the pre-edit snapshot and are a real docx zip — the edit
//      PERSISTED through the real docserver, not just in the page.
// Any pageerror is a FAIL. Exit code is the gate result.
//
// Run:  bash apps/web/apps/ribbon-leptos/gate/docroundtrip.sh   (spawns this probe)
const { chromium } = require('@playwright/test');
const fs = require('fs');

const url = process.argv[2];
const docId = process.argv[3];
const prePath = process.argv[4];
if (!url || !docId || !prePath) {
  console.log('FAIL docroundtrip: usage: node docroundtrip.cjs <editor-url> <doc-id> <pre-edit.docx>');
  process.exit(1);
}

let failed = 0;
const check = (name, ok, detail = '') => {
  if (!ok) failed++;
  console.log(`${ok ? 'PASS' : 'FAIL'} docroundtrip: ${name}${detail ? ' — ' + detail : ''}`);
};

(async () => {
  const pre = fs.readFileSync(prePath);
  const browser = await chromium.launch();
  // Same launch idiom as gate/sweep.cjs: clipboard-read/write on the context.
  const page = await (
    await browser.newContext({
      viewport: { width: 1600, height: 1000 },
      permissions: ['clipboard-read', 'clipboard-write'],
    })
  ).newPage();
  const errors = [];
  page.on('pageerror', (e) => errors.push(e.message.split('\n')[0]));
  page.on('console', (m) =>
    m.type() === 'error' && !/status of 404|Failed to load resource/.test(m.text()) && errors.push(m.text()),
  );

  try {
    // ── 1+2. the docserver-served editor boots from ?doc_id= (docclient GET contents → engine) ──
    await page.goto(url, { waitUntil: 'networkidle' });
    await page.waitForFunction(
      () => /^(ready|doc load failed)/.test(document.querySelector('#status')?.textContent ?? ''),
      null,
      { timeout: 30000 },
    );
    const bootStatus = (await page.textContent('#status')) ?? '';
    check('editor served by the docserver boots ?doc_id= to ready', bootStatus === 'ready', bootStatus);
    if (bootStatus === 'ready') {
      const lines = Number(await page.evaluate(() => window.woProbe('lines')));
      check('engine opened the docserver bytes', lines >= 1, `${lines} lines`);
    }

    // ── 3. the document is editable: click the page, type ──
    await page.locator('.page canvas').first().click({ position: { x: 100, y: 100 } });
    await page.keyboard.type(`wasm-docserver-roundtrip-${Date.now()}`);
    await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'insert ok', null, {
      timeout: 15000,
    });
    check('typed text into the docserver-backed document', true);

    // ── 4. File > Save → saveFile → docclient PUT /api/documents/{id}/contents ──
    //    Transient ack is `saveFile ok (saving to the docserver…)`; the LANDED status — the
    //    spawned PUT's outcome — must be exactly `saveFile ok (saved to docserver)`.
    //    #file-save lives on the File tab since the backstage move (fa1cced16) — open it first
    //    (the ai-roundtrip pattern: the display:none-until-open control needs its opener).
    await page.click('[role=tab]#tab-file');
    await page.click('#file-save');
    await page.waitForFunction(
      () => document.querySelector('#status')?.textContent === 'saveFile ok (saved to docserver)',
      null,
      { timeout: 20000 },
    );
    check('saveFile PUTs through the docserver (landed status)', true);

    // ── 5. re-read the document FROM the docserver and diff against the pre-edit snapshot ──
    const b64 = await page.evaluate(async (id) => {
      const r = await fetch(`/api/documents/${encodeURIComponent(id)}/contents`);
      if (!r.ok) throw new Error(`GET /api/documents/${id}/contents → ${r.status}`);
      const buf = new Uint8Array(await r.arrayBuffer());
      let s = '';
      for (let i = 0; i < buf.length; i += 0x8000) {
        s += String.fromCharCode(...buf.subarray(i, i + 0x8000));
      }
      return btoa(s);
    }, docId);
    const saved = Buffer.from(b64, 'base64');
    check('GET contents after save returns bytes', saved.length > 0, `${saved.length} B`);
    check('saved bytes are a docx zip (PK…)', saved.subarray(0, 2).toString('latin1') === 'PK');
    check(
      'saved docx DIFFERS from the pre-edit contents — the edit persisted',
      Buffer.compare(saved, pre) !== 0,
      `pre ${pre.length} B → saved ${saved.length} B`,
    );
  } catch (e) {
    check('probe completed without an uncaught error', false, e.message.split('\n')[0]);
  }

  check('no page errors', errors.length === 0, errors.slice(0, 3).join(' | '));
  await browser.close().catch(() => {});
  console.log(failed === 0 ? 'docroundtrip: ROUND-TRIP PERSISTED' : `docroundtrip: ${failed} check(s) FAILED`);
  process.exit(failed === 0 ? 0 : 1);
})();
