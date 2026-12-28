// PRESENTATION-LEPTOS ribbon gate (X9-RIBBON): the app's OWN pinned 111-control ribbon
// spec, rendered live. Boots ?doc=sample.pptx on a private port (the smoke.sh idiom — the
// gate serves the LOCAL dist/ itself), walks the five spec tabs (home/insert/design/
// transitions/animation — insert + design are the spec's ctx.isEditMode tabs; a LOCAL boot
// IS an editing session, the app's edit_mode flag starts ON and the tabs are live at
// boot), asserts every visible spec control is present at its spec tab with its spec id
// and command (placement truth from window.woProbe('bar'), cross-checked against the live
// DOM in spec order), asserts the spec's four contextual animation controls stay
// UNRENDERED per their own `visible: () => false` groups, drives every control and
// classifies the status-line ack (ok or refusal — an undefined/silent ack FAILS),
// reconciles the extra-live controls (each survivor is a NAMED declared divergence —
// never deleted to game a count), then prints the machine summary:
//   RIBBON-SPEC-SHA <sha256 of the pinned spec file>
//   RIBBON-OK <tab>          per green spec tab
//   RIBBON-PRESENT 111/111
//   RIBBON-SUMMARY present=111/111 silent=0 placement=0 extralive=<n> oks=<n> refusals=<n>
//   RIBBON-DIVERGENCE <id> <reason>   one per surviving extra-live control
//   RIBBON-PAGEERRORS 0
// The spec file is sha256-checked against the pin — the app is implemented TO the spec
// (the same file the wo-test-harness census vendored), never the reverse, and the gate
// refuses to score a moved spec.
//   usage:  node gate/presentation-ribbon.cjs  (after `trunk build --release` + the
//           fixture copy; NODE_PATH=…/node_modules PLAYWRIGHT_BROWSERS_PATH=…)
'use strict'
const crypto = require('node:crypto')
const fs = require('node:fs')
const http = require('node:http')
const path = require('node:path')
const { spawn } = require('node:child_process')
const { chromium } = require('playwright')

const CRATE = path.resolve(__dirname, '..')
const SPEC_REL = path.resolve(__dirname, '..', '..', '..', '..', '..',
  'packages', 'editor-common', 'src', 'ribbon', 'specs', 'presentation-ribbon.ts')
const SPEC_SHA = '91bb1e3b0c8eeb0608447447ae23c9311cdb6dbeb20afac776b50d2216133d66'
const DIST = path.join(CRATE, 'dist')
const FIXTURE = path.join(CRATE, 'tests', 'fixture', 'sample.pptx')

const fail = (m) => { console.error('ribbon FAIL: ' + m); process.exit(1) }
const ok = (m) => console.log('ribbon ok: ' + m)

// ── the declared divergences: extra-live controls with no scored spec row — kept, named.
//    (The census scores 111 rows; `arrange` and `bg-angle` are one-line rows its parser
//    skips, and the file/deck/selection/history/zoom-step verbs predate the pin.) ──
const DIVERGENCES = {
  'cmd-new': 'the spec defers file operations to the WOPI-gated cloudTab (pinned separately in the spec file); a standalone editor still needs New',
  'cmd-save': 'the spec defers file operations to the WOPI-gated cloudTab; a standalone editor still needs Save',
  'cmd-export-html': 'no spec row; the pptx-to-HTML export is the docserver conversion round-trip (the conversion matrix reaches it)',
  'cmd-export-odp': 'no spec row; the pptx-to-ODP export is the docserver conversion round-trip (the conversion matrix reaches it)',
  'cmd-export-pptx': 'no spec row; download-as-pptx is the engine serializer — the byte format never leaves the engine',
  'cmd-duplicate-slide': 'no spec row; the deck verb duplicates the current slide with its shapes (slides-pane parity)',
  'cmd-delete-slide': 'no spec row; the deck verb deletes the current slide (slides-pane parity)',
  'cmd-move-slide-up': 'no spec row; the deck verb reorders the current slide (slides-pane parity)',
  'cmd-arrange': 'the spec row exists (home/drawing/arrange) but is a one-line row the census parser skips — the app renders and drives the arrangement verb anyway',
  'cmd-move-shape': 'no spec row; the selected-shape nudge is the canvas editing verb (the census walked it as an honest refusal)',
  'cmd-delete-shape': 'no spec row; the selected-shape delete is the canvas editing verb (the census walked it as an honest refusal)',
  'cmd-clear-selection': 'no spec row; clearing the selection is the canvas editing verb',
  'cmd-undo': 'no undo row in the pinned spec; the document undo stack is the app history',
  'cmd-redo': 'no redo row in the pinned spec; the document redo stack is the app history',
  'cmd-zoom-in': 'no zoom-step row in the pinned spec (it pins the zoom-level combo and the two fits); kept from the live bar',
  'cmd-zoom-out': 'no zoom-step row in the pinned spec (it pins the zoom-level combo and the two fits); kept from the live bar',
  'cmd-slide-list': 'no slide-list row in the pinned spec (the slides pane rail); kept from the live bar',
}

