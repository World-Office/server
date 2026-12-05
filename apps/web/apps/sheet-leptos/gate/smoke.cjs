// SHEET-LEPTOS smoke gate: load the sample XLSX through ?doc=, wait for the grid to
// actually paint (non-blank pixels + a `ready` status with BOTH sheets), click one REAL
// command (bold on the selected cell), assert the status line moved honestly, verify the
// sheet tab strip and the zoom combo repaint, require an honest refusal from a stub, and
// demand zero page errors.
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
  await page.goto(base + '?doc=sample.xlsx')

  // ── boot: the app must report a real, parsed workbook ──
  await page.waitForFunction(
    () => document.querySelector('.statusbar')?.textContent?.includes('ready'),
    null, { timeout: 20000 },
  )
  const boot = await page.textContent('.statusbar')
  if (!boot.includes('2 sheet(s)')) fail(`boot status does not tell the truth: "${boot}"`)
  ok('boot: ' + boot.trim())

  // ── the grid really painted (header bands + gridlines are ink, not a white page) ──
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

  // ── the sheet tab strip (the SheetTabBar) shows BOTH sheets, Budget active ──
  const tabs = await page.$$eval('.sheettab', (els) => els.map((e) => e.textContent.trim()))
  if (!tabs.includes('Budget') || !tabs.includes('Notes')) fail(`sheet tabs missing: ${tabs.join(',')}`)
  if (!await page.$('.sheettab.sel')) fail('no active sheet tab marked')
  ok('sheet tabs: ' + tabs.join(', '))

  // ── click one REAL command: bold the selected (A1) cell; the status must move honestly ──
  // The bar shows the ACTIVE tab's controls only (the shell's CommandBar) — go to Home first.
  await page.click('.bar-tab:has-text("Home")')
  const before = await page.textContent('.statusbar')
  await page.click('#cmd-bold')
  await page.waitForFunction(
    (prev) => document.querySelector('.statusbar')?.textContent !== prev,
    before, { timeout: 10000 },
  )
  const after = await page.textContent('.statusbar')
  if (!after.includes('bold ok')) fail(`bold did not answer honestly: "${after}"`)
  if (!after.includes('A1')) fail(`bold did not report the target cell: "${after}"`)
  ok('command: ' + after.trim())

  // ── a select control repaints: the zoom combo changes the sheet's pixel size ──
  await page.click('.bar-tab:has-text("View")')
  await page.selectOption('#cmd-zoom', '150')
  await page.waitForFunction(
    () => document.querySelector('.statusbar')?.textContent?.includes('zoom 150%'),
    null, { timeout: 10000 },
  )
  ok('zoom: ' + (await page.textContent('.statusbar')).trim())

  // ── an honest refusal is a status change, never a fake ok ──
  await page.click('.bar-tab:has-text("Data")')
  await page.click('#cmd-filter')
  const refused = await page.textContent('.statusbar')
  if (!refused.includes('filter —')) fail(`filter must refuse honestly: "${refused}"`)
  ok('refusal: ' + refused.trim())

  if (errors.length) fail('page errors: ' + errors.join(' | '))
  ok('zero page errors')

  await browser.close()
})().catch((e) => fail(e.stack || String(e)))
