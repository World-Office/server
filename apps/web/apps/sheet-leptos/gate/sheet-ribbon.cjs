// SHEET-LEPTOS ribbon gate (X8-RIBBON): the app's OWN pinned 78-control ribbon spec,
// rendered live. Boots ?doc=sample.xlsx on a private port (the smoke.sh idiom — the gate
// serves the LOCAL dist/ itself), walks the five censused spec tabs (home / insert /
// layout / formula present; datatable asserted ABSENT per its own spec gate
// `visible: () => false`), asserts every censused (tab, group, id) is present at its spec
// tab with its spec command (placement truth from window.woProbe('bar'), checked against
// the live DOM in spec order), drives every control and classifies the status-line ack
// (ok or refusal — an undefined/silent ack FAILS), reconciles the extra-live controls
// (each survivor is a NAMED declared divergence — never deleted to game a count), then
// prints the machine summary:
//   RIBBON-SPEC-SHA <sha256 of the pinned spec file>
//   RIBBON-OK <tab>          per green tab (datatable's OK is the honest absence)
//   RIBBON-PRESENT 67/67     the census floor: home 28 + insert 18 + layout 11 + formula 10
//   RIBBON-SUMMARY present=67/67 silent=0 placement=0 extralive=<n> oks=<n> refusals=<n>
//   RIBBON-DIVERGENCE <id> <reason>   one per surviving extra-live control
//   RIBBON-PAGEERRORS 0
// The spec file is sha256-checked against the pin — the app is implemented TO the spec,
// never the reverse, and the gate refuses to score a moved spec.
//   usage:  node gate/sheet-ribbon.cjs  (after `trunk build --release` + the fixture copy;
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
  'packages', 'editor-common', 'src', 'ribbon', 'specs', 'spreadsheet-ribbon.ts')
const SPEC_SHA = '526c2823e26d51831dd74a504fe421a4f7b27e93b1df7468693a61c301f99d2c'
const DIST = path.join(CRATE, 'dist')
const FIXTURE = path.join(CRATE, 'tests', 'fixture', 'sample.xlsx')

const fail = (m) => { console.error('ribbon FAIL: ' + m); process.exit(1) }
const ok = (m) => console.log('ribbon ok: ' + m)

