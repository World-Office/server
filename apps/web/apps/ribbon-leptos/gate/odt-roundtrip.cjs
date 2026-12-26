// Gate probe for the ODT lane (X-ODT-OPEN): the editor's CANONICAL save must boot back.
// The app saves through saveFile → serialize_document_to_odt (ODT is the standard format),
// so the bytes a user keeps are ODT — and Doc::open (the boot seam) must route them to the
// engine's odt parser, not hardcode "docx". This gate proves the LIVE-DOM cycle:
//   boot the LOCAL dist → woSetEditMode → canvas click seeds focus → type text → Ctrl+B
//   → the SAVE lane (the app's own trunk module: discover the live handle by matching
//   dump_model(h) === woProbe('model') over 1000..1200, then serialize_document_to_odt(h)
//   — the exact wasm export the app's save path runs) → write dist/odt-gate.odt
//   → reboot ?doc=odt-gate.odt → the reloaded model carries the text AND the bold run.
// Prints ROUNDTRIP-OK per subject (text, bold). Exit code is the gate result.
// Self-serving: serves dist/ on an ephemeral port (parallel gates never share a server).
const { chromium } = require('@playwright/test');
const http = require('http');
const fs = require('fs');
const path = require('path');

const DIST = path.join(__dirname, '..', 'dist');
const TEXT = 'odt gate roundtrip';
const MIME = {
  '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css',
  '.wasm': 'application/wasm', '.json': 'application/json',
  '.odt': 'application/octet-stream', '.docx': 'application/octet-stream',
  '.png': 'image/png', '.svg': 'image/svg+xml', '.ico': 'image/x-icon',
};

const serve = http.createServer((req, res) => {
  let p = decodeURIComponent((req.url || '/').split('?')[0]);
  if (p === '/') p = '/index.html';
  const file = path.join(DIST, path.normalize(p).replace(/^([/\\])+/, ''));
  fs.readFile(file, (err, data) => {
    if (err) { res.writeHead(404); res.end('not found'); return; }
    res.writeHead(200, { 'Content-Type': MIME[path.extname(file)] || 'application/octet-stream' });
    res.end(data);
  });
});

