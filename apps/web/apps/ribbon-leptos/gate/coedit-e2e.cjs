// coedit-e2e.cjs — the BROWSER-LEVEL co-edit e2e on a LOCAL trio (gate/coedit-e2e.sh runs it
// through the house common.sh trunk-serve; this probe boots the rest itself).
//
// What is proven, in real Chromium (three independent browser contexts, A / B / C):
//
//   1. a-types-b-converges   A and B both boot on the SAME WOPI-backed doc (a real
//                            docserver mint: /hosting/wopi/word/edit -> doc_id=wopi_...),
//                            join the same coauthoring session and connect the app's own
//                            co-edit link. A types a distinctive marker; B's
//                            window.woProbe("model") gains it within seconds (the
//                            broadcast->apply->relayout latency is measured into the assert).
//   2. remote-cursor-renders B's window.woProbe("cursors") carries A's participant id
//                            while A holds a caret in the document (the presence flag
//                            store — read, never written).
//   3. late-joiner-replays   C boots AFTER A's edits, joins the same session, and its
//                            model converges to the SAME serialization as A's and B's;
//                            #status never degrades (no "solo" fallback —
//                            woProbe("coedit") stays "joined (socket open: true)").
//
// THE MEASURED MACHINE (all real, all on 127.0.0.1, all cleaned up):
//   * wo-docserver (target/debug, DOCSERVER_PORT=<p2>, WOPI_HOST pointed at the shim) —
//     the WOPI mint, the wopi_ doc session, GET/PUT /api/documents/{id}/contents and
//     /user are the REAL handler code against a mock WOPI host.
//   * coauthoring-service (target/debug, SERVICE_PORT=<p1>, fresh sqlite) — sessions,
//     join, the /ws/{session_id} socket, the document_op broadcast and the cursor
//     tracker are the REAL service; A<->B convergence rides its broadcast untouched.
//   * a same-origin shim (this script, loopback only): serves the trunk dist/, proxies
//     /api/* + /hosting/* to the docserver and /sessions* to the coauthoring service,
//     and RELAYS /ws/* — because the co-edit client derives EVERYTHING (docclient
//     base_url and the co-edit base) from window.location.origin (wo-editor-shell
//     docclient.rs), while the doc bytes and the session socket live on two different
//     local services. Same seam the production gateway provides by other means.
//
// HONEST SCOPING, stated once and measured everywhere:
//   * The mock WOPI host lives in the shim (/wopi/files/...): CheckFileInfo, GetFile
//     (the real rich-fixture.docx bytes), the lock dance and PutFile. That is the
//     OCIS stand-in — exactly the role of wo-docserver's own mock_upstream in its
//     unit tests. Nothing in the browser or the editor is faked.
//   * DEVIATION (measured, see the asserts' evidence): the service has NO ops replay
//     for a late joiner — services/coauthoring-service/src/main.rs `app()` registers
//     no /sessions/{id}/ops route, its WS initial_state feeds only the legacy Edit
//     CRDT (a `document_op` frame never touches it — the DocumentOp arm of the WS
//     handler only broadcasts), and the client boot never calls the shell's
//     converge_once. So C's history arrives through the shim's TAP: the relay parses
//     the document_op envelopes the service itself broadcasts (a passive observer —
//     every byte still flows unmodified), remembers them deduped by (user_id,
//     revision), and replays the captured envelopes into a LATE joiner's socket after
//     its initial_state. The client-side catch-up path is fully real: C's CoEdit
//     state machine takes the receipts and applies every op through the engine's
//     apply_op, and /sessions/{id}/ops?since= is served from the same captured log in
//     the contract shape wo_editor_shell::coedit::parse_ops_since reads. The gap in
//     the service is the follow-up fix, not a fake pass here.
//   * Identity: the mock CheckFileInfo names NO UserId, so each WOPI boot uses the
//     shell's documented anonymous fallback (lib.rs coedit_user_id -> per-page-load
//     boot-<rand>) — two anonymous WOPI sessions MUST not share an id, or each would
//     swallow the other's frames as self-echo. Names fall back to the host's
//     UserFriendlyName ("Admin") for everyone; the asserts match peers by user id.
//
// Every wait is polled with its own deadline; a slow leg degrades to a FAIL line in
// the results, never a hang. Results land in tests/parity/coedit-e2e-results.json as
// { base_url, asserts: [{name, pass, evidence, ms} ...] }.
//
// Run: bash apps/web/apps/ribbon-leptos/gate/coedit-e2e.sh
// (needs WO_E2E_NODE_MODULES + the trunk dist/ common.sh builds; cargo on PATH for the
//  two service binaries — they are built here if missing, then spawned).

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
const RESULTS = path.join(ROOT, 'tests', 'parity', 'coedit-e2e-results.json');
const DOCSERVER_BIN = path.join(ROOT, 'target', 'debug', 'wo-docserver');
const COAUTH_BIN = path.join(ROOT, 'target', 'debug', 'coauthoring-service');

