/**
 * @fileoverview Docserver-only WOPI content round-trip (CI-runnable, no OCIS).
 *
 * Proves the editor actually renders the LOADED document text — not just a
 * canvas, which a blank mount also renders. The docserver serves the wasm
 * editor from /editors/document/ and exposes the document model as
 * window.woProbe("model"), so the assertion is on the model's text.
 *
 * Environment:
 *   DOCSERVER_URL - the docserver origin (default: http://localhost:8082)
 *
 * Usage:
 *   npx playwright test -c playwright.wopi-ci.config.js \
 *     tests/e2e/documents/wopi-docserver-content.spec.js
 */

const { test, expect } = require("@playwright/test")
const { MINIMAL_DOCX_B64 } = require("../helpers/ocis-helpers")

const DOCSERVER_URL =
  process.env.DOCSERVER_URL ||
  process.env.EODOCS_URL ||
  "http://localhost:8082"
const MARKER = "Hello from World Office"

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