// ── the censused spec contract (wo-test-harness census/ledger/sheet-ribbon-leptos.json,
//    artifact CM-SHEET-PRES): the 67 VISIBLE spec controls the census scores. command
//    null = the spec row carries its dispatch in onChange (the census pairs it by id).
//    The six spec one-line rows the census parser skips (sort, filter, func-min,
//    func-max, func-if, group) are in the app's BAR_SPEC too — asserted + driven as
//    SIBLINGS below, never counted in the 67 and never reported as extra-live. ──
const CENSUS = [
  // home (28)
  ['home', 'clipboard', 'cut', 'cut'],
  ['home', 'clipboard', 'copy', 'copy'],
  ['home', 'clipboard', 'paste', 'paste'],
  ['home', 'clipboard', 'format-painter', 'formatPainter'],
  ['home', 'font', 'bold', 'bold'],
  ['home', 'font', 'italic', 'italic'],
  ['home', 'font', 'underline', 'underline'],
  ['home', 'font', 'strikethrough', 'strikethrough'],
  ['home', 'font', 'increase-font-size', 'increaseFontSize'],
  ['home', 'font', 'decrease-font-size', 'decreaseFontSize'],
  ['home', 'font', 'text-color', null],
  ['home', 'font', 'fill-color', null],
  ['home', 'alignment', 'align-left', 'alignLeft'],
  ['home', 'alignment', 'align-center', 'alignCenter'],
  ['home', 'alignment', 'align-right', 'alignRight'],
  ['home', 'alignment', 'merge-cells', 'mergeCells'],
  ['home', 'alignment', 'wrap-text', 'wrapText'],
  ['home', 'number', 'currency-format', 'currencyFormat'],
  ['home', 'number', 'percent-format', 'percentFormat'],
  ['home', 'number', 'decimal-format', 'decimalFormat'],
  ['home', 'styles', 'cell-styles', 'cellStyles'],
  ['home', 'styles', 'conditional-formatting', 'conditionalFormatting'],
  ['home', 'cells', 'insert-cells', 'insertCells'],
  ['home', 'cells', 'delete-cells', 'deleteCells'],
  ['home', 'cells', 'format-cells', 'formatCells'],
  ['home', 'editing', 'find', 'find'],
  ['home', 'editing', 'replace', 'replace'],
  ['home', 'editing', 'sum', 'sum'],
  // insert (18; the spec gates the tab on ctx.isEditMode)
  ['insert', 'tables', 'pivot-table', 'pivotTable'],
  ['insert', 'tables', 'insert-table', 'insertTable'],
  ['insert', 'charts', 'column-chart', 'insertColumnChart'],
  ['insert', 'charts', 'line-chart', 'insertLineChart'],
  ['insert', 'charts', 'pie-chart', 'insertPieChart'],
  ['insert', 'charts', 'bar-chart', 'insertBarChart'],
  ['insert', 'charts', 'area-chart', 'insertAreaChart'],
  ['insert', 'charts', 'scatter-chart', 'insertScatterChart'],
  ['insert', 'images', 'insert-picture', 'insertPicture'],
  ['insert', 'images', 'online-pictures', 'onlinePictures'],
  ['insert', 'shapes', 'insert-shape', 'insertShape'],
  ['insert', 'links', 'insert-link', 'insertLink'],
  ['insert', 'text', 'insert-header', 'insertHeader'],
  ['insert', 'text', 'insert-footer', 'insertFooter'],
  ['insert', 'sparklines', 'line-sparkline', 'insertLineSparkline'],
  ['insert', 'sparklines', 'column-sparkline', 'insertColumnSparkline'],
  ['insert', 'sparklines', 'win-loss-sparkline', 'insertWinLossSparkline'],
  ['insert', 'icons', 'insert-icons', 'insertIcons'],
  // layout (11; the spec gates the tab on ctx.isEditMode)
  ['layout', 'page-setup', 'margins', null],
  ['layout', 'page-setup', 'orientation', null],
  ['layout', 'page-setup', 'size', null],
  ['layout', 'sheet-options', 'gridlines', null],
  ['layout', 'sheet-options', 'headings', null],
  ['layout', 'arrange', 'bring-forward', 'bringForward'],
  ['layout', 'arrange', 'send-backward', 'sendBackward'],
  ['layout', 'arrange', 'bring-to-front', 'bringToFront'],
  ['layout', 'arrange', 'send-to-back', 'sendToBack'],
  ['layout', 'arrange', 'align', 'alignObjects'],
  ['layout', 'arrange', 'ungroup', 'ungroupObjects'],
  // formula (10)
  ['formula', 'function-library', 'func-sum', 'funcSum'],
  ['formula', 'function-library', 'func-average', 'funcAverage'],
  ['formula', 'function-library', 'func-count', 'funcCount'],
  ['formula', 'function-library', 'func-vlookup', 'funcVLookup'],
  ['formula', 'defined-names', 'name-manager', 'nameManager'],
  ['formula', 'defined-names', 'create-from-selection', 'createFromSelection'],
  ['formula', 'formula-auditing', 'trace-precedents', 'tracePrecedents'],
  ['formula', 'formula-auditing', 'trace-dependents', 'traceDependents'],
  ['formula', 'calculation', 'calculate-automatic', 'calcAutomatic'],
  ['formula', 'calculation', 'calculate-manual', 'calcManual'],
]
if (CENSUS.length !== 67) fail(`the embedded census carries ${CENSUS.length} rows, not 67`)

// The six spec one-line rows the census parser skips — REAL spec rows (spreadsheet-ribbon.ts
// lines "…command: "sort" }"-style), rendered and driven, reported separately.
const SIBLINGS = [
  ['home', 'editing', 'sort', 'sort'],
  ['home', 'editing', 'filter', 'filter'],
  ['formula', 'function-library', 'func-min', 'funcMin'],
  ['formula', 'function-library', 'func-max', 'funcMax'],
  ['formula', 'function-library', 'func-if', 'funcIf'],
  ['layout', 'arrange', 'group', 'groupObjects'],
]

