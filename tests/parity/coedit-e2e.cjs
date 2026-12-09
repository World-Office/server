// coedit-e2e.cjs — the LIVE two-browser co-edit e2e (tests/parity/coedit-e2e.sh runs it).
//
// Two Playwright contexts ("Alice" and "Bob") edit the SAME WOPI-backed document on the
// legion deployment at the same time, through the app's own co-edit link
// (wo_editor_shell::coedit + ribbon/ops/coedit.rs):
//
//   1. coedit-stack-live         docserver :8082 AND coauthoring-service :8004 healthy
//   2. coedit-doc-minted         a fresh .docx goes OCIS WebDAV → /app/open → the WOPI
//                                hosting mint → doc_id=wopi_… served by the docserver
//   3. coedit-both-joined        A and B both JOIN the same co-authoring session of that
//                                document (woProbe("coedit"): joined + same session_id)
//   4. coedit-a-types-b-sees     A types a marker → it lands in B's model (woProbe("model"))
//   5. coedit-b-types-a-sees     B types a marker → it lands in A's model
//   6. coedit-cursor-name        B's cursor flag on A carries B's NAME (woProbe("cursors"))
//   7. coedit-b-left-a-keeps     B disconnects → A's roster/cursor tear down and A KEEPS
//                                EDITING (the graceful-degrade contract)
//   8. coedit-b-reconnects       A saves (File > Save → PUT contents → WOPI PutFile), B
//                                reconnects on the same doc → B's fresh boot CATCHES UP on
//                                A's edit and re-joins the session
//   9. coedit-saved-both-markers after BOTH close, the OpenCloud bytes hold BOTH markers
//                                (the persisted PUT path, read back from the OCIS DAV)
//
// Every assertion is on TEXT through the gate probes — never on pixels.
//
// The serving seam, honestly scoped: the deployed editor UI on :8082 was built BEFORE the
// co-edit client landed (build-info sha fd3f964c), so a UI served from :8082 cannot join a
// session at all — and the co-edit client derives its base from window.location.origin,
// while the doc bytes live on :8082 and the session/WS routes on :8004. This spec therefore
// serves the FRESHLY BUILT editor (scripts/build-editor-wasm.sh, the code under test) behind
// a same-origin shim on a loopback port that forwards:
//     /api/*, /hosting/*  → the LIVE docserver :8082
//     /sessions*, /ws/*   → the LIVE coauthoring-service :8004 (WS via TCP tunnel)
// Nothing is faked: the document, its identity payload, the session, every op/cursor frame
// and every saved byte ride the live legion services. Only the identity GET
// (/api/documents/{id}/user) is stubbed per context — the live stack has a single admin, and
// two boots sharing one WOPI user id would swallow each other's frames as self-echo; Alice
// and Bob get distinct ids so the session's self-echo filter sees two real peers.
//
// Every curl carries a hard --max-time (the gate hangs without one); every wait is polled
// with its own deadline — a slow live stack degrades the run to a FAIL line, never a hang.
//
// Run: tests/parity/coedit-e2e.sh   (needs Playwright in WO_E2E_NODE_MODULES)

'use strict';

const path = require('path');
const zlib = require('zlib');
const http = require('http');
const net = require('net');
const fs = require('fs');
const os = require('os');
const { execFileSync } = require('child_process');

const NM = process.env.WO_E2E_NODE_MODULES || '/tmp/wo-pw/node_modules';
const { chromium } = require(path.join(NM, 'playwright'));

const OCIS = process.env.OCIS_URL || 'http://192.168.42.42:9200';
const DOCSERVER = process.env.DOCSERVER_URL || 'http://192.168.42.42:8082';
const COAUTH = process.env.COAUTH_URL || 'http://192.168.42.42:8004';
const USER = process.env.OCIS_USER || 'admin';
const PASS_ENV = process.env.OCIS_PASS || 'wo-od-2026';
const CURL_MAX = process.env.COEDIT_CURL_MAX || '25';
const UI_DIR = process.env.WO_COEDIT_UI || '/tmp/ui-CE-E2E';

