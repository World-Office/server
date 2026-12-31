// VISIO-LEPTOS ribbon gate (X10-RIBBON): the app's OWN pinned 12-control ribbon spec,
// rendered live. Boots ?doc=sample.vsdx on a private port (the smoke.sh idiom — the gate
// serves the LOCAL dist/ itself), walks the spec's ONE censused tab (view — the header's
// "Currently minimal — View tab only" contract; the WOPI-gated cloud tab stays out by the
// artifact's declared divergence: a local dist boot is not a WOPI session) and its SEVEN
// groups, asserts every spec control present at its spec tab/group with the spec id
// verbatim (cmd-<spec-id>, the X7 idiom — placement truth from window.woProbe('bar'),
// cross-checked against the live DOM in spec order), drives every button, checkbox and
// select and classifies the status-line ack (ok or refusal — an undefined/silent ack
// FAILS), reconciles the extra-live controls (each survivor is a NAMED declared divergence
// — never deleted to game a count), then prints the machine summary:
//   VISIO-RIBBON-SPEC-SHA <sha256 of the pinned spec file>
//   VISIO-RIBBON-OK <group>   per green group (the spec's seven view-tab groups)
//   VISIO-RIBBON-PRESENT 12/12
//   VISIO-RIBBON-SUMMARY present=12/12 silent=0 placement=0 extralive=<n> oks=<n> refusals=<n>
//   VISIO-RIBBON-DIVERGENCE <id> <reason>   one per surviving extra-live control
//   VISIO-RIBBON-PAGEERRORS 0
// The spec file is sha256-checked against the pin — the app is implemented TO the spec,
// never the reverse, and the gate refuses to score a moved spec.
//   usage:  node gate/visio-ribbon.cjs  (after `trunk build --release` + the fixture copy;
//           NODE_PATH=…/node_modules PLAYWRIGHT_BROWSERS_PATH=…)
'use strict'
const crypto = require('node:crypto')
const fs = require('node:fs')
const http = require('node:http')
const path = require('node:path')
const { spawn } = require('node:child_process')
const { chromium } = require('playwright')

const CRATE = path.resolve(__dirname, '..')
const SPEC_REL = path.resolve(__dirname, '..', '..', '..', '..', '..',
  'packages', 'editor-common', 'src', 'ribbon', 'specs', 'visio-ribbon.ts')
const SPEC_SHA = 'ff1e6fe0620dec44b94750ed484c4da12c32f0cde6e6d467e6c35df6be966f35'
const DIST = path.join(CRATE, 'dist')
const FIXTURE = path.join(CRATE, 'tests', 'fixture', 'sample.vsdx')

const fail = (m) => { console.error('visio-ribbon FAIL: ' + m); process.exit(1) }
const ok = (m) => console.log('visio-ribbon ok: ' + m)

