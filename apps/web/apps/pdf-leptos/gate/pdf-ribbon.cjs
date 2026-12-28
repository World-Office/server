// PDF-LEPTOS ribbon gate (X7-RIBBON): the app's OWN pinned 57-control ribbon spec,
// rendered live. Boots ?doc=sample.pdf on a private port (the smoke.sh idiom — the gate
// serves the LOCAL dist/ itself), enters edit mode through the app's own
// toggle-edit-mode switch (pdf-ribbon.ts gates insert/redact/forms on ctx.isEditMode),
// walks the six spec tabs, asserts every (tab, group, id) of the spec is present at its
// spec tab with its spec command (placement truth from window.woProbe('bar'), checked
// against the live DOM in spec order), drives every control and classifies the
// status-line ack (ok or refusal — an undefined/silent ack FAILS), reconciles the
// extra-live controls (each survivor is a NAMED declared divergence — never deleted to
// game a count), then prints the machine summary:
//   RIBBON-SPEC-SHA <sha256 of the pinned spec file>
//   RIBBON-OK <tab>          per green tab
//   RIBBON-PRESENT 57/57
//   RIBBON-SUMMARY present=57/57 silent=0 placement=0 extralive=<n> oks=<n> refusals=<n>
//   RIBBON-DIVERGENCE <id> <reason>   one per surviving extra-live control
//   RIBBON-PAGEERRORS 0
// The spec file is sha256-checked against the pin — the app is implemented TO the spec,
// never the reverse, and the gate refuses to score a moved spec.
//   usage:  node gate/pdf-ribbon.cjs  (after `trunk build --release` + the fixture copy;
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
  'packages', 'editor-common', 'src', 'ribbon', 'specs', 'pdf-ribbon.ts')
const SPEC_SHA = 'f698aaad7eec50e77c85cd8b764de2c822cd055a51bb4ce2bfcb51cc8a4e2ff3'
const DIST = path.join(CRATE, 'dist')
const FIXTURE = path.join(CRATE, 'tests', 'fixture', 'sample.pdf')

const fail = (m) => { console.error('ribbon FAIL: ' + m); process.exit(1) }
const ok = (m) => console.log('ribbon ok: ' + m)

// ── the declared divergences: extra-live controls with no spec row — kept, named ──
const DIVERGENCES = {
  'cmd-new': 'the spec defers file operations to the WOPI-gated cloud tab (the artifact declared divergence); a standalone editor still needs New',
  'cmd-save': 'the spec defers file operations to the WOPI-gated cloud tab; a standalone editor still needs Save',
  'cmd-export-pdf': 'the spec defers file operations to the WOPI-gated cloud tab; the annotated-PDF export is the docserver round-trip',
  'cmd-export-png': 'the spec defers file operations to the WOPI-gated cloud tab; the PNG export is the docserver round-trip',
  'cmd-undo': 'no undo row in the pinned spec; the annotation undo stack is the app history (React AnnotationEditor parity)',
  'cmd-redo': 'no redo row in the pinned spec; the annotation redo stack is the app history (React AnnotationEditor parity)',
  'cmd-toggle-freetext': 'the boxed FreeText tool has no spec row (the spec Text Comment covers the note plane); kept as the app boxed-text tool',
  'cmd-zoom-in': 'no zoom-step row in the pinned spec (it pins the zoom combo and the two fits); kept from the live bar',
  'cmd-zoom-out': 'no zoom-step row in the pinned spec (it pins the zoom combo and the two fits); kept from the live bar',
  'cmd-toggle-thumbnails': 'no thumbnails row in the pinned spec (Left Panel covers the rail); kept from the live bar',
  'cmd-delete-annotation': 'no delete row in the pinned spec; the selected-annotation delete is the annotation plane verb',
  'cmd-clear-annotations': 'no clear row in the pinned spec; document-wide clear is the annotation plane verb',
}