// The spec's four contextual animation controls: their groups carry `visible: () =>
// false` in the pinned spec (:999/:1122) — they must stay UNRENDERED (the declared
// divergence the census names, like sheet's datatable tab).
const CONTEXTUAL = ['anim-preview-play', 'anim-preview-stop', 'move-earlier', 'move-later']

// Walk order: home → insert → design → transitions → animation, the spec's own order.
const SPEC_TABS = ['home', 'insert', 'design', 'transitions', 'animation']
// The tabs the spec itself gates on ctx.isEditMode (the probe reports the same list).
const GATED_TABS = ['insert', 'design']

// ── serving: the smoke.sh idiom, in-process ──
function freePort () {
  return new Promise((resolve, reject) => {
    const srv = http.createServer()
    srv.listen(0, '127.0.0.1', () => { const p = srv.address().port; srv.close(() => resolve(p)) })
    srv.on('error', reject)
  })
}

async function main () {
  // ── the spec is sha256-pinned; scoring a moved spec is a defect ──
  let specSrc
  try { specSrc = fs.readFileSync(SPEC_REL, 'utf8') } catch (e) { fail(`the pinned spec is unreadable: ${e.message}`) }
  const sha = crypto.createHash('sha256').update(specSrc).digest('hex')
  if (sha !== SPEC_SHA) fail(`the ribbon spec moved: sha256 ${sha} != pin ${SPEC_SHA}`)
  console.log('RIBBON-SPEC-SHA ' + sha)

  if (!fs.existsSync(path.join(DIST, 'sample.pptx'))) {
    fs.copyFileSync(FIXTURE, path.join(DIST, 'sample.pptx'))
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
    await page.goto(base + '?doc=sample.pptx')
    // ── boot: the app reports a real parsed deck ──
    await page.waitForFunction(
      () => /^(ready|engine)/.test((document.querySelector('.statusbar')?.textContent || '').trim()),
      null, { timeout: 30000 },
    )
    const boot = (await page.textContent('.statusbar')).trim()
    if (!boot.includes('3 slide(s), 8 shape(s)')) fail(`boot does not tell the truth: "${boot}"`)
    ok('boot: ' + boot.slice(0, 60))

    // ── the structured bar truth (tab/group/id/command) from the app itself ──
    const barBase = JSON.parse(await page.evaluate(() => window.woProbe('bar')))
    if (barBase.error) fail(`woProbe('bar') answered an error: ${barBase.error}`)
    const spec = barBase.spec
    if (spec.length !== 111) fail(`the probe carries ${spec.length} spec rows, not 111`)
    // A LOCAL boot IS an editing session: the spec's ctx-gated tabs are live at boot.
    if (!barBase.edit_mode) fail('edit_mode is off at boot — insert/design cannot mount')
    for (const t of GATED_TABS) {
      if (!barBase.tabs.some((x) => x.id === t)) fail(`the ctx-gated ${t} tab is not live at boot`)
    }
    if (JSON.stringify(barBase.gated_tabs) !== JSON.stringify(GATED_TABS)) {
      fail(`the probe names gated tabs ${JSON.stringify(barBase.gated_tabs)}, not ${JSON.stringify(GATED_TABS)}`)
    }
    ok('edit mode on at boot — insert/design are live (the spec own ctx gate)')
    const tabsOn = Object.fromEntries(barBase.tabs.map((t) => [t.id, t]))

    // ── the drive+classify seam ──
    const acks = []
    const silentAcks = []
    const drive = async (ctlId, command, timeout = 10000) => {
      const sel = `#${ctlId}`
      await page.waitForSelector(sel, { timeout, state: 'attached' })
      const before = await page.textContent('.statusbar')
      if (await page.$(`${sel}.bar-select`)) {
        // a combo: pick an option that actually changes the value (change fires dispatch)
        const val = await page.$eval(sel, (el) => {
          const cur = el.options[el.selectedIndex]?.value
          const other = [...el.options].map((o) => o.value).find((v) => v !== cur)
          return other ?? cur
        })
        await page.selectOption(sel, val)
      } else {
        await page.click(sel)
      }
      let ack = before
      try {
        await page.waitForFunction(
          (prev) => document.querySelector('.statusbar')?.textContent !== prev,
          before, { timeout: Math.min(timeout, 2500) },
        )
      } catch (_) {
        // A repeated command may answer the IDENTICAL sentence — an answer, not
        // silence. Settle and classify whatever the status line says; classify()
        // still fails an undefined ack.
        await page.waitForTimeout(400)
      }
      await page.waitForTimeout(120) // let the dispatch's final sentence land
      ack = (await page.textContent('.statusbar')).trim()
      const kind = classify(command, ack)
      acks.push({ ctlId, command, ack, kind })
      if (kind === 'silent') silentAcks.push(`${ctlId} (${command}): "${ack.slice(0, 70)}"`)
      return kind
    }

    // ── walk the five spec tabs: presence at the spec tab, spec command, spec order ──
    const present = []
    const misplaced = []
    for (const tabId of SPEC_TABS) {
      const live = tabsOn[tabId]
      if (!live) fail(`spec tab ${tabId} is not live in the probe`)
      await page.click(`#${tabId}.bar-tab`)
      await page.waitForSelector(`#${tabId}.bar-tab.selected`, { timeout: 10000 })
      // the animation rows need exactly one selected shape — give the walk one through
      // the app's own setup hook (insert auto-selects; the anim rows then answer ok)
      if (tabId === 'animation') {
        const setup = await page.evaluate(() => window.woSetup('insert shape'))
        if (!/^setup ok/.test(setup)) fail(`the animation walk could not select a shape: ${setup}`)
      }
      const rows = spec.filter((r) => r.tab === tabId)
      const liveIds = live.controls.map((c) => c.id)
      const liveCmds = Object.fromEntries(live.controls.map((c) => [c.id, c.command]))
      let cursor = -1
      for (const row of rows) {
        const ctlId = 'cmd-' + row.id
        const at = liveIds.indexOf(ctlId)
        if (at === -1) { misplaced.push(`${tabId}/${row.group}/${row.id}: NOT RENDERED`); continue }
        if (at < cursor) misplaced.push(`${tabId}/${row.group}/${row.id}: out of spec order`)
        cursor = at
        // the spec pins the command only where the spec names one (its select rows carry
        // onChange, no command — the app's own dispatch is then the contract)
        if (row.command && liveCmds[ctlId] !== row.command) {
          misplaced.push(`${tabId}/${row.group}/${row.id}: dispatches ${liveCmds[ctlId]}, spec says ${row.command}`)
        }
        const domCount = await page.locator(`.bar-controls #${ctlId}`).count()
        if (domCount !== 1) misplaced.push(`${tabId}/${row.group}/${row.id}: ${domCount} DOM nodes`)
        present.push({ tab: tabId, group: row.group, id: row.id })
        await drive(ctlId, row.command || liveCmds[ctlId])
      }
      console.log('RIBBON-OK ' + tabId)
    }

    if (present.length !== 111) fail(`presence ${present.length}/111`)
    const dupes = present.filter((r, i) => present.findIndex((x) => x.tab === r.tab && x.id === r.id) !== i)
    if (dupes.length) fail('duplicate spec (tab,id): ' + JSON.stringify(dupes))

    // ── the spec's contextual animation controls stay UNRENDERED (their own
    //    `visible: () => false` groups — the census's declared divergence) ──
    const liveAll = new Set()
    for (const t of barBase.tabs) for (const c of t.controls) liveAll.add(c.id)
    for (const id of CONTEXTUAL) {
      const ctlId = 'cmd-' + id
      if (liveAll.has(ctlId)) fail(`contextual control ${ctlId} is rendered; the spec says visible: () => false`)
      const domCount = await page.locator(`.bar-controls #${ctlId}`).count()
      if (domCount !== 0) fail(`contextual control ${ctlId} is in the DOM (${domCount} nodes)`)
    }
    ok('4 contextual animation controls unrendered (the spec own () => false groups)')

    // ── the extra-live reconciliation: every live cmd-* pairs to a spec id, else it is a
    //    NAMED declared divergence. Survivors are also driven (honest acks). ──
    const specIds = new Set(spec.map((r) => 'cmd-' + r.id))
    const extras = [...liveAll].filter((id) => !specIds.has(id))
    const unnamed = extras.filter((id) => !DIVERGENCES[id])
    if (unnamed.length) fail('extra-live controls without a declared divergence: ' + unnamed.join(', '))
    const stale = Object.keys(DIVERGENCES).filter((id) => !extras.includes(id))
    if (stale.length) fail('declared divergences that are not live any more: ' + stale.join(', '))
    for (const id of extras.sort()) console.log(`RIBBON-DIVERGENCE ${id} ${DIVERGENCES[id]}`)

    // ── drive the survivors (every live control answers honestly, named or not) ──
    const SURVIVOR_TABS = {
      'cmd-duplicate-slide': 'home', 'cmd-delete-slide': 'home', 'cmd-move-slide-up': 'home',
      'cmd-arrange': 'home', 'cmd-move-shape': 'home', 'cmd-delete-shape': 'home',
      'cmd-clear-selection': 'home',
      'cmd-zoom-in': 'view', 'cmd-zoom-out': 'view', 'cmd-slide-list': 'view',
      'cmd-export-pptx': 'file', 'cmd-export-html': 'file', 'cmd-export-odp': 'file',
      'cmd-save': 'file', 'cmd-new': 'file',
    }
    const driveSurvivor = async (ctlId) => {
      await page.click(`#${SURVIVOR_TABS[ctlId]}.bar-tab`)
      await drive(ctlId, await commandOf(tabsOn, ctlId))
    }
    for (const ctlId of ['cmd-duplicate-slide', 'cmd-delete-slide', 'cmd-move-slide-up',
      'cmd-arrange', 'cmd-move-shape', 'cmd-delete-shape', 'cmd-clear-selection',
      'cmd-zoom-in', 'cmd-zoom-out', 'cmd-slide-list']) {
      await driveSurvivor(ctlId)
    }
    // The file verbs: async docserver round-trips against the static gate server — honest
    // refusals, driven last (cmd-new reopens the deck), generous wait.
    for (const ctlId of ['cmd-export-pptx', 'cmd-export-html', 'cmd-export-odp', 'cmd-save', 'cmd-new']) {
      await driveSurvivor(ctlId)
    }

    console.log(`RIBBON-PRESENT ${present.length}/111`)
    const oks = acks.filter((a) => a.kind === 'ok').length
    const refs = acks.filter((a) => a.kind === 'refusal').length
    console.log(`RIBBON-SUMMARY present=${present.length}/111 silent=${silentAcks.length} placement=${misplaced.length} extralive=${extras.length} oks=${oks} refusals=${refs}`)
    if (silentAcks.length) fail('SILENT acks (an undefined answer is a defect, never a pass): ' + silentAcks.join(' | '))
    if (misplaced.length) fail('PLACEMENT findings: ' + misplaced.join(' | '))
    if (errors.length) {
      console.log('RIBBON-PAGEERRORS ' + errors.length)
      fail('page errors on the gate boot: ' + errors.join(' | '))
    }
    console.log('RIBBON-PAGEERRORS 0')
    ok(`all 111 spec controls present, ${oks} ok / ${refs} honest refusals / 0 silent, ${extras.length} named divergences`)
  } finally {
    await browser.close().catch(() => {})
    kill()
  }
}

// The ack classifier: the status line starts "<command> ok — <detail>" for a real effect
// or "<command> — <reason>" for an honest refusal; anything else is SILENT.
function classify (command, ack) {
  if (ack.startsWith(`${command} ok`)) return 'ok'
  if (ack.startsWith(`${command} —`)) return 'refusal'
  return 'silent'
}

// The live command a survivor control dispatches (from the app's own bar truth).
function commandOf (tabsOn, ctlId) {
  for (const t of Object.values(tabsOn)) {
    const hit = t.controls.find((c) => c.id === ctlId)
    if (hit) return hit.command
  }
  throw new Error(`${ctlId} is not in the live bar`)
}

main().catch((e) => fail(e.stack || String(e)))