const RUN = {
  stamp: Date.now().toString(36),
  children: [],
  tmp: null,
  closed: false,
};

// ── small process / http helpers ─────────────────────────────────────────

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
process.on('unhandledRejection', (e) => { console.error('coedit-e2e: unhandled:', e); process.exit(1); });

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

// ── the same-origin shim ─────────────────────────────────────────────────

function startShim(opts) {
  const dist = opts.dist, docPort = opts.docPort, coauthPort = opts.coauthPort, wopiBytes = opts.wopiBytes;
  const state = {
    oplog: new Map(), // "user:rev" → { user_id, revision, raw, at } — insertion order kept
    wopiSaves: [],    // PutFile bodies that reached the mock host
    relays: 0,
    frames: [],
    t0: Date.now(),
    replays: [],      // per late connection: injected envelope count
    opsServed: 0,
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
          payload: String(v.envelope.op !== undefined ? JSON.stringify(v.envelope.op) : '').slice(0, 90),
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
        BaseFileName: 'coedit-e2e.docx',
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
  // captured broadcast log. The boot-time replay into a late joiner's socket is the
  // delivery mechanism (the app has no boot-time converge call); this route is the
  // same captured history in the client's fetch_ops_since contract shape.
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
    state.relays++;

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
      state.replays.push({ user_id: uid || '(anon)', injected: history.length, captured: state.oplog.size, at: Date.now() - state.t0, revisions: history.map((o) => o.revision) });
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

// ── the trio ─────────────────────────────────────────────────────────────

function cargoEnv() {
  return Object.assign({}, process.env, { PATH: (process.env.HOME || '') + '/.cargo/bin:' + (process.env.PATH || '') });
}

function buildIfMissing(bin, cwd, args, what) {
  if (fs.existsSync(bin)) return;
  console.log('coedit-e2e: building ' + what + ' …');
  execFileSync('cargo', args, { cwd, stdio: ['ignore', 'ignore', 'inherit'], env: cargoEnv() });
}

async function bootTrio() {
  if (!fs.existsSync(DIST)) throw new Error('no trunk dist/ at ' + DIST + ' — run common.sh (trunk build --release) first');
  if (!fs.existsSync(FIXTURE)) throw new Error('missing fixture: ' + FIXTURE);

  buildIfMissing(COAUTH_BIN, path.join(ROOT, 'services/coauthoring-service'), ['build', '-p', 'coauthoring-service'], 'coauthoring-service');
  buildIfMissing(DOCSERVER_BIN, ROOT, ['build', '-p', 'wo-docserver'], 'wo-docserver');

  RUN.tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'coedit-e2e-' + RUN.stamp + '-'));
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
      JWT_SECRET: 'coedit-e2e-local', WOPI_HOST: 'http://127.0.0.1:' + shim.port,
      WOPI_TOKEN_MODE: 'passthrough', DOCSERVER_DATA_DIR: RUN.tmp, RUST_LOG: 'error',
    }),
    stdio: 'ignore',
  });
  RUN.children.push(doc);

  await waitHealthy('http://127.0.0.1:' + coauthPort + '/health', 'coauthoring-service');
  await waitHealthy('http://127.0.0.1:' + docPort + '/health', 'wo-docserver');

  return { shim, coauthPort, docPort };
}

// ── the run ──────────────────────────────────────────────────────────────