// ── the declared divergences: extra-live controls with no spec row — kept, named ──
// The spec is deliberately view-only BY DESIGN (its own header says so); the app's real,
// effect-proved verbs (the census's 23 extraLive) stay. The pdf precedent (X7) landed
// 57/57 presence with 12 extraLive findings standing — removing proved controls to green
// a census is metric-gaming.
const DIVERGENCES = {
  'cmd-new': 'no file row in the pinned view-only spec (it defers file operations to the WOPI-gated cloud tab); a standalone editor still needs New',
  'cmd-save': 'no file row in the pinned view-only spec (cloud tab defers it); the save is PROVED through the live docserver round-trip',
  'cmd-export-png': 'no file row in the pinned view-only spec; the PNG round-trip is PROVED through the live docserver (CZ-5: the matrix has a real vsdx→png conversion pair)',
  'cmd-insert-rectangle': 'no shape-family row in the pinned view-only spec; the Home insert family is the app effect-proved palette',
  'cmd-insert-process': 'no shape-family row in the pinned view-only spec; the Home insert family is the app effect-proved palette',
  'cmd-insert-decision': 'no shape-family row in the pinned view-only spec; the Home insert family is the app effect-proved palette',
  'cmd-insert-ellipse': 'no shape-family row in the pinned view-only spec; the Home insert family is the app effect-proved palette',
  'cmd-duplicate': 'no duplicate row in the pinned view-only spec; the Home selection verbs are effect-proved',
  'cmd-move': 'no move row in the pinned view-only spec; the Home selection verbs are effect-proved',
  'cmd-delete': 'no delete row in the pinned view-only spec; the Home selection verbs are effect-proved',
  'cmd-connect': 'no connect row in the pinned view-only spec; the connector verb is effect-proved (needs exactly 2 selected)',
  'cmd-select-all': 'no select-all row in the pinned view-only spec; the Home selection verbs are effect-proved',
  'cmd-clear-selection': 'no clear-selection row in the pinned view-only spec; the Home selection verbs are effect-proved',
  'cmd-undo': 'no undo row in the pinned view-only spec; the document undo stack is the app history',
  'cmd-redo': 'no redo row in the pinned view-only spec; the document redo stack is the app history',
  'cmd-zoom-in': 'no zoom-step row in the pinned spec (it pins the zoom combo and the two fits); kept from the live bar',
  'cmd-zoom-out': 'no zoom-step row in the pinned spec (it pins the zoom combo and the two fits); kept from the live bar',
  'cmd-cut': 'no clipboard row in the pinned view-only spec; the Edit clipboard family is effect-proved',
  'cmd-copy': 'no clipboard row in the pinned view-only spec; the Edit clipboard family is effect-proved',
  'cmd-paste': 'no clipboard row in the pinned view-only spec; the Edit clipboard family is effect-proved',
  'cmd-find': 'no find row in the pinned view-only spec; the Edit text family is effect-proved',
  'cmd-replace': 'no replace row in the pinned view-only spec; the Edit text family is effect-proved',
  'cmd-format': 'no format row in the pinned view-only spec; the Edit text family is effect-proved',
}

// The walk order inside the view tab = the spec's own control order (the parser keeps it).
const TAB = 'view'

// ── serving: the smoke.sh idiom, in-process ──
function freePort () {
  return new Promise((resolve, reject) => {
    const srv = http.createServer()
    srv.listen(0, '127.0.0.1', () => { const p = srv.address().port; srv.close(() => resolve(p)) })
    srv.on('error', reject)
  })
}

// ── the spec parser: the pinned TS is stable, so a structural walk is safe. ONE censused
//    tab (view) with inline groups; the cloudTab import stays out of the census contract. ──
function parseSpec (src) {
  const rows = []
  const groupRe = /id: "([a-z0-9-]+)",\n          label: "[^"]*",\n          controls: \[([\s\S]*?)\n          \],/g
  let g
  while ((g = groupRe.exec(src)) !== null) {
    const group = g[1]
    for (const chunk of g[2].split(/\n            \{/).slice(1)) {
      const id = (chunk.match(/id: "([^"]+)"/) || [])[1]
      const type = (chunk.match(/type: "([^"]+)"/) || [])[1]
      const command = (chunk.match(/command: "([^"]+)"/) || [])[1] || null
      if (id) rows.push({ tab: TAB, group, id, type, command })
    }
  }
  return rows
}

