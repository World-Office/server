// Gate probe for X5-WIRE: the AI plugins REAL — translator, thesaurus, ocr through
// /ai/generate (dialog-depth2.cjs's lane, ai-roundtrip.cjs's wire). The floor: ≥2 plugins
// working end-to-end and ≥1 whose effect survives the docx round-trip; the manager listing
// the live plugins is asserted on the way.
//
// THE WIRE (never a stub — the answers come from the real local gateway):
//   the gate serves dist/ AND answers POST /ai/generate by PROXYING to the litellm gateway
//   (LITELLM_BASE, default http://127.0.0.1:4000/v1, LITELLM_API_KEY — the app's same-origin
//   default AI_BASE_URL is exactly this server). Text prompts go to the text model
//   (GATE_AI_MODEL, default glm-5.3-flash); a request carrying `image` (the ocr plugin's
//   vision body — the docserver's /ai/generate contract) goes to the vision model
//   (GATE_VISION_MODEL, default glm-4.6V — measured live: it reads images). The answer is
//   wrapped in the docserver's `{markdown}` shape. Every AI wait is bounded (60 s); a
//   gateway failure surfaces as the app's honest "… failed —" status and a PLUGIN-FAIL.
//
// THE LANE (dialog-depth2's, proven): boot the LOCAL dist (#status ^(ready|engine) →
// woSetEditMode(true) → the '.page canvas' click 120,220 seeds typing) → the plugin's OWN
// affordance (the Plugins-tab ribbon button opens the panel; the panel's Run button
// re-dispatches the command WITH a value) → the AI round-trip → #status quotes the delta →
// dump_model asserts the model REALLY changed (the seed gone / the result present).
//   THE ROUND TRIP: save via the app's own serialize_document (the live handle DISCOVERED by
// dump_model(h) === woProbe('model') scanning 1000..1200) → the bytes land in
// dist/plugins-ai-<plugin>.docx → reboot ?doc=<saved> through the app's own parse lane →
// the plugin's text SURVIVES → SURVIVE-OK.
//   The OCR seed's picture lands through the app's own engine export
// apply_structure_op_with_value(handle, 'insert-image', data-url) — the same module import
// the save lane uses; the caret-pairing rule (the block after the caret) is what the ocr
// run reads (get_selected_image).
//
// The AI is non-deterministic: the verdicts assert the EFFECT SHAPE — the document gained
// text that differs from the seed (translator: the German seed's words are gone; thesaurus:
// the seed word replaced by the picked synonym; ocr: the recognised marker present) — never
// exact strings. Zero page errors tolerated. MANAGER-OK: the manager lists the registered
// plugins and the ≥2 wired ones show `ready` (live), the rest `unavailable`.
//
// Usage: node gate/plugins-ai.cjs [baseUrl]   (no url: serves dist/ itself + the AI route)
// Exit code is the gate result.

const fs = require('fs');
const path = require('path');
const net = require('net');
const http = require('http');
const { spawn } = require('child_process');
const { execFileSync } = require('child_process');

const CRATE = path.resolve(__dirname, '..');
const DIST = path.join(CRATE, 'dist');
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const VIEWPORT = { width: 2400, height: 1400 }; // the census's width: the whole tab bar visible

// ── the AI gateway the same-origin default points at ────────────────────────────────────────
const LITELLM_BASE = (process.env.LITELLM_BASE || 'http://127.0.0.1:4000/v1').replace(/\/?$/, '');
const LITELLM_KEY = process.env.LITELLM_API_KEY || '';
const TEXT_MODEL = process.env.GATE_AI_MODEL || 'glm-5.3-flash';
const VISION_MODEL = process.env.GATE_VISION_MODEL || 'glm-4.6V';
const AI_TIMEOUT_MS = 60000; // the plugins' own honest "… failed —" lands when this bursts

