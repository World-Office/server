// Gate probe for X17-COMPRESS: the precompressed bundle is THE measured 2.6x
// first-paint win (roadmap "THE FIRST PAINT, MEASURED": raw 648 ms / runtime
// gzip 1635 ms = 2.5x REGRESSION, FORBIDDEN / precompressed 246 ms). The gate
// pins every floor the campaign names, over the REAL dist, through a server
// that mirrors wo-docserver's negotiation exactly:
//
//   1. the build emitted <name>.wasm.gz (gzip -9) beside the bundle and the
//      staged .gz is <= 45% of the raw wasm (measured 38.5%);
//   2. a gzip-offering request reads the PRECOMPRESSED variant —
//      Content-Encoding: gzip + Vary: Accept-Encoding — and the wire bytes are
//      <= 45% of raw AND gunzip back to the byte-identical bundle;
//   3. a client that offers NOTHING gets the byte-identical raw bundle and no
//      Content-Encoding at all;
//   4. a stale .gz is never served for a renamed bundle: raw gone + orphaned
//      .gz present → 404 (hashed names make a new build a new filename);
//   5. THE PAINT: the house boot check (#status matching ^(ready|engine) — the
//      same selector gate/odt-page.cjs reads; a body-text regex matches the
//      landing copy and reports a fake boot) in a REAL headless Chromium,
//      3 runs, MEDIAN <= 450 ms — the floor sits between the measured raw 648
//      and precompressed 246, so a runtime-gzip-style regression CANNOT pass;
//   6. the boots themselves fetched the wasm as gzip (the real browser
//      request, recorded by the serving lane, not assumed).
//
// Usage: node gate/precompressed-paint.cjs [distDir]
//   (no arg: the crate's own dist/). Exit code is the gate result.

const fs = require('fs');
const path = require('path');
const http = require('http');
const zlib = require('zlib');
const { chromium } = require('@playwright/test');

const CRATE = path.resolve(__dirname, '..');
const DIST = path.resolve(process.argv[2] || path.join(CRATE, 'dist'));
const MIME = {
  '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css',
  '.wasm': 'application/wasm', '.json': 'application/json',
  '.odt': 'application/vnd.oasis.opendocument.text', '.docx': 'application/octet-stream',
  '.png': 'image/png', '.svg': 'image/svg+xml', '.ico': 'image/x-icon',
  '.gz': 'application/octet-stream',
};
const PAINT_FLOOR_MS = 450;   // measured: precompressed 246, raw 648 — floor between
const WIRE_FLOOR = 0.45;      // measured 38.5% of raw — floor is the measurement minus margin

// ── the serving lane (mirrors wo-docserver serve_ui_fallback exactly) ──
// A bare `*` counts as an offer; an explicit `;q=0` refuses the coding; no
// header → no offer. The raw file is the source of truth: read FIRST, so an
// orphaned .gz whose raw bundle is gone is a 404 (never a stale .gz).
const clientAcceptsGzip = (ae) => {
  if (!ae) return false;
  for (const part of String(ae).split(',')) {
    const segs = part.split(';');
    const coding = (segs[0] || '').trim().toLowerCase();
    if (coding !== 'gzip' && coding !== '*') continue;
    const offered = segs.slice(1).every((p) => {
      const t = p.trim();
      if (!/^q=/i.test(t)) return true;
      const q = parseFloat(t.slice(2));
      return !(q === 0);
    });
    if (offered) return true;
  }
  return false;
};

// what the lane actually served per path — the boot assertion reads this
// (via='browser' = the request carried sec-fetch-*, i.e. the real page)
const served = [];
let servePort = 0;
const serve = http.createServer((req, res) => {
  const viaBrowser = !!req.headers['sec-fetch-dest'];
  let p = decodeURIComponent((req.url || '/').split('?')[0]);
  if (p === '/') p = '/index.html';
  const file = path.join(DIST, path.normalize(p).replace(/^([/\\])+/, ''));
  const gzWanted = clientAcceptsGzip(req.headers['accept-encoding']);
  fs.readFile(file, (err, raw) => {
    if (err) {
      served.push({ path: p, status: 404, gz: false, wire: 0, viaBrowser });
      res.writeHead(404); res.end('not found'); return;
    }
    const base = { 'Vary': 'Accept-Encoding', 'Content-Type': MIME[path.extname(file)] || 'application/octet-stream' };
    if (gzWanted) {
      fs.readFile(file + '.gz', (err2, gz) => {
        if (!err2) {
          served.push({ path: p, status: 200, gz: true, wire: gz.length, viaBrowser });
          res.writeHead(200, { ...base, 'Content-Encoding': 'gzip', 'Content-Length': gz.length });
          res.end(gz);
        } else {
          served.push({ path: p, status: 200, gz: false, wire: raw.length, viaBrowser });
          res.writeHead(200, { ...base, 'Content-Length': raw.length });
          res.end(raw);
        }
      });
    } else {
      served.push({ path: p, status: 200, gz: false, wire: raw.length, viaBrowser });
      res.writeHead(200, { ...base, 'Content-Length': raw.length });
      res.end(raw);
    }
  });
});

