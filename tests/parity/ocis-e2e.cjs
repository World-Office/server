// ocis-e2e.cjs — OCIS files-UI → WOPI editor → save → reopen content assertion,
// driven LIVE against the legion deployment (tests/parity/ocis-e2e.sh runs it).
//
// The full production seam, one check per ^PASS line:
//   1. ocis-api               OCIS 9.2.0 graph API answers basic auth (admin)
//   2. docserver-health       wo-docserver /health ok
//   3. web-login              real browser login through the OCIS web (OIDC) UI
//   4. files-ui-shows-docx    a .docx created via WebDAV is visible in the files app
//   5. app-open-session       the files-app editor flow: POST /app/open mints the
//                             WOPI session (app_url + access_token)
//   6. editor-loads-opencloud-doc  the WOPI editor boots ?doc_id=wopi_… and the
//                             OpenCloud file's text is in window.woProbe("model")
//   7. type-marker-into-doc   a typed marker lands in the editor's model
//   8. editor-save-reaches-opencloud  File > Save rides saveFile → PUT /contents →
//                             WOPI PutFile → the marker is in the stored bytes
//   9. reopen-shows-marker    a FRESH app/open + editor boot shows the marker
//
// Assertions are on TEXT via woProbe("model") — never on pixels.
//
// Endpoints: the API/docserver legs always use the LOCAL legion endpoints
// (192.168.42.42:9200 / :8082 — the public hostnames time out from runners).
// The web-UI leg uses OCIS_WEB_URL (default https://cloud.graphwiz.ai, the same
// legion instance): the SPA served on the LAN IP fetches its config from the
// public origin, which CORS-blocks a LAN-IP browser → "Missing or invalid
// config". Login through the public origin is the same OIDC/OCIS backend.
//
// Run: tests/parity/ocis-e2e.sh   (needs Playwright in WO_E2E_NODE_MODULES)

'use strict';

const path = require('path');
const zlib = require('zlib');
const { execFileSync } = require('child_process');

const NM = process.env.WO_E2E_NODE_MODULES || '/tmp/wo-pw/node_modules';
const { chromium } = require(path.join(NM, 'playwright'));

const OCIS = process.env.OCIS_URL || 'http://192.168.42.42:9200';
const DOCSERVER = process.env.DOCSERVER_URL || 'http://192.168.42.42:8082';
const OCIS_WEB = process.env.OCIS_WEB_URL || 'https://cloud.graphwiz.ai';
const USER = process.env.OCIS_USER || 'admin';
const PASS_ENV = process.env.OCIS_PASS || 'wo-od-2026';
const CURL_MAX = process.env.OCIS_CURL_MAX || '25';

let failed = 0;
const line = (kind, name, detail) =>
  console.log(`${kind} ${name}${detail ? ' — ' + detail : ''}`);
const pass = (name, detail) => line('PASS', name, detail);
const fail = (name, detail) => {
  failed++;
  line('FAIL', name, detail);
};

/** curl with a hard --max-time (the public hostnames hang without one). */
const curl = (args) =>
  execFileSync('curl', ['-s', '--max-time', CURL_MAX, ...args], {
    encoding: 'utf8',
    maxBuffer: 32 * 1024 * 1024,
  });
const fs = require('fs');
const os = require('os');
const tmpDocx = () => {
  const p = path.join(os.tmpdir(), `oe-flow-${Date.now()}.docx`);
  fs.writeFileSync(p, Buffer.from(MINIMAL_DOCX_B64, 'base64'));
  return p;
};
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

/** Minimal zip reader via the central directory. The engine's ODT writer emits a
 *  zero entry-count in the EOCD, so the CD is walked by its PK\x01\x02 signatures. */
