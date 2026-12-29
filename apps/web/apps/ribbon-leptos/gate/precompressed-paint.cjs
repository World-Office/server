// Gate probe for X17-COMPRESS + X19-BRSERVE: the precompressed bundles are
// THE measured first-paint wins (roadmap "THE FIRST PAINT, MEASURED": raw
// 648 ms / runtime gzip 1635 ms = 2.5x REGRESSION, FORBIDDEN / precompressed
// 246 ms). X19 adds the measured brotli variant — `brotli -q 11` on the
// shipped word bundle = 2,211,570 B = 27.1% of raw, 29.7% fewer bytes than
// gzip's 38.5%, at ~19 s to ENCODE (a build-time cost only). The gate pins
// every floor the campaign names, over the REAL dist, through a server that
// mirrors wo-docserver's negotiation exactly (br > gzip > identity):
//
//   1. the build emitted <name>.wasm.gz (gzip -9) AND <name>.wasm.br
//      (brotli -q 11) beside the bundle; the staged .gz is <= 45% of the raw
//      wasm (measured 38.5%) and the staged .br is <= 30% of raw (measured
//      27.1%); both decode back to the byte-identical bundle;
//   2. a br-offering request reads the PRECOMPRESSED .br variant —
//      Content-Encoding: br + Vary: Accept-Encoding — bytes AS STORED, wire
//      <= 30% of raw; br is only served on an EXPLICIT br offer (a bare `*`
//      offers gzip, never br);
//   3. a gzip-only client STILL gets gz (<= 45%) even with .br staged; an
//      explicit ;q=0 refuses a coding (br;q=0, gzip → gzip; gzip;q=0, br →
//      br);
//   4. a client that offers NOTHING gets the byte-identical raw bundle and no
//      Content-Encoding at all;
//   5. a stale variant is never served for a renamed bundle: raw gone +
//      orphaned .gz/.br present → 404 (hashed names make a new build a new
//      filename);
//   6. THE PAINT: the house boot check (#status matching ^(ready|engine) — the
//      same selector gate/odt-page.cjs reads; a body-text regex matches the
//      landing copy and reports a fake boot) in a REAL headless Chromium,
//      3 runs, MEDIAN <= 450 ms — the floor sits between the measured raw 648
//      and precompressed 246, so a runtime-compression-style regression
//      CANNOT pass;
//   7. the boots themselves fetched the wasm AS BROTLI (the real browser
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
};
const PAINT_FLOOR_MS = 450;   // measured: precompressed 246, raw 648 — floor between
const BR_WIRE_FLOOR = 0.30;   // measured 27.1% of raw — floor is the measurement minus margin
const GZ_WIRE_FLOOR = 0.45;   // measured 38.5% of raw — floor is the measurement minus margin