(async () => {
  let failed = 0;
  const check = (name, ok, detail = '') => {
    if (!ok) failed++;
    console.log(`${ok ? 'PASS' : 'FAIL'} odt: ${name}${detail ? ' — ' + detail : ''}`);
  };

  await new Promise((r) => serve.listen(0, '127.0.0.1', r));
  const base = `http://127.0.0.1:${serve.address().port}`;

  const browser = await chromium.launch();
  const ctx = await browser.newContext({ viewport: { width: 1600, height: 1000 } });
  const page = await ctx.newPage();
  const pageErrors = [];
  page.on('pageerror', (e) => { pageErrors.push(String(e)); console.log(`pageError: ${e}`); });
  const consoleErrors = [];
  page.on('console', (m) => m.type() === 'error' && consoleErrors.push(m.text()));

  const status = () => page.textContent('#status');
  // A healthy boot says `ready`; a failed open is loud: `engine: open failed — …`.
  const waitBoot = (t = 20000) => page.waitForFunction(
    () => /^(ready|engine)/.test(document.querySelector('#status')?.textContent || ''), null, { timeout: t }
  );
  const waitExact = (want, t = 15000) => page.waitForFunction(
    (w) => document.querySelector('#status')?.textContent === w, want, { timeout: t }
  );
  const model = async () => JSON.parse(await page.evaluate(() => window.woProbe('model')));
  const boldRun = (m) =>
    (m.blocks || []).some((b) => (b.runs || []).some((r) => r.bold === true && (r.text || '').trim().length > 0));

  try {
    // ── 1. boot the local dist, seed typing focus, type, bold ──
    await page.goto(`${base}/index.html`, { waitUntil: 'networkidle' });
    await waitBoot();
    const bootStatus = await status();
    check('plain boot', bootStatus === 'ready', bootStatus);
    if (bootStatus !== 'ready') throw new Error(`boot: ${bootStatus}`);

    await page.evaluate(() => window.woSetEditMode(true));
    await page.locator('.page canvas').click({ position: { x: 120, y: 220 } });
    await page.keyboard.type(TEXT, { delay: 15 });
    await waitExact('insert ok');
    check('typed text landed', (await model()).blocks.some((b) => (b.runs || []).some((r) => (r.text || '').includes(TEXT))));

    await page.keyboard.press('Control+a');
    await page.keyboard.press('Control+b');
    const boldLanded = await page
      .waitForFunction(() => {
        try { return JSON.parse(window.woProbe('model')).blocks.some((b) => (b.runs || []).some((r) => r.bold === true && (r.text || '').trim().length > 0)); }
        catch (e) { return false; }
      }, null, { timeout: 10000 })
      .then(() => true)
      .catch(() => false);
    check('Ctrl+B bolds the run (pre-save model)', boldLanded);

    // ── 2. the SAVE lane: the app's own module, the live handle, the exact wasm export ──
    // (the evaluate callback stays free of node-only identifiers — a swallowed
    // ReferenceError here would exhaust the handle scan)
    const saved = await page.evaluate(async () => {
      const html = await (await fetch('/index.html', { cache: 'no-store' })).text();
      const m = html.match(/from\s*['"]([^'"]+\.js)['"]/) || html.match(/import\(\s*['"]([^'"]+\.js)['"]/);
      if (!m) return { error: 'no dist .js import found in index.html' };
      const src = m[1];
      const mod = await import(src);
      const want = window.woProbe('model');
      let handle = -1;
      for (let h = 1000; h <= 1200; h++) {
        let s;
        try { s = await mod.dump_model(h); } catch (e) { continue; }
        if (s === want) { handle = h; break; }
      }
      if (handle < 0) return { error: 'no live handle in 1000..1200 with dump_model(h) === woProbe("model")' };
      const bytes = mod.serialize_document_to_odt(handle);
      return { handle, src, bytes: Array.from(bytes) };
    });
    if (saved.error) throw new Error(`save lane: ${saved.error}`);
    const n = saved.bytes.length;
    const isZip = n > 4 && saved.bytes[0] === 0x50 && saved.bytes[1] === 0x4b;
    check('save lane returned package bytes', isZip, `handle=${saved.handle} via ${saved.src} bytes=${n}`);
    const out = path.join(DIST, 'odt-gate.odt');
    fs.writeFileSync(out, Buffer.from(saved.bytes));
    check('wrote dist/odt-gate.odt', fs.existsSync(out) && fs.statSync(out).size === n);

    // ── 3. reboot over the saved bytes — the boot seam must route ODT to the odt parser ──
    await page.goto(`${base}/index.html?doc=odt-gate.odt`, { waitUntil: 'networkidle' });
    await waitBoot();
    const rebootStatus = await status();
    check('reboot boots the saved ODT', rebootStatus === 'ready', rebootStatus);

    const reloaded = await model();
    const text = (reloaded.blocks || []).flatMap((b) => b.runs || []).map((r) => r.text || '').join('');
    const textOk = text.includes(TEXT);
    const boldOk = rebootStatus === 'ready' && boldRun(reloaded);
    check('reloaded model carries the text', textOk, JSON.stringify(text.slice(0, 140)));
    check('reloaded model carries the bold run', boldOk);

    if (textOk) console.log('ROUNDTRIP-OK text');
    if (boldOk) console.log('ROUNDTRIP-OK bold');
    check('no page errors', pageErrors.length === 0, pageErrors.join(' | ') || consoleErrors.join(' | ') || 'clean');
  } catch (e) {
    check('gate completed', false, String(e).slice(0, 300));
  }

  await browser.close().catch(() => {});
  serve.close();
  process.exit(failed);
})();