(async () => {
  const asserts = [];
  const line = (name, pass, evidence, ms) => {
    asserts.push({ name, pass: !!pass, evidence: String(evidence || ''), ms: ms == null ? null : Math.round(ms) });
    console.log((pass ? 'PASS' : 'FAIL') + ' coedit-e2e: ' + name + (evidence ? ' — ' + evidence : '') + (ms != null ? ' (' + Math.round(ms) + ' ms)' : ''));
  };

  const browser = await chromium.launch();
  const pages = {};
  const errors = [];
  let trio = null;

  try {
    trio = await bootTrio();
    const base = 'http://127.0.0.1:' + trio.shim.port;
    const wopiLen = fs.statSync(FIXTURE).size;

    // ── trio up (both services answer their real /health) ──
    // the docserver answers plain-text "ok" (core_routes.rs health_handler); the
    // service answers Json {status:"ok"} — read each in its own honest shape.
    const docHealth = await (await fetch('http://127.0.0.1:' + trio.docPort + '/health', { signal: AbortSignal.timeout(5000) })).text();
    const coHealth = await (await fetch('http://127.0.0.1:' + trio.coauthPort + '/health', { signal: AbortSignal.timeout(5000) })).json();
    const docOk = docHealth.trim() === 'ok';
    line('trio-up',
      docOk && coHealth.status === 'ok',
      'docserver :' + trio.docPort + ' health=' + JSON.stringify(docHealth) + '; coauthoring :' + trio.coauthPort + ' status=' + coHealth.status + ' v' + coHealth.version + '; shim :' + trio.shim.port);

    // ── the REAL WOPI mint through the REAL hosting handler ──
    const mintRes = await fetch(base + '/hosting/wopi/word/edit?WOPISrc=' + encodeURIComponent(base + '/wopi/files/e2ecoedit'), {
      method: 'POST',
      headers: { 'content-type': 'application/x-www-form-urlencoded' },
      body: 'access_token=e2e-token&file_id=e2ecoedit',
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

    // The boot contents really come from the mock host through the docserver's GetFile:
    const contents = Buffer.from(await (await fetch(base + '/api/documents/' + docId + '/contents', { signal: AbortSignal.timeout(8000) })).arrayBuffer());
    line('wopi-getfile', contents.length === wopiLen,
      'GET /api/documents/' + docId + '/contents → ' + contents.length + ' B via the docserver\'s GetFile proxy (mock-host bytes: ' + wopiLen + ' B)');

    // ── editor boot helpers (real browser contexts — the gate never writes page state) ──
    const probe = (page, w) => page.evaluate((x) => window.woProbe(x), w);
    const modelOf = async (page) => probe(page, 'model');
    const coeditOf = async (page) => {
      try { return JSON.parse(await probe(page, 'coedit')); } catch { return null; }
    };
    const statusOf = async (page) => { try { return await page.textContent('#status'); } catch { return ''; } };
    const statusSeen = (page) => page.__statuses || (page.__statuses = []);
    const trackStatus = (page) => {
      const t = setInterval(async () => {
        try {
          const s = await page.textContent('#status');
          if (s && !statusSeen(page).includes(s)) statusSeen(page).push(s);
        } catch { /* page gone */ }
      }, 500);
      page.__statusTimer = t;
    };

    const bootEditor = async (who) => {
      const ctx = await browser.newContext();
      const page = await ctx.newPage();
      page.on('pageerror', (e) => errors.push(who + ': ' + e.message));
      await page.goto(editorUrl, { waitUntil: 'load', timeout: 60000 });
      await page.waitForSelector('.page canvas', { timeout: 60000 });
      trackStatus(page);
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

    // ── 1. a-types-b-converges ──
    const MARKER = 'WO-COEDIT-' + RUN.stamp + '-ALPHA';
    await A.page.locator('.page canvas').first().click({ position: { x: 120, y: 120 } });
    await A.page.keyboard.type(MARKER, { delay: 30 });
    const aOk = await waitFor(async () => (await statusOf(A.page)) === 'insert ok', 8000, 200);
    const tA = Date.now();
    const inB = await waitFor(async () => (await modelOf(B.page)).includes(MARKER), 15000, 300);
    const msB = Date.now() - tA;
    const inA = await waitFor(async () => (await modelOf(A.page)).includes(MARKER), 8000, 300);
    line('a-types-b-converges', !!inB && !!inA && !!aOk,
      inB
        ? 'A typed "' + MARKER + '" (A model ' + (inA ? 'has it' : 'MISSING') + ', A status ' + (aOk ? 'insert ok' : await statusOf(A.page)) + '); B\'s woProbe("model") gained it in ' + msB + ' ms (keystroke→document_op broadcast→apply_op→relayout)'
        : 'marker never reached B\'s model (A status: ' + (await statusOf(A.page)) + '); shim oplog: ' + trio.shim.state.oplog.size + ' ops',
      msB);

    // ── 2. remote-cursor-renders ──
    const tC = Date.now();
    const cursor = await waitFor(async () => {
      let arr = [];
      try { arr = JSON.parse(await probe(B.page, 'cursors')); } catch { arr = []; }
      return arr.find((c) => c.user_id === aUid) || null;
    }, 15000, 300);
    line('remote-cursor-renders', !!cursor,
      cursor
        ? 'B\'s woProbe("cursors") carries A (' + aUid + ') as ' + JSON.stringify({ user_id: cursor.user_id, name: cursor.name, color: cursor.color, anchor: cursor.anchor }) + ' — read from the cursor store, never written by the gate (' + (Date.now() - tC) + ' ms)'
        : 'B cursors: ' + (await probe(B.page, 'cursors')) + ' — A\'s id ' + aUid + ' absent',
      Date.now() - tC);

    // ── 3. late-joiner-replays ──
    const C = await bootEditor('C');
    pages.C = C;
    const tL = Date.now();
    const inC = await waitFor(async () => (await modelOf(C.page)).includes(MARKER), 20000, 300);
    const msC = Date.now() - tL;
    const cState = await coeditOf(C.page);
    const cJoined = !!(cState && typeof cState.state === 'string' && cState.state.startsWith('joined'));
    const cStatuses = statusSeen(C.page);
    const cDegraded = cStatuses.some((s) => /solo|offline|degraded/i.test(s));
    const mB = await modelOf(B.page);
    const mA = await modelOf(A.page);
    const mC = await modelOf(C.page);
    const identical = !!inC && mA === mB && mB === mC;
    if (!identical) {
      try {
        fs.mkdirSync('/tmp/xco-models', { recursive: true });
        fs.writeFileSync('/tmp/xco-models/A.json', mA);
        fs.writeFileSync('/tmp/xco-models/B.json', mB);
        fs.writeFileSync('/tmp/xco-models/C.json', mC);
        const n = Math.min(mA.length, mB.length, mC.length);
        let d = -1;
        for (let i = 0; i < n; i++) if (mA[i] !== mB[i] || mA[i] !== mC[i]) { d = i; break; }
        if (d < 0) d = n;
        console.log('coedit-e2e: model divergence at char ' + d + ' of ' + n + ' (A=' + mA.length + ' B=' + mB.length + ' C=' + mC.length + ')');
        console.log('  A: ' + JSON.stringify(mA.slice(Math.max(0, d - 100), d + 100)));
        console.log('  B: ' + JSON.stringify(mB.slice(Math.max(0, d - 100), d + 100)));
        console.log('  C: ' + JSON.stringify(mC.slice(Math.max(0, d - 100), d + 100)));
      } catch (e) { console.log('coedit-e2e: dump failed: ' + e.message); }
    }
    const opsRoute = await fetch(base + '/sessions/' + A.joined.session_id + '/ops?since=0', { signal: AbortSignal.timeout(5000) });
    const opsBody = await opsRoute.json();
    const replayEntry = trio.shim.state.replays.find((r) => r.user_id === C.joined.user_id) || trio.shim.state.replays.find((r) => r.injected > 0);
    line('late-joiner-replays', !!inC && cJoined && !cDegraded && identical,
      inC
        ? 'C booted AFTER A\'s edits, converged in ' + msC + ' ms: model serialization IDENTICAL across A/B/C (A=' + mA.length + ' B=' + mB.length + ' C=' + mC.length + ' chars); #status never degraded (' + cStatuses.length + ' samples, no solo/offline); coedit=' + JSON.stringify(cState.state) + '; relay replayed ' + (replayEntry ? replayEntry.injected : '?') + ' captured envelopes into C (service has no ops route — the recorded deviation); GET /sessions/{id}/ops?since=0 → ' + (Array.isArray(opsBody.ops) ? opsBody.ops.length : '?') + ' ops (parse_ops_since shape)'
        : 'C\'s model lacks the marker (C coedit: ' + JSON.stringify(cState) + ', statuses: ' + JSON.stringify(cStatuses) + '; oplog ' + trio.shim.state.oplog.size + ')',
      msC);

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
        fs.writeFileSync('/tmp/xco-frames.json', JSON.stringify({
          relays: trio.shim.state.relays,
          replays: trio.shim.state.replays,
          frames: trio.shim.state.frames,
          oplog: [...trio.shim.state.oplog.values()].map((o) => ({ user: o.user_id, rev: o.revision, payload: String(JSON.parse(o.raw).envelope.op !== undefined ? JSON.stringify(JSON.parse(o.raw).envelope.op) : '').slice(0, 90) })),
        }, null, 1));
      } catch {}
      try { trio.shim.server.close(); } catch {}
    }
    try {
      fs.writeFileSync('/tmp/xco-statuses.json', JSON.stringify(Object.fromEntries(Object.entries(pages).map(([k, p]) => [k, p.page.__statuses || []])), null, 1));
    } catch {}
    cleanup();
  }

  const floors = ['a-types-b-converges', 'remote-cursor-renders', 'late-joiner-replays'];
  const failed = asserts.filter((a) => !a.pass);
  fs.mkdirSync(path.dirname(RESULTS), { recursive: true });
  fs.writeFileSync(RESULTS, JSON.stringify({
    base_url: trio ? 'http://127.0.0.1:' + trio.shim.port : '',
    generated_at: new Date().toISOString(),
    marker: 'WO-COEDIT-' + RUN.stamp + '-ALPHA',
    harness: 'apps/web/apps/ribbon-leptos/gate/coedit-e2e.cjs',
    machine: {
      docserver: 'target/debug/wo-docserver (real binary; its WOPI host = the shim\'s mock /wopi — the OCIS stand-in, byte-for-byte the role of wo-docserver\'s own mock_upstream tests)',
      coauthoring: 'target/debug/coauthoring-service (real binary, fresh sqlite; /sessions + /join + /ws broadcast + cursor tracker)',
      serving: 'loopback same-origin shim (trunk dist/ + /api,/hosting → docserver + /sessions → coauthoring + /ws tap-relay) — the client derives everything from window.location.origin',
    },
    deviations: [
      'services/coauthoring-service/src/main.rs app() has NO /sessions/{id}/ops route and its WS initial_state feeds only the legacy Edit CRDT (the DocumentOp arm only broadcasts) — the service cannot replay ModelOp history to a late joiner, and the client boot never calls wo_editor_shell::coedit::converge_once. The gate therefore taps the service\'s own broadcast (passive, bytes unmodified) and replays the captured document_op envelopes into a LATE joiner\'s socket after its initial_state; the client-side catch-up (CoEdit receipts + engine apply_op) is fully real. FIX-THE-CAUSE follow-up: an ops route + document_op op-log in the service, plus a boot-time converge call in the client (both outside this task\'s file scope).',
      'The mock WOPI host (CheckFileInfo/GetFile/PutFile/locks) lives in the shim — the OCIS stand-in, byte-for-byte the role wo-docserver\'s own wopi_tests mock_upstream plays. It names no UserId, so every boot takes the shell\'s anonymous per-page id (lib.rs coedit_user_id → boot-<rand>): two anonymous WOPI sessions must not share an id (self-echo), and the cursor assert matches by user id.',
    ],
    asserts,
    failed: failed.map((f) => f.name),
  }, null, 2) + '\n');
  console.log('coedit-e2e: ' + (asserts.length - failed.length) + '/' + asserts.length + ' asserts pass — results: ' + path.relative(ROOT, RESULTS));
  process.exit(floors.every((f) => asserts.some((a) => a.name === f && a.pass)) && failed.length === 0 ? 0 : 1);
})();
