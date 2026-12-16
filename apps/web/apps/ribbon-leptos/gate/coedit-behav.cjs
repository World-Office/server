// coedit-behav.cjs — the CLIENT-SIDE behavior suite of the co-edit link in real Chromium
// (gate/coedit-behav.sh runs it through the house common.sh trunk-serve; this probe boots the
// rest itself). Same machine as gate/coedit-e2e.cjs — the boot (shim, trio, WOPI mint,
// editor boot helpers) is copied from it VERBATIM so the two gates measure one stack.
//
// The FIVE behaviors X-CO-E2E's floors (converge / cursor / late-join) do not touch — each
// one is a DECLARED contract, and a "pass" below means the measured behavior matched it:
//
//   1. self-echo-filter          A types N chars; A's model carries every char EXACTLY ONCE
//                                (the service rebroadcasts A's own frames to A — the filter
//                                must swallow them) and A's own id is absent from A's own
//                                woProbe("cursors"). Which of the two the wire really did
//                                (the echoes were ON the socket) is in the evidence.
//   2. presence-ui-renders       A + B joined: the CE-PRESENCE surfaces render BOTH
//                                participants (the remote flag `.wo-remote-cursor` /
//                                `.rc-flag` on each page for the OTHER peer, in the roster
//                                color; the Online tab's `#cloud-collab-count` pill = 2).
//                                B closes its page; A's roster drops to one within a grace
//                                window — or the stale entry is recorded as the behavior.
//   3. degrade-once-stays-solo   The coauthoring SERVICE is killed mid-session. #status
//                                shows the once-only solo sentence ("co-edit offline — solo",
//                                ops/coedit.rs degrade()) EXACTLY ONCE over a ~5 s sample
//                                (no retry spin: no new /ws relay, no new /sessions fetch),
//                                and A keeps editing (typing still mutates the model).
//   4. concurrent-same-position  A and B put carets at the SAME path and type distinctive
//                                markers concurrently. Both models are recorded; pass means
//                                they agree byte-identically — whatever that agreement is.
//   5. rejoin-catches-up         B closes mid-session, A keeps typing, B rejoins on a FRESH
//                                page (same doc): B's model converges to A's through the
//                                catch-up path and B's link stays joined (never degrades).
//
// MEASURED VERDICT (2026-12-15, tests/parity/coedit-behav-results.json): 1, 2, 3, 5 PASS;
// 4 FAILS HONESTLY — interleaved same-position typing DIVERGES even with a fully serialized
// wire order (both sides publish the identical path sequence, yet each computes its next path
// against its own document and apply_op transforms neither the remote path nor the local caret).
// The fix is a client/engine design change outside this gate's file scope; the assert stays
// red rather than being redefined. Two client findings are named in the evidence:
// #coa-same-position-diverges (leg 4) and #coa-stale-flag-after-left (leg 2: the roster drops,
// the RemoteCursor flag does not).
//
// THE MEASURED MACHINE: see coedit-e2e.cjs — target/debug wo-docserver (WOPI_HOST = the
// shim's mock host) + target/debug coauthoring-service (fresh sqlite) + the loopback
// same-origin shim (dist/ + /api,/hosting → docserver + /sessions → service + the /ws
// tap-relay). Nothing in the browser is faked: every state below is read through
// window.woProbe("model" | "cursors" | "coedit"), the #status line and the rendered DOM.
// The shim's TAP is a passive observer of the service's own broadcasts (bytes untouched);
// its late-joiner replay and /sessions/{id}/ops route are the recorded X-CO-E2E deviation
// (the service has no ops replay for a document_op late joiner) — restated in the results.
//
// Every wait is polled with its own deadline; a leg that cannot complete degrades to a FAIL
// line with its measured reason, never a hang. Results land in
// tests/parity/coedit-behav-results.json as { base_url, asserts: [{name, pass, evidence, ms}] }.
//
// Run: bash apps/web/apps/ribbon-leptos/gate/coedit-behav.sh
// (needs WO_E2E_NODE_MODULES + the trunk dist/ common.sh builds; cargo on PATH for the two
//  service binaries — built here if missing, then spawned; everything is cleaned up on exit).

'use strict';

const path = require('path');
const fs = require('fs');
const os = require('os');
const http = require('http');
const net = require('net');
const crypto = require('crypto');
const { execFileSync, spawn } = require('child_process');

const NM = process.env.WO_E2E_NODE_MODULES || '/tmp/wo-pw/node_modules';
const { chromium } = require(path.join(NM, 'playwright'));

const ROOT = path.resolve(__dirname, '..', '..', '..', '..', '..');
const CRATE = path.join(ROOT, 'apps', 'web', 'apps', 'ribbon-leptos');
const DIST = path.join(CRATE, 'dist');
const FIXTURE = path.join(CRATE, 'tests', 'fixture', 'rich-fixture.docx');
const RESULTS = path.join(ROOT, 'tests', 'parity', 'coedit-behav-results.json');
const DOCSERVER_BIN = path.join(ROOT, 'target', 'debug', 'wo-docserver');
const COAUTH_BIN = path.join(ROOT, 'target', 'debug', 'coauthoring-service');

const RUN = {
  stamp: Date.now().toString(36),
  children: [],
  tmp: null,
  closed: false,
};

const SOLO_RE = /co-edit offline — solo/;

// ── small process / http helpers (verbatim from coedit-e2e.cjs) ───────────

function cleanup() {
  if (RUN.closed) return;
  RUN.closed = true;
  for (const c of RUN.children) {
    try { c.kill('SIGKILL'); } catch { /* already gone */ }
  }
  if (RUN.tmp) {
    try { fs.rmSync(RUN.tmp, { recursive: true, force: true }); } catch { /* best effort */ }
  }
}
process.on('exit', cleanup);
process.on('SIGINT', () => process.exit(130));
process.on('SIGTERM', () => process.exit(143));
process.on('unhandledRejection', (e) => { console.error('coedit-behav: unhandled:', e); process.exit(1); });

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/** Poll `probe()` until truthy or `ms` elapse (null on timeout). */
async function waitFor(probe, ms, step = 400) {
  const t0 = Date.now();
  for (;;) {
    let v = null;
    try { v = await probe(); } catch { v = null; }
    if (v) return v;
    if (Date.now() - t0 > ms) return null;
    await sleep(step);
  }
}

/** A free loopback port (bound, read, released — the spawner binds it next). */
function freePort() {
  return new Promise((resolve, reject) => {
    const srv = net.createServer();
    srv.unref();
    srv.on('error', reject);
    srv.listen(0, '127.0.0.1', () => {
      const { port } = srv.address();
      srv.close(() => resolve(port));
    });
  });
}

const httpGet = (url) => fetch(url, { signal: AbortSignal.timeout(5000) });

async function waitHealthy(url, what, ms = 20000) {
  const ok = await waitFor(async () => {
    const r = await httpGet(url);
    return r.ok ? r : null;
  }, ms, 300);
  if (!ok) throw new Error(what + ' never became healthy at ' + url);
}

// ── the coauthoring WS frame codec (tap + inject; the bytes themselves are piped raw) ──

const WS_GUID = '258EAFA5-E914-47DA-95CA-C5AB0DC85B11';