// ── the serving lane (mirrors wo-docserver serve_ui_fallback exactly) ──
// wo-docserver's offered_codings: br > gzip > identity. brotli ONLY on an
// explicit `br` offer — a bare `*` says "anything you like", it does not say
// "I can decode brotli", so `*` offers gzip. An explicit `;q=0` refuses the
// coding (against `*` too); no header → no offer → raw. The raw file is the
// source of truth: read FIRST, so an orphaned .gz/.br whose raw bundle is
// gone is a 404 (never a stale variant).
const offeredCodings = (ae) => {
  if (!ae) return [];
  const codingOffered = (coding) => {
    for (const part of String(ae).split(',')) {
      const segs = part.split(';');
      const name = (segs[0] || '').trim().toLowerCase();
      if (name !== coding) continue;
      const offered = segs.slice(1).every((p) => {
        const t = p.trim();
        if (!/^q=/i.test(t)) return true;
        return parseFloat(t.slice(2)) > 0;
      });
      if (offered) return true;
    }
    return false;
  };
  const br = codingOffered('br');
  const gz = codingOffered('gzip') || codingOffered('*');
  if (br && gz) return ['br', 'gzip'];
  if (br) return ['br'];
  if (gz) return ['gzip'];
  return [];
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
  const codings = offeredCodings(req.headers['accept-encoding']);
  fs.readFile(file, (err, raw) => {
    if (err) {
      served.push({ path: p, status: 404, coding: null, wire: 0, viaBrowser });
      res.writeHead(404); res.end('not found'); return;
    }
    const base = { 'Vary': 'Accept-Encoding', 'Content-Type': MIME[path.extname(file)] || 'application/octet-stream' };
    const tryCoding = (i) => {
      const coding = codings[i];
      if (!coding) {
        served.push({ path: p, status: 200, coding: null, wire: raw.length, viaBrowser });
        res.writeHead(200, { ...base, 'Content-Length': raw.length });
        res.end(raw);
        return;
      }
      const suffix = coding === 'br' ? '.br' : '.gz';
      fs.readFile(file + suffix, (err2, staged) => {
        if (!err2) {
          served.push({ path: p, status: 200, coding, wire: staged.length, viaBrowser });
          res.writeHead(200, { ...base, 'Content-Encoding': coding, 'Content-Length': staged.length });
          res.end(staged);
        } else {
          tryCoding(i + 1); // preferred coding unstaged → fall down the offer list
        }
      });
    };
    tryCoding(0);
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
    // ── floor 1: both variants staged, sized, and byte-coherent ──────────
    const brPath = path.join(DIST, wasm) + '.br';
    const gzPath = path.join(DIST, wasm) + '.gz';
    const brBytes = fs.existsSync(brPath) ? fs.readFileSync(brPath) : null;
    const gzBytes = fs.existsSync(gzPath) ? fs.readFileSync(gzPath) : null;
    const brPct = brBytes ? (100 * brBytes.length / rawBytes.length) : NaN;
    const gzPct = gzBytes ? (100 * gzBytes.length / rawBytes.length) : NaN;
    check('build emitted <name>.wasm.br (brotli -q 11) beside the bundle', !!brBytes,
      brBytes ? `${brBytes.length} B = ${brPct.toFixed(1)}% of raw` : `missing ${brPath}`);
    check('build emitted <name>.wasm.gz (gzip -9) beside the bundle', !!gzBytes,
      gzBytes ? `${gzBytes.length} B = ${gzPct.toFixed(1)}% of raw` : `missing ${gzPath}`);
    check(`staged .br is <= ${(BR_WIRE_FLOOR * 100).toFixed(0)}% of raw (measured 27.1%)`,
      !!brBytes && brBytes.length <= rawBytes.length * BR_WIRE_FLOOR,
      brBytes ? `${brPct.toFixed(1)}% (floor ${BR_WIRE_FLOOR * 100}%)` : 'no .br');
    check(`staged .gz is <= ${(GZ_WIRE_FLOOR * 100).toFixed(0)}% of raw (measured 38.5%)`,
      !!gzBytes && gzBytes.length <= rawBytes.length * GZ_WIRE_FLOOR,
      gzBytes ? `${gzPct.toFixed(1)}% (floor ${GZ_WIRE_FLOOR * 100}%)` : 'no .gz');
    check('the staged .br brotli-decodes to the byte-identical bundle',
      !!brBytes && zlib.brotliDecompressSync(brBytes).equals(rawBytes),
      brBytes ? `${zlib.brotliDecompressSync(brBytes).length} B === ${rawBytes.length} B` : 'no .br');
    check('the staged .gz gunzips to the byte-identical bundle',
      !!gzBytes && zlib.gunzipSync(gzBytes).equals(rawBytes),
      gzBytes ? `${zlib.gunzipSync(gzBytes).length} B === ${rawBytes.length} B` : 'no .gz');
    check('br beats gzip on the wire (measured 29.7% fewer bytes)',
      !!brBytes && !!gzBytes && brBytes.length < gzBytes.length,
      brBytes && gzBytes ? `br ${brBytes.length} < gz ${gzBytes.length}` : 'missing variant');

    // ── floor 2: the br-offering request reads the .br variant AS STORED ──
    const brResp = await get('/' + wasm, { 'Accept-Encoding': 'gzip, deflate, br, zstd' });
    const brOk = brResp.status === 200
      && brResp.headers['content-encoding'] === 'br'
      && brResp.headers['vary'] === 'Accept-Encoding'
      && brResp.body.equals(brBytes || Buffer.alloc(0))
      && brResp.body.length <= rawBytes.length * BR_WIRE_FLOOR;
    check('br-offering request: Content-Encoding: br + Vary + wire <= 30% of raw', brOk,
      `${brResp.status} enc=${brResp.headers['content-encoding'] || 'none'} wire=${brResp.body.length} B (${(100 * brResp.body.length / rawBytes.length).toFixed(1)}%)`);
    check('the served br variant decodes to the byte-identical bundle',
      brOk && zlib.brotliDecompressSync(brResp.body).equals(rawBytes));

    // ── floor 3: negotiation — br only on an explicit offer ──────────────
    const gzOnly = await get('/' + wasm, { 'Accept-Encoding': 'gzip' });
    const gzOnlyOk = gzOnly.status === 200
      && gzOnly.headers['content-encoding'] === 'gzip'
      && gzOnly.body.equals(gzBytes || Buffer.alloc(0))
      && gzOnly.body.length <= rawBytes.length * GZ_WIRE_FLOOR;
    check('gzip-only client still gets gz (<= 45%) even with .br staged', gzOnlyOk,
      `${gzOnly.status} enc=${gzOnly.headers['content-encoding'] || 'none'} wire=${gzOnly.body.length} B`);
    const star = await get('/' + wasm, { 'Accept-Encoding': '*' });
    check('a bare * offers gzip, NEVER br (it does not say "I decode brotli")',
      star.status === 200 && star.headers['content-encoding'] === 'gzip' && star.body.equals(gzBytes || Buffer.alloc(0)),
      `enc=${star.headers['content-encoding'] || 'none'}`);
    const brRefused = await get('/' + wasm, { 'Accept-Encoding': 'br;q=0, gzip' });
    check('explicit br;q=0 refusal falls to gzip', brRefused.status === 200
      && brRefused.headers['content-encoding'] === 'gzip' && brRefused.body.equals(gzBytes || Buffer.alloc(0)),
      `enc=${brRefused.headers['content-encoding'] || 'none'}`);
    const gzRefused = await get('/' + wasm, { 'Accept-Encoding': 'gzip;q=0, br;q=0.5' });
    check('explicit gzip;q=0 refusal leaves br', gzRefused.status === 200
      && gzRefused.headers['content-encoding'] === 'br' && gzRefused.body.equals(brBytes || Buffer.alloc(0)),
      `enc=${gzRefused.headers['content-encoding'] || 'none'}`);

    // ── floor 4: the non-offering client gets byte-identical raw ─────────
    const rawResp = await get('/' + wasm, {});
    check('non-offering client: byte-identical raw bundle, no Content-Encoding',
      rawResp.status === 200
      && !rawResp.headers['content-encoding']
      && rawResp.headers['vary'] === 'Accept-Encoding'
      && rawResp.body.equals(rawBytes),
      `${rawResp.status} enc=${rawResp.headers['content-encoding'] || 'none'} ${rawResp.body.length} B`);
    const identity = await get('/' + wasm, { 'Accept-Encoding': 'identity' });
    check('identity-only client gets raw too',
      identity.status === 200 && !identity.headers['content-encoding'] && identity.body.equals(rawBytes));

    // ── floor 5: a stale variant is never served for a renamed bundle ────
    const probe = 'x19-stale-probe_bg.wasm';
    fs.writeFileSync(path.join(DIST, probe) + '.gz', 'STALE-GZ-NEVER-SERVE');
    fs.writeFileSync(path.join(DIST, probe) + '.br', 'STALE-BR-NEVER-SERVE');
    const stale = await get('/' + probe, { 'Accept-Encoding': 'br, gzip' });
    const staleOk = stale.status === 404
      && !stale.body.includes('STALE-GZ-NEVER-SERVE')
      && !stale.body.includes('STALE-BR-NEVER-SERVE');
    check('renamed bundle (raw gone, orphaned .br/.gz present) is a 404, never a stale variant', staleOk,
      `${stale.status}`);
    fs.unlinkSync(path.join(DIST, probe) + '.gz');
    fs.unlinkSync(path.join(DIST, probe) + '.br');

    // ── floor 6: THE PAINT — house boot check, 3 runs, median <= 450 ms ──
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
    const wasmServed = served.filter((s) => s.viaBrowser && s.path.endsWith('_bg.wasm') && s.status === 200);
    check('the boots fetched the wasm AS BROTLI through the serving lane (real browser request)',
      wasmServed.length >= 3 && wasmServed.every((s) => s.coding === 'br'),
      wasmServed.map((s) => `${s.coding || 'RAW'}:${s.wire}B`).join(' ') || 'no wasm request recorded');
    check('zero page errors across the boots', errors.length === 0, errors.slice(0, 3).join(' | '));
    await browser.close();

    const okAll = failed === 0;
    console.log(okAll
      ? `PAINT-OK — precompressed serving holds every floor: br ${brPct.toFixed(1)}% of raw (gz ${gzPct.toFixed(1)}%), median to ready ${median} ms over 3 runs`
      : `precompressed-paint: ${failed} FAIL`);
    process.exitCode = okAll ? 0 : 1;
  } catch (e) {
    console.log(`FAIL precompressed-paint: gate lane error — ${String(e).slice(0, 300)}`);
    process.exitCode = 1;
  } finally {
    serve.close();
  }
})().catch((e) => { console.error(String(e).slice(0, 300)); process.exit(1); });
