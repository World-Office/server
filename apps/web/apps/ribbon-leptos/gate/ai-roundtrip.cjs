// Gate probe: the AI value path round-trip (WIRING-AI-ROUNDTRIP).
// Two servers, two legs, one exit code:
//   Leg A — wired: server A serves dist/ AND answers POST /ai/generate with a deterministic
//     markdown body (the docserver shape; index.html defaults window.AI_BASE_URL to the
//     origin, so the app is wired to exactly this server). The stub enforces the request
//     contract ({prompt, format:"markdown"} — anything else is a 400), so a passing leg
//     proves the payload shape, not just a canned answer. Clicking Run must POST, apply the
//     returned markdown into the document and answer in #status.
//   Leg B — unwired: server B serves dist/ but answers /ai/generate with 404 — what
//     "AI_BASE_URL unset" means on a plain origin (same-origin default, no route). Run must
//     keep the honest "AI not wired" answer in #status and must NOT mutate the document.
// Exit code is the gate result; every check asserts; page errors are FAILs.
const http = require('http');
const path = require('path');
const fs = require('fs');
const { chromium } = require('@playwright/test');

const DIST = process.argv[2];
if (!DIST || !fs.existsSync(path.join(DIST, 'index.html'))) {
  console.error('usage: node ai-roundtrip.cjs <dist-dir>');
  process.exit(2);
}

const MARKER = 'AI roundtrip ok';
const MIME = {
  '.html': 'text/html', '.js': 'text/javascript', '.mjs': 'text/javascript',
  '.wasm': 'application/wasm', '.css': 'text/css', '.json': 'application/json',
  '.png': 'image/png', '.svg': 'image/svg+xml', '.ico': 'image/x-icon',
  '.map': 'application/json', '.txt': 'text/plain', '.xml': 'application/xml',
  '.ttf': 'font/ttf', '.woff': 'font/woff', '.woff2': 'font/woff2',
};

// Static dist/ + the AI contract route (or a deliberate 404 for the unwired leg).
function startServer(withRoute) {
  return new Promise((resolve, reject) => {
    const srv = http.createServer((req, res) => {
      const url = (req.url || '/').split('?')[0];
      if (req.method === 'POST' && url === '/ai/generate') {
        let body = '';
        req.on('data', (c) => { body += c; if (body.length > 1e6) req.destroy(); });
        req.on('end', () => {
          if (!withRoute) {
            res.writeHead(404, { 'Content-Type': 'text/plain' });
            return res.end('no such route');
          }
          let parsed = {};
          try { parsed = JSON.parse(body || '{}'); } catch { parsed = {}; }
          // The contract ai.rs must send: the typed prompt + format "markdown".
          if (typeof parsed.prompt !== 'string' || parsed.prompt.length === 0 || parsed.format !== 'markdown') {
            res.writeHead(400, { 'Content-Type': 'application/json' });
            return res.end(JSON.stringify({ error: 'expected {prompt, format:"markdown"}' }));
          }
          res.writeHead(200, { 'Content-Type': 'application/json' });
          res.end(JSON.stringify({ markdown: `## ${MARKER}\n\n- prompt: ${parsed.prompt}` }));
        });
        return;
      }
      let rel = url === '/' ? '/index.html' : decodeURIComponent(url);
      const file = path.join(DIST, path.normalize(rel).replace(/^(\.\.[/\\])+/, ''));
      if (!file.startsWith(DIST) || !fs.existsSync(file) || !fs.statSync(file).isFile()) {
        res.writeHead(404, { 'Content-Type': 'text/plain' });
        return res.end('not found');
      }
      res.writeHead(200, { 'Content-Type': MIME[path.extname(file)] || 'application/octet-stream' });
      fs.createReadStream(file).pipe(res);
    });
    srv.on('error', reject);
    srv.listen(0, '127.0.0.1', () => resolve({ srv, port: srv.address().port }));
  });
}

let failed = 0;
const check = (name, ok, detail) => {
  console.log(`${ok ? 'PASS' : 'FAIL'} ai-roundtrip: ${name}${detail ? ' — ' + detail : ''}`);
  if (!ok) failed++;
};

async function boot(page, url) {
  await page.goto(url, { waitUntil: 'networkidle' });
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'ready');
  await page.evaluate(() => window.woSetEditMode(true));
  // Put the caret in a text run so the value path's insert has somewhere to land.
  await page.locator('.page').first().click();
  await page.keyboard.type('hello ');
}