/** Minimal RFC6455 reader: parses complete frames out of a byte stream (masked or not). */
class WsReader {
  constructor() { this.buf = Buffer.alloc(0); this.frag = null; this.fragOp = 0; }
  push(chunk, onFrame) {
    this.buf = this.buf.length ? Buffer.concat([this.buf, chunk]) : Buffer.from(chunk);
    for (;;) {
      const f = this.tryFrame();
      if (!f) break;
      this.emit(f, onFrame);
    }
  }
  tryFrame() {
    const b = this.buf;
    if (b.length < 2) return null;
    const fin = (b[0] & 0x80) !== 0;
    const opcode = b[0] & 0x0f;
    const masked = (b[1] & 0x80) !== 0;
    let len = b[1] & 0x7f;
    let off = 2;
    if (len === 126) {
      if (b.length < 4) return null;
      len = b.readUInt16BE(2); off = 4;
    } else if (len === 127) {
      if (b.length < 10) return null;
      const big = b.readBigUInt64BE(2);
      if (big > 16n * 1024n * 1024n) throw new Error('ws frame too large for the tap');
      len = Number(big); off = 10;
    }
    let mask = null;
    if (masked) {
      if (b.length < off + 4) return null;
      mask = b.subarray(off, off + 4); off += 4;
    }
    if (b.length < off + len) return null;
    const payload = Buffer.from(b.subarray(off, off + len));
    this.buf = Buffer.from(b.subarray(off + len));
    if (mask) for (let i = 0; i < payload.length; i++) payload[i] ^= mask[i & 3];
    return { fin, opcode, payload };
  }
  emit(f, onFrame) {
    if ((f.opcode === 0x1 || f.opcode === 0x2) && !f.fin) {
      this.frag = this.frag ? Buffer.concat([this.frag, f.payload]) : Buffer.from(f.payload);
      this.fragOp = f.opcode;
      return;
    }
    if (f.opcode === 0x0) { // final continuation
      const op = this.fragOp;
      const payload = this.frag ? Buffer.concat([this.frag, f.payload]) : f.payload;
      this.frag = null;
      onFrame(op, payload, true);
      return;
    }
    onFrame(f.opcode, f.payload, f.fin);
  }
}

/** One server→client TEXT frame (unmasked, per RFC6455). */
function wsTextFrame(str) {
  const payload = Buffer.from(str, 'utf8');
  const head = payload.length < 126
    ? Buffer.from([0x81, payload.length])
    : payload.length < 65536
      ? (() => { const h = Buffer.alloc(4); h[0] = 0x81; h[1] = 126; h.writeUInt16BE(payload.length, 2); return h; })()
      : (() => { const h = Buffer.alloc(10); h[0] = 0x81; h[1] = 127; h.writeBigUInt64BE(BigInt(payload.length), 2); return h; })();
  return Buffer.concat([head, payload]);
}

// ── the same-origin shim (coedit-e2e.cjs, plus the request/relay counters this suite reads) ──

