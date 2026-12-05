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

  // ── Data ops are real now: filter installs an autofilter (toggle), and an
  // honest refusal is still a status change, never a fake ok ──
  await page.click('.bar-tab:has-text("Data")')
  await page.click('#cmd-filter')
  const filtered = await page.textContent('.statusbar')
  if (!filtered.includes('autofilter on over')) fail(`filter must install the autofilter: "${filtered}"`)
  ok('filter: ' + filtered.trim())
  await page.click('#cmd-filter')
  const off = await page.textContent('.statusbar')
  if (!off.includes('toggled OFF')) fail(`filter toggle off: "${off}"`)
  ok('filter off: ' + off.trim())
  // ── Data validation is REAL now: the plain click installs a whole-number rule
  // into the wo-sheet model over the used block, and the validator flags the
  // fixture's non-conforming values (prices 1.2/3.5, text items, formulas) ──
  await page.click('#cmd-validation')
  const validated = await page.textContent('.statusbar')
  if (!validated.includes('dataValidation ok —')) fail(`validation must install a real rule: "${validated}"`)
  if (!validated.includes('installed on')) fail(`validation must report the rule range: "${validated}"`)
  if (!/violate it \(/.test(validated)) fail(`validation must flag the fixture's violating values: "${validated}"`)
  ok('validation: ' + validated.trim())

  // ── the function-arguments host: IF() opened, filled, confirmed — stored AND evaluated ──
  const census = () => page.evaluate(() => {
    const c = document.querySelector('.page canvas')
    if (!c) return -1
    const d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data
    let n = 0
    for (let i = 0; i < d.length; i += 4) if (d[i] !== 255 || d[i + 1] !== 255 || d[i + 2] !== 255) n++
    return n
  })
  await page.click('#cmd-func-if')
  await page.waitForSelector('.funcpanel', { timeout: 10000 })
  const fxTitle = await page.textContent('.fx-title')
  if (!fxTitle.includes('IF() arguments')) fail(`the IF() host opened wrong: "${fxTitle}"`)
  const fx = await page.$$('.fx-input')
  if (fx.length !== 3) fail(`the IF() host has ${fx.length} fields, expected 3`)
  await fx[0].fill('B2>10')   // B2 = 12 in the fixture → the TRUE branch
  await fx[1].fill('1')
  await fx[2].fill('0')
  await page.click('#fx-confirm')
  await page.waitForFunction(
    () => document.querySelector('.statusbar')?.textContent?.includes('funcIf ok'),
    null, { timeout: 10000 },
  )
  const inserted = await page.textContent('.statusbar')
  if (!inserted.includes('IF() stored in A1')) fail(`IF() did not store: "${inserted}"`)
  if (!inserted.includes('evaluates it to 1')) fail(`IF() did not evaluate: "${inserted}"`)
  if (await page.$('.funcpanel')) fail('the host did not close after confirm')
  ok('funcIf host: ' + inserted.trim())

  // ── VLOOKUP through the same host: REAL evaluation over the fixture table ──
  await page.click('#cmd-vlookup')
  await page.waitForSelector('.funcpanel', { timeout: 10000 })
  const vx = await page.$$('.fx-input')
  if (vx.length !== 4) fail(`the VLOOKUP() host has ${vx.length} fields, expected 4`)
  await vx[0].fill('Pads')    // A3 = Pads, B3 = 7 in the fixture
  await vx[1].fill('A2:B6')
  await vx[2].fill('2')
  await vx[3].fill('EXACT')
  await page.click('#fx-confirm')
  await page.waitForFunction(
    () => document.querySelector('.statusbar')?.textContent?.includes('funcVLookup ok'),
    null, { timeout: 10000 },
  )
  const looked = await page.textContent('.statusbar')
  if (!looked.includes('evaluates it to 7')) fail(`VLOOKUP() did not find Pads → 7: "${looked}"`)
  ok('funcVLookup host: ' + looked.trim())

  // ── sparkline: inserted into A1 over the used block, and the CELL really paints it ──
  await page.click('.bar-tab:has-text("Edit")')
  const inkBefore = await census()
  await page.click('#cmd-spark-line')
  await page.waitForFunction(
    () => document.querySelector('.statusbar')?.textContent?.includes('sparkline inserted'),
    null, { timeout: 10000 },
  )
  const spark = await page.textContent('.statusbar')
  if (!spark.includes('Line sparkline inserted in A1 over A1:')) fail(`sparkline refused: "${spark}"`)
  let inkAfter = inkBefore
  for (let i = 0; i < 20 && inkAfter <= inkBefore; i++) {
    await page.waitForTimeout(150)
    inkAfter = await census()
  }
  if (inkAfter <= inkBefore) fail(`the sparkline did not paint (ink ${inkBefore} → ${inkAfter})`)
  ok(`sparkline: ${spark.trim()} (ink ${inkBefore} → ${inkAfter})`)

  // ── wrap text: a real render-state toggle, honestly reported ──
  await page.click('#cmd-wrap')
  await page.waitForFunction(
    (prev) => document.querySelector('.statusbar')?.textContent !== prev,
    spark, { timeout: 10000 },
  )
  const wrap = await page.textContent('.statusbar')
  if (!wrap.includes('wrapText ok — wrap ON for A1')) fail(`wrap did not apply: "${wrap}"`)
  ok('wrap: ' + wrap.trim())

  // ── remove-conditional-format refuses honestly when nothing carries the fill ──
  await page.click('.bar-tab:has-text("Home")')
  await page.click('#cmd-cond-remove')
  await page.waitForFunction(
    (prev) => document.querySelector('.statusbar')?.textContent !== prev,
    wrap, { timeout: 10000 },
  )
  const uncond = await page.textContent('.statusbar')
  if (!uncond.includes('removeConditionalFormat — no conditional-format fill to remove'))
    fail(`cond-remove must refuse honestly on a fill-less sheet: "${uncond}"`)
  ok('cond-remove: ' + uncond.trim())

  if (errors.length) fail('page errors: ' + errors.join(' | '))
  ok('zero page errors')

  await browser.close()
})().catch((e) => fail(e.stack || String(e)))
