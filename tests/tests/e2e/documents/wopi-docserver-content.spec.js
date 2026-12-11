/**
 * @fileoverview Docserver-only WOPI content round-trip (CI-runnable, no OCIS).
 *
 * Proves the editor actually renders the LOADED document text — not just a
 * canvas, which a blank mount also renders. The docserver serves the wasm
 * editor from /editors/document/ and exposes the document model as
 * window.woProbe("model"), so the assertion is on the model's text.
 *
 * Also covers the WOPI write-path contract on the docserver's LOCAL
 * (:8082-style) endpoints:
 *   - lock → edit → 409 Conflict → unlock → edit
 *     (/api/documents/{id}/lock|unlock gate PUT .../contents with the
 *     x-wopi-lock holder token; a competitor save is answered 409 with the
 *     current holder in x-wopi-lock — MS-WOPI PutFile conflict semantics)
 *   - PutRelativeFile rename / save-as
 *     (POST /wopi/files/{id}/put_relative_file stores the upload under the
 *     vetted X-WOPI-FileName and mints an access token for the new file;
 *     the renamed document is then readable AND editable locally)
 *
 * Environment:
 *   DOCSERVER_URL - the docserver origin (default: http://localhost:8082)
 *
 * Usage:
 *   npx playwright test -c playwright.wopi-ci.config.js \
 *     tests/e2e/documents/wopi-docserver-content.spec.js
 */

const { test, expect } = require("@playwright/test")
const crypto = require("crypto")
const { MINIMAL_DOCX_B64 } = require("../helpers/ocis-helpers")

const DOCSERVER_URL =
  process.env.DOCSERVER_URL ||
  process.env.EODOCS_URL ||
  "http://localhost:8082"
const MARKER = "Hello from World Office"

// The docserver validates WOPI access_tokens as HS256 JWTs signed with its
// JWT_SECRET (WOPI_TOKEN_MODE=jwt); CI boots it with JWT_SECRET=ci-secret.
const WOPI_JWT_SECRET =
  process.env.WOPI_JWT_SECRET || process.env.JWT_SECRET || "ci-secret"

/** Mint a docserver-grade WOPI access token ({sub, exp}, HS256, base64url). */
function mintWopiToken(secret, subject = "e2e-lock-rename") {
  const b64 = (o) => Buffer.from(JSON.stringify(o)).toString("base64url")
  const header = b64({ alg: "HS256", typ: "JWT" })
  const exp = Math.floor(Date.now() / 1000) + 3600
  const payload = b64({ sub: subject, exp })
  const sig = crypto
    .createHmac("sha256", secret)
    .update(`${header}.${payload}`)
    .digest("base64url")
  return `${header}.${payload}.${sig}`
}

test.describe("Docserver WOPI content round-trip", () => {
  test("editor loads the document text and a save round-trips", async ({
    request,
    page,
  }) => {
    const docx = Buffer.from(MINIMAL_DOCX_B64, "base64")

    // 1. Mint a docserver document (the editor's boot contract).
    const mint = await request.post(`${DOCSERVER_URL}/api/documents/new`)
    expect(mint.ok(), `POST /api/documents/new failed: ${mint.status()}`).toBeTruthy()
    const { doc_id } = await mint.json()
    expect(doc_id).toBeTruthy()

    // 2. Upload the marker docx (the editor's load path: GET contents).
    const put = await request.put(
      `${DOCSERVER_URL}/api/documents/${doc_id}/contents`,
      { data: docx },
    )
    expect(put.ok(), `PUT contents failed: ${put.status()}`).toBeTruthy()

    // 3. Boot the editor on ?doc_id and wait for the wasm model hook.
    await page.goto(`${DOCSERVER_URL}/editors/document/?doc_id=${doc_id}`, {
      waitUntil: "networkidle",
    })
    await page.waitForFunction(
      () => typeof window.woProbe === "function",
      null,
      { timeout: 30000 },
    )

    // 4. Content assert: the model must carry the document's text. A blank
    //    mount only renders a canvas, so this is the assertion that catches
    //    the broken WOPI load seam.
    const model = await page.evaluate(() => window.woProbe("model"))
    expect(
      model,
      `Editor model was: ${String(model).slice(0, 200)}`,
    ).toContain(MARKER)

    // 5. Save round-trip: PUT again and re-fetch, proving load+save both work.
    const save = await request.put(
      `${DOCSERVER_URL}/api/documents/${doc_id}/contents`,
      { data: docx },
    )
    expect(save.ok(), `save failed: ${save.status()}`).toBeTruthy()
    const got = await request.get(`${DOCSERVER_URL}/api/documents/${doc_id}/contents`)
    expect(got.ok(), `contents re-fetch failed: ${got.status()}`).toBeTruthy()
    const gotBody = await got.body()
    expect(gotBody.toString("utf8")).toContain("[Content_Types].xml")
  })
})