function startShim(opts) {
  const dist = opts.dist, docPort = opts.docPort, coauthPort = opts.coauthPort, wopiBytes = opts.wopiBytes;
  const state = {
    oplog: new Map(), // "user:rev" → { user_id, revision, raw, at } — insertion order kept
    wopiSaves: [],    // PutFile bodies that reached the mock host
    relays: [],       // every /ws relay start: { at, uid } — the "no retry spin" witness
    sessionReqs: [],  // every proxied /sessions* HTTP request: { at, path }
    frames: [],       // every document_op envelope seen on any leg (the tap)
    t0: Date.now(),
    replays: [],      // per late connection: injected envelope count
    opsServed: 0,
    serviceDeadAt: 0, // set by the harness when it kills the service (leg 3)
  };

  const noteOp = (raw, src, conn) => {
    try {
      const v = JSON.parse(raw);
      if (v && v.type === 'document_op' && v.envelope
        && typeof v.envelope.user_id === 'string'
        && Number.isFinite(v.envelope.revision)) {
        const key = v.envelope.user_id + ':' + v.envelope.revision;
        if (!state.oplog.has(key)) {
          state.oplog.set(key, { user_id: v.envelope.user_id, revision: v.envelope.revision, raw, at: Date.now() });
        }
        state.frames.push({
          at: Date.now() - state.t0, src, conn: conn || '?',
          user: v.envelope.user_id, rev: v.envelope.revision,
          payload: JSON.stringify({ op: v.envelope.op, at: v.envelope.at, content: v.envelope.content }).slice(0, 120),
        });
      }
    } catch { /* a frame that is not a document_op Json — nothing to record */ }
  };

  const server = http.createServer((req, res) => {
    route(req, res).catch((e) => {
      if (!res.headersSent) res.writeHead(502, { 'content-type': 'text/plain' });
      try { res.end('shim: ' + e.message); } catch { /* socket gone */ }
    });
  });

  const MIME = {
    '.html': 'text/html; charset=utf-8', '.js': 'text/javascript', '.css': 'text/css',
    '.wasm': 'application/wasm', '.json': 'application/json', '.svg': 'image/svg+xml',
    '.png': 'image/png', '.ico': 'image/x-icon',
    '.docx': 'application/vnd.openxmlformats-officedocument.wordprocessingml.document',
    '.map': 'application/json', '.txt': 'text/plain', '.woff2': 'font/woff2',
  };

  function serveStatic(p, res) {
    let rel = decodeURIComponent(p.split('?')[0]);
    if (rel === '/' || rel === '/editors/document' || rel === '/editors/document/') rel = '/index.html';
    const abs = path.join(dist, path.normalize(rel).replace(/^([.][.][/\\])+/, ''));
    if (!abs.startsWith(dist) || !fs.existsSync(abs) || fs.statSync(abs).isDirectory()) {
      // SPA-ish fallback: any extension-less path is an editor boot on its index.
      if (!path.extname(rel)) {
        const idx = path.join(dist, 'index.html');
        if (fs.existsSync(idx)) {
          res.writeHead(200, { 'content-type': MIME['.html'] });
          fs.createReadStream(idx).pipe(res);
          return;
        }
      }
      res.writeHead(404, { 'content-type': 'text/plain' });
      res.end('shim: not found');
      return;
    }
    res.writeHead(200, { 'content-type': MIME[path.extname(abs)] || 'application/octet-stream' });
    fs.createReadStream(abs).pipe(res);
  }

  function proxy(req, res, port) {
    if (port === coauthPort && new URL(req.url, 'http://x').pathname.startsWith('/sessions')) {
      state.sessionReqs.push({ at: Date.now() - state.t0, path: req.url.split('?')[0], method: req.method });
    }
    const headers = Object.assign({}, req.headers, { host: '127.0.0.1:' + port });
    const up = http.request({ host: '127.0.0.1', port, path: req.url, method: req.method, headers }, (pr) => {
      res.writeHead(pr.statusCode, pr.headers);
      pr.pipe(res);
    });
    up.on('error', (e) => {
      if (!res.headersSent) res.writeHead(502, { 'content-type': 'text/plain' });
      try { res.end('proxy :' + port + ': ' + e.message); } catch { /* socket gone */ }
    });
    req.pipe(up);
  }

  // The OCIS stand-in (the WOPI HOST side of the docserver's client):
  //   GET  /wopi/files/{fid}            CheckFileInfo (no UserId → anonymous boots)
  //   GET  /wopi/files/{fid}/contents   GetFile → the real fixture bytes
  //   POST /wopi/files/{fid}            LockFile / UnlockFile / RefreshLock
  //   POST /wopi/files/{fid}/contents   PutFile (recorded; the honest sink)
  function mockWopi(req, res) {
    const p = new URL(req.url, 'http://x').pathname;
    const isContents = p.endsWith('/contents');
    if (req.method === 'GET' && isContents) {
      res.writeHead(200, { 'content-type': MIME['.docx'], 'content-length': wopiBytes.length });
      res.end(wopiBytes);
      return;
    }
    if (req.method === 'POST' && isContents) {
      const chunks = [];
      req.on('data', (c) => chunks.push(c));
      req.on('end', () => {
        state.wopiSaves.push(Buffer.concat(chunks).length);
        res.writeHead(200, { 'content-type': 'application/json' });
        res.end('{}');
      });
      return;
    }
    if (req.method === 'POST') {
      // the lock dance — swallowed like the docserver's own mock scripts
      res.writeHead(200, { 'content-type': 'application/json' });
      res.end('{}');
      return;
    }
    if (req.method === 'GET') {
      res.writeHead(200, { 'content-type': 'application/json' });
      res.end(JSON.stringify({
        BaseFileName: 'coedit-behav.docx',
        Size: wopiBytes.length,
        Version: String(state.wopiSaves.length + 1),
        UserId: '',
        UserFriendlyName: 'Admin',
        IsAnonymousUser: false,
        OwnerId: 'admin',
        SupportsLocks: true,
        UserCanWrite: true,
        ReadOnly: false,
      }));
      return;
    }
    res.writeHead(405); res.end();
  }

  // GET /sessions/{id}/ops?since=N — the catch-up contract in the shape
  // wo_editor_shell::coedit::parse_ops_since reads ({"ops":[...]}), served from the
  // captured broadcast log (the X-CO-E2E deviation: the service has no such route).
  function serveOps(req, res) {
    const u = new URL(req.url, 'http://x');
    const since = Number(u.searchParams.get('since') || 0) || 0;
    const ops = [...state.oplog.values()].filter((o) => o.revision > since).map((o) => o.raw);
    state.opsServed = Math.max(state.opsServed, ops.length);
    res.writeHead(200, { 'content-type': 'application/json' });
    res.end(JSON.stringify({ ops }));
  }

  async function route(req, res) {
    const p = new URL(req.url, 'http://x').pathname;
    if (p.startsWith('/wopi/')) return mockWopi(req, res);
    if (/^\/sessions\/[^/]+\/ops$/.test(p)) return serveOps(req, res);
    if (p.startsWith('/sessions')) return proxy(req, res, coauthPort);
    if (p.startsWith('/api/') || p.startsWith('/hosting/')) return proxy(req, res, docPort);
    return serveStatic(p, res);
  }

  // The /ws/{session_id} relay: browser ⇄ service, bytes untouched, frames tapped.
  server.on('upgrade', (req, browser, head) => {
    const m = /^\/ws\/([^/?]+)/.exec(req.url);
    if (!m) { browser.destroy(); return; }
    const uid = new URL(req.url, 'http://x').searchParams.get('user_id') || '';
    // THE LATE-JOINER SET, taken at connection start: every op captured BEFORE this
    // socket existed. The service broadcasts only to connections that already exist,
    // so these are exactly the ops this socket would otherwise never see — anything
    // captured later arrives live and must NOT be replayed (the app's apply path has
    // no dedupe; a double delivery would splice the text twice).
    const history = [...state.oplog.values()].filter((o) => o.user_id !== uid);
    const key = req.headers['sec-websocket-key'] || crypto.randomBytes(16).toString('base64');
    const accept = crypto.createHash('sha1').update(key + WS_GUID).digest('base64');
    // Accept the browser's upgrade WITHOUT negotiating extensions (no permessage-deflate
    // → every frame stays plain text and the tap reads true bytes).
    browser.write('HTTP/1.1 101 Switching Protocols\r\n' +
      'Upgrade: websocket\r\nConnection: Upgrade\r\n' +
      'Sec-WebSocket-Accept: ' + accept + '\r\n\r\n');
    if (head && head.length) browser.unshift(head);

    const up = net.connect(coauthPort, '127.0.0.1', () => {
      const ownKey = crypto.randomBytes(16).toString('base64');
      up.write('GET ' + req.url + ' HTTP/1.1\r\nHost: 127.0.0.1:' + coauthPort + '\r\n' +
        'Upgrade: websocket\r\nConnection: Upgrade\r\n' +
        'Sec-WebSocket-Key: ' + ownKey + '\r\nSec-WebSocket-Version: 13\r\n\r\n');
    });
    state.relays.push({ at: Date.now() - state.t0, uid: uid || '(anon)' });

    const toSvc = new WsReader(); // browser → service (client frames are masked)
    const toBr = new WsReader();  // service → browser (the broadcast tap)
    let upHeadersDone = false;
    let hbuf = Buffer.alloc(0);
    let injected = false;

    const svcFrame = (opcode, payload) => {
      if (opcode === 0x1) noteOp(payload.toString('utf8'), 's2c', uid);
    };

    const inject = () => {
      if (injected || browser.destroyed) return;
      injected = true;
      for (const op of history) {
        try { browser.write(wsTextFrame(op.raw)); } catch { break; }
      }
      state.replays.push({ user_id: uid || '(anon)', injected: history.length, captured: state.oplog.size, at: Date.now() - state.t0, revisions: history.map((o) => o.revision), users: [...new Set(history.map((o) => o.user_id))] });
    };

    up.on('data', (chunk) => {
      if (!upHeadersDone) {
        hbuf = Buffer.concat([hbuf, chunk]);
        const idx = hbuf.indexOf('\r\n\r\n');
        if (idx < 0) return;
        upHeadersDone = true;
        if (!hbuf.subarray(0, idx).toString().includes('101')) {
          browser.destroy(); up.destroy(); return;
        }
        const rest = hbuf.subarray(idx + 4);
        if (rest.length) { if (!browser.destroyed) browser.write(rest); toBr.push(rest, svcFrame); }
        // Replay AFTER the service's initial_state had a beat to land (mount + render
        // settle), so the late joiner's engine handle exists when the ops arrive.
        setTimeout(inject, 400);
        return;
      }
      if (!browser.destroyed) browser.write(chunk); // the pipe — the tap never consumes
      toBr.push(chunk, svcFrame);
    });
    browser.on('data', (chunk) => {
      up.write(chunk);
      toSvc.push(chunk, (opcode, payload) => {
        if (opcode === 0x1) noteOp(payload.toString('utf8'), 'c2s', uid);
      });
    });
    const drop = () => { try { browser.destroy(); } catch {} try { up.destroy(); } catch {} };
    up.on('error', drop);
    browser.on('error', drop);
    up.on('close', drop);
    browser.on('close', drop);
  });

  return new Promise((resolve) => {
    server.listen(0, '127.0.0.1', () => resolve({ server, port: server.address().port, state }));
  });
}

// ── the trio (verbatim from coedit-e2e.cjs) ──────────────────────────────

function cargoEnv() {
  return Object.assign({}, process.env, { PATH: (process.env.HOME || '') + '/.cargo/bin:' + (process.env.PATH || '') });
}

function buildIfMissing(bin, cwd, args, what) {
  if (fs.existsSync(bin)) return;
  console.log('coedit-behav: building ' + what + ' …');
  execFileSync('cargo', args, { cwd, stdio: ['ignore', 'ignore', 'inherit'], env: cargoEnv() });
}

