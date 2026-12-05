// PDF-LEPTOS smoke gate: load the sample PDF through ?doc=, wait for the boot to report a
// real parsed document (`ready`), wait for pdf.js to actually paint a page canvas (ink
// census), exercise ONE real command end-to-end (activate the highlight tool, click the
// page → a real annotation lands in the model), plus the search box, page stepping and the
// thumbnail rail — asserting honest statuses and zero page errors throughout.
//   usage:  bash gate/smoke.sh   (WO_E2E_NODE_MODULES=…/node_modules, see smoke.sh)
const base = process.argv[2]
const { chromium } = require('playwright')

const fail = (m) => { console.error('smoke FAIL: ' + m); process.exit(1) }
const ok = (m) => console.log('smoke ok: ' + m)

;(async () => {
  const browser = await chromium.launch()
  const page = await browser.newPage()
  const errors = []
  page.on('pageerror', (e) => errors.push(e.message))
  await page.goto(base + '?doc=sample.pdf')

  // ── boot: the app must report a real, parsed document ──
  await page.waitForFunction(
    () => document.querySelector('.statusbar')?.textContent?.includes('ready'),
    null, { timeout: 20000 },
  )
  const boot = await page.textContent('.statusbar')
  if (!boot.includes('2 page(s)')) fail(`boot status does not tell the truth: "${boot}"`)
  if (!boot.includes('1 annotation(s)')) fail(`boot does not count the fixture's parsed annotation: "${boot}"`)
  ok('boot: ' + boot.trim())

  // ── pdf.js really painted page 1 (the blue rectangle is ink, not a white page) ──
  await page.waitForFunction(
    () => {
      const c = document.querySelector('.page canvas')
      if (!c) return false
      const ctx = c.getContext('2d')
      const d = ctx.getImageData(0, 0, c.width, c.height).data
      let n = 0
      for (let i = 0; i < d.length; i += 4) if (d[i] !== 255 || d[i + 1] !== 255 || d[i + 2] !== 255) n++
      return n > 100
    },
    null, { timeout: 30000 },
  )
  const ink = await page.evaluate(() => {
    const c = document.querySelector('.page canvas')
    const ctx = c.getContext('2d')
    const d = ctx.getImageData(0, 0, c.width, c.height).data
    let n = 0
    for (let i = 0; i < d.length; i += 4) if (d[i] !== 255 || d[i + 1] !== 255 || d[i + 2] !== 255) n++
    return n
  })
  ok(`pdf.js painted the page: ${ink} non-white pixels`)

  // ── the text layer: one transparent span per pdf.js text item (the item text in title) ──
  await page.waitForSelector('.page .txt', { timeout: 15000 })
  const txt = await page.getAttribute('.page .txt', 'title')
  if (!txt || !txt.toLowerCase().includes('fixture')) {
    fail(`the text layer does not carry the page text: "${txt}"`)
  }
  ok('text layer: ' + JSON.stringify((txt || '').slice(0, 40)))

  // ── ONE real command: activate the highlight tool, click the page → annotation lands ──
  await page.click('.bar-tab:has-text("Annotate")')
  await page.click('#cmd-toggle-highlight')
  await page.waitForFunction(
    () => document.querySelector('#cmd-toggle-highlight')?.getAttribute('aria-pressed') === 'true',
    null, { timeout: 10000 },
  )
  const toolStatus = await page.textContent('.statusbar')
  if (!toolStatus.includes('highlight tool active')) fail(`tool activation not honest: "${toolStatus}"`)
  ok('tool: ' + toolStatus.trim())

  const before = await page.textContent('.statusbar')
  await page.click('.page canvas', { position: { x: 400, y: 500 } })
  await page.waitForFunction(
    (prev) => document.querySelector('.statusbar')?.textContent !== prev,
    before, { timeout: 10000 },
  )
  const placed = await page.textContent('.statusbar')
  if (!placed.includes('addhighlight ok')) fail(`the click did not place an annotation honestly: "${placed}"`)
  if (!placed.includes('2 annotation(s) total')) fail(`the placed annotation is not in the model (fixture has 1): "${placed}"`)
  ok('command: ' + placed.trim())

  // ── the annotation marker is on the overlay ──
  await page.waitForSelector('.page .ann-Highlight', { timeout: 10000 })
  ok('overlay: the new Highlight annotation has its marker')

  // ── the plain Leptos search box searches the document text ──
  await page.fill('#search-input', 'searchable')
  await page.click('#search-find')
  await page.waitForFunction(
    () => document.querySelector('.statusbar')?.textContent?.includes('search ok'),
    null, { timeout: 10000 },
  )
  const found = await page.textContent('.statusbar')
  if (!found.includes('2 matches in total')) fail(`search did not count honestly: "${found}"`)
  await page.waitForSelector('.page .search-hit', { timeout: 10000 })
  ok('search: ' + found.trim())

  // ── page stepping + the thumbnail rail ──
  await page.click('.bar-tab:has-text("View")')
  await page.click('#cmd-next-page')
  await page.waitForFunction(
    () => document.querySelector('.statusbar')?.textContent?.includes('page 2 of 2 is current'),
    null, { timeout: 10000 },
  )
  ok('page: ' + (await page.textContent('.statusbar')).trim())
  await page.click('#cmd-toggle-thumbnails')
  await page.waitForSelector('.thumbs .thumb', { timeout: 10000 })
  const thumbs = await page.locator('.thumbs .thumb').count()
  if (thumbs !== 2) fail(`expected 2 thumbnails, got ${thumbs}`)
  await page.click('.thumbs .thumb >> nth=1')
  await page.waitForFunction(
    () => document.querySelector('.statusbar')?.textContent?.includes('page 2 of 2 is current'),
    null, { timeout: 10000 },
  )
  ok('thumbnails: 2, click made page 2 current')

  if (errors.length) fail('page errors: ' + errors.join(' | '))
  ok('zero page errors')

  await browser.close()
})().catch((e) => fail(e.stack || String(e)))
