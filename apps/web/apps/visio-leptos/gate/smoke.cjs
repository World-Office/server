// VISIO-LEPTOS smoke gate: load the sample VSDX through ?doc=, wait for the canvas to
// actually paint (non-blank pixels + a `ready` status), click one REAL command (insert
// shape), assert the status line moved honestly, and require zero page errors.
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
  await page.goto(base + '?doc=sample.vsdx')

  // ── boot: the app must report a real, parsed document ──
  await page.waitForFunction(
    () => document.querySelector('.statusbar')?.textContent?.includes('ready'),
    null, { timeout: 20000 },
  )
  const boot = await page.textContent('.statusbar')
  if (!boot.includes('1 page(s), 4 shape(s)')) fail(`boot status does not tell the truth: "${boot}"`)
  ok('boot: ' + boot.trim())

  // ── the canvas really painted (the palette's colored shapes are on the page) ──
  const ink = await page.evaluate(() => {
    const c = document.querySelector('.page canvas')
    if (!c) return -1
    const ctx = c.getContext('2d')
    const d = ctx.getImageData(0, 0, c.width, c.height).data
    let n = 0
    for (let i = 0; i < d.length; i += 4) if (d[i] !== 255 || d[i + 1] !== 255 || d[i + 2] !== 255) n++
    return n
  })
  if (ink <= 0) fail(`canvas is blank (${ink} non-white pixels)`)
  ok(`canvas painted: ${ink} non-white pixels`)

  // ── click one REAL command: insert a shape; the status must move honestly ──
  // The bar shows the ACTIVE tab's controls only (the shell's CommandBar) — go to Home first.
  await page.click('.bar-tab:has-text("Home")')
  const before = await page.textContent('.statusbar')
  await page.click('#cmd-insert-rectangle')
  await page.waitForFunction(
    (prev) => document.querySelector('.statusbar')?.textContent !== prev,
    before, { timeout: 10000 },
  )
  const after = await page.textContent('.statusbar')
  if (!after.includes('insertRectangle ok')) fail(`insert did not answer honestly: "${after}"`)
  if (!after.includes('#5')) fail(`insert did not report the new shape id (fixture has 4 shapes): "${after}"`)
  ok('command: ' + after.trim())

  // ── the zoom combo (a select control) repaints at the new size ──
  await page.click('.bar-tab:has-text("View")')
  await page.selectOption('#cmd-zoom-level', '150')
  await page.waitForFunction(
    () => document.querySelector('.statusbar')?.textContent?.includes('zoom 150%'),
    null, { timeout: 10000 },
  )
  ok('zoom: ' + (await page.textContent('.statusbar')).trim())

  // ── an honest refusal is a status change, never a fake ok ──
  await page.click('.bar-tab:has-text("Home")')
  await page.click('#cmd-connect')
  const refused = await page.textContent('.statusbar')
  if (!refused.includes('connectShapes —')) fail(`connect over 1 selection must refuse: "${refused}"`)
  ok('refusal: ' + refused.trim())

  if (errors.length) fail('page errors: ' + errors.join(' | '))
  ok('zero page errors')

  await browser.close()
})().catch((e) => fail(e.stack || String(e)))