let failed = 0;
const line = (kind, name, detail) =>
  console.log(`${kind} ${name}${detail ? ' — ' + detail : ''}`);
const pass = (name, detail) => line('PASS', name, detail);
const fail = (name, detail) => {
  failed++;
  line('FAIL', name, detail);
};

/** curl with a hard --max-time (a live-stack hang must not eat the gate timeout). */
const curl = (args) =>
  execFileSync('curl', ['-s', '--max-time', CURL_MAX, ...args], {
    encoding: 'utf8',
    maxBuffer: 32 * 1024 * 1024,
  });
const curlBin = (args) =>
  execFileSync('curl', ['-s', '--max-time', CURL_MAX, ...args], {
    maxBuffer: 32 * 1024 * 1024,
  });
const curlCode = (args, input) =>
  execFileSync(
    'curl',
    ['-s', '--max-time', CURL_MAX, '-o', '/dev/null', '-w', '%{http_code}', ...args],
    { encoding: 'utf8', input, maxBuffer: 32 * 1024 * 1024 },
  );
const basic = () => ['-u', `${USER}:${PASS_ENV}`];

/** Poll `probe()` until it returns truthy or `ms` elapse (null on timeout). */
async function waitFor(probe, ms, step = 600) {
  const t0 = Date.now();
  for (;;) {
    let v = null;
    try {
      v = await probe();
    } catch (e) {
      v = null;
    }
    if (v) return v;
    if (Date.now() - t0 > ms) return null;
    await new Promise((r) => setTimeout(r, step));
  }
}

// ── the same zip reader the ocis e2e uses (the engine's ODT writer emits an EOCD
//    entry-count of 0, so the central directory is walked by its signatures) ──────
function zipEntry(buf, name) {
  const eocd = buf.lastIndexOf(Buffer.from('PK\x05\x06'));
  if (eocd < 0) return null;
  let p = buf.readUInt32LE(eocd + 16);
  const end = Math.min(eocd, p + buf.readUInt32LE(eocd + 12) + 64);
  for (; p + 46 <= end && buf.slice(p, p + 4).toString() === 'PK\x01\x02'; ) {
    const method = buf.readUInt16LE(p + 10);
    const size = buf.readUInt32LE(p + 24);
    const nameLen = buf.readUInt16LE(p + 28);
    const extraLen = buf.readUInt16LE(p + 30);
    const commentLen = buf.readUInt16LE(p + 32);
    const lho = buf.readUInt32LE(p + 42);
    const fname = buf.slice(p + 46, p + 46 + nameLen).toString();
    if (fname === name) {
      const nameLenL = buf.readUInt16LE(lho + 26);
      const extraLenL = buf.readUInt16LE(lho + 28);
      const start = lho + 30 + nameLenL + extraLenL;
      const data = buf.slice(start, start + size);
      return method === 8 ? zlib.inflateRawSync(data) : data;
    }
    p += 46 + nameLen + extraLen + commentLen;
  }
  return null;
}
const isOdt = (buf) => zipEntry(buf, 'mimetype')?.toString().includes('opendocument') || false;
/** The readable text layer of stored doc bytes (ODT content.xml or DOCX word/document.xml). */
function textOfDoc(buf) {
  const xml = zipEntry(buf, 'content.xml') ?? zipEntry(buf, 'word/document.xml');
  return xml ? xml.toString('utf8') : buf.toString('utf8');
}