// Walk order: home LAST — driving its edit-mode switch flips the spec's own gate (the
// gated tabs unmount), which must not disturb the walks before it.
const TABS = ['comment', 'insert', 'redact', 'forms', 'view', 'home']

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

  if (!fs.existsSync(path.join(DIST, 'sample.pdf'))) {
    fs.copyFileSync(FIXTURE, path.join(DIST, 'sample.pdf'))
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
    await page.goto(base + '?doc=sample.pdf')
    // ── boot: the app reports a real parsed document (#status ^(ready|engine)) ──
    await page.waitForFunction(
      () => /^(ready|engine)/.test((document.querySelector('.statusbar')?.textContent || '').trim()),
      null, { timeout: 30000 },
    )
    const boot = (await page.textContent('.statusbar')).trim()
    if (!boot.includes('2 page(s)')) fail(`boot does not tell the truth: "${boot}"`)
    ok('boot: ' + boot.slice(0, 60))

    // ── the structured bar truth (tab/group/id/command) from the app itself ──
    const barBase = JSON.parse(await page.evaluate(() => window.woProbe('bar')))
    if (barBase.error) fail(`woProbe('bar') answered an error: ${barBase.error}`)
    const spec = barBase.spec
    if (spec.length !== 57) fail(`the probe carries ${spec.length} spec rows, not 57`)

    // ── enter edit mode through the app's OWN switch (the spec gates insert/redact/forms
    //    on ctx.isEditMode) ──
    await page.click('#home.bar-tab')
    await page.click('#cmd-toggle-edit-mode')
    await page.waitForFunction(
      () => /edit mode on/.test(document.querySelector('.statusbar')?.textContent || ''),
      null, { timeout: 10000 },
    )
    const barOn = JSON.parse(await page.evaluate(() => window.woProbe('bar')))
    if (!barOn.edit_mode) fail('the edit-mode switch did not flip the app state')
    for (const t of ['insert', 'redact', 'forms']) {
      if (!barOn.tabs.some((x) => x.id === t)) fail(`edit mode on but the ${t} tab is not live`)
    }
    ok('edit mode on — insert/redact/forms are live (the spec own switch)')
    const tabsOn = Object.fromEntries(barOn.tabs.map((t) => [t.id, t]))

    // ── the drive+classify seam ──
    const acks = []
    const drive = async (ctlId, specCommand, timeout = 10000) => {
      const sel = `#${ctlId}`
      // The edit-mode switch remounts the whole bar (the spec's gate) — wait out the
      // swap before touching the control.
      await page.waitForSelector(sel, { timeout, state: 'attached' })
      // A control inside hidden chrome (the toolbar can be display:none from an earlier
      // drive) still dispatches through a DOM click — the same handler, honestly.
      const hidden = await page.$eval(sel, (el) => el.offsetParent === null)
      const before = await page.textContent('.statusbar')
      if (hidden) {
        await page.$eval(sel, (el) => el.click())
      } else if (await page.$(`${sel}.bar-select`)) {
        await page.selectOption(sel, '150')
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
        // A repeated command (addFormField drives eleven controls with ONE dispatch) may
        // answer the IDENTICAL sentence — an answer, not silence. Settle and classify
        // whatever the status line says; classify() still fails an undefined ack.
        await page.waitForTimeout(400)
      }
      ack = (await page.textContent('.statusbar')).trim()
      const kind = classify(specCommand, ack)
      acks.push({ ctlId, specCommand, ack, kind })
      if (kind === 'silent') silentAcks.push(`${ctlId} (${specCommand}): "${ack.slice(0, 70)}"`)
      return kind
    }
    const silentAcks = []

    // ── walk the six spec tabs: presence at the spec tab, spec command, spec order ──
    const present = []
    const misplaced = []
    for (const tabId of TABS) {
      const live = tabsOn[tabId]
      if (!live) fail(`tab ${tabId} is not live after edit mode`)
      await page.click(`#${tabId}.bar-tab`)
      await page.waitForSelector(`#${tabId}.bar-tab.selected`, { timeout: 10000 })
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
        if (liveCmds[ctlId] !== row.command) {
          misplaced.push(`${tabId}/${row.group}/${row.id}: dispatches ${liveCmds[ctlId]}, spec says ${row.command}`)
        }
        const domCount = await page.locator(`.bar-controls #${ctlId}`).count()
        if (domCount !== 1) misplaced.push(`${tabId}/${row.group}/${row.id}: ${domCount} DOM nodes`)
        present.push({ tab: tabId, group: row.group, id: row.id })
        await drive(ctlId, row.command)
        // Chrome-hiding drives are walked back at once (the toolbar must be visible for
        // the tab clicks that follow; the status bar for the reads).
        if (ctlId === 'cmd-show-toolbar' || ctlId === 'cmd-show-statusbar') {
          const a = acks[acks.length - 1]
          if (a.kind === 'ok') await page.$eval(`#${ctlId}`, (el) => el.click()).catch(() => {})
        }
        // Driving the spec's edit-mode switch flips the gate: the bar remounts (base tabs
        // when it went off) and the active tab resets — re-activate this walk's tab.
        if (row.id === 'toggle-edit-mode') {
          await page.click(`#${tabId}.bar-tab`)
          await page.waitForSelector('.bar-controls #cmd-select-tool', { timeout: 10000, state: 'attached' })
        }
      }
      console.log('RIBBON-OK ' + tabId)
    }

    if (present.length !== 57) fail(`presence ${present.length}/57`)
    const dupes = present.filter((r, i) => present.findIndex((x) => x.id === r.id) !== i)
    if (dupes.length) fail('duplicate spec ids: ' + JSON.stringify(dupes))

    // ── the extra-live reconciliation: every live cmd-* pairs to a spec id, else it is a
    //    NAMED declared divergence. Survivors are also driven (honest acks) — except the
    //    four async docserver round-trips, driven last with a generous wait. ──
    const liveAll = new Set()
    for (const t of barOn.tabs) for (const c of t.controls) liveAll.add(c.id)
    const specIds = new Set(spec.map((r) => 'cmd-' + r.id))
    const extras = [...liveAll].filter((id) => !specIds.has(id))
    const unnamed = extras.filter((id) => !DIVERGENCES[id])
    if (unnamed.length) fail('extra-live controls without a declared divergence: ' + unnamed.join(', '))
    for (const id of extras.sort()) console.log(`RIBBON-DIVERGENCE ${id} ${DIVERGENCES[id]}`)
    const SURVIVOR_TABS = {
      'cmd-toggle-freetext': 'comment',
      'cmd-zoom-in': 'view', 'cmd-zoom-out': 'view', 'cmd-toggle-thumbnails': 'view',
      'cmd-undo': 'edit', 'cmd-redo': 'edit',
      'cmd-delete-annotation': 'edit', 'cmd-clear-annotations': 'edit',
      'cmd-export-pdf': 'file', 'cmd-export-png': 'file', 'cmd-save': 'file', 'cmd-new': 'file',
    }
    const driveSurvivor = async (ctlId) => {
      await page.click(`#${SURVIVOR_TABS[ctlId]}.bar-tab`)
      await drive(ctlId, await commandOf(tabsOn, ctlId))
    }
    for (const ctlId of ['cmd-toggle-freetext', 'cmd-zoom-in', 'cmd-zoom-out', 'cmd-toggle-thumbnails',
      'cmd-undo', 'cmd-redo', 'cmd-delete-annotation', 'cmd-clear-annotations']) {
      await driveSurvivor(ctlId)
    }
    // The file verbs: async docserver round-trips against the static gate server — honest
    // refusals, driven last (newDocument mutates the view), generous wait.
    for (const ctlId of ['cmd-export-pdf', 'cmd-export-png', 'cmd-save', 'cmd-new']) {
      await driveSurvivor(ctlId)
    }

    console.log(`RIBBON-PRESENT ${present.length}/57`)
    const oks = acks.filter((a) => a.kind === 'ok').length
    const refs = acks.filter((a) => a.kind === 'refusal').length
    console.log(`RIBBON-SUMMARY present=${present.length}/57 silent=${silentAcks.length} placement=${misplaced.length} extralive=${extras.length} oks=${oks} refusals=${refs}`)
    if (silentAcks.length) fail('SILENT acks (an undefined answer is a defect, never a pass): ' + silentAcks.join(' | '))
    if (misplaced.length) fail('PLACEMENT findings: ' + misplaced.join(' | '))
    if (errors.length) {
      console.log('RIBBON-PAGEERRORS ' + errors.length)
      fail('page errors on the gate boot: ' + errors.join(' | '))
    }
    console.log('RIBBON-PAGEERRORS 0')
    ok(`all 57 spec controls present, ${oks} ok / ${refs} honest refusals / 0 silent, ${extras.length} named divergences`)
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