async function runLeg(url, leg) {
  const browser = await chromium.launch();
  const page = await (await browser.newContext({ viewport: { width: 1600, height: 1000 } })).newPage();
  const errors = [];
  page.on('pageerror', (e) => errors.push(e.message));
  page.on('console', (m) => {
    if (m.type() !== 'error') return;
    // The unwired leg's premise IS a 404 on /ai/generate — the browser logs that expected
    // refusal as a console error. Exactly that line is the leg working; anything else fails.
    if (leg === 'unwired' && m.text().includes('404') && m.location()?.url?.includes('/ai/generate')) return;
    errors.push(m.text());
  });
  try {
    await boot(page, url);

    // The AI tab is up and the panel shows the resolved backend (the same origin here).
    await page.click('[role=tab]#tab-ai');
    const backend = await page.textContent('#ops-ai-settings p');
    check(`${leg}: panel names the resolved backend`, /Backend: http:\/\/127\.0\.0\.1:\d+/.test(backend || ''), backend);

    if (leg === 'wired') {
      // The panels are compact dialogs: display:none until their ribbon button opens them
      // (ops/ai.rs, 6bcea8921). Click the opener first or page.fill waits forever.
      await page.click('#ai-chatbot');
      // Type a prompt into the chatbot Run box and click Run.
      await page.fill('#ops-ai-chatbot .ai-prompt', 'summarize this document');
      await page.click('#ops-ai-chatbot .ai-run');
      // The async answer must land: applied, not just "sent".
      await page.waitForFunction(() =>
        document.querySelector('#status')?.textContent.includes('AI text applied'));
      const status = await page.textContent('#status');
      check('wired: #status answers the applied value path', status.startsWith('aiChatbot ok'), status);

      // Document truth: select all and read through the engine probe. The response markdown
      // must be in the document, and the echoed prompt proves the REQUEST carried it.
      await page.locator('.page').first().click();
      await page.keyboard.press('Control+A');
      const doc = await page.evaluate(() => window.woProbe('selected'));
      check('wired: returned markdown lands in the document', doc.includes(MARKER), JSON.stringify(doc.slice(0, 200)));
      check('wired: document carries the typed prompt (round-trip, not canned)',
        doc.includes('prompt: summarize this document'), JSON.stringify(doc.slice(0, 200)));
      check('wired: seed text still present before the insert', doc.startsWith('hello'), JSON.stringify(doc.slice(0, 60)));
    } else {
      // Unwired origin: Run must answer honestly and leave the document alone.
      await page.click('#ai-summarization');
      await page.fill('#ops-ai-summarization .ai-prompt', 'summarize this document');
      await page.click('#ops-ai-summarization .ai-run');
      await page.waitForFunction(() =>
        document.querySelector('#status')?.textContent.includes('not wired'));
      const status = await page.textContent('#status');
      check('unwired: #status keeps the honest "AI not wired" answer', status.includes('AI not wired'), status);
      check('unwired: no success is faked', !status.includes('AI text applied'), status);

      await page.locator('.page').first().click();
      await page.keyboard.press('Control+A');
      const doc = await page.evaluate(() => window.woProbe('selected'));
      check('unwired: document is NOT mutated', doc === 'hello ', JSON.stringify(doc));
      check('unwired: no markdown leaked into the document', !doc.includes(MARKER), JSON.stringify(doc.slice(0, 120)));
    }

    check(`${leg}: no page errors`, errors.length === 0, errors.join(' | ').slice(0, 300));
  } catch (e) {
    check(`${leg}: probe ran to completion`, false, String(e).slice(0, 300));
  } finally {
    await browser.close().catch(() => {});
  }
}

(async () => {
  const wired = await startServer(true);
  const unwired = await startServer(false);
  try {
    await runLeg(`http://127.0.0.1:${wired.port}/`, 'wired');
    await runLeg(`http://127.0.0.1:${unwired.port}/`, 'unwired');
  } finally {
    wired.srv.close();
    unwired.srv.close();
  }
  console.log(failed === 0 ? 'ai-roundtrip: ALL PASS' : `ai-roundtrip: ${failed} FAIL`);
  process.exit(failed === 0 ? 0 : 1);
})().catch((e) => { console.error('ai-roundtrip: crashed —', e); process.exit(1); });