// Minimal valid OOXML .docx containing "Hello from World Office!" (the same proven fixture
// the ocis e2e uploads — the WOPI boot parses DOCX only).
const MINIMAL_DOCX_B64 =
  'UEsDBBQAAAAIAO9h+VzXeYTq8QAAALgBAAATAAAAW0NvbnRlbnRfVHlwZXNdLnhtbH2QzU7DMBCE730Ky9cqccoBIZSkB36OwKE8wMreJFb9J69b2rdn00KREOVozXwz62nXB+/EHjPZGDq5qhspMOhobBg7+b55ru6koALBgIsBO3lEkut+0W6OCUkwHKiTUynpXinSE3qgOiYMrAwxeyj8zKNKoLcworppmlulYygYSlXmDNkvhGgfcYCdK+LpwMr5loyOpHg4e+e6TkJKzmoorKt9ML+Kqq+SmsmThyabaMkGqa6VzOL1jh/0lSfK1qB4g1xewLNRfcRslIl65xmu/0/649o4DFbjhZ/TUo4aiXh77+qL4sGG71+06jR8/wlQSwMEFAAAAAgA72H5XCAbhuqyAAAALgEAAAsAAABfcmVscy8ucmVsc43Puw6CMBQG4J2naM4uBQdjDIXFmLAafICmPZRGeklbL7y9HRzEODie23fyN93TzOSOIWpnGdRlBQStcFJbxeAynDZ7IDFxK/nsLDJYMELXFs0ZZ57yTZy0jyQjNjKYUvIHSqOY0PBYOo82T0YXDE+5DIp6Lq5cId1W1Y6GTwPagpAVS3rJIPSyBjIsHv/h3ThqgUcnbgZt+vHlayPLPChMDB4uSCrf7TKzQHNKuorZvgBQSwMEFAAAAAgA72H5XFUH2HrvAAAAbQEAABEAAAB3b3JkL2RvY3VtZW50LnhtbEVQy07DMBC89yuM79RpVFAVJekNcUEgAeLs2uskku217IVQvh47JfQymtnXeNwev51lXxDThL7ju23FGXiFevJDx9/fHm4PnCWSXkuLHjp+hsSP/aadG43q04Enli/41MwdH4lCI0RSIziZthjA557B6CRlGQcxY9QhooKUsoGzoq6qe+Hk5Hm/YSxfPaE+F7qI0GeIBah/BGuRmYiOfWC0mj0bMym4aUXpFowLhv/tBIpelu0wvP6wuTxxV9f7HHFuxszvDpmLy8CTjLlKGHJ9fxmJ0zDSVZ6QCN1VWzBrVyzOf34lh1iDFLZ+VP8LUEsBAhQDFAAAAAgA72H5XNd5hOrxAAAAuAEAABMAAAAAAAAAAAAAAIABAAAAAFtDb250ZW50X1R5cGVzXS54bWxQSwECFAMUAAAACADvYflcIBuG6rIAAAAuAQAACwAAAAAAAAAAAAAAgAEiAQAAX3JlbHMvLnJlbHNQSwECFAMUAAAACADvYflcVQfYeu8AAABtAQAAEQAAAAAAAAAAAAAAgAH9AQAAd29yZC9kb2N1bWVudC54bWxQSwUGAAAAAAMAAwC5AAAAGwMAAAAA';

// ── the same-origin shim ────────────────────────────────────────────────────────
// Static editor UI + two live upstreams (doc bytes ← :8082, sessions/ws ← :8004).

const MIME = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript',
  '.css': 'text/css',
  '.wasm': 'application/wasm',
  '.json': 'application/json',
  '.png': 'image/png',
  '.svg': 'image/svg+xml',
  '.map': 'application/json',
};

