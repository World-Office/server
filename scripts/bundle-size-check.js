#!/usr/bin/env node
//usr/bin/env node "$0" "$@"; exit $? # sh->node exec shim (PZ-EDITOR-MODE): the campaign
// gate invokes this checker as `bash scripts/bundle-size-check.js`; under bash this line
// re-execs node on this file and `exit $?` keeps node's status — under node it is a plain
// `//` comment, so logic, budgets and output are byte-identical either way. Without it
// the bash invocation died parsing the doc block below (rc=2) and the floor measured
// nothing.
/**
 * Bundle size checker for the World Office Leptos (trunk) editors.
 *
 * Every editor under apps/web/apps is a standalone trunk workspace whose
 * dist IS the shipped payload: index.html + `*_bg.wasm` (the engine) + the
 * wasm-bindgen `.js` glue + the CSS. The previous version of this checker
 * parsed `<script src=...>` out of dist/index.html — trunk inlines its
 * module loader instead, so it always printed "[SKIP] ... no entry chunks
 * found" and measured nothing while prod served a 7.6 MB uncompressed wasm.
 *
 * This version walks the whole dist and measures what actually ships,
 * split per KIND (wasm / js / css / html / other) against a per-kind budget,
 * because a budget on the sum hides which file grew. A MISSING dist stays
 * "skipped" (never a failure — the app was simply not built here); a dist
 * that EXISTS but yields no trunk entry chunk is a FAILURE: that silent
 * skip is exactly the defect this gate exists to remove.
 *
 * Measured baselines (2026-12-11, leptos-port 8372570b0, uncompressed):
 *   ribbon-leptos  wasm 7.28 MB (7,636,785 B on prod) | js 0.18 MB | css/html <0.1 MB
 * (the other four apps: first measured run recorded in the task report).
 *
 * Usage:
 *   node scripts/bundle-size-check.js [--threshold=10] [--json]
 *
 * Options:
 *   --threshold=N   wasm budget in MB (default: 10; the dominant kind)
 *   --json          Output results as JSON (for CI parsing)
 */

import { existsSync, readFileSync, readdirSync } from "node:fs"
import { gzipSync } from "node:zlib"
import path from "node:path"
import { fileURLToPath } from "node:url"

const __dirname = path.dirname(fileURLToPath(import.meta.url))
const ROOT = path.resolve(__dirname, "..")
const APPS_WEB = path.join(ROOT, "apps/web/apps")

// All five editor apps in this repo (the retired React suite is gone —
// 2026-12-05; the word-dom spike retired 2026-12-29). Each is a trunk
// workspace; its dist is only present after a
// `scripts/build-editor-wasm.sh <app>` run.
const EDITOR_APPS = [
  "ribbon-leptos",
  "sheet-leptos",
  "presentation-leptos",
  "visio-leptos",
  "pdf-leptos",
]

// Per-kind budgets, MB uncompressed, set from the measured baselines
// (2026-12-11, all five dists built locally, warm trunk caches):
//   wasm  max 7.28 MB (ribbon-leptos, 7,637,967 B — prod serves 7,636,785 B)
//   js    max 1.75 MB (pdf-leptos: wasm-bindgen glue 44 KB + vendored pdfjs .mjs)
//   css   max 0.01 MB (ribbon-leptos, 9 stylesheets)
//   html  max 0.02 MB (ribbon-leptos index.html)
//   other max 0.81 MB (pdf-leptos standard_fonts + pdfjs LICENSE)
// Each budget passes day one with headroom for toolchain/vendor drift, yet is
// small enough to fire on real growth: the wasm budget trips at +2.7 MB of
// engine (a single new dependency or debug-symbol leak), the js budget at a
// pdfjs upgrade gone wrong, the others at someone inlining a new asset.
const KIND_BUDGETS_MB = {
  wasm: 10,
  js: 3,
  css: 1,
  html: 0.5,
  other: 2,
}

function parseArgs() {
  const args = process.argv.slice(2)
  const opts = { threshold: KIND_BUDGETS_MB.wasm, json: false }
  for (const arg of args) {
    if (arg.startsWith("--threshold=")) {
      opts.threshold = Number.parseFloat(arg.split("=")[1])
      if (Number.isNaN(opts.threshold) || opts.threshold <= 0) {
        console.error(`Invalid threshold: ${arg.split("=")[1]}`)
        process.exit(1)
      }
    }
    if (arg === "--json") opts.json = true
  }
  return opts
}