// The OCR seed: a real rendered PNG (PIL, /usr/bin/python3) — the vision model must READ it;
// the gate asserts the marker's digits land in the document.
const OCR_TEXT = 'WO-OCR-2026';
function renderOcrPng() {
  const script = `
import base64, sys
from PIL import Image, ImageDraw, ImageFont
img = Image.new("RGB", (560, 140), "white")
d = ImageDraw.Draw(img)
try:
    import glob
    cands = sorted(glob.glob("/usr/share/fonts/**/DejaVuSans-Bold.ttf", recursive=True)) or \\
            sorted(glob.glob("/usr/share/fonts/**/*Sans*Bold*.ttf", recursive=True))
    font = ImageFont.truetype(cands[0], 64) if cands else ImageFont.load_default(size=64)
except Exception:
    font = ImageFont.load_default(size=64)
d.text((30, 30), ${JSON.stringify(OCR_TEXT)}, fill="black", font=font)
import io
b = io.BytesIO(); img.save(b, "PNG")
sys.stdout.write(base64.b64encode(b.getvalue()).decode())
`;
  return execFileSync('/usr/bin/python3', ['-c', script], { encoding: 'utf8' }).trim();
}

const MIME = {
  '.html': 'text/html', '.js': 'text/javascript', '.mjs': 'text/javascript',
  '.wasm': 'application/wasm', '.css': 'text/css', '.json': 'application/json',
  '.png': 'image/png', '.svg': 'image/svg+xml', '.ico': 'image/x-icon',
  '.map': 'application/json', '.txt': 'text/plain', '.xml': 'application/xml',
  '.ttf': 'font/ttf', '.woff': 'font/woff', '.woff2': 'font/woff2', '.docx':
    'application/vnd.openxmlformats-officedocument.wordprocessingml.document',
};