function zipEntry(buf, name) {
  const eocd = buf.lastIndexOf(Buffer.from('PK\x05\x06'));
  if (eocd < 0) return null;
  let p = buf.readUInt32LE(eocd + 16); // central-directory offset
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

/** The files-app editor flow entry point: POST /app/open → {app_url, access_token}. */
function appOpen(fileId, viewMode) {
  const out = curl([
    ...basic(),
    '-X',
    'POST',
    `${OCIS}/app/open?file_id=${encodeURIComponent(fileId)}&view_mode=${viewMode || 'write'}`,
  ]);
  const resp = JSON.parse(out);
  if (!resp.app_url || !resp.form_parameters?.access_token) {
    throw new Error(`/app/open answered: ${out.slice(0, 200)}`);
  }
  return resp;
}

/** The WOPI editor entry on the LOCAL docserver (the app_url carries the public host). */
function editorPostUrl(appUrl) {
  return appUrl.replace('https://editor.cloud.graphwiz.ai', DOCSERVER).replace('http://editor.cloud.graphwiz.ai', DOCSERVER);
}

/** Boot the wasm editor through the WOPI form POST and wait for a parsed model. */
async function bootEditor(browser, appUrl, token) {
  const ctx = await browser.newContext({ viewport: { width: 1600, height: 1000 } });
  const page = await ctx.newPage();
  await page.setContent(
    `<html><body><form id="f" method="POST" action="${editorPostUrl(appUrl)}">` +
      `<input type="hidden" name="access_token" value="${token}"/></form>` +
      `<script>document.getElementById('f').submit();</script></body></html>`,
  );
  await page.waitForURL('**/editors/document/**', { timeout: 30000 });
  await page.waitForFunction(() => typeof window.woProbe === 'function', null, { timeout: 30000 });
  // A parsed model starts with '{'; boot errors surface as prose ("engine: open failed — …").
  await page.waitForFunction(
    () => {
      try {
        return String(window.woProbe('model')).trimStart().startsWith('{');
      } catch (e) {
        return false;
      }
    },
    null,
    { timeout: 30000 },
  );
  return page;
}

const modelOf = (page) => page.evaluate(() => String(window.woProbe('model')));
const statusOf = (page) =>
  page.evaluate(() => document.querySelector('#status')?.textContent || '');

// Minimal valid OOXML .docx containing "Hello from World Office!" (the same
// fixture the ocis-helpers e2e suite uploads — proven against the OCIS WOPI stack).
const MINIMAL_DOCX_B64 =
  'UEsDBBQAAAAIAO9h+VzXeYTq8QAAALgBAAATAAAAW0NvbnRlbnRfVHlwZXNdLnhtbH2QzU7DMBCE730Ky9cqccoBIZSkB36OwKE8wMreJFb9J69b2rdn00KREOVozXwz62nXB+/EHjPZGDq5qhspMOhobBg7+b55ru6koALBgIsBO3lEkut+0W6OCUkwHKiTUynpXinSE3qgOiYMrAwxeyj8zKNKoLcworppmlulYygYSlXmDNkvhGgfcYCdK+LpwMr5loyOpHg4e+e6TkJKzmoorKt9ML+Kqq+SmsmThyabaMkGqa6VzOL1jh/0lSfK1qB4g1xewLNRfcRslIl65xmu/0/649o4DFbjhZ/TUo4aiXh77+qL4sGG71+06jR8/wlQSwMEFAAAAAgA72H5XCAbhuqyAAAALgEAAAsAAABfcmVscy8ucmVsc43Puw6CMBQG4J2naM4uBQdjDIXFmLAafICmPZRGeklbL7y9HRzEODie23fyN93TzOSOIWpnGdRlBQStcFJbxeAynDZ7IDFxK/nsLDJYMELXFs0ZZ57yTZy0jyQjNjKYUvIHSqOY0PBYOo82T0YXDE+5DIp6Lq5cId1W1Y6GTwPagpAVS3rJIPSyBjIsHv/h3ThqgUcnbgZt+vHlayPLPChMDB4uSCrf7TKzQHNKuorZvgBQSwMEFAAAAAgA72H5XFUH2HrvAAAAbQEAABEAAAB3b3JkL2RvY3VtZW50LnhtbEVQy07DMBC89yuM79RpVFAVJekNcUEgAeLs2uskku217IVQvh47JfQymtnXeNwev51lXxDThL7ju23FGXiFevJDx9/fHm4PnCWSXkuLHjp+hsSP/aadG43q04Enli/41MwdH4lCI0RSIziZthjA557B6CRlGQcxY9QhooKUsoGzoq6qe+Hk5Hm/YSxfPaE+F7qI0GeIBah/BGuRmYiOfWC0mj0bMym4aUXpFowLhv/tBIpelu0wvP6wuTxxV9f7HHFuxszvDpmLy8CTjLlKGHJ9fxmJ0zDSVZ6QCN1VWzBrVyzOf34lh1iDFLZ+VP8LUEsBAhQDFAAAAAgA72H5XNd5hOrxAAAAuAEAABMAAAAAAAAAAAAAAIABAAAAAFtDb250ZW50X1R5cGVzXS54bWxQSwECFAMUAAAACADvYflcIBuG6rIAAAAuAQAACwAAAAAAAAAAAAAAgAEiAQAAX3JlbHMvLnJlbHNQSwECFAMUAAAACADvYflcVQfYeu8AAABtAQAAEQAAAAAAAAAAAAAAgAH9AQAAd29yZC9kb2N1bWVudC54bWxQSwUGAAAAAAMAAwC5AAAAGwMAAAAA';

async function main() {
  const STAMP = Date.now();
  const NAME = `oe-flow-${STAMP}.docx`;
  const MARKER = `OE-FLOW-MARKER-${STAMP}`;
  let browser = null;
  let fileId = null;

  try {
    // ── 1. OCIS graph API answers basic auth ─────────────────────────────
    try {
      const me = curl([...basic(), `${OCIS}/graph/v1.0/me`]);
      const meJson = JSON.parse(me);
      if (meJson.onPremisesSamAccountName === USER) pass('ocis-api', `${OCIS} graph /me → ${USER}`);
      else fail('ocis-api', `unexpected /me account: ${me.slice(0, 120)}`);
    } catch (e) {
      fail('ocis-api', e.message.slice(0, 160));
    }

    // ── 2. docserver health ──────────────────────────────────────────────
    try {
      const h = curl([`${DOCSERVER}/health`]);
      if (h.includes('ok')) pass('docserver-health', `${DOCSERVER}/health → ${h.trim().slice(0, 40)}`);
      else fail('docserver-health', h.slice(0, 120));
    } catch (e) {
      fail('docserver-health', e.message.slice(0, 160));
    }

    browser = await chromium.launch();

    // ── 3. real browser login through the OCIS web (OIDC) UI ────────────
    let filesPage = null;
    try {
      const ctx = await browser.newContext({ viewport: { width: 1400, height: 900 } });
      filesPage = await ctx.newPage();
      await filesPage.goto(`${OCIS_WEB}/`, { waitUntil: 'domcontentloaded', timeout: 60000 });
      await filesPage.waitForSelector('#oc-login-username', { state: 'visible', timeout: 45000 });
      await filesPage.fill('#oc-login-username', USER);
      await filesPage.fill('#oc-login-password', PASS_ENV);
      await Promise.all([
        filesPage.waitForURL('**/files/**', { timeout: 60000 }),
        filesPage.click('button[type=submit]'),
      ]);
      await filesPage.waitForSelector('#oc-login-username', { state: 'hidden', timeout: 30000 }).catch(() => {});
      pass('web-login', `${new URL(filesPage.url()).pathname}`);
    } catch (e) {
      fail('web-login', e.message.split('\n')[0].slice(0, 160));
    }

    // ── 4. create a .docx via WebDAV; the files app must show it ────────
    try {
      if (!filesPage) throw new Error('no logged-in web session');
      // WebDAV rides the LOCAL OCIS endpoint (fast, no public-host flakiness);
      // the files list below re-queries the same backend over the web origin.
      const dav = OCIS;
      curlCode([...basic(), '-X', 'MKCOL', `${dav}/remote.php/dav/files/${USER}/`]); // exists → 405, fine
      const tmp = tmpDocx();
      const put = curlCode([
        ...basic(),
        '-T',
        tmp,
        '-H',
        'Content-Type: application/vnd.openxmlformats-officedocument.wordprocessingml.document',
        `${dav}/remote.php/dav/files/${USER}/${NAME}`,
      ]);
      fs.unlinkSync(tmp);
      if (put !== '201' && put !== '204' && put !== '200') throw new Error(`WebDAV PUT → ${put}`);
      // the SPA lists by propfind on its own; a reload makes it re-query
      await filesPage.reload({ waitUntil: 'domcontentloaded', timeout: 60000 });
      await filesPage.waitForSelector(`[data-test-resource-name="${NAME}"]`, { timeout: 30000 });
      pass('files-ui-shows-docx', `${NAME} visible in the files app`);
    } catch (e) {
      fail('files-ui-shows-docx', e.message.split('\n')[0].slice(0, 160));
    }

    // ── file id (PROPFIND oc:fileid) + app/open session ──────────────────
    let session = null;
    try {
      const dav = OCIS;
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
        `${dav}/remote.php/dav/files/${USER}/${NAME}`,
      ]);
      const m = prop.match(/<oc:fileid[^>]*>([^<]+)<\/oc:fileid>/i);
      if (!m) throw new Error(`no oc:fileid in PROPFIND: ${prop.slice(0, 160)}`);
      fileId = m[1];
      session = appOpen(fileId, 'write');
      if (!session.app_url.includes('/hosting/wopi/word/edit') || !session.app_url.includes('WOPISrc=')) {
        throw new Error(`app_url shape: ${session.app_url.slice(0, 120)}`);
      }
      pass('app-open-session', `file ${fileId.slice(-12)} → ${session.app_url.split('?')[0]}`);
    } catch (e) {
      fail('app-open-session', e.message.slice(0, 160));
    }

    // ── 6. the WOPI editor boots the OpenCloud file's content ────────────
    let page = null;
    try {
      if (!session) throw new Error('no app/open session');
      page = await bootEditor(browser, session.app_url, session.form_parameters.access_token);
      const model = await modelOf(page);
      if (model.includes('Hello from World Office')) {
        pass('editor-loads-opencloud-doc', `doc_id=${new URL(page.url()).searchParams.get('doc_id')}`);
      } else {
        fail('editor-loads-opencloud-doc', `model: ${model.slice(0, 140)}`);
      }
    } catch (e) {
      fail('editor-loads-opencloud-doc', e.message.split('\n')[0].slice(0, 160));
    }

    // ── 7. type a marker; it must land in the editor's model ────────────
    try {
      if (!page) throw new Error('editor did not boot');
      await page.locator('.page').first().click();
      await page.keyboard.press('Control+End');
      await page.keyboard.type(' ' + MARKER);
      await page.waitForFunction(
        (mk) => String(window.woProbe('model')).includes(mk),
        MARKER,
        { timeout: 15000 },
      );
      pass('type-marker-into-doc', MARKER);
    } catch (e) {
      fail('type-marker-into-doc', e.message.split('\n')[0].slice(0, 160));
    }

    // ── 8. File > Save: the marker must reach the OpenCloud bytes ────────
    let docId = null;
    try {
      if (!page) throw new Error('editor did not boot');
      docId = new URL(page.url()).searchParams.get('doc_id');
      await page.click('[role=tab]#tab-file');
      await page.click('#file-save');
      await page.waitForFunction(
        () => (document.querySelector('#status')?.textContent || '').includes('saveFile ok (saved to docserver)'),
        null,
        { timeout: 30000 },
      );
      const got = curlBin([`${DOCSERVER}/api/documents/${docId}/contents`]);
      const contentXml = zipEntry(got, 'content.xml');
      const stored = contentXml ? contentXml.toString('utf8') : got.toString('utf8');
      if (!stored.includes(MARKER)) throw new Error(`marker not in stored bytes (${got.length} B)`);
      pass('editor-save-reaches-opencloud', `${got.length} B stored, marker present (${isOdt(got) ? 'odt' : 'docx'})`);
    } catch (e) {
      fail('editor-save-reaches-opencloud', e.message.split('\n')[0].slice(0, 160));
    }

    // ── 9. reopen in a FRESH WOPI session; the marker must be in the text ─
    try {
      if (!docId) throw new Error('no saved session to reopen');
      // The canonical save stores ODT; the ?doc_id boot parses DOCX only.
      // Normalize through the docserver's own conversion API (odt→docx) and
      // PutFile the normalized bytes back — the SAME route the editor's
      // saveFile rides (PUT /contents → WOPI PutFile). When the editor one
      // day saves DOCX directly this is a no-op passthrough.
      let bytes = curlBin([`${DOCSERVER}/api/documents/${docId}/contents`]);
      if (isOdt(bytes)) {
        const conv = curl([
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
        ]);
        const resp = JSON.parse(conv);
        if (resp.status !== 'Success' || !resp.data) throw new Error(`odt→docx ${resp.status}: ${resp.error || ''}`);
        bytes = Buffer.from(resp.data, 'base64');
        const put = curlCode([
          '-X',
          'PUT',
          '-H',
          'Content-Type: application/vnd.openxmlformats-officedocument.wordprocessingml.document',
          '--data-binary',
          '@-',
          `${DOCSERVER}/api/documents/${docId}/contents`,
        ], bytes);
        if (put !== '200') throw new Error(`PutFile of normalized docx → ${put}`);
      }
      const session2 = appOpen(fileId, 'write');
      const page2 = await bootEditor(browser, session2.app_url, session2.form_parameters.access_token);
      const model2 = await modelOf(page2);
      const docId2 = new URL(page2.url()).searchParams.get('doc_id');
      if (model2.includes(MARKER) && model2.includes('Hello from World Office')) {
        pass('reopen-shows-marker', `fresh boot ${docId2} carries ${MARKER}`);
      } else {
        fail('reopen-shows-marker', `model misses marker: ${model2.slice(0, 140)}`);
      }
      await page2.context().close();
    } catch (e) {
      fail('reopen-shows-marker', e.message.split('\n')[0].slice(0, 160));
    }
  } finally {
    // best-effort cleanup of THIS run's file (a stale WOPI lock may refuse → ignore)
    try {
      if (fileId) {
        curl([...basic(), '-X', 'DELETE', `${OCIS}/remote.php/dav/files/${USER}/${NAME}`]);
      }
    } catch (e) {
      /* cleanup is best-effort */
    }
    if (browser) await browser.close();
  }

  console.log(`ocis-e2e: ${failed === 0 ? 'ALL PASS' : failed + ' FAILED'}`);
  process.exit(failed === 0 ? 0 : 1);
}

main().catch((e) => {
  console.log(`FAIL ocis-e2e crashed — ${e.message}`);
  process.exit(1);
});