function startProxy(uiDir, docservUrl, coauthUrl) {
  const docserv = new URL(docservUrl);
  const coauth = new URL(coauthUrl);
  return new Promise((resolve, reject) => {
    const srv = http.createServer((req, res) => {
      const pathname = new URL(req.url, 'http://shim').pathname;
      const forward = (target) => {
        const headers = { ...req.headers };
        delete headers.host;
        const up = http.request(
          {
            protocol: target.protocol,
            hostname: target.hostname,
            port: target.port,
            path: req.url,
            method: req.method,
            headers,
          },
          (upRes) => {
            res.writeHead(upRes.statusCode || 502, upRes.headers);
            upRes.pipe(res);
          },
        );
        up.on('error', () => {
          if (!res.headersSent) res.writeHead(502).end('shim: upstream down');
          else res.end();
        });
        req.pipe(up);
      };
      if (pathname.startsWith('/api/') || pathname.startsWith('/hosting/')) {
        return forward(docserv);
      }
      if (pathname === '/sessions' || pathname.startsWith('/sessions/')) {
        return forward(coauth);
      }
      // static: the freshly built editor under any editor root (/editors/document/, /word/…)
      const rel = pathname.replace(/^\/(editors\/[a-z]+|word)\//, '');
      const safe = path
        .normalize(rel === '' || rel === '/' ? 'index.html' : rel)
        .replace(/^(\.\.[/\\])+/, '');
      const file = path.join(uiDir, safe);
      if (!file.startsWith(uiDir) || !fs.existsSync(file) || !fs.statSync(file).isFile()) {
        res.writeHead(404).end('shim: not found');
        return;
      }
      res.writeHead(200, {
        'content-type': MIME[path.extname(file)] || 'application/octet-stream',
      });
      fs.createReadStream(file).pipe(res);
    });
    // WebSocket upgrade: a raw TCP tunnel to the live coauthoring-service — the bytes of
    // the handshake and every frame pass through untouched.
    srv.on('upgrade', (req, client, head) => {
      const target = net.connect(Number(coauth.port), coauth.hostname, () => {
        const lines = [`${req.method} ${req.url} HTTP/1.1`];
        for (let i = 0; i < req.rawHeaders.length; i += 2) {
          const name = req.rawHeaders[i];
          const value = name.toLowerCase() === 'host' ? `${coauth.hostname}:${coauth.port}` : req.rawHeaders[i + 1];
          lines.push(`${name}: ${value}`);
        }
        target.write(lines.join('\r\n') + '\r\n\r\n');
        if (head && head.length) target.write(head);
        target.pipe(client);
        client.pipe(target);
      });
      const kill = () => {
        try { client.destroy(); } catch (e) { /* already gone */ }
        try { target.destroy(); } catch (e) { /* already gone */ }
      };
      target.on('error', kill);
      client.on('error', kill);
      client.on('close', kill);
    });
    srv.on('error', reject);
    srv.listen(0, '127.0.0.1', () => resolve({ srv, port: srv.address().port }));
  });
}

/** Boot the freshly built editor on the shim for one WOPI doc session, with a stubbed
 *  identity (the live stack has one admin; two boots must be two DISTINCT co-edit peers). */
async function bootEditor(browser, port, docId, name, uid) {
  const ctx = await browser.newContext({ viewport: { width: 1600, height: 1000 } });
  await ctx.route(/\/api\/documents\/[^/]+\/user$/, (route) =>
    route.fulfill({
      status: 200,
      contentType: 'application/json',
      body: JSON.stringify({
        wopi: true,
        is_anonymous: false,
        user_id: uid,
        user_name: name,
      }),
    }),
  );
  const page = await ctx.newPage();
  await page.goto(`http://127.0.0.1:${port}/editors/document/?doc_id=${docId}`, {
    waitUntil: 'domcontentloaded',
    timeout: 60000,
  });
  await page.waitForFunction(() => typeof window.woProbe === 'function', null, {
    timeout: 60000,
  }).catch(() => {});
  // A parsed model starts with '{'; boot errors surface as prose. A failed boot is
  // RETURNED (the callers assert on the concrete probes and say so in their FAIL line).
  await page.waitForFunction(
    () => {
      try {
        return String(window.woProbe('model')).trimStart().startsWith('{');
      } catch (e) {
        return false;
      }
    },
    null,
    { timeout: 60000 },
  ).catch(() => {});
  return { ctx, page };
}

const modelOf = (page) => page.evaluate(() => String(window.woProbe('model')));
const coeditOf = (page) =>
  page.evaluate(() => {
    try {
      return JSON.parse(String(window.woProbe('coedit')));
    } catch (e) {
      return { state: 'probe-error' };
    }
  });
// probe_state spells the joined state "joined (socket open: true|false)"
const isJoined = (c) => typeof c.state === 'string' && c.state.startsWith('joined');
const cursorsOf = (page) =>
  page.evaluate(() => {
    try {
      return JSON.parse(String(window.woProbe('cursors')));
    } catch (e) {
      return [];
    }
  });

/** Type a marker at the document end. `End` (NOT Ctrl+End) — the engine handles the plain
 *  key (ENGINE_KEYS) and moves the caret to the line end deterministically; the Ctrl+End
 *  combo is left to the browser, so the caret stays at the canvas-click position and the
 *  marker lands mid-text (probed live: it even spliced into the peer's marker). */
async function typeMarker(page, marker) {
  await page.locator('.page').first().click();
  await page.keyboard.press('End');
  await page.keyboard.type(' ' + marker);
}

async function main() {
  const STAMP = Date.now();
  const NAME = `coedit-e2e-${STAMP}.docx`;
  const A_MARKER = `CEALPHA${STAMP}`;
  const B_MARKER = `CEBETA${STAMP}`;
  const SOLO_MARKER = `CESOLO${STAMP}`;
  const ALICE_ID = `e2e-alice-${STAMP}`;
  const BOB_ID = `e2e-bob-${STAMP}`;
  let browser = null;
  let proxy = null;
  let alice = null;
  let bob = null;
  let bob2 = null;
  let fileId = null;

  try {
    // ── 1. the live co-edit stack answers ───────────────────────────────
    try {
      const dh = curl([`${DOCSERVER}/health`]);
      const ch = curl([`${COAUTH}/health`]);
      const dok = /ok/i.test(dh);
      const cok = /ok/i.test(ch) && /coauthoring/i.test(ch);
      if (dok && cok) {
        pass('coedit-stack-live', `${DOCSERVER} + ${COAUTH} healthy`);
      } else {
        fail('coedit-stack-live', `docserver: ${dh.slice(0, 40) || 'no answer'} / coauth: ${ch.slice(0, 40) || 'no answer'}`);
      }
    } catch (e) {
      fail('coedit-stack-live', e.message.slice(0, 160));
    }

    // ── 2. a fresh WOPI-backed doc on the live stack ────────────────────
    let docId = null;
    try {
      const tmp = path.join(os.tmpdir(), `coedit-e2e-${STAMP}.docx`);
      fs.writeFileSync(tmp, Buffer.from(MINIMAL_DOCX_B64, 'base64'));
      const put = curlCode([
        ...basic(),
        '-T',
        tmp,
        '-H',
        'Content-Type: application/vnd.openxmlformats-officedocument.wordprocessingml.document',
        `${OCIS}/remote.php/dav/files/${USER}/${NAME}`,
      ]);
      fs.unlinkSync(tmp);
      if (put !== '201' && put !== '204' && put !== '200') throw new Error(`WebDAV PUT → ${put}`);
      const prop = curl([
        ...basic(),
        '-X',
        'PROPFIND',
        '-H',
        'Depth: 0',
        '-H',
        'Content-Type: application/xml',
        '--data',
        '<?xml version="1.0"?><d:propfind xmlns:d="DAV:" xmlns:oc="http://owncloud.org/ns"><d:prop><oc:fileid/></d:prop></d:propfind>',
        `${OCIS}/remote.php/dav/files/${USER}/${NAME}`,
      ]);
      fileId = (prop.match(/<oc:fileid[^>]*>([^<]+)<\/oc:fileid>/i) || [])[1];
      if (!fileId) throw new Error(`no oc:fileid in PROPFIND: ${prop.slice(0, 120)}`);
      const open = JSON.parse(
        curl([
          ...basic(),
          '-X',
          'POST',
          `${OCIS}/app/open?file_id=${encodeURIComponent(fileId)}&view_mode=write`,
        ]),
      );
      const appUrl = String(open.app_url || '').replace(
        /^https?:\/\/editor\.cloud\.graphwiz\.ai/,
        DOCSERVER,
      );
      const token = open.form_parameters?.access_token;
      if (!appUrl.includes('/hosting/wopi/') || !token) {
        throw new Error(`/app/open shape: ${JSON.stringify(open).slice(0, 140)}`);
      }
      // the hosting mint (exactly what the OCIS web form POST drives): doc_id in the HTML redirect
      const mint = curl(['-X', 'POST', '--data-urlencode', `access_token=${token}`, appUrl]);
      docId = (mint.match(/doc_id=(wopi_[A-Za-z0-9]+)/) || [])[1];
      if (!docId) throw new Error(`no wopi doc_id in hosting mint: ${mint.slice(0, 140)}`);
      const bytes = curlBin([`${DOCSERVER}/api/documents/${docId}/contents`]);
      if (!bytes.length) throw new Error(`minted doc serves ${bytes.length} B`);
      if (!textOfDoc(bytes).includes('Hello from World Office')) {
        throw new Error(`minted doc lost its text (${bytes.length} B)`);
      }
      pass('coedit-doc-minted', `${docId} ← ${NAME} (${bytes.length} B via WOPI GetFile)`);
    } catch (e) {
      fail('coedit-doc-minted', e.message.split('\n')[0].slice(0, 160));
    }

    // ── the shim + browser ──────────────────────────────────────────────
    if (!fs.existsSync(path.join(UI_DIR, 'index.html'))) {
      throw new Error(`no editor UI at ${UI_DIR} — run scripts/build-editor-wasm.sh ribbon-leptos first`);
    }
    proxy = await startProxy(UI_DIR, DOCSERVER, COAUTH);
    browser = await chromium.launch();

    // ── 3. Alice and Bob both join the same session ─────────────────────
    try {
      if (!docId) throw new Error('no minted doc');
      alice = await bootEditor(browser, proxy.port, docId, 'Alice', ALICE_ID);
      const a1 = await waitFor(
        async () => {
          const c = await coeditOf(alice.page);
          return isJoined(c) && c.session_id && c.user_id === ALICE_ID ? c : null;
        },
        30000,
      );
      if (!a1) throw new Error(`Alice never joined: ${JSON.stringify(await coeditOf(alice.page)).slice(0, 120)}`);
      bob = await bootEditor(browser, proxy.port, docId, 'Bob', BOB_ID);
      const both = await waitFor(
        async () => {
          const a = await coeditOf(alice.page);
          const b = await coeditOf(bob.page);
          return isJoined(a) &&
            isJoined(b) &&
            a.session_id === b.session_id &&
            a.participants >= 2 &&
            b.participants >= 2
            ? { a, b }
            : null;
        },
        30000,
      );
      if (!both) {
        throw new Error(
          `roster never converged: A=${JSON.stringify(await coeditOf(alice.page))} B=${JSON.stringify(await coeditOf(bob.page))}`,
        );
      }
      pass('coedit-both-joined', `session ${both.a.session_id.slice(0, 8)}… — A+B, roster ${both.a.participants}/${both.b.participants}`);
    } catch (e) {
      fail('coedit-both-joined', e.message.split('\n')[0].slice(0, 160));
    }

    // ── 4. Alice types → Bob sees it ────────────────────────────────────
    try {
      if (!alice || !bob) throw new Error('editors not co-editing');
      await typeMarker(alice.page, A_MARKER);
      const seen = await waitFor(async () => (await modelOf(bob.page)).includes(A_MARKER), 30000);
      if (!seen) {
        throw new Error(`Bob's model misses ${A_MARKER}: ${(await modelOf(bob.page)).slice(0, 120)}`);
      }
      pass('coedit-a-types-b-sees', `${A_MARKER} reached Bob's model`);
    } catch (e) {
      fail('coedit-a-types-b-sees', e.message.split('\n')[0].slice(0, 160));
    }

    // ── 5. Bob types → Alice sees it ────────────────────────────────────
    try {
      if (!alice || !bob) throw new Error('editors not co-editing');
      await typeMarker(bob.page, B_MARKER);
      const seen = await waitFor(async () => (await modelOf(alice.page)).includes(B_MARKER), 30000);
      if (!seen) {
        throw new Error(`Alice's model misses ${B_MARKER}: ${(await modelOf(alice.page)).slice(0, 120)}`);
      }
      pass('coedit-b-types-a-sees', `${B_MARKER} reached Alice's model`);
    } catch (e) {
      fail('coedit-b-types-a-sees', e.message.split('\n')[0].slice(0, 160));
    }

    // ── 6. Bob's cursor flag on Alice carries Bob's name ────────────────
    try {
      if (!alice) throw new Error('Alice not booted');
      // Bob's typing moved his caret; his caret frame names HIM on Alice's flag store.
      const flag = await waitFor(async () => {
        const cursors = await cursorsOf(alice.page);
        return cursors.find((c) => c.user_id === BOB_ID && c.name === 'Bob') || null;
      }, 30000);
      if (!flag) {
        throw new Error(`Alice's flags: ${JSON.stringify(await cursorsOf(alice.page)).slice(0, 140)}`);
      }
      pass('coedit-cursor-name', `Alice sees Bob's flag — name "${flag.name}", color ${flag.color}`);
    } catch (e) {
      fail('coedit-cursor-name', e.message.split('\n')[0].slice(0, 160));
    }

    // ── 7. Bob disconnects → Alice tears the roster down and KEEPS EDITING ─
    let soloMarker = null;
    try {
      if (!alice || !bob) throw new Error('editors not co-editing');
      await bob.ctx.close();
      bob = null;
      const gone = await waitFor(async () => {
        const c = await coeditOf(alice.page);
        const flags = await cursorsOf(alice.page);
        return c.participants === 1 && flags.length === 0 ? c : null;
      }, 45000);
      if (!gone) {
        throw new Error(
          `stale peer remains: ${JSON.stringify(await coeditOf(alice.page))} flags=${JSON.stringify(await cursorsOf(alice.page))}`,
        );
      }
      await typeMarker(alice.page, SOLO_MARKER);
      const kept = await waitFor(
        async () => ((await modelOf(alice.page)).includes(SOLO_MARKER) ? SOLO_MARKER : null),
        20000,
      );
      if (!kept) throw new Error(`Alice's solo edit did not land: ${(await modelOf(alice.page)).slice(0, 120)}`);
      soloMarker = kept;
      pass('coedit-b-left-a-keeps', `roster torn down (1 left, flag cleared) — Alice kept editing (${SOLO_MARKER})`);
    } catch (e) {
      fail('coedit-b-left-a-keeps', e.message.split('\n')[0].slice(0, 160));
    }

    // ── 8. Alice saves; Bob reconnects and catches up ───────────────────
    try {
      if (!alice || !docId) throw new Error('no Alice / no doc');
      await alice.page.click('[role=tab]#tab-file');
      await alice.page.click('#file-save');
      const saved = await waitFor(async () =>
        (await alice.page.evaluate(() => document.querySelector('#status')?.textContent || '')).includes(
          'saveFile ok',
        ),
      30000);
      if (!saved) {
        throw new Error(
          `save never confirmed: ${(await alice.page.evaluate(() => document.querySelector('#status')?.textContent || '')).slice(0, 100)}`,
        );
      }
      // The PutFile write lags behind the editor's ok (reva/events pipeline) — poll the
      // doc session until Alice's solo marker is actually served.
      let bytes = await waitFor(() => {
        const b = curlBin([`${DOCSERVER}/api/documents/${docId}/contents`]);
        return textOfDoc(b).includes(SOLO_MARKER) ? b : null;
      }, 45000);
      if (!bytes) throw new Error('the saved marker never reached the doc session');
      // The canonical save stores ODT; the ?doc_id boot parses DOCX only. Normalize through
      // the docserver's own conversion API and PutFile the DOCX back (the ocis-e2e recipe) —
      // the SAME PUT route the editor's save rides.
      if (isOdt(bytes)) {
        const conv = JSON.parse(
          curl([
            '-X',
            'POST',
            `${DOCSERVER}/api/conversion/convert`,
            '-H',
            'Content-Type: application/json',
            '--data',
            JSON.stringify({
              source_format: 'odt',
              target_format: 'docx',
              data: bytes.toString('base64'),
            }),
          ]),
        );
        if (conv.status !== 'Success' || !conv.data) throw new Error(`odt→docx ${conv.status}`);
        bytes = Buffer.from(conv.data, 'base64');
        const put = curlCode(
          [
            '-X',
            'PUT',
            '-H',
            'Content-Type: application/vnd.openxmlformats-officedocument.wordprocessingml.document',
            '--data-binary',
            '@-',
            `${DOCSERVER}/api/documents/${docId}/contents`,
          ],
          bytes,
        );
        if (put !== '200') throw new Error(`PutFile of normalized docx → ${put}`);
      }
      bob2 = await bootEditor(browser, proxy.port, docId, 'Bob', BOB_ID);
      const caught = await waitFor(async () => (await modelOf(bob2.page)).includes(SOLO_MARKER), 45000);
      if (!caught) {
        const m = await modelOf(bob2.page).catch((e) => `probe error: ${e.message.slice(0, 60)}`);
        throw new Error(`Bob's fresh boot misses ${SOLO_MARKER} (${bytes.length} B served): ${m.slice(0, 120)}`);
      }
      const rejoined = await waitFor(async () => {
        const c = await coeditOf(bob2.page);
        return isJoined(c) && c.session_id ? c : null;
      }, 30000);
      if (!rejoined) throw new Error(`Bob re-booted solo: ${JSON.stringify(await coeditOf(bob2.page)).slice(0, 120)}`);
      pass('coedit-b-reconnects', `Bob re-joined ${rejoined.session_id.slice(0, 8)}… and caught up on Alice's ${SOLO_MARKER}`);
    } catch (e) {
      fail('coedit-b-reconnects', e.message.split('\n')[0].slice(0, 160));
    }

    // ── 9. after BOTH close, the OpenCloud bytes hold both markers ──────
    try {
      if (!fileId) throw new Error('no file');
      if (alice) {
        await alice.ctx.close();
        alice = null;
      }
      if (bob2) {
        await bob2.ctx.close();
        bob2 = null;
      }
      // give the WOPI PutFile → OCIS events pipeline a moment, then read the OWNER DAV bytes
      let lastDav = Buffer.alloc(0);
      const got = await waitFor(() => {
        lastDav = curlBin([
          ...basic(),
          `${OCIS}/remote.php/dav/files/${USER}/${encodeURIComponent(NAME)}`,
        ]);
        const text = textOfDoc(lastDav);
        return text.includes(A_MARKER) && text.includes(B_MARKER) ? text : null;
      }, 30000);
      if (!got) {
        const text = textOfDoc(lastDav);
        const session = textOfDoc(curlBin([`${DOCSERVER}/api/documents/${docId}/contents`]));
        throw new Error(
          `stored bytes miss a marker — DAV ${lastDav.length} B (A:${text.includes(A_MARKER)} B:${text.includes(B_MARKER)} solo:${text.includes(SOLO_MARKER)}) / doc session (A:${session.includes(A_MARKER)} B:${session.includes(B_MARKER)})`,
        );
      }
      pass('coedit-saved-both-markers', `OCIS bytes hold ${A_MARKER} + ${B_MARKER} after both editors closed`);
    } catch (e) {
      fail('coedit-saved-both-markers', e.message.split('\n')[0].slice(0, 160));
    }
  } finally {
    // teardown — best-effort, never mask a check
    for (const [k, v] of Object.entries({ alice, bob, bob2 })) {
      if (v) {
        try {
          await v.ctx.close();
        } catch (e) {
          /* already gone */
        }
      }
    }
    if (browser) {
      try {
        await browser.close();
      } catch (e) {
        /* already gone */
      }
    }
    if (proxy) {
      try {
        proxy.srv.close();
      } catch (e) {
        /* already gone */
      }
    }
    if (fileId) {
      try {
        curlCode([...basic(), '-X', 'DELETE', `${OCIS}/remote.php/dav/files/${USER}/${encodeURIComponent(NAME)}`]);
      } catch (e) {
        console.log(`note: OCIS scratch file ${NAME} not deleted (${e.message.slice(0, 80)})`);
      }
    }
  }

  const n = 9;
  console.log(
    failed === 0
      ? `coedit-e2e: all ${n} checks PASS`
      : `coedit-e2e: ${failed}/${n} checks FAILED`,
  );
  if (failed > 0) process.exit(1);
}

main().catch((e) => {
  fail('coedit-e2e', `unrecoverable: ${String(e && e.message ? e.message : e).slice(0, 160)}`);
  process.exit(1);
});