async function bootTrio() {
  if (!fs.existsSync(DIST)) throw new Error('no trunk dist/ at ' + DIST + ' — run common.sh (trunk build --release) first');
  if (!fs.existsSync(FIXTURE)) throw new Error('missing fixture: ' + FIXTURE);

  buildIfMissing(COAUTH_BIN, path.join(ROOT, 'services/coauthoring-service'), ['build', '-p', 'coauthoring-service'], 'coauthoring-service');
  buildIfMissing(DOCSERVER_BIN, ROOT, ['build', '-p', 'wo-docserver'], 'wo-docserver');

  RUN.tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'coedit-behav-' + RUN.stamp + '-'));
  const coauthPort = await freePort();
  const docPort = await freePort();

  // The shim first: the docserver's WOPI_HOST needs its port (the shim IS the mock host).
  const wopiBytes = fs.readFileSync(FIXTURE);
  const shim = await startShim({ dist: DIST, docPort, coauthPort, wopiBytes });

  const coauth = spawn(COAUTH_BIN, [], {
    env: Object.assign(cargoEnv(), {
      SERVICE_HOST: '127.0.0.1', SERVICE_PORT: String(coauthPort),
      DATABASE_PATH: path.join(RUN.tmp, 'coauthoring.db'), RUST_LOG: 'error',
    }),
    stdio: 'ignore',
  });
  RUN.children.push(coauth);
  const doc = spawn(DOCSERVER_BIN, [], {
    env: Object.assign(cargoEnv(), {
      DOCSERVER_HOST: '127.0.0.1', DOCSERVER_PORT: String(docPort),
      JWT_SECRET: 'coedit-behav-local', WOPI_HOST: 'http://127.0.0.1:' + shim.port,
      WOPI_TOKEN_MODE: 'passthrough', DOCSERVER_DATA_DIR: RUN.tmp, RUST_LOG: 'error',
    }),
    stdio: 'ignore',
  });
  RUN.children.push(doc);

  await waitHealthy('http://127.0.0.1:' + coauthPort + '/health', 'coauthoring-service');
  await waitHealthy('http://127.0.0.1:' + docPort + '/health', 'wo-docserver');

  return { shim, coauthPort, docPort, coauth };
}

// ── model helpers: the paragraph texts of a woProbe("model") DocxBody JSON ──

/** Every paragraph's text (runs concatenated) in document order — tables walked depth-first. */
function paraTexts(model) {
  const out = [];
  const walk = (v) => {
    if (Array.isArray(v)) { for (const x of v) walk(x); return; }
    if (!v || typeof v !== 'object') return;
    if (Array.isArray(v.runs)) {
      out.push(v.runs.map((r) => (r && typeof r.text === 'string' ? r.text : '')).join(''));
      return;
    }
    for (const k of Object.keys(v)) walk(v[k]);
  };
  let v;
  try { v = JSON.parse(model); } catch { return out; }
  walk(v);
  return out;
}

/** Where a single-marker insert landed: { index, before, after, once } across two text arrays. */
function singleInsert(before, after, marker) {
  const changed = [];
  const n = Math.max(before.length, after.length);
  for (let i = 0; i < n; i++) if (before[i] !== after[i]) changed.push(i);
  if (changed.length !== 1) return { changed: changed.length, once: false };
  const i = changed[0];
  const occurrences = after[i].split(marker).length - 1;
  // every char exactly once: removing the ONE marker gives the paragraph back
  const once = occurrences === 1 && after[i].replace(marker, '') === before[i];
  return { index: i, before: before[i], after: after[i], occurrences, once };
}

const count = (hay, needle) => hay.split(needle).length - 1;

// ── the run ──────────────────────────────────────────────────────────────