// ── the declared divergences: extra-live controls with no spec row — kept, named ──
const DIVERGENCES = {
  'cmd-new': 'the spec defers file operations to the WOPI-gated cloud tab (declared divergence, excluded from the census contract); a standalone editor still needs New',
  'cmd-save': 'the spec defers file operations to the WOPI-gated cloud tab; a standalone editor still needs Save',
  'cmd-export-ods': 'the spec defers file operations to the WOPI-gated cloud tab; the ODS export is the local wo-sheet writer',
  'cmd-export-pdf': 'the spec defers file operations to the WOPI-gated cloud tab; the PDF export is the docserver round-trip',
  'cmd-font-family': 'the spec font group names no font picker; the font-family engine command is real (xlsx round-trip) and stays',
  'cmd-unmerge': 'the spec alignment group has merge-cells only; undoing a merge is a real need and the unmergeCells op is real',
  'cmd-cond-remove': 'the spec styles group has the conditional apply only; removing the conditional fill is the honest counterpart',
  'cmd-sort-asc': 'the spec editing group pins sort only; the asc/desc refinements are real engine verbs',
  'cmd-sort-desc': 'the spec editing group pins sort only; the asc/desc refinements are real engine verbs',
  'cmd-insert-row': 'the spec cells group is cell-level (insert-cells); whole-row insert is the app row/col plane',
  'cmd-insert-col': 'the spec cells group is cell-level (insert-cells); whole-column insert is the app row/col plane',
  'cmd-delete-row': 'the spec cells group is cell-level (delete-cells); whole-row delete is the app row/col plane',
  'cmd-delete-col': 'the spec cells group is cell-level (delete-cells); whole-column delete is the app row/col plane',
  'cmd-validation': 'no data-validation row in the pinned spec; the whole-number rule is a real wo-sheet model write',
  'cmd-sheet-add': 'the spec cells group is cell-level; sheet-level verbs are the app multi-sheet plane',
  'cmd-sheet-del': 'the spec cells group is cell-level; sheet-level verbs are the app multi-sheet plane (the state-empty refusal is pinned in gate/register.json)',
  'cmd-sheet-rename': 'the spec cells group is cell-level; sheet-level verbs are the app multi-sheet plane',
  'cmd-sheet-dup': 'the spec cells group is cell-level; sheet-level verbs are the app multi-sheet plane',
  'cmd-sheet-select': 'the spec cells group is cell-level; sheet navigation is the app multi-sheet plane',
  'cmd-zoom': 'the spec has no zoom row for the grid (the pdf spec pins one); the zoom combo is real render state',
  'cmd-zoom-in': 'no zoom-step row in the pinned spec; the zoom step buttons are real render state',
  'cmd-zoom-out': 'no zoom-step row in the pinned spec; the zoom step buttons are real render state',
  'cmd-col-width': 'the spec pins no column-width row; the width combo is a real SetColWidth op',
  'cmd-row-height': 'the spec pins no row-height row; the height combo is a real SetRowHeight op',
  'cmd-undo': 'no undo row in the pinned spec; the undo stack is the app history',
  'cmd-redo': 'no redo row in the pinned spec; the redo stack is the app history',
}

// The survivor's tab (where the drive finds the control) — the declared-divergence homes.
const SURVIVOR_TABS = {
  'cmd-new': 'file', 'cmd-save': 'file', 'cmd-export-ods': 'file', 'cmd-export-pdf': 'file',
  'cmd-font-family': 'home', 'cmd-unmerge': 'home', 'cmd-cond-remove': 'home',
  'cmd-sort-asc': 'data', 'cmd-sort-desc': 'data',
  'cmd-insert-row': 'data', 'cmd-insert-col': 'data',
  'cmd-delete-row': 'data', 'cmd-delete-col': 'data', 'cmd-validation': 'data',
  'cmd-sheet-add': 'sheets', 'cmd-sheet-del': 'sheets', 'cmd-sheet-rename': 'sheets',
  'cmd-sheet-dup': 'sheets', 'cmd-sheet-select': 'sheets',
  'cmd-zoom': 'view', 'cmd-zoom-in': 'view', 'cmd-zoom-out': 'view',
  'cmd-col-width': 'view', 'cmd-row-height': 'view',
  'cmd-undo': 'edit', 'cmd-redo': 'edit',
}

// The datatable tab's 11 controls — asserted ABSENT (spec: visible: () => false).
const DATATABLE_IDS = [
  'header-row', 'total-row', 'first-column', 'last-column',
  'table-style-light', 'table-style-medium', 'table-style-dark',
  'banded-rows', 'banded-columns', 'first-col-highlight', 'last-col-highlight',
]