function formatSize(bytes) {
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`
}

function classify(rel) {
  if (/\.wasm$/i.test(rel)) return "wasm"
  if (/\.(js|mjs)$/i.test(rel)) return "js"
  if (/\.css$/i.test(rel)) return "css"
  if (/\.html?$/i.test(rel)) return "html"
  return "other"
}

// Walk the dist recursively, reading each file once for size + gzip size.
function walkDist(dir, base = "") {
  const files = []
  for (const e of readdirSync(dir, { withFileTypes: true })) {
    const rel = base ? `${base}/${e.name}` : e.name
    const abs = path.join(dir, e.name)
    if (e.isDirectory()) {
      files.push(...walkDist(abs, rel))
    } else if (e.isFile()) {
      const buf = readFileSync(abs)
      files.push({ name: rel, abs, kind: classify(rel), size: buf.length, gz: gzipSync(buf).length })
    }
  }
  return files
}

// The trunk entry marker: wasm-bindgen emits `<crate>_bg.wasm` and trunk
// inlines its loader into index.html (memory: the dist index.html has NO
// data-trunk and NO <script src> — `_bg.wasm` is the surviving marker).
function findEntryChunks(files) {
  return files.filter((f) => f.kind === "wasm" && /_bg\.wasm$/i.test(f.name))
}

function checkApp(app, budgets) {
  const distDir = path.join(APPS_WEB, app, "dist")

  // A missing dist is "skipped", never a failure (the standing rule).
  if (!existsSync(distDir)) {
    return { app, status: "skipped", reason: "dist not built", dist: distDir }
  }

  const files = walkDist(distDir)

  // A dist that EXISTS but yields no trunk entry chunk is a FAILURE —
  // that is the silent skip this gate exists to remove.
  if (!existsSync(path.join(distDir, "index.html"))) {
    return { app, status: "FAIL", reason: "dist exists but has no index.html — not a trunk editor bundle", dist: distDir }
  }
  const entries = findEntryChunks(files)
  if (entries.length === 0) {
    return { app, status: "FAIL", reason: "dist exists but no *_bg.wasm entry chunk — trunk build missing or changed shape", dist: distDir }
  }

  const kinds = {}
  for (const f of files) {
    const k = kinds[f.kind] ?? (kinds[f.kind] = { size: 0, gz: 0, count: 0, files: [] })
    k.size += f.size
    k.gz += f.gz
    k.count += 1
    k.files.push({ name: f.name, size: f.size, gz: f.gz })
  }
  for (const [kind, budgetMB] of Object.entries(budgets)) {
    if (kinds[kind] && !kinds[kind].budgetMB) kinds[kind].budgetMB = budgetMB
  }

  const total = files.reduce((s, f) => s + f.size, 0)
  const totalGz = files.reduce((s, f) => s + f.gz, 0)

  const violations = []
  for (const f of files) {
    const budgetMB = budgets[f.kind]
    if (budgetMB !== undefined && f.size > budgetMB * 1024 * 1024) {
      violations.push({ name: f.name, kind: f.kind, size: f.size, budgetMB })
    }
  }

  return {
    app,
    status: violations.length > 0 ? "FAIL" : "PASS",
    dist: path.relative(ROOT, distDir),
    entryChunks: entries.map((f) => ({ name: f.name, size: f.size, sizeFormatted: formatSize(f.size) })),
    // keep the per-file list on each kind: JSON consumers get the same
    // breakdown the human report prints (a budget on the sum hides which
    // file grew)
    kinds: Object.fromEntries(
      Object.entries(kinds).map(([k, v]) => [
        k,
        { count: v.count, size: v.size, sizeFormatted: formatSize(v.size), gz: v.gz, gzFormatted: formatSize(v.gz), budgetMB: v.budgetMB ?? budgets.other, files: v.files },
      ]),
    ),
    total,
    totalFormatted: formatSize(total),
    totalGz,
    totalGzFormatted: formatSize(totalGz),
    violations,
  }
}

function printHuman(results, budgets) {
  console.log("\n=== World Office editor bundle budget (trunk dists) ===\n")

  for (const r of results) {
    if (r.status === "skipped") {
      console.log(`  [SKIP] ${r.app} — ${r.reason} (no ${path.relative(ROOT, r.dist)})`)
      continue
    }
    if (r.reason) {
      console.log(`  ✗ ${r.app} — FAIL: ${r.reason}`)
      continue
    }

    const icon = r.status === "PASS" ? "✓" : "✗"
    console.log(`  ${icon} ${r.app} — ${r.dist}`)
    const order = ["wasm", "js", "css", "html", "other"]
    for (const kind of order) {
      const k = r.kinds[kind]
      if (!k) continue
      const budget = `budget ${k.budgetMB.toFixed(2)} MB`
      if (kind === "other") {
        console.log(`      other (${k.count} file${k.count === 1 ? "" : "s"}) ${k.sizeFormatted} (gz ${k.gzFormatted})  ${budget}`)
        for (const f of r.violations.filter((v) => v.kind === "other")) {
          console.log(`        ⚠ OVER LIMIT ${f.name}: ${formatSize(f.size)}`)
        }
        continue
      }
      for (const f of k.files) {
        const over = r.violations.some((v) => v.name === f.name) ? "  ⚠ OVER LIMIT" : ""
        console.log(`      ${kind.padEnd(4)} ${f.name}  ${formatSize(f.size)} (gz ${formatSize(f.gz)})  ${budget}${over}`)
      }
    }
    console.log(`      total shipped ${r.totalFormatted} (gz ${r.totalGzFormatted})`)
    console.log()
  }

  const fails = results.filter((r) => r.status === "FAIL")
  const measured = results.filter((r) => r.status !== "skipped").length
  const skipped = results.length - measured
  if (fails.length === 0) {
    console.log(`  ✓ bundle budget ok — ${measured} dist${measured === 1 ? "" : "s"} measured, ${skipped} skipped (wasm budget ${budgets.wasm.toFixed(2)} MB).\n`)
  } else {
    console.log(`  ✗ ${fails.length} app${fails.length === 1 ? "" : "s"} over budget or missing a trunk entry:\n     ${fails.map((f) => f.app + (f.violations.length ? ` (${f.violations.map((v) => v.name).join(", ")})` : "")).join(", ")}\n`)
  }
}

async function main() {
  const opts = parseArgs()
  const budgets = { ...KIND_BUDGETS_MB, wasm: opts.threshold }

  const results = EDITOR_APPS.map((app) => checkApp(app, budgets))

  if (opts.json) {
    console.log(JSON.stringify(results, null, 2))
  } else {
    printHuman(results, budgets)
  }

  process.exit(results.some((r) => r.status === "FAIL") ? 1 : 0)
}

main().catch((err) => {
  console.error("Bundle size check failed:", err)
  process.exit(1)
})