const get = (p, headers) => new Promise((resolve, reject) => {
  const req = http.request(
    { host: '127.0.0.1', port: servePort, path: p, headers: headers || {} },
    (res) => {
      const chunks = [];
      res.on('data', (c) => chunks.push(c));
      res.on('end', () => resolve({ status: res.statusCode, headers: res.headers, body: Buffer.concat(chunks) }));
    });
  req.on('error', reject);
  req.end();
});
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

(async () => {
  const wasm = fs.readdirSync(DIST).filter((f) => f.endsWith('_bg.wasm')).sort()[0];
  if (!wasm || !fs.existsSync(path.join(DIST, 'index.html'))) {
    console.error('precompressed-paint: no dist/index.html + *_bg.wasm — build first (flock /tmp/wo-trunk.lock scripts/build-word-wasm.sh)');
    process.exit(2);
  }
  const rawBytes = fs.readFileSync(path.join(DIST, wasm));
  let failed = 0;
  const check = (name, ok, detail = '') => {
    if (!ok) failed++;
    console.log(`${ok ? 'PASS' : 'FAIL'} precompressed-paint: ${name}${detail ? ' — ' + detail : ''}`);
  };

  await new Promise((r) => serve.listen(0, '127.0.0.1', r));
  servePort = serve.address().port;
  const base = `http://127.0.0.1:${servePort}`;
  console.log(`precompressed-paint: serving ${DIST} at ${base} — bundle ${wasm} raw ${rawBytes.length} B`);

  try {
    // ── floor 1: the staged .gz exists and is <= 45% of raw ──────────────
    const gzPath = path.join(DIST, wasm) + '.gz';
    const gzBytes = fs.existsSync(gzPath) ? fs.readFileSync(gzPath) : null;
    const gzPct = gzBytes ? (100 * gzBytes.length / rawBytes.length) : NaN;
    check('build emitted <name>.wasm.gz (gzip -9) beside the bundle', !!gzBytes,
      gzBytes ? `${gzBytes.length} B = ${gzPct.toFixed(1)}% of raw` : `missing ${gzPath}`);
    check(`staged .gz is <= ${(WIRE_FLOOR * 100).toFixed(0)}% of raw`, !!gzBytes && gzBytes.length <= rawBytes.length * WIRE_FLOOR,
      gzBytes ? `${gzPct.toFixed(1)}% (floor ${WIRE_FLOOR * 100}%)` : 'no .gz');
    check('the staged .gz gunzips to the byte-identical bundle',
      !!gzBytes && zlib.gunzipSync(gzBytes).equals(rawBytes),
      gzBytes ? `${zlib.gunzipSync(gzBytes).length} B === ${rawBytes.length} B` : 'no .gz');

    // ── floor 2: the gzip-offering request reads the precompressed variant ──
    const gzResp = await get('/' + wasm, { 'Accept-Encoding': 'gzip, deflate, br, zstd' });
    const gzOk = gzResp.status === 200
      && gzResp.headers['content-encoding'] === 'gzip'
      && gzResp.headers['vary'] === 'Accept-Encoding'
      && gzResp.body.equals(gzBytes || Buffer.alloc(0))
      && gzResp.body.length <= rawBytes.length * WIRE_FLOOR;
    check('gzip-offering request: Content-Encoding: gzip + Vary + wire <= 45% of raw', gzOk,
      `${gzResp.status} enc=${gzResp.headers['content-encoding'] || 'none'} wire=${gzResp.body.length} B (${(100 * gzResp.body.length / rawBytes.length).toFixed(1)}%)`);
    check('the served variant gunzips to the byte-identical bundle',
      gzOk && zlib.gunzipSync(gzResp.body).equals(rawBytes));

    // ── floor 3: the non-offering client gets byte-identical raw ─────────
    const rawResp = await get('/' + wasm, {});
    check('non-offering client: byte-identical raw bundle, no Content-Encoding',
      rawResp.status === 200
      && !rawResp.headers['content-encoding']
      && rawResp.headers['vary'] === 'Accept-Encoding'
      && rawResp.body.equals(rawBytes),
      `${rawResp.status} enc=${rawResp.headers['content-encoding'] || 'none'} ${rawResp.body.length} B`);
    const q0 = await get('/' + wasm, { 'Accept-Encoding': 'gzip;q=0' });
    check('explicit gzip;q=0 refusal gets raw too', q0.status === 200 && !q0.headers['content-encoding'] && q0.body.equals(rawBytes));

    // ── floor 4: a stale .gz is never served for a renamed bundle ────────
    const probe = 'x17-stale-probe_bg.wasm';
    fs.writeFileSync(path.join(DIST, probe) + '.gz', 'STALE-GZ-NEVER-SERVE');
    const stale = await get('/' + probe, { 'Accept-Encoding': 'gzip' });
    const staleOk = stale.status === 404 && !stale.body.includes('STALE-GZ-NEVER-SERVE');
    check('renamed bundle (raw gone, orphaned .gz present) is a 404, never the stale .gz', staleOk,
      `${stale.status}`);
    fs.unlinkSync(path.join(DIST, probe) + '.gz');

    // ── floor 5: THE PAINT — house boot check, 3 runs, median <= 450 ms ──
    const browser = await chromium.launch();
    const page = await (await browser.newContext({ viewport: { width: 1600, height: 1200 } })).newPage();
    const errors = [];
    page.on('pageerror', (e) => errors.push(String(e).slice(0, 200)));
    page.on('console', (m) => m.type() === 'error' && errors.push(m.text().slice(0, 200)));

    const bootOnce = async () => {
      const t0 = Date.now();
      await page.goto(base + '/index.html', { waitUntil: 'domcontentloaded', timeout: 45000 });
      await page.waitForFunction(
        () => /^(ready|engine)/.test((document.getElementById('status') || {}).textContent || ''),
        null, { timeout: 45000 }
      );
      return Date.now() - t0;
    };
    const runs = [];
    try {
      for (let i = 0; i < 3; i++) { runs.push(await bootOnce()); await sleep(300); }
    } catch (e) {
      check('3 boots reached #status ^(ready|engine)', false, String(e).slice(0, 200));
    }
    runs.sort((a, b) => a - b);
    const median = runs.length === 3 ? runs[1] : Infinity;
    check(`median ms-to-ready over 3 runs <= ${PAINT_FLOOR_MS}`, median <= PAINT_FLOOR_MS,
      `runs=${runs.join(' / ')} median=${median === Infinity ? 'n/a' : median} ms (measured: raw 648, precompressed 246)`);
    const wasmServedGz = served.filter((s) => s.viaBrowser && s.path.endsWith('_bg.wasm') && s.status === 200);
    check('the boots fetched the wasm COMPRESSED through the serving lane (real browser request)',
      wasmServedGz.length >= 3 && wasmServedGz.every((s) => s.gz),
      wasmServedGz.map((s) => `${s.gz ? 'gzip' : 'RAW'}:${s.wire}B`).join(' ') || 'no wasm request recorded');
    check('zero page errors across the boots', errors.length === 0, errors.slice(0, 3).join(' | '));
    await browser.close();

    const okAll = failed === 0;
    console.log(okAll
      ? `PAINT-OK — precompressed serving holds every floor: wire ${gzPct.toFixed(1)}% of raw, median to ready ${median} ms over 3 runs`
      : `precompressed-paint: ${failed} FAIL`);
    process.exitCode = okAll ? 0 : 1;
  } catch (e) {
    console.log(`FAIL precompressed-paint: gate lane error — ${String(e).slice(0, 300)}`);
    process.exitCode = 1;
  } finally {
    serve.close();
  }
})().catch((e) => { console.error(String(e).slice(0, 300)); process.exit(1); });