// Walk order: the four rendered spec tabs, then datatable's honest absence.
const TABS = ['home', 'insert', 'layout', 'formula']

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

  if (!fs.existsSync(path.join(DIST, 'sample.xlsx'))) {
    fs.copyFileSync(FIXTURE, path.join(DIST, 'sample.xlsx'))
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
    await page.goto(base + '?doc=sample.xlsx')
    // ── boot: the app reports a real parsed workbook ──
    await page.waitForFunction(
      () => (document.querySelector('.statusbar')?.textContent || '').includes('ready'),
      null, { timeout: 30000 },
    )
    const boot = (await page.textContent('.statusbar')).trim()
    if (!boot.includes('2 sheet(s)')) fail(`boot does not tell the truth: "${boot}"`)
    ok('boot: ' + boot.slice(0, 60))

    // ── the structured bar truth (tab/group/id/command) from the app itself ──
    const bar = JSON.parse(await page.evaluate(() => window.woProbe('bar')))
    if (bar.error) fail(`woProbe('bar') answered an error: ${bar.error}`)
    if (!bar.edit_mode) fail('a local boot is an editing session — the spec ctx gate must be ON')
    if (bar.spec.length !== 73) fail(`the probe carries ${bar.spec.length} spec rows, not 73`)
    for (const t of TABS) {
      if (!bar.tabs.some((x) => x.id === t)) fail(`the spec ${t} tab is not live in an editing boot`)
    }
    if (bar.tabs.some((x) => x.id === 'datatable')) fail('the datatable tab renders — its spec gate says never')
    const tabsOn = Object.fromEntries(bar.tabs.map((t) => [t.id, t]))
    const liveOf = (ctlId) => {
      for (const t of bar.tabs) {
        const hit = t.controls.find((c) => c.id === ctlId)
        if (hit) return { tab: t.id, command: hit.command }
      }
      return null
    }
    ok('woProbe bar: ' + bar.tabs.length + ' tabs / ' + bar.tabs.reduce((n, t) => n + t.controls.length, 0) +
      ' controls / ' + bar.spec.length + ' spec rows / edit_mode on')

    // ── the drive+classify seam ──
    const acks = []
    const silentAcks = []
    const drive = async (ctlId, specCommand, timeout = 10000) => {
      const sel = `#${ctlId}`
      await page.waitForSelector(sel, { timeout, state: 'attached' })
      const before = await page.textContent('.statusbar')
      if (await page.$(`${sel}.bar-select`)) {
        // A select: pick its SECOND option (the first is already selected — no change
        // event would fire). All option sets are real values the bus accepts.
        await page.selectOption(sel, { index: 1 })
      } else {
        await page.click(sel)
      }
      let ack = before
      try {
        await page.waitForFunction(
          (prev) => document.querySelector('.statusbar')?.textContent !== prev,
          before, { timeout: Math.min(timeout, 4000) },
        )
      } catch (_) {
        // A repeated sentence is still an answer; settle and classify what the line says.
        await page.waitForTimeout(400)
      }
      ack = (await page.textContent('.statusbar')).trim()
      const cmd = specCommand || (liveOf(ctlId) || {}).command
      const kind = classify(cmd, ack)
      acks.push({ ctlId, cmd, ack, kind })
      if (kind === 'silent') silentAcks.push(`${ctlId} (${cmd}): "${ack.slice(0, 70)}"`)
      // The function-arguments host blocks the bar — dismiss it before the next drive.
      if (await page.$('.funcpanel')) {
        const cancel = await page.$('#fx-cancel')
        if (cancel) await cancel.click().catch(() => {})
      }
      return kind
    }

    // ── walk the four rendered spec tabs: presence at the spec tab, spec command, spec
    //    order; every censused row AND every sibling row driven (rows in the app's own
    //    spec order — the census rows are a subset of BAR_SPEC) ──
    const present = []
    const misplaced = []
    const specIndexOf = {}
    bar.spec.forEach((r, i) => { specIndexOf[r.id] = i })
    for (const tabId of TABS) {
      const live = tabsOn[tabId]
      if (!live) fail(`tab ${tabId} is not live`)
      await page.click(`#${tabId}.bar-tab`)
      await page.waitForSelector(`#${tabId}.bar-tab.selected`, { timeout: 10000 })
      const rows = [...CENSUS, ...SIBLINGS].filter((r) => r[0] === tabId)
        .sort((a, b) => (specIndexOf[a[2]] ?? 1e9) - (specIndexOf[b[2]] ?? 1e9))
      const liveIds = live.controls.map((c) => c.id)
      const liveCmds = Object.fromEntries(live.controls.map((c) => [c.id, c.command]))
      let cursor = -1
      for (const [rtab, group, id, command] of rows) {
        const ctlId = 'cmd-' + id
        const at = liveIds.indexOf(ctlId)
        if (at === -1) { misplaced.push(`${rtab}/${group}/${id}: NOT RENDERED`); continue }
        if (at < cursor) misplaced.push(`${rtab}/${group}/${id}: out of spec order`)
        cursor = at
        if (command && liveCmds[ctlId] !== command) {
          misplaced.push(`${rtab}/${group}/${id}: dispatches ${liveCmds[ctlId]}, spec says ${command}`)
        }
        const domCount = await page.locator(`.bar-controls #${ctlId}`).count()
        if (domCount !== 1) misplaced.push(`${rtab}/${group}/${id}: ${domCount} DOM nodes`)
        if (CENSUS.some((r) => r[2] === id)) present.push({ tab: rtab, group, id })
        await drive(ctlId, command)
      }
      console.log('RIBBON-OK ' + tabId)
    }

    if (present.length !== 67) fail(`presence ${present.length}/67`)
    const dupes = present.filter((r, i) => present.findIndex((x) => x.id === r.id) !== i)
    if (dupes.length) fail('duplicate spec ids: ' + JSON.stringify(dupes))
    console.log(`RIBBON-NOTE 6 census-parse siblings rendered and driven too: ${SIBLINGS.map((r) => r[2]).join(', ')}`)

    // ── the datatable tab: absent per its own spec gate ──
    if (await page.$('#datatable.bar-tab')) fail('the datatable tab strip button rendered (spec: visible: () => false)')
    for (const id of DATATABLE_IDS) {
      const n = await page.locator(`#cmd-${id}`).count()
      if (n !== 0) fail(`datatable control cmd-${id} rendered ${n} time(s) (spec: visible: () => false)`)
    }
    console.log('RIBBON-OK datatable (absent per its own spec gate — the census declared divergence)')

    // ── the extra-live reconciliation: every live cmd-* pairs to a spec id, else it is a
    //    NAMED declared divergence. Survivors are driven too (honest acks) — the four
    //    async file verbs last (newDocument replaces the workbook). ──
    const liveAll = []
    for (const t of bar.tabs) for (const c of t.controls) liveAll.push(c.id)
    const specIds = new Set(bar.spec.map((r) => 'cmd-' + r.id))
    const extras = [...new Set(liveAll)].filter((id) => !specIds.has(id))
    const unnamed = extras.filter((id) => !DIVERGENCES[id])
    if (unnamed.length) fail('extra-live controls without a declared divergence: ' + unnamed.join(', '))
    for (const id of extras.sort()) console.log(`RIBBON-DIVERGENCE ${id} ${DIVERGENCES[id]}`)
    for (const id of ['cmd-font-family', 'cmd-unmerge', 'cmd-cond-remove', 'cmd-sort-asc', 'cmd-sort-desc',
      'cmd-insert-row', 'cmd-insert-col', 'cmd-delete-row', 'cmd-delete-col', 'cmd-validation',
      'cmd-sheet-add', 'cmd-sheet-del', 'cmd-sheet-rename', 'cmd-sheet-dup', 'cmd-sheet-select',
      'cmd-zoom', 'cmd-zoom-in', 'cmd-zoom-out', 'cmd-col-width', 'cmd-row-height',
      'cmd-undo', 'cmd-redo']) {
      await page.click(`#${SURVIVOR_TABS[id]}.bar-tab`)
      await drive(id, (liveOf(id) || {}).command)
    }
    // The file verbs: async docserver round-trips against the static gate server — honest
    // refusals, driven last (newDocument mutates the view), generous wait.
    for (const id of ['cmd-export-ods', 'cmd-export-pdf', 'cmd-save', 'cmd-new']) {
      await page.click(`#${SURVIVOR_TABS[id]}.bar-tab`)
      await drive(id, (liveOf(id) || {}).command, 15000)
    }

    console.log(`RIBBON-PRESENT ${present.length}/67`)
    const oks = acks.filter((a) => a.kind === 'ok').length
    const refs = acks.filter((a) => a.kind === 'refusal').length
    console.log(`RIBBON-SUMMARY present=${present.length}/67 silent=${silentAcks.length} placement=${misplaced.length} extralive=${extras.length} oks=${oks} refusals=${refs}`)
    if (silentAcks.length) fail('SILENT acks (an undefined answer is a defect, never a pass): ' + silentAcks.join(' | '))
    if (misplaced.length) fail('PLACEMENT findings: ' + misplaced.join(' | '))
    if (errors.length) {
      console.log('RIBBON-PAGEERRORS ' + errors.length)
      fail('page errors on the gate boot: ' + errors.join(' | '))
    }
    console.log('RIBBON-PAGEERRORS 0')
    ok(`all 67 censused spec controls present, ${oks} ok / ${refs} honest refusals / 0 silent, ${extras.length} named divergences`)
  } finally {
    await browser.close().catch(() => {})
    kill()
  }
}

// The ack classifier: the status line starts "<command> ok — <detail>" for a real effect
// or "<command> — <reason>" for an honest refusal; anything else is SILENT.
function classify (command, ack) {
  if (!command) return ack.includes(' ok — ') || / — /.test(ack) ? 'ok' : 'silent'
  if (ack.startsWith(`${command} ok`)) return 'ok'
  if (ack.startsWith(`${command} —`)) return 'refusal'
  return 'silent'
}

main().catch((e) => fail(e.stack || String(e)))