// Static dist/ + POST /ai/generate proxied to the real litellm gateway (or a deliberate 502
// when the gateway is unreachable — the app answers honestly and the gate fails visibly).
function startServer() {
  return new Promise((resolve, reject) => {
    const srv = http.createServer((req, res) => {
      const url = (req.url || '/').split('?')[0];
      if (req.method === 'POST' && url === '/ai/generate') {
        let body = '';
        req.on('data', (c) => { body += c; if (body.length > 30e6) req.destroy(); });
        req.on('end', async () => {
          let parsed = {};
          try { parsed = JSON.parse(body || '{}'); } catch { /* honest 400 below */ }
          const prompt = typeof parsed.prompt === 'string' ? parsed.prompt : '';
          const image = typeof parsed.image === 'string' && parsed.image.trim() ? parsed.image : null;
          if (!prompt) {
            res.writeHead(400, { 'Content-Type': 'application/json' });
            return res.end(JSON.stringify({ error: 'expected {prompt, format:"markdown"[, image]}' }));
          }
          const model = image ? VISION_MODEL : TEXT_MODEL;
          const message = image
            ? {
                role: 'user',
                content: [
                  { type: 'text', text: prompt },
                  { type: 'image_url', image_url: { url: image } },
                ],
              }
            : { role: 'user', content: prompt };
          const payload = JSON.stringify({
            model,
            max_tokens: 2048,
            messages: [
              { role: 'system', content: 'You are a document assistant. Answer with markdown only, no preamble.' },
              message,
            ],
          });
          let upstream;
          try {
            upstream = await new Promise((ok, bad) => {
              const u = new URL(LITELLM_BASE + '/chat/completions');
              const rq = http.request(
                u,
                {
                  method: 'POST',
                  headers: {
                    'Content-Type': 'application/json',
                    'Content-Length': Buffer.byteLength(payload),
                    ...(LITELLM_KEY ? { Authorization: 'Bearer ' + LITELLM_KEY } : {}),
                  },
                  timeout: AI_TIMEOUT_MS,
                },
                (rs) => {
                  let rb = '';
                  rs.on('data', (c) => { rb += c; });
                  rs.on('end', () => ok({ status: rs.statusCode, body: rb }));
                },
              );
              rq.on('timeout', () => { rq.destroy(new Error('gateway timeout after ' + AI_TIMEOUT_MS + ' ms')); });
              rq.on('error', bad);
              rq.end(payload);
            });
          } catch (e) {
            res.writeHead(502, { 'Content-Type': 'application/json' });
            return res.end(JSON.stringify({ error: 'gateway unreachable: ' + String(e).slice(0, 200) }));
          }
          if (upstream.status !== 200) {
            res.writeHead(502, { 'Content-Type': 'application/json' });
            return res.end(JSON.stringify({ error: `gateway ${upstream.status}: ${upstream.body.slice(0, 200)}` }));
          }
          let content = '';
          try { content = JSON.parse(upstream.body).choices[0].message.content || ''; } catch { /* empty below */ }
          if (!content.trim()) {
            res.writeHead(502, { 'Content-Type': 'application/json' });
            return res.end(JSON.stringify({ error: 'gateway answered empty content' }));
          }
          res.writeHead(200, { 'Content-Type': 'application/json' });
          res.end(JSON.stringify({ status: 'Success', model, format: 'markdown', markdown: content }));
        });
        return;
      }
      if (url === '/favicon.ico') { res.writeHead(204); return res.end(); }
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
  console.log(`${ok ? 'PASS' : 'FAIL'} plugins-ai: ${name}${detail ? ' — ' + detail : ''}`);
  if (!ok) failed++;
};

(async () => {
  if (!fs.existsSync(path.join(DIST, 'index.html'))) {
    console.error('plugins-ai: no dist/index.html — build first (trunk build --release)');
    process.exit(2);
  }
  const ocrB64 = renderOcrPng();
  const ocrDataUrl = 'data:image/png;base64,' + ocrB64;

  let base = process.argv[2] || '';
  let srv = null;
  if (!base) {
    const r = await startServer();
    srv = r.srv;
    base = 'http://127.0.0.1:' + r.port + '/';
  }
  base = base.replace(/\/?$/, '/');
  const jsFile = fs.readdirSync(DIST).find((f) => f.endsWith('.js') && !f.endsWith('.config.js'));
  if (!jsFile) { console.error('plugins-ai: no trunk .js in dist/'); process.exit(2); }
  const bindingsUrl = '/' + jsFile;
  console.log(`plugins-ai: serving ${DIST} at ${base} — AI ${LITELLM_BASE} (text ${TEXT_MODEL}, vision ${VISION_MODEL})`);

  const { chromium } = require('@playwright/test');
  const browser = await chromium.launch();
  const page = await (await browser.newContext({ viewport: VIEWPORT })).newPage();
  const errors = [];
  page.on('pageerror', (e) => errors.push(String(e).slice(0, 200)));
  page.on('console', (m) => m.type() === 'error' && errors.push(m.text().slice(0, 200)));

  try {
    // ── reads (the house lane's) ──
    const modelJson = async () => JSON.parse(await page.evaluate(() => window.woProbe('model')));
    const status = () => page.evaluate(() => (document.getElementById('status') || {}).textContent || '');
    const settle = async () => {
      let s = await status();
      for (let i = 0; i < 10; i++) { await sleep(250); const s2 = await status(); if (s2 === s) return s; s = s2; }
      return s;
    };
    const boot = async (url) => {
      await page.goto(url, { waitUntil: 'domcontentloaded', timeout: 45000 });
      await page.waitForFunction(() => { const s = document.getElementById('status'); return s && /^(ready|engine)/.test(s.textContent); }, { timeout: 45000 });
      await page.evaluate(() => window.woSetEditMode(true));
      await sleep(500);
      await page.locator('.page canvas').first().click({ position: { x: 120, y: 220 } });
      await sleep(250);
      await settle();
    };
    const typeText = async (text) => {
      await page.locator('.page canvas').first().click({ position: { x: 120, y: 220 } });
      await sleep(200);
      await page.keyboard.type(text, { delay: 3 });
      await sleep(400);
    };
    const ensureTab = async (tab) => {
      const cur = await page.evaluate(() => (document.querySelector('section[role=tabpanel]') || {}).getAttribute('data-tab') || '');
      if (cur !== tab) { await page.locator('#tab-' + tab).click(); await sleep(400); }
    };
    // The live handle + the module (the app's own exports; the save lane's discovery).
    const withModule = () => page.evaluate(async (url) => {
      const live = window.woProbe ? window.woProbe('model') : null;
      const m = await import(url);
      let handle = -1;
      for (let h = 1000; h < 1200; h++) {
        try { if (m.dump_model(h) === live) { handle = h; break; } } catch (e) { /* not live */ }
      }
      return { handle };
    }, bindingsUrl);
    // THE SAVE: the app's own serialize_document (a pure read of the live model).
    const saveBytes = () => page.evaluate(async (url) => {
      const live = window.woProbe ? window.woProbe('model') : null;
      const m = await import(url);
      if (typeof m.serialize_document !== 'function' || typeof m.dump_model !== 'function')
        return { error: 'bindings missing' };
      let handle = -1;
      for (let h = 1000; h < 1200; h++) {
        try { if (m.dump_model(h) === live) { handle = h; break; } } catch (e) { /* not live */ }
      }
      if (handle < 0) return { error: 'no live handle matched woProbe("model")' };
      const bytes = m.serialize_document(handle);
      const b = new Uint8Array(bytes);
      let s = '';
      for (let i = 0; i < b.length; i += 0x8000) s += String.fromCharCode.apply(null, b.subarray(i, i + 0x8000));
      return { b64: btoa(s), n: b.length, handle };
    }, bindingsUrl);
    // The AI wait: the immediate line says "request sent" and never quotes; the FINAL answer
    // (applied-and-quoted, or the honest failure) replaces it. Bounded, gateway-local.
    const waitAiFinal = async () => {
      const t0 = Date.now();
      let s = await status();
      let stable = 0;
      while (Date.now() - t0 < AI_TIMEOUT_MS + 15000) {
        await sleep(500);
        const s2 = await status();
        if (s2 === s) stable++; else stable = 0;
        s = s2;
        if (!s.includes('request sent') && stable >= 1) return s;
      }
      return s;
    };
    const textOf = (m) =>
      (m.blocks || [])
        .map((b) => ((b.runs || []).map((r) => r.text || '').join('') || (b.rows ? '<table>' : '')))
        .join('\n');
    const squash = (t) => (t || '').replace(/\s+/g, ' ').trim();

    // ── THE MANAGER: the listing is the honesty ──
    await boot(base);
    await ensureTab('plugins');
    await page.locator('#plugin-manager').click();
    await sleep(400);
    const mgr = await page.evaluate(() => {
      const panel = document.getElementById('ops-plugins');
      const rows = [...(panel || {}).querySelectorAll('.pl-row')];
      return {
        visible: !!(panel && panel.offsetParent !== null),
        title: (panel || {}).querySelector('.pl-title')?.textContent || '',
        meta: (panel || {}).querySelector('.pl-meta')?.textContent || '',
        rows: rows.length,
        live: rows.filter((r) => r.querySelector('.pl-status.live')).map((r) => r.querySelector('span')?.textContent || ''),
        unavailable: rows.filter((r) => r.querySelector('.pl-status.unavailable')).length,
        liveIds: rows.filter((r) => r.querySelector('.pl-status.live')).map((r) => r.querySelector('.pl-status')?.getAttribute('id') || r.textContent.trim().split(/\s+/)[0]),
      };
    });
    check('manager: the dialog opens and lists the registry', mgr.visible && mgr.rows >= 12, `${mgr.rows} rows — ${mgr.meta}`);
    check('manager: ≥2 wired plugins show ready/live', mgr.live.length >= 2, `live: ${mgr.live.join(', ')}`);
    check('manager: the unwired plugins stay unavailable', mgr.unavailable >= 1, `${mgr.unavailable} unavailable`);
    if (mgr.visible && mgr.rows >= 12 && mgr.live.length >= 2 && mgr.unavailable >= 1) {
      console.log(`MANAGER-OK pluginManager — ${mgr.rows} listed, live: ${mgr.live.join(', ')}`);
    } else {
      console.log('MANAGER-FAIL pluginManager — ' + JSON.stringify(mgr));
    }

    // ── shared legs: run → assert the model delta → save → reboot → survive ──
    const saveAndReboot = async (name) => {
      const sb = await saveBytes();
      if (sb.error) throw new Error('save lane: ' + sb.error);
      const bytes = Buffer.from(sb.b64, 'base64');
      if (bytes.length !== sb.n || bytes.length < 100) throw new Error('save produced ' + sb.n + ' bytes');
      fs.writeFileSync(path.join(DIST, name), bytes);
      return { file: name, bytes: bytes.length };
    };

    // ═══ translator: the selection translates and REPLACES the selection ═══
    {
      console.log('plugins-ai: translator …');
      await boot(base);
      const seed = 'Der schnelle braune Fuchs springt über den faulen Hund.';
      await typeText(seed);
      await page.keyboard.press('Control+a');
      await sleep(300);
      const before = squash(textOf(await modelJson()));
      await ensureTab('plugins');
      await page.locator('#translator').click();
      await sleep(300);
      const runVisible = await page.locator('#translator-run').isVisible().catch(() => false);
      if (!runVisible) throw new Error('translator: the panel run button never mounted');
      await page.locator('#translator-run').click();
      const st = await waitAiFinal();
      const okSt = st.startsWith('translator ok');
      const after = squash(textOf(await modelJson()));
      const changed = after !== before && after.length > 0;
      const seedGone = !after.includes('springt') && !after.includes('Fuchs');
      check('translator: #status answers the applied delta', okSt, st.slice(0, 120));
      check('translator: the model gained text differing from the seed', changed && seedGone, `before "${before}" → after "${after.slice(0, 120)}"`);
      if (okSt && changed && seedGone) {
        console.log(`PLUGIN-OK translator — status: ${st.trim()}; model now: "${after.slice(0, 100)}"`);
      } else {
        console.log(`PLUGIN-FAIL translator — status: ${st.trim()}; model: "${after.slice(0, 120)}"`);
      }
      // THE ROUND TRIP
      const saved = await saveAndReboot('plugins-ai-translator.docx');
      await boot(base + '?doc=' + saved.file);
      const reloaded = squash(textOf(await modelJson()));
      const result = squash((st.match(/the selection is now: "([^"]+)"/) || [])[1] || '');
      const survives = result ? reloaded.includes(result) : false;
      check('translator: the result survives the docx round-trip', survives, `saved ${saved.bytes} B → reloaded "${reloaded.slice(0, 100)}"`);
      if (survives) console.log(`SURVIVE-OK translator — "${result.slice(0, 60)}" is in the rebooted document`);
      else console.log(`SURVIVE-FAIL translator — wanted "${result.slice(0, 60)}", reloaded "${reloaded.slice(0, 100)}"`);
    }

    // ═══ thesaurus: the word at the selection → synonyms → a pick replaces the word ═══
    {
      console.log('plugins-ai: thesaurus …');
      await boot(base);
      const seed = 'The happy fox stays happy today.';
      await typeText(seed);
      const hd = await withModule();
      if (hd.handle < 0) throw new Error('thesaurus: no live handle matched woProbe("model")');
      const handle = hd.handle;
      // Select the word "happy" (the engine's own select_range on the live handle).
      const sel = await page.evaluate(async ({ url, h }) => {
        const m = await import(url);
        const para = JSON.parse(window.woProbe('model')).blocks[0];
        const text = (para.runs || []).map((r) => r.text || '').join('');
        const i = text.indexOf('happy');
        if (i < 0) return { error: 'the seed lost its word' };
        m.select_range(h, 0, i, i + 'happy'.length, 'A4', 'portrait', 90);
        return { i, text };
      }, { url: bindingsUrl, h: handle });
      if (sel.error) throw new Error('thesaurus: ' + sel.error);
      await sleep(300);
      await ensureTab('plugins');
      await page.locator('#thesaurus').click();
      await sleep(300);
      if (!(await page.locator('#thesaurus-run').isVisible().catch(() => false)))
        throw new Error('thesaurus: the panel run button never mounted');
      await page.locator('#thesaurus-run').click();
      const stFind = await waitAiFinal();
      const findOk = stFind.startsWith('thesaurus ok') && /synonyms for "happy"/.test(stFind);
      const chips = await page.evaluate(() =>
        [...document.querySelectorAll('#ops-plugins .th-word')].map((b) => b.textContent.trim()));
      check('thesaurus: the synonyms list renders', findOk && chips.length >= 1, `${chips.length} chips: ${chips.slice(0, 5).join(', ')} — ${stFind.slice(0, 80)}`);
      if (!findOk || !chips.length) {
        console.log(`PLUGIN-FAIL thesaurus — find: ${stFind.trim()}`);
      } else {
        // Pick the first chip that is NOT the seed word (the run excludes it, but be exact).
        const pick = chips.find((w) => w.toLowerCase() !== 'happy') || chips[0];
        await page.locator('#ops-plugins .th-word').first().click();
        const stApply = await waitAiFinal();
        const applyOk = stApply.startsWith('thesaurus ok') && stApply.includes('replaced');
        const after = squash(textOf(await modelJson()));
        const wordGone = !after.includes('happy');
        const synIn = after.includes(pick);
        check('thesaurus: the pick replaced the word in the model', applyOk && wordGone && synIn, `pick "${pick}" — ${stApply.slice(0, 100)} — model "${after}"`);
        if (applyOk && wordGone && synIn) {
          console.log(`PLUGIN-OK thesaurus — "${pick}" replaced "happy"; model: "${after}"`);
        } else {
          console.log(`PLUGIN-FAIL thesaurus — apply: ${stApply.trim()}; model: "${after}"`);
        }
        // THE ROUND TRIP (the applied state must survive, the seed word must stay gone)
        const saved = await saveAndReboot('plugins-ai-thesaurus.docx');
        await boot(base + '?doc=' + saved.file);
        const reloaded = squash(textOf(await modelJson()));
        const survives = reloaded.includes(pick) && !reloaded.includes('happy');
        check('thesaurus: the applied synonym survives the docx round-trip', survives, `saved ${saved.bytes} B → reloaded "${reloaded}"`);
        if (survives) console.log(`SURVIVE-OK thesaurus — "${pick}" is in the rebooted document, "happy" is gone`);
        else console.log(`SURVIVE-FAIL thesaurus — reloaded "${reloaded}"`);
      }
    }

    // ═══ ocr: the image at the caret → the vision route → the text at the caret ═══
    {
      console.log('plugins-ai: ocr …');
      await boot(base);
      await typeText('figure: ');
      const hd = await withModule();
      if (hd.handle < 0) throw new Error('ocr: no live handle matched woProbe("model")');
      // The seed's picture: the engine's own insert-image on the live handle (the same
      // module import the save lane uses); it lands right after the caret's paragraph.
      const ins = await page.evaluate(async ({ url, h, dataUrl }) => {
        const m = await import(url);
        try {
          m.apply_structure_op_with_value(h, 'insert-image', dataUrl, 'A4', 'portrait', 90);
          return { ok: true };
        } catch (e) { return { error: String(e) }; }
      }, { url: bindingsUrl, h: hd.handle, dataUrl: ocrDataUrl });
      if (ins.error) throw new Error('ocr seed: ' + ins.error);
      await sleep(500);
      const seededImg = await page.evaluate(() => JSON.parse(window.woProbe('model')).blocks.some((b) => b.image || b.kind === 'image' || b.type === 'image'));
      check('ocr: the seed picture is in the model', seededImg, 'insert-image on the live handle');
      await ensureTab('plugins');
      await page.locator('#ocr').click();
      await sleep(300);
      if (!(await page.locator('#ocr-run').isVisible().catch(() => false)))
        throw new Error('ocr: the panel run button never mounted');
      await page.locator('#ocr-run').click();
      const st = await waitAiFinal();
      const okSt = st.startsWith('ocr ok');
      const after = squash(textOf(await modelJson()));
      const marker = /2026/.test(after) || /WO[\s-]?OCR/i.test(after);
      check('ocr: #status answers the recognised text', okSt, st.slice(0, 120));
      check('ocr: the model gained the recognised marker', okSt && marker, `model "${after.slice(0, 140)}"`);
      if (okSt && marker) {
        console.log(`PLUGIN-OK ocr — status: ${st.trim()}; model: "${after.slice(0, 100)}"`);
      } else {
        console.log(`PLUGIN-FAIL ocr — status: ${st.trim()}; model: "${after.slice(0, 140)}"`);
      }
      // THE ROUND TRIP (the recognised text survives; the image travels with the docx)
      const saved = await saveAndReboot('plugins-ai-ocr.docx');
      await boot(base + '?doc=' + saved.file);
      const reloaded = squash(textOf(await modelJson()));
      const survives = /2026/.test(reloaded) || /WO[\s-]?OCR/i.test(reloaded);
      check('ocr: the recognised text survives the docx round-trip', survives, `saved ${saved.bytes} B → reloaded "${reloaded.slice(0, 120)}"`);
      if (survives) console.log('SURVIVE-OK ocr — the recognised text is in the rebooted document');
      else console.log(`SURVIVE-FAIL ocr — reloaded "${reloaded.slice(0, 120)}"`);
    }

    // ── zero page errors ──
    check('zero page errors across the whole gate', errors.length === 0, errors.slice(0, 4).join(' | '));
  } catch (e) {
    check('gate completed without a lane error', false, String(e).slice(0, 300));
  } finally {
    await browser.close();
    if (srv) srv.close();
  }

  console.log(failed === 0 ? 'plugins-ai: ALL GREEN' : `plugins-ai: ${failed} FAIL`);
  process.exit(failed === 0 ? 0 : 1);
})().catch((e) => { console.error(e); process.exit(1); });