test.describe("Docserver WOPI lock + put_relative rename (local endpoints)", () => {
  test("lock → edit → 409 conflict → unlock → edit", async ({ request }) => {
    const docx = Buffer.from(MINIMAL_DOCX_B64, "base64")

    // 1. Mint a document; an unlocked doc saves freely.
    const mint = await request.post(`${DOCSERVER_URL}/api/documents/new`)
    expect(mint.ok(), `POST /api/documents/new failed: ${mint.status()}`).toBeTruthy()
    const { doc_id } = await mint.json()
    expect(doc_id).toBeTruthy()
    const unlocked = await request.put(
      `${DOCSERVER_URL}/api/documents/${doc_id}/contents`,
      { data: docx },
    )
    expect(unlocked.ok(), `unlocked save failed: ${unlocked.status()}`).toBeTruthy()

    // 2. Lock: the docserver mints the holder token and returns it in
    //    x-wopi-lock (MS-WOPI lock semantics on the editor API).
    const lock = await request.post(`${DOCSERVER_URL}/api/documents/${doc_id}/lock`)
    expect(lock.ok(), `LOCK failed: ${lock.status()}`).toBeTruthy()
    const lockToken = lock.headers()["x-wopi-lock"]
    expect(lockToken, "lock response must carry the x-wopi-lock holder token").toBeTruthy()

    // 3. The holder can still save (presented lock matches).
    const held = await request.put(
      `${DOCSERVER_URL}/api/documents/${doc_id}/contents`,
      { data: docx, headers: { "x-wopi-lock": lockToken } },
    )
    expect(held.ok(), `save with the held lock failed: ${held.status()}`).toBeTruthy()

    // 4. A competing save without the holder's lock → 409 Conflict that
    //    exposes the current holder in x-wopi-lock (MS-WOPI PutFile
    //    conflict semantics) — and a wrong lock is refused just the same.
    const conflict = await request.put(
      `${DOCSERVER_URL}/api/documents/${doc_id}/contents`,
      { data: docx },
    )
    expect(conflict.status(), "stale-lock save must be refused").toBe(409)
    expect(conflict.headers()["x-wopi-lock"]).toBe(lockToken)
    expect((await conflict.json()).error).toContain("lock mismatch")
    const wrongLock = await request.put(
      `${DOCSERVER_URL}/api/documents/${doc_id}/contents`,
      { data: docx, headers: { "x-wopi-lock": "editor-not-the-holder" } },
    )
    expect(wrongLock.status(), "wrong-lock save must be refused").toBe(409)

    // 5. Unlock releases the file …
    const unlock = await request.post(`${DOCSERVER_URL}/api/documents/${doc_id}/unlock`)
    expect(unlock.ok(), `UNLOCK failed: ${unlock.status()}`).toBeTruthy()

    // 6. … and editing works again without a lock; the bytes round-trip.
    const after = await request.put(
      `${DOCSERVER_URL}/api/documents/${doc_id}/contents`,
      { data: docx },
    )
    expect(after.ok(), `post-unlock save failed: ${after.status()}`).toBeTruthy()
    const got = await request.get(`${DOCSERVER_URL}/api/documents/${doc_id}/contents`)
    expect(got.ok(), `contents re-fetch failed: ${got.status()}`).toBeTruthy()
    expect((await got.body()).toString("utf8")).toContain("[Content_Types].xml")
  })

  test("put_relative_file renames the upload (save-as) and the new file is editable", async ({
    request,
  }) => {
    const docx = Buffer.from(MINIMAL_DOCX_B64, "base64")
    const token = mintWopiToken(WOPI_JWT_SECRET)
    const NAME = "renamed-e2e-marker.docx"

    // 1. PutRelativeFile stores the upload under the vetted X-WOPI-FileName
    //    (MS-WOPI rename / save-as; the route validates the JWT access token).
    const rel = await request.post(
      `${DOCSERVER_URL}/wopi/files/source.docx/put_relative_file?access_token=${encodeURIComponent(token)}`,
      { data: docx, headers: { "x-wopi-file-name": NAME } },
    )
    expect(rel.ok(), `put_relative_file failed: ${rel.status()}`).toBeTruthy()

    // 2. The payload reports the FINAL name plus a usable WOPI session for
    //    the new file (Name/BaseFileName/Size/AccessToken/Host*Url).
    const payload = await rel.json()
    expect(payload.Name).toBe(NAME)
    expect(payload.BaseFileName).toBe(NAME)
    expect(payload.Size).toBe(docx.length)
    expect(
      payload.AccessToken,
      "rename must mint an access token for the new file",
    ).toBeTruthy()
    expect(String(payload.HostEditUrl)).toContain("/wopi/files/")

    // 3. The renamed bytes landed in the local store under the vetted id
    //    (parsed from the returned Url — collisions get a -2, -3, … suffix).
    const newId = decodeURIComponent(new URL(payload.Url).pathname.split("/").pop())
    expect(newId).toContain(".docx")
    const got = await request.get(`${DOCSERVER_URL}/api/documents/${newId}/contents`)
    expect(got.ok(), `renamed file GET failed: ${got.status()}`).toBeTruthy()
    expect((await got.body()).toString("utf8")).toContain("[Content_Types].xml")

    // 4. The renamed (unlocked) file is directly editable through the local API.
    const save = await request.put(`${DOCSERVER_URL}/api/documents/${newId}/contents`, {
      data: docx,
    })
    expect(save.ok(), `save to the renamed file failed: ${save.status()}`).toBeTruthy()
  })
})