(async () => {
  const asserts = [];
  const line = (name, pass, evidence, ms) => {
    asserts.push({ name, pass: !!pass, evidence: String(evidence || ''), ms: ms == null ? null : Math.round(ms) });
    console.log((pass ? 'PASS' : 'FAIL') + ' coedit-behav: ' + name + (evidence ? ' — ' + evidence : '') + (ms != null ? ' (' + Math.round(ms) + ' ms)' : ''));
  };

  const browser = await chromium.launch();
  const pages = {};
  const errors = [];
  let trio = null;

  try {
    trio = await bootTrio();
    const base = 'http://127.0.0.1:' + trio.shim.port;
    const wopiLen = fs.statSync(FIXTURE).size;
    const st = trio.shim.state;

    // ── trio up ──
    const docHealth = await (await fetch('http://127.0.0.1:' + trio.docPort + '/health', { signal: AbortSignal.timeout(5000) })).text();
    const coHealth = await (await fetch('http://127.0.0.1:' + trio.coauthPort + '/health', { signal: AbortSignal.timeout(5000) })).json();
    line('trio-up',
      docHealth.trim() === 'ok' && coHealth.status === 'ok',
      'docserver :' + trio.docPort + ' health=' + JSON.stringify(docHealth) + '; coauthoring :' + trio.coauthPort + ' status=' + coHealth.status + ' v' + coHealth.version + '; shim :' + trio.shim.port);

    // ── the REAL WOPI mint through the REAL hosting handler ──
    const mintRes = await fetch(base + '/hosting/wopi/word/edit?WOPISrc=' + encodeURIComponent(base + '/wopi/files/behavcoedit'), {
      method: 'POST',
      headers: { 'content-type': 'application/x-www-form-urlencoded' },
      body: 'access_token=behav-token&file_id=behavcoedit',
      signal: AbortSignal.timeout(8000),
    });
    const mintHtml = await mintRes.text();
    const mint = /doc_id=(wopi_[A-Za-z0-9._$!-]+)/.exec(mintHtml);
    const docId = mint ? mint[1] : '';
    const editorUrl = base + '/editors/document/?doc_id=' + docId;
    line('wopi-mint', !!docId,
      docId
        ? 'POST /hosting/wopi/word/edit → ' + docId + ' (the docserver\'s wopi_doc register; boot ' + editorUrl + ')'
        : 'mint HTML carried no doc_id: ' + mintHtml.slice(0, 160));

    const contents = Buffer.from(await (await fetch(base + '/api/documents/' + docId + '/contents', { signal: AbortSignal.timeout(8000) })).arrayBuffer());
    line('wopi-getfile', contents.length === wopiLen,
      'GET /api/documents/' + docId + '/contents → ' + contents.length + ' B via the docserver\'s GetFile proxy (mock-host bytes: ' + wopiLen + ' B)');

    // ── editor boot helpers (real browser contexts — the gate never writes page state) ──
    const probe = (page, w) => page.evaluate((x) => window.woProbe(x), w);
    const modelOf = async (page) => probe(page, 'model');
    const coeditOf = async (page) => {
      try { return JSON.parse(await probe(page, 'coedit')); } catch { return null; }
    };
    const cursorsOf = async (page) => {
      try { return JSON.parse(await probe(page, 'cursors')); } catch { return []; }
    };
    const statusOf = async (page) => { try { return await page.textContent('#status'); } catch { return ''; } };
    // The #status timeline, two honest readers: a 100 ms Node-side sample (the brief's
    // "sample #status over ~5s") and an in-page MutationObserver that records every text
    // change with its timestamp. Neither writes anything the editor reads.
    const samplesOf = (page) => page.__samples || (page.__samples = []);
    const trackStatus = (page) => {
      const t = setInterval(async () => {
        try {
          const s = await page.textContent('#status');
          if (s != null) samplesOf(page).push({ t: Date.now(), s });
        } catch { /* page gone */ }
      }, 100);
      page.__statusTimer = t;
    };
    const installStatusObserver = (page) => page.evaluate(() => {
      const el = document.getElementById('status');
      window.__woStatusLog = [];
      const rec = () => {
        const s = el ? (el.textContent || '') : '';
        const log = window.__woStatusLog;
        if (!log.length || log[log.length - 1].s !== s) log.push({ t: performance.now(), s });
      };
      rec();
      if (el) new MutationObserver(rec).observe(el, { childList: true, characterData: true, subtree: true });
    });
    const statusLogOf = (page) => page.evaluate(() => window.__woStatusLog || []);
    /** How many times a reader saw #status ENTER a solo sentence (runs, not samples). */
    const soloRuns = (entries) => {
  let n = 0, prev = null;
      for (const e of entries) {
        const hit = SOLO_RE.test(e.s);
        if (hit && !(prev && SOLO_RE.test(prev))) n++;
        prev = e.s;
      }
      return n;
    };
    // The CE-PRESENCE surfaces as rendered: the remote flags (label + roster color) and the
    // Online tab's participant pill. The pill only mounts while its tab is active.
    const presenceOf = async (page) => {
      const flags = await page.evaluate(() => [...document.querySelectorAll('.wo-remote-cursor')].map((f) => {
        const caret = f.querySelector('.rc-caret');
        const label = f.querySelector('.rc-flag');
        return {
          name: label ? label.textContent : '',
          color: caret ? ((caret.getAttribute('style') || '').match(/--rc-c:\s*([^;]+)/) || [])[1] || '' : '',
          left: (f.getAttribute('style') || '').replace(/\s+/g, ' '),
        };
      }));
      // the pill = icon span ("Users") + the count caption — read the caption alone
      let pill = null;
      try { pill = (await page.textContent('#cloud-collab-count .caption')) || ''; } catch { /* tab not active */ }
      return { flags, pill };
    };

    const bootEditor = async (who) => {
      const ctx = await browser.newContext();
      const page = await ctx.newPage();
      page.on('pageerror', (e) => errors.push(who + ': ' + e.message));
      await page.goto(editorUrl, { waitUntil: 'load', timeout: 60000 });
      await page.waitForSelector('.page canvas', { timeout: 60000 });
      trackStatus(page);
      await installStatusObserver(page);
      const joined = await waitFor(async () => {
        const c = await coeditOf(page);
        return c && typeof c.state === 'string' && c.state.startsWith('joined') ? c : null;
      }, 30000, 300);
      if (!joined) {
        const c = await coeditOf(page);
        throw new Error(who + ' never joined the session (coedit probe: ' + JSON.stringify(c) + ', status: ' + (await statusOf(page)) + ')');
      }
      return { who, ctx, page, joined };
    };
    const clickText = async (page) => {
      await page.locator('.page canvas').first().click({ position: { x: 120, y: 120 } });
    };
    const typeIn = async (page, text) => {
      await page.keyboard.type(text, { delay: 30 });
      return waitFor(async () => (await statusOf(page)) === 'insert ok', 8000, 200);
    };
    const stopTracking = async (p) => {
      try { clearInterval(p.page.__statusTimer); } catch {}
      try { await p.ctx.close(); } catch {}
    };

    // ── A and B boot on the SAME WOPI doc ──
    const A = await bootEditor('A');
    pages.A = A;
    const B = await bootEditor('B');
    pages.B = B;
    const aUid = A.joined.user_id;
    const bUid = B.joined.user_id;
    const sameSession = A.joined.session_id === B.joined.session_id;
    line('boots-share-session', sameSession && aUid !== bUid,
      'A ' + aUid + ' and B ' + bUid + ' in session ' + A.joined.session_id + ' (roster ' + A.joined.participants + '→' + B.joined.participants + ')');

    // ══ 1. self-echo-filter ═════════════════════════════════════════════════
    const ECHO = 'WO-ECHO-' + RUN.stamp + '-A';
    await clickText(A.page);
    await sleep(300);
    const echoBefore = paraTexts(await modelOf(A.page));
    const tEcho = Date.now();
    await typeIn(A.page, ECHO);
    await sleep(600); // let every echo come back through the service and the relay
    const mA1 = await modelOf(A.page);
    const echoAfter = paraTexts(mA1);
    const ins = singleInsert(echoBefore, echoAfter, ECHO);
    // per-char: every char of the marker, exactly once, in the paragraph it landed in
    const paraNow = ins.once ? ins.after : (echoAfter[ins.index] || '');
    const paraBefore = ins.once ? ins.before : (echoBefore[ins.index] || '');
    const charCounts = [...new Set(ECHO)].map((ch) => {
      const inMarker = count(ECHO, ch);
      const delta = count(paraNow, ch) - count(paraBefore, ch);
      return { ch, inMarker, delta, ok: delta === inMarker };
    });
    const echoesBackToA = st.frames.filter((f) => f.src === 's2c' && f.conn === aUid && f.user === aUid).length;
    const aOps = st.frames.filter((f) => f.src === 'c2s' && f.conn === aUid && f.user === aUid).length;
    const selfCursors = (await cursorsOf(A.page)).filter((c) => c.user_id === aUid);
    const bHasEcho = count((await modelOf(B.page)), ECHO);
    const charsOk = ins.once && charCounts.every((c) => c.ok);
    line('self-echo-filter', !!charsOk && selfCursors.length === 0,
      (charsOk
        ? 'A typed ' + ECHO.length + ' chars (' + ECHO + '): every char exactly once — paragraph ' + ins.index + ' gained the marker once and nothing else (occurrences in A\'s model: ' + count(mA1, ECHO) + ')'
        : 'A\'s paragraph ' + ins.index + ' before=' + JSON.stringify(ins.before) + ' after=' + JSON.stringify(paraNow) + ' (occurrences ' + count(mA1, ECHO) + ')') +
      '; the service DID echo A\'s own frames back to A: ' + echoesBackToA + ' of ' + aOps + ' document_op echoes entered A\'s socket (filtered by user id — the model shows no double-apply)' +
      '; A\'s own id in A\'s own woProbe("cursors"): ' + (selfCursors.length === 0 ? 'NEITHER (own cursor echoes swallowed as Incoming::SelfEcho)' : 'PRESENT as a documented exception ' + JSON.stringify(selfCursors)) +
      '; B\'s model has the marker ' + bHasEcho + '×; B\'s cursors carry A ' + ((await cursorsOf(B.page)).some((c) => c.user_id === aUid) ? 'yes' : 'no') +
      ' (' + (Date.now() - tEcho) + ' ms)',
      Date.now() - tEcho);

    // ══ 2. presence-ui-renders ═════════════════════════════════════════════
    const tPres = Date.now();
    await clickText(B.page);
    await B.page.keyboard.type('WO-PRES-' + RUN.stamp + '-B', { delay: 30 });
    await waitFor(async () => (await statusOf(B.page)) === 'insert ok', 8000, 200);
    // both pages: the other peer's flag must render (label + roster color) and the pill = 2
    await A.page.click('[role=tab]#tab-cloud');
    await B.page.click('[role=tab]#tab-cloud');
    const bColorOnA = ((await cursorsOf(A.page)).find((c) => c.user_id === bUid) || {}).color || '';
    const aColorOnB = ((await cursorsOf(B.page)).find((c) => c.user_id === aUid) || {}).color || '';
    const rendered = await waitFor(async () => {
      const pa = await presenceOf(A.page);
      const pb = await presenceOf(B.page);
      const aHasB = pa.flags.some((f) => f.color === bColorOnA);
      const bHasA = pb.flags.some((f) => f.color === aColorOnB);
      return aHasB && bHasA ? { pa, pb } : null;
    }, 10000, 250);
    const presA = rendered ? rendered.pa : await presenceOf(A.page);
    const presB = rendered ? rendered.pb : await presenceOf(B.page);
    const cursorsA = await cursorsOf(A.page);
    const cursorsB = await cursorsOf(B.page);
    const rosterA = (await coeditOf(A.page)).participants;
    const rosterB = (await coeditOf(B.page)).participants;
    const pillOk = presA.pill.trim() === '2' && presB.pill.trim() === '2';
    // B closes its page (a hard page close — no leave frame): A's roster must drop to one.
    const tDrop = Date.now();
    await stopTracking(B);
    // The brief's criterion: A's ROSTER drops to one within a grace window (OR the stale
    // entry is the documented behavior). The rendered flag/pill are recorded beside it.
    const dropped = await waitFor(async () => {
      const c = await coeditOf(A.page);
      return c && c.participants === 1 ? { c } : null;
    }, 8000, 100);
    const dropMs = Date.now() - tDrop;
    await sleep(400); // let the reactive surfaces (flag, pill) follow the roster
    const afterDrop = await presenceOf(A.page);
    const leftStatus = (await statusLogOf(A.page)).map((e) => e.s).filter((s) => /left/.test(s)).pop() || '';
    const cursorsAfterDrop = await cursorsOf(A.page);
    const flagStale = afterDrop.flags.length > 0;
    const pillAfter = afterDrop.pill.trim();
    line('presence-ui-renders', !!rendered && pillOk && !!dropped,
      'with A + B joined: A\'s page renders ' + JSON.stringify(presA.flags) + ' (B\'s roster color ' + bColorOnA + '), B\'s page renders ' + JSON.stringify(presB.flags) + ' (A\'s roster color ' + aColorOnB + ') — label is the host\'s UserFriendlyName for every anonymous boot; #cloud-collab-count read ' + JSON.stringify(presA.pill.trim()) + ' on A and ' + JSON.stringify(presB.pill.trim()) + ' on B (Online tab); rosters ' + rosterA + '/' + rosterB +
      '. B\'s page closed: ' + (dropped
        ? 'A\'s roster dropped to ' + dropped.c.participants + ' in ' + dropMs + ' ms (grace window 8000 ms; the service broadcast participant_update left on the socket drop; status "' + leftStatus + '"; A\'s woProbe("cursors") ' + JSON.stringify(cursorsAfterDrop) + '; pill ' + JSON.stringify(pillAfter) + '; rendered flags still ' + JSON.stringify(afterDrop.flags) + (flagStale ? ' — FINDING #coa-stale-flag-after-left: the state machine drops the departed cursor but ops/coedit.rs on_frame() never calls sync_cursors() on ParticipantEvent::Left, so the RemoteCursor signal keeps the flag mounted until the next cursor event or degrade' : ' — unmounted with the roster')
        : 'A\'s roster still ' + JSON.stringify(await coeditOf(A.page)) + ' after ' + dropMs + ' ms — STALE ENTRY (documented, not a pass)'),
      Date.now() - tPres);

    // ══ 5. rejoin-catches-up (B is away from here on — it rejoins on a fresh page) ══
    await A.page.click('[role=tab]#tab-home'); // A's ribbon back to Home — the same chrome B2 boots with
    const tRej = Date.now();
    const AWAY = 'WO-AWAY-' + RUN.stamp + '-A';
    await clickText(A.page);
    const rejOk = await typeIn(A.page, AWAY);
    const mA = await modelOf(A.page);
    const relaysBefore = st.relays.length;
    const B2 = await bootEditor('B2');
    pages.B2 = B2;
    const b2Uid = B2.joined.user_id;
    const tConv = Date.now();
    const converged = await waitFor(async () => ((await modelOf(B2.page)) === (await modelOf(A.page)) ? true : null), 20000, 300);
    const convMs = Date.now() - tConv;
    const mB2 = await modelOf(B2.page);
    const cB2 = await coeditOf(B2.page);
    const cA = await coeditOf(A.page);
    const b2Statuses = (await statusLogOf(B2.page)).map((e) => e.s);
    const b2Degraded = b2Statuses.filter((s) => /solo|offline|degraded/i.test(s));
    const replay = st.replays.find((r) => r.user_id === b2Uid);
    const opsRoute = await (await fetch(base + '/sessions/' + A.joined.session_id + '/ops?since=0', { signal: AbortSignal.timeout(5000) })).json();
    const hasAll = count(mB2, ECHO) === 1 && count(mB2, AWAY) === 1 && count(mB2, 'WO-PRES-' + RUN.stamp + '-B') === 1;
    const rejPass = !!converged && hasAll && !!cB2 && typeof cB2.state === 'string' && cB2.state.startsWith('joined') && b2Degraded.length === 0 && !!rejOk;
    let divergence = '';
    if (!converged) {
      const n = Math.min(mA.length, mB2.length);
      let d = -1;
      for (let i = 0; i < n; i++) if (mA[i] !== mB2[i]) { d = i; break; }
      if (d < 0) d = n;
      divergence = '; DIVERGED at char ' + d + ' of ' + n + ' (A=' + mA.length + ' B2=' + mB2.length + '): A ' + JSON.stringify(mA.slice(Math.max(0, d - 60), d + 60)) + ' vs B2 ' + JSON.stringify(mB2.slice(Math.max(0, d - 60), d + 60));
    }
    line('rejoin-catches-up', rejPass,
      (converged
        ? 'B closed its page, A typed ' + AWAY + ' alone (A status insert ok), B rejoined on a FRESH page (new id ' + b2Uid + '): B\'s woProbe("model") converged byte-identically to A\'s in ' + convMs + ' ms (A=' + mA.length + ' B2=' + mB2.length + ' chars; markers echo/away/pres present once each: ' + hasAll + ')'
        : 'B2\'s model did NOT converge to A\'s within ' + convMs + ' ms' + divergence) +
      '; the relay replayed ' + (replay ? replay.injected + ' captured envelopes from ' + replay.users.length + ' users ' + JSON.stringify(replay.users.map((u) => (u === aUid ? 'A' : u === bUid ? 'B(old)' : u === b2Uid ? 'B2' : u))) : '?') + ' into B2 after its initial_state (the recorded X-CO-E2E deviation — the service has no ops replay; ' + (st.relays.length - relaysBefore) + ' new relay)' +
      '; GET /sessions/{id}/ops?since=0 → ' + (Array.isArray(opsRoute.ops) ? opsRoute.ops.length : '?') + ' ops (parse_ops_since shape, same captured log)' +
      '; B2 coedit=' + JSON.stringify(cB2 && cB2.state) + ' roster ' + (cB2 && cB2.participants) + ' (A sees ' + (cA && cA.participants) + ' — the service keeps the departed B in its persisted roster, #coa-no-gc)' +
      '; #status on B2: ' + b2Statuses.length + ' transitions, degraded sentences ' + b2Degraded.length + ', final "' + (await statusOf(B2.page)) + '"',
      Date.now() - tRej);

    // ══ 4. concurrent-same-position ═══════════════════════════════════════
    const tCc = Date.now();
    const MA = 'CCA' + RUN.stamp + 'AAAA';
    const MB = 'CCB' + RUN.stamp + 'BBBB';
    const textsBeforeCc = paraTexts(await modelOf(A.page));
    await clickText(A.page);
    await clickText(B2.page);
    // "the SAME position" is read from the probe state: each side's woProbe("cursors")
    // carries the OTHER side's published caret path — both must be the same path.
    let spot = null;
    const sameSpot = await waitFor(async () => {
      const ca = await cursorsOf(A.page);
      const cb = await cursorsOf(B2.page);
      const a = ca.find((c) => c.user_id === b2Uid);
      const b = cb.find((c) => c.user_id === aUid);
      spot = { aSeesB2: a || null, b2SeesA: b || null };
      // the probe serializes the path as a Json VALUE — compare the canonical strings
      return a && b && JSON.stringify(a.anchor) === JSON.stringify(b.anchor) ? { a: JSON.stringify(a.anchor), b: JSON.stringify(b.anchor) } : null;
    }, 5000, 150);
    const ccPara = sameSpot ? (JSON.parse(sameSpot.a).para ?? 0) : -1;
    const frameMark = st.frames.length;
    const tType = Date.now();
    await Promise.all([
      A.page.keyboard.type(MA, { delay: 40 }),
      B2.page.keyboard.type(MB, { delay: 40 }),
    ]);
    // quiescence: both models unchanged AND no frame for 1500 ms (15 s cap)
    let last = '', stableSince = Date.now();
    const quiesce = await waitFor(async () => {
      const sig = (await modelOf(A.page)) + '\u0000' + (await modelOf(B2.page)) + '\u0000' + st.frames.length;
      if (sig !== last) { last = sig; stableSince = Date.now(); return null; }
      return Date.now() - stableSince > 1500 ? sig : null;
    }, 15000, 250);
    const mA2 = await modelOf(A.page);
    const mB2b = await modelOf(B2.page);
    const identical = mA2 === mB2b;
    const textsA2 = paraTexts(mA2);
    const textsB2 = paraTexts(mB2b);
    const changedParas = (tb, ta) => { const out = []; for (let i = 0; i < Math.max(tb.length, ta.length); i++) if (tb[i] !== ta[i]) out.push(i); return out; };
    const changedA = changedParas(textsBeforeCc, textsA2);
    const changedB = changedParas(textsBeforeCc, textsB2);
    const where = (texts, m) => {
      for (let i = 0; i < texts.length; i++) { const k = texts[i].indexOf(m); if (k >= 0) return { para: i, at: k }; }
      return null;
    };
    const locA = { a: where(textsA2, MA), b: where(textsA2, MB) };
    const locB = { a: where(textsB2, MA), b: where(textsB2, MB) };
    const orderOf = (l) => (!l.a || !l.b) ? (l.a ? 'A marker only' : l.b ? 'B marker only' : 'NEITHER marker contiguous (characters interleaved)') : (l.a.at < l.b.at ? 'A-then-B' : 'B-then-A');
    const legFrames = st.frames.slice(frameMark);
    const firstC2s = (u) => { const f = legFrames.find((x) => x.src === 'c2s' && x.user === u); return f ? f.at : null; };
    const firstArrival = (conn, user) => { const f = legFrames.find((x) => x.src === 's2c' && x.conn === conn && x.user === user); return f ? f.at : null; };
    const a1 = firstC2s(aUid), b1 = firstC2s(b2Uid);
    const b1AtA = firstArrival(aUid, b2Uid), a1AtB = firstArrival(b2Uid, aUid);
    const race = (a1 != null && b1 != null && a1AtB != null && b1AtA != null)
      ? ((b1 < a1AtB && a1 < b1AtA) ? 'CONCURRENT (each first op typed before the other\'s arrived: A→B ' + (a1AtB - a1).toFixed(0) + ' ms, B→A ' + (b1AtA - b1).toFixed(0) + ' ms)' : 'serialized (first keystrokes ' + Math.abs(a1 - b1).toFixed(0) + ' ms apart, each landed at the peer before the peer\'s next key)')
      : 'unknown (frame log incomplete)';
    const paraA = changedA.length ? textsA2[changedA[0]] : '';
    const paraB = changedB.length ? textsB2[changedB[0]] : '';
    const snippet = (full, probe) => {
      // the paragraph's text around the first difference vs the pre-typing text
      const base = textsBeforeCc[ccPara] || '';
      let k = 0;
      while (k < full.length && k < base.length && full[k] === base[k]) k++;
      return full.slice(Math.max(0, k - 10), k + 70);
    };
    const ats = legFrames.filter((f) => f.src === 'c2s').map((f) => { try { return JSON.parse(f.payload).at; } catch { return null; } });
    const atStr = (at) => at ? 'p' + at.para + '/c' + at.char : '?';
    const atsA = legFrames.filter((f) => f.src === 'c2s' && f.user === aUid).map((f) => { try { return atStr(JSON.parse(f.payload).at); } catch { return '?'; } });
    const atsB = legFrames.filter((f) => f.src === 'c2s' && f.user === b2Uid).map((f) => { try { return atStr(JSON.parse(f.payload).at); } catch { return '?'; } });
    const sA = snippet(paraA), sB = snippet(paraB);
    line('concurrent-same-position', !!sameSpot && identical && !!quiesce,
      (sameSpot ? 'same caret path on both sides (' + sameSpot.a + ')' : 'caret paths NOT confirmed identical: ' + JSON.stringify(spot)) +
      '; A typed ' + MA + ' and B2 typed ' + MB + ' concurrently (' + MA.length + '+' + MB.length + ' keystrokes at 40 ms, first pair ' + race + ')' +
      '; ' + legFrames.filter((f) => f.src === 'c2s').length + ' ops, quiesced ' + (quiesce ? 'after ' + (stableSince - tType) + ' ms' : 'NOT within 15 s') +
      '; A typed at ' + JSON.stringify(atsA) + ', B2 typed at ' + JSON.stringify(atsB) +
      '; A\'s paragraph ' + changedA.join(',') + ': ' + orderOf(locA) + ' ' + JSON.stringify(sA) +
      '; B2\'s paragraph ' + changedB.join(',') + ': ' + orderOf(locB) + ' ' + JSON.stringify(sB) +
      '; ' + (identical ? 'BYTE-IDENTICAL (A=' + mA2.length + ' chars)' : 'DIVERGENT (A=' + mA2.length + ' B2=' + mB2b.length + ' chars)'),
      Date.now() - tCc);

    // ══ 3. degrade-once-stays-solo (the service dies — the last leg, nothing needs it after) ══
    const tDg = Date.now();
    const samplesA = samplesOf(A.page);
    const samplesB2 = samplesOf(B2.page);
    const markA = samplesA.length, markB2 = samplesB2.length;
    const logMarkA = (await statusLogOf(A.page)).length;
    const logMarkB2 = (await statusLogOf(B2.page)).length;
    const relaysAtKill = st.relays.length;
    const sessionReqsAtKill = st.sessionReqs.length;
    const killPf = await A.page.evaluate(() => performance.now()); // the page clock at the kill
    const deadAt = Date.now();
    trio.coauth.kill('SIGKILL');
    st.serviceDeadAt = deadAt - st.t0;
    let serviceDead = false;
    try { await httpGet('http://127.0.0.1:' + trio.coauthPort + '/health'); } catch { serviceDead = true; }
    // the brief's sample: #status over ~5 s, 100 ms apart
    await sleep(5000);
    const sampledA = samplesA.slice(markA);
    const sampledB2 = samplesB2.slice(markB2);
    const logA = (await statusLogOf(A.page)).slice(logMarkA);
    const logB2 = (await statusLogOf(B2.page)).slice(logMarkB2);
    const soloA = soloRuns(sampledA), soloB2 = soloRuns(sampledB2);
    const obsA = soloRuns(logA), obsB2 = soloRuns(logB2);
    const soloSentenceA = logA.map((e) => e.s).find((s) => SOLO_RE.test(s)) || '';
    const firstSoloMs = (() => { const f = logA.find((e) => SOLO_RE.test(e.s)); return f && killPf != null ? Math.round(f.t - killPf) : null; })();
    const sampleASeen = [...new Set(sampledA.map((e) => e.s))];
    const cA2 = await coeditOf(A.page);
    const cB22 = await coeditOf(B2.page);
    // A stays fully functional: typing still mutates the model (once), the link does not
    // come back to life (no new relay, no new /sessions fetch, no second sentence)
    const SOLO = 'WO-SOLO-' + RUN.stamp + '-A';
    await clickText(A.page); // focus the editor again (the tab click moved it to the tab button)
    const soloBefore = paraTexts(await modelOf(A.page));
    const typedOk = await typeIn(A.page, SOLO);
    const soloAfter = paraTexts(await modelOf(A.page));
    const insSolo = singleInsert(soloBefore, soloAfter, SOLO);
    await sleep(1200);
    const sampledA2 = samplesA.slice(markA);
    const logA2 = (await statusLogOf(A.page)).slice(logMarkA);
    const soloA2 = soloRuns(sampledA2), obsA2 = soloRuns(logA2);
    const relaysAfter = st.relays.slice(relaysAtKill);
    const reqsAfter = st.sessionReqs.slice(sessionReqsAtKill);
    const framesAfter = st.frames.filter((f) => f.at >= st.serviceDeadAt).length;
    const statusTailA = [...new Set(sampledA2.map((e) => e.s))];
    line('degrade-once-stays-solo', serviceDead && soloA === 1 && obsA === 1 && soloA2 === 1 && obsA2 === 1 && !!typedOk && insSolo.once
      && framesAfter === 0 && cA2 && /^degraded: co-edit offline/.test(String(cA2.state)),
      'service SIGKILLed (pid ' + trio.coauth.pid + ', /health now ' + (serviceDead ? 'refused' : 'STILL ANSWERING') + '); #status on A over 5 s / ' + sampledA.length + ' samples: solo sentence entered ' + soloA + '× (MutationObserver: ' + obsA + '×; first ' + firstSoloMs + ' ms after the kill — "' + soloSentenceA + '"); statuses seen: ' + JSON.stringify(sampleASeen) +
      '; B2 (the other side): entered ' + soloB2 + '× (observer ' + obsB2 + '×), coedit=' + JSON.stringify(cB22 && cB22.state) +
      '; no retry spin: /ws relays after the kill ' + relaysAfter.length + ', /sessions requests after the kill ' + reqsAfter.length + ', document_op frames after the kill ' + framesAfter +
      '; A keeps editing: typed ' + SOLO + ' → status "' + (await statusOf(A.page)) + '", paragraph ' + insSolo.index + ' gained it once (occurrences ' + insSolo.occurrences + ')' +
      '; statuses after the kill in order: ' + JSON.stringify(statusTailA) + ' — the solo sentence count is still ' + soloA2 + '×/' + obsA2 + '× 1.2 s later (no repeat, no retry); A coedit=' + JSON.stringify(cA2 && cA2.state),
      Date.now() - tDg);

    // ── housekeeping evidence ──
    const realErrors = errors.filter((e) => !/Failed to load resource|the server responded with a status/.test(e));
    line('no-page-errors', realErrors.length === 0, realErrors.length ? realErrors.slice(0, 3).join(' | ') : 'no pageerror on any of the three boots');
  } catch (e) {
    line('run-completed', false, 'harness error: ' + (e && e.message));
  } finally {
    for (const p of Object.values(pages)) {
      try { clearInterval(p.page.__statusTimer); } catch {}
      try { await p.ctx.close(); } catch {}
    }
    try { await browser.close(); } catch {}
    if (trio) {
      try {
        fs.mkdirSync('/tmp/xcoa-behav', { recursive: true });
        fs.writeFileSync('/tmp/xcoa-behav/frames.json', JSON.stringify({
          relays: trio.shim.state.relays,
          replays: trio.shim.state.replays,
          sessionReqs: trio.shim.state.sessionReqs,
          serviceDeadAt: trio.shim.state.serviceDeadAt,
          frames: trio.shim.state.frames,
        }, null, 1));
      } catch {}
      try { trio.shim.server.close(); } catch {}
    }
    cleanup();
  }

  const floors = ['self-echo-filter', 'presence-ui-renders', 'degrade-once-stays-solo', 'concurrent-same-position', 'rejoin-catches-up'];
  const failed = asserts.filter((a) => !a.pass);
  fs.mkdirSync(path.dirname(RESULTS), { recursive: true });
  fs.writeFileSync(RESULTS, JSON.stringify({
    base_url: trio ? 'http://127.0.0.1:' + trio.shim.port : '',
    generated_at: new Date().toISOString(),
    harness: 'apps/web/apps/ribbon-leptos/gate/coedit-behav.cjs',
    machine: {
      docserver: 'target/debug/wo-docserver (real binary; its WOPI host = the shim\'s mock /wopi — the OCIS stand-in, byte-for-byte the role of wo-docserver\'s own mock_upstream tests)',
      coauthoring: 'target/debug/coauthoring-service (real binary, fresh sqlite; /sessions + /join + /ws broadcast + cursor tracker)',
      serving: 'loopback same-origin shim (trunk dist/ + /api,/hosting → docserver + /sessions → coauthoring + /ws tap-relay) — the client derives everything from window.location.origin',
      readers: 'window.woProbe("model"|"cursors"|"coedit"), #status (100 ms sample + in-page MutationObserver), the rendered presence DOM (.wo-remote-cursor/.rc-flag/.rc-caret, #cloud-collab-count)',
    },
    deviations: [
      'IDENTICAL BOOT to gate/coedit-e2e.cjs, deviations included: services/coauthoring-service/src/main.rs app() has NO /sessions/{id}/ops route and its WS initial_state feeds only the legacy Edit CRDT (the DocumentOp arm only broadcasts), and the client boot never calls wo_editor_shell::coedit::converge_once. A late joiner (the rejoining B) therefore receives its history through the shim\'s TAP replay (passive capture of the service\'s own broadcasts, deduped by user_id:revision, injected after the initial_state); the client-side catch-up (CoEdit receipts + engine apply_op) is fully real. /sessions/{id}/ops?since= is served by the shim in the parse_ops_since shape from the same captured log.',
      'The mock WOPI host (CheckFileInfo/GetFile/PutFile/locks) lives in the shim — the OCIS stand-in. It names no UserId, so every boot takes the shell\'s anonymous per-page id (lib.rs coedit_user_id → boot-<rand>): a rejoining page is a NEW participant (B2), and the service keeps the departed B in its persisted roster (robustness.rs #coa-no-gc) — measured in the rejoin evidence.',
      'Behavior order is fixed by the machine: presence (2) ends with B\'s page close, which IS the rejoin leg\'s (5) premise; the concurrent leg (4) runs with the rejoined B2; the service kill (3) is last because nothing after it can talk to the service.',
    ],
    asserts,
    failed: failed.map((f) => f.name),
  }, null, 2) + '\n');
  console.log('coedit-behav: ' + (asserts.length - failed.length) + '/' + asserts.length + ' asserts pass — results: ' + path.relative(ROOT, RESULTS));
  process.exit(floors.every((f) => asserts.some((a) => a.name === f && a.pass)) && failed.length === 0 ? 0 : 1);
})();