async function main () {
  // ── the spec is sha256-pinned; scoring a moved spec is a defect ──
  let specSrc
  try { specSrc = fs.readFileSync(SPEC_REL, 'utf8') } catch (e) { fail(`the pinned spec is unreadable: ${e.message}`) }
  const sha = crypto.createHash('sha256').update(specSrc).digest('hex')
  if (sha !== SPEC_SHA) fail(`the ribbon spec moved: sha256 ${sha} != pin ${SPEC_SHA}`)
  console.log('VISIO-RIBBON-SPEC-SHA ' + sha)

  const spec = parseSpec(specSrc)
  if (spec.length !== 12) fail(`the spec parses to ${spec.length} controls, not 12`)
  const groups = [...new Set(spec.map((r) => r.group))]
  if (groups.length !== 7) fail(`the spec parses to ${groups.length} groups, not 7`)
  ok(`spec parsed: ${groups.length} groups / ${spec.length} controls (cloud tab excluded — WOPI-gated)`)
  const EXPECT_IDS = ['zoom-level', 'fit-page', 'fit-width', 'toggle-editor-mode', 'export-svg',
    'snap-to-grid', 'interface-theme', 'toggle-minimap', 'toggle-word-wrap',
    'show-toolbar', 'show-statusbar', 'show-left-panel']
  if (JSON.stringify(spec.map((r) => r.id)) !== JSON.stringify(EXPECT_IDS)) {
    fail('the spec ids drifted: ' + spec.map((r) => r.id).join(','))
  }

  if (!fs.existsSync(path.join(DIST, 'sample.vsdx'))) {
    fs.copyFileSync(FIXTURE, path.join(DIST, 'sample.vsdx'))
  }
  const port = await freePort()
  const srv = spawn('/usr/bin/python3', ['-m', 'http.server', String(port), '--bind', '127.0.0.1',
    '--directory', DIST], { stdio: 'ignore' })
  const kill = () => { try { srv.kill('SIGKILL') } catch (_) { /* gone */ } }
  process.on('exit', kill)
  await new Promise((r) => setTimeout(r, 700))
  const base = `http://127.0.0.1:${port}/`

  const browser = await chromium.launch()
  const page = await browser.newPage()
  const errors = []
  page.on('pageerror', (e) => errors.push(e.message))

  try {
    await page.goto(base + '?doc=sample.vsdx')
    // ── boot: the app reports a real parsed document ──
    await page.waitForFunction(
      () => (document.querySelector('.statusbar')?.textContent || '').includes('ready'),
      null, { timeout: 30000 },
    )
    const boot = (await page.textContent('.statusbar')).trim()
    if (!boot.includes('1 page(s), 4 shape(s)')) fail(`boot does not tell the truth: "${boot}"`)
    ok('boot: ' + boot.slice(0, 60))

    // ── the structured bar truth (tab/group/id/command + chrome) from the app itself ──
    const bar = JSON.parse(await page.evaluate(() => window.woProbe('bar')))
    if (bar.error) fail(`woProbe('bar') answered an error: ${bar.error}`)
    if (!bar.spec || bar.spec.length !== 12) fail(`the probe carries ${bar.spec?.length ?? 0} spec rows, not 12`)
    // The app implements TO the pinned spec: its transcription must equal the file.
    for (let i = 0; i < spec.length; i++) {
      const a = spec[i]; const b = bar.spec[i]
      if (a.tab !== b.tab || a.group !== b.group || a.id !== b.id) {
        fail(`spec row ${i} drifted between file and probe: ${JSON.stringify(a)} vs ${JSON.stringify(b)}`)
      }
    }
    ok("the app's BAR_SPEC transcription matches the pinned file, row for row")

    const tabsOn = Object.fromEntries(bar.tabs.map((t) => [t.id, t]))
    const liveView = tabsOn[TAB]
    if (!liveView) fail(`the ${TAB} tab is not live`)
    // The chrome flags the View > Show checkboxes drive start ON.
    if (!bar.chrome.toolbar || !bar.chrome.statusbar) fail('the chrome flags do not start on')

    // ── the drive+classify seam ──
    const acks = []
    const silentAcks = []
    const drive = async (ctlId, command, timeout = 10000) => {
      const sel = `#${ctlId}`
      await page.waitForSelector(sel, { timeout, state: 'attached' })
      // A control inside hidden chrome still dispatches through a DOM click — the same
      // handler, honestly.
      const hidden = await page.$eval(sel, (el) => el.offsetParent === null)
      const before = await page.textContent('.statusbar')
      if (hidden) {
        await page.$eval(sel, (el) => el.click())
      } else if (await page.$(`${sel}.bar-select`)) {
        await page.selectOption(sel, '150')
      } else {
        await page.click(sel)
      }
      try {
        await page.waitForFunction(
          (prev) => document.querySelector('.statusbar')?.textContent !== prev,
          before, { timeout: Math.min(timeout, 2500) },
        )
      } catch (_) {
        // The async docserver round-trips against the static server can take longer than
        // 2.5s to answer; settle and classify whatever the status line says.
        await page.waitForTimeout(400)
      }
      const ack = (await page.textContent('.statusbar')).trim()
      const kind = classify(command, ack)
      acks.push({ ctlId, command, ack, kind })
      if (kind === 'silent') silentAcks.push(`${ctlId} (${command}): "${ack.slice(0, 70)}"`)
      return kind
    }

    // ── walk the spec's seven view-tab groups: presence at the spec tab, spec id verbatim,
    //    spec command, spec order ──
    const present = []
    const misplaced = []
    const liveIds = liveView.controls.map((c) => c.id)
    const liveCmds = Object.fromEntries(liveView.controls.map((c) => [c.id, c.command]))
    let cursor = -1
    let lastGroup = null
    for (const row of spec) {
      if (row.group !== lastGroup) {
        if (lastGroup !== null) console.log('VISIO-RIBBON-OK ' + lastGroup)
        lastGroup = row.group
      }
      const ctlId = 'cmd-' + row.id
      const at = liveIds.indexOf(ctlId)
      if (at === -1) { misplaced.push(`${row.tab}/${row.group}/${row.id}: NOT RENDERED`); continue }
      if (at < cursor) misplaced.push(`${row.tab}/${row.group}/${row.id}: out of spec order`)
      cursor = at
      // Command truth: the spec-declared command when the row declares one; otherwise the
      // app-named dispatch the probe carries (the pairing the census reads).
      const wantCmd = row.command || liveCmds[ctlId]
      if (liveCmds[ctlId] !== wantCmd) {
        misplaced.push(`${row.tab}/${row.group}/${row.id}: dispatches ${liveCmds[ctlId]}, spec says ${wantCmd}`)
      }
      await page.click(`#${TAB}.bar-tab`)
      await page.waitForSelector(`#${TAB}.bar-tab.selected`, { timeout: 10000 })
      const domCount = await page.locator(`.bar-controls #${ctlId}`).count()
      if (domCount !== 1) misplaced.push(`${row.tab}/${row.group}/${row.id}: ${domCount} DOM nodes`)
      present.push({ tab: row.tab, group: row.group, id: row.id })
      const kind = await drive(ctlId, wantCmd)
      // Chrome-hiding drives are walked back at once (the toolbar must be visible for the
      // later drives; the status bar for the reads — both stay mounted under the classes).
      if ((ctlId === 'cmd-show-toolbar' || ctlId === 'cmd-show-statusbar') && kind === 'ok') {
        await page.$eval(`#${ctlId}`, (el) => el.click()).catch(() => {})
      }
    }
    if (lastGroup !== null) console.log('VISIO-RIBBON-OK ' + lastGroup)

    if (present.length !== 12) fail(`presence ${present.length}/12`)
    const dupes = present.filter((r, i) => present.findIndex((x) => x.id === r.id) !== i)
    if (dupes.length) fail('duplicate spec ids: ' + JSON.stringify(dupes))

    // ── the extra-live reconciliation: every live cmd-* pairs to a spec id, else it is a
    //    NAMED declared divergence. Survivors are also driven (honest acks) — except the
    //    async docserver round-trips, driven last with a generous wait. ──
    const liveAll = new Set()
    for (const t of bar.tabs) for (const c of t.controls) liveAll.add(c.id)
    const specIds = new Set(spec.map((r) => 'cmd-' + r.id))
    const extras = [...liveAll].filter((id) => !specIds.has(id))
    const unnamed = extras.filter((id) => !DIVERGENCES[id])
    if (unnamed.length) fail('extra-live controls without a declared divergence: ' + unnamed.join(', '))
    for (const id of extras.sort()) console.log(`VISIO-RIBBON-DIVERGENCE ${id} ${DIVERGENCES[id]}`)
    const SURVIVOR_TABS = {
      'cmd-new': 'file', 'cmd-save': 'file', 'cmd-export-png': 'file',
      'cmd-insert-rectangle': 'home', 'cmd-insert-process': 'home', 'cmd-insert-decision': 'home',
      'cmd-insert-ellipse': 'home', 'cmd-duplicate': 'home', 'cmd-move': 'home',
      'cmd-delete': 'home', 'cmd-connect': 'home', 'cmd-select-all': 'home',
      'cmd-clear-selection': 'home', 'cmd-undo': 'home', 'cmd-redo': 'home',
      'cmd-zoom-in': 'view', 'cmd-zoom-out': 'view',
      'cmd-cut': 'edit', 'cmd-copy': 'edit', 'cmd-paste': 'edit', 'cmd-find': 'edit',
      'cmd-replace': 'edit', 'cmd-format': 'edit',
    }
    const driveSurvivor = async (ctlId) => {
      await page.click(`#${SURVIVOR_TABS[ctlId]}.bar-tab`)
      await page.waitForSelector(`#${SURVIVOR_TABS[ctlId]}.bar-tab.selected`, { timeout: 10000 })
      await drive(ctlId, liveAll.has(ctlId) ? commandOf(bar.tabs, ctlId) : null, 15000)
    }
    // Fluid verbs first, the async file round-trips LAST (newDocument mutates the view).
    for (const ctlId of Object.keys(SURVIVOR_TABS).filter((k) => !['cmd-new', 'cmd-save', 'cmd-export-png'].includes(k))) {
      await driveSurvivor(ctlId)
    }
    for (const ctlId of ['cmd-export-png', 'cmd-save', 'cmd-new']) await driveSurvivor(ctlId)

    console.log(`VISIO-RIBBON-PRESENT ${present.length}/12`)
    const oks = acks.filter((a) => a.kind === 'ok').length
    const refs = acks.filter((a) => a.kind === 'refusal').length
    console.log(`VISIO-RIBBON-SUMMARY present=${present.length}/12 silent=${silentAcks.length} placement=${misplaced.length} extralive=${extras.length} oks=${oks} refusals=${refs}`)
    if (silentAcks.length) fail('SILENT acks (an undefined answer is a defect, never a pass): ' + silentAcks.join(' | '))
    if (misplaced.length) fail('PLACEMENT findings: ' + misplaced.join(' | '))
    if (errors.length) {
      console.log('VISIO-RIBBON-PAGEERRORS ' + errors.length)
      fail('page errors on the gate boot: ' + errors.join(' | '))
    }
    console.log('VISIO-RIBBON-PAGEERRORS 0')
    ok(`all 12 spec controls present at their spec tab/group, ${oks} ok / ${refs} honest refusals / 0 silent, ${extras.length} named divergences`)
  } finally {
    await browser.close().catch(() => {})
    kill()
  }
}

// The ack classifier: the status line starts "<command> ok — <detail>" for a real effect
// or "<command> — <reason>" for an honest refusal; anything else is SILENT.
function classify (command, ack) {
  if (command && ack.startsWith(`${command} ok`)) return 'ok'
  if (command && ack.startsWith(`${command} —`)) return 'refusal'
  return 'silent'
}

// The live command a control dispatches (from the app's own bar truth).
function commandOf (tabs, ctlId) {
  for (const t of tabs) {
    const hit = t.controls.find((c) => c.id === ctlId)
    if (hit) return hit.command
  }
  throw new Error(`${ctlId} is not in the live bar`)
}

main().catch((e) => fail(e.stack || String(e)))
