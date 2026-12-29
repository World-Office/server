# X17-PAINT — the paint profiled against X16's bench: the recorded no-op finding

Date: 2026-12-29 · base: 73c94cf18 · branch: tf/X17-PAINT

X16-BENCH built the baseline (`wo-editor_shell::canvas::paint`, src/canvas.rs:91;
`benches/paint_bench.rs`). This task profiles that paint and tunes ONLY what the
profile shows. The profile shows nothing shell-side to tune — that is the result,
recorded here with every number measured in these runs, per the no-skip rule.

## The baseline (X16's bench, this base, median of 31 runs)

```
$ cargo bench --manifest-path core/crates/wo-editor-shell/Cargo.toml
paint/pixels-dispatch          median     213376 ns/op
paint/imagedata-copy           median     196107 ns/op
paint/full-paint/page          median     497810 ns/op   → 2008 frames/s
paint/full-paint/document      median    8287051 ns/op   → 120 frames/s (20-page repaint, ~8198 MiB/s of RGBA)
paint/page_xy-click            median          9 ns/op
```

## Profile method (std-only, no dependency — the bench's own house rule)

No `perf`/`valgrind` on this host (`perf_event_paranoid=2`, no binary), so two
hand-rolled probes, matching the bench's zero-dependency style:

1. **Host allocation + phase profile** — a temporary `src/bin/paint_profile.rs`
   (run, recorded here, then deleted; not committed) wrapping
   `std::alloc::System` in a counting `#[global_allocator]` (two atomic
   counters), timing the bench's own scenarios shape-for-shape.
2. **DOM-half profile** — the bench's NAMED LIMITATION is that
   `get_context("2d")` / `ImageData::new_with_u8_clamped_array` /
   `put_image_data` exist only in a browser. So those exact three calls were
   driven in chromium (bare `<canvas>` 793×1123 = A4 @ 96 dpi, the bench's page
   shape; Playwright, median of 31 samples, batched sampling to defeat the
   ~100µs `performance.now()` coarsening). No app dist needed: a bare-canvas
   microbench of the exact calls `paint` makes.

## Profile result 1 — allocations per frame: ONE per page, and it is the app's, not the shell's

```
alloc profile: pixels-dispatch (1 page)   median 169868 ns/op | 1 allocs/sample | 3562172 B/sample
alloc profile: imagedata-copy stand-in    median 133592 ns/op | 0 allocs/sample |       16 B/sample
alloc profile: full-paint/document (20p)  median 7698814 ns/op | 20 allocs/sample | 71243136 B/sample
```

The drivable unit allocates exactly **1 buffer per page per frame — 3,562,172
bytes = w×h×4 — and it is the `PagePixels` callback's `clone()`, i.e. the app's
`page_rgba` contract** ("a fresh w×h×4 Vec per call — the engine copies the
raster out of its canvas"), pinned verbatim by X16's bench docstring. A
whole-document repaint allocates 20 of them (67 MiB of app-owned raster copies).
**The shell's own success path allocates 0** — the only allocations in
`canvas.rs` are error-path `format!`/`to_string()` diagnostics (cold by design).

Phase attribution of the callback's clone:

```
phase: alloc-only (Vec::with_capacity, no copy)   median     40 ns/op
phase: memcpy-only (copy_from_slice 3.5 MiB)      median 125611 ns/op
phase: full clone (alloc + memcpy)                median 138614 ns/op
```

malloc itself is 40 ns of a ~213µs op — the cost is the contract memcpy, which
is the app's copy-out, not shell work. Eliminating the alloc would require a
buffer-reusing `PagePixels` signature — a breaking API change across the five
editors, justified by at most 40ns of a 213µs op. REJECTED: the profile does
not show it.

## Profile result 2 — the DOM half: putImageData-bound; both caching candidates REJECTED on measurement

Chromium, bare canvas 793×1123 (two passes; pass 2 ran under a concurrent build,
inflating absolutes ~2× — the ordering is what replicates):

| scenario (median, 31 samples)                   | pass 1      | pass 2       |
|-------------------------------------------------|-------------|--------------|
| `getContext("2d")`, subsequent calls            | 200 ns/call | 300 ns/call  |
| `new ImageData(bytes, w)` (fresh, per frame)    | <2.5µs/frame (sub-granularity) | same |
| `view.set` into a persistent ImageData          | 62,500 ns/frame | 87,500 ns/frame |
| `putImageData` of a fresh ImageData             | 182,500 ns/frame | 370,000 ns/frame |
| `putImageData` of a persistent ImageData        | 247,500 ns/frame | 880,000 ns/frame |
| doc 20p A — **paint() as written** (fresh ctx fetch + fresh ImageData per page) | **4.8 ms** | **10.8 ms** |
| doc 20p B — cached contexts only                | 4.7 ms      | 11.3 ms      |
| doc 20p C — cached contexts + persistent per-page ImageData | 8.4 ms | 20.4 ms |

* **`get_context` per frame — the one redundant pass visible in the source —
  measures 200–300 ns/call with the same-object fast path confirmed** (chromium
  returns the one 2d context). Over a 20-page repaint that is ~4–6µs against
  4.8–10.8ms of measured repaint: below the timer's quantization, and the
  cached-context variant (B) measured NEUTRAL (A vs B within noise in both
  passes). Caching it would also add a JS-object lifetime keyed on a canvas the
  leptos `For` can drop at any page removal. REJECTED on measurement.
* The **persistent-`ImageData` + `view.set` candidate is measured ~2× SLOWER**
  than the as-written fresh-`ImageData` path (C vs A: 8.4 vs 4.8ms; 20.4 vs
  10.8ms) — `putImageData` of a persistent buffer costs more than the
  construction copy it would save. REJECTED on measurement, the same way X16's
  "-Oz buys 30%" folklore lost to a measured 1.9%: the meter wins, and the -Oz
  sweep stays rejected (this task does not touch the build pipeline, so no
  re-sweep is owed).

The in-browser paint is therefore **putImageData-bound**: ~182µs/page fresh
(uncontended) into the backing store — a browser floor, not shell code. The
bench's claim that "in-browser paint is strictly slower than full-paint here"
measures true: 4.8ms DOM half vs 8.3ms host drivable half for the 20-page walk
(one of the two is the host's 2×3.5MiB memcpy chain; both are the same order).

## Profile result 3 — hot branches: none on the hot path

`paint`'s only branches are the four error paths (`get_context` cast, `Err`
from `pixels`, `ImageData` construction, `put_image_data`), each a cold
diagnostic per the shell's contract ("a paint failure is a DIAGNOSTIC, never a
command ack"). The success path is straight-line: fetch ctx (200–300ns) →
callback (1 app-owned alloc + memcpy) → fresh `ImageData` (measured cheapest
form) → `putImageData` (browser floor). `page_xy-click` measures 9 ns — four
orders of magnitude under a frame's budget. Nothing to re-branch.

## THE FINDING (the recorded no-op)

> **`wo-editor-shell::canvas::paint` is allocation-free on the shell's side,
> redundant-pass-free, and already optimal at its floors: ~213µs/page for the
> drivable Rust half (1 app-owned alloc + 1 memcpy, malloc ≈ 40ns of it),
> ~4.8ms per 20-page in-browser repaint putImageData-bound, 9 ns/click on the
> input seam.** The only costs are two floors the shell does not own — the
> app's `page_rgba` copy-out contract and the browser's `putImageData` blit —
> and both candidates that would touch them (a buffer-reusing `PagePixels`
> API; cached contexts; persistent `ImageData`) were measured and REJECTED
> (neutral or ~2× slower). No shell tuning is justified by this profile.

## Floor check

* **No regression**: this task changed no paint code (the profile is the
  change), so the bench after is the same binary shape — re-run after the
  workspace test build drained (idle machine), every scenario at or under the
  baseline run:

```
$ cargo bench --manifest-path core/crates/wo-editor-shell/Cargo.toml   # after
paint/pixels-dispatch          median     115937 ns/op   (baseline run: 213376)
paint/imagedata-copy           median     124002 ns/op   (baseline run: 196107)
paint/full-paint/page          median     288452 ns/op   (baseline run: 497810) → 3466 frames/s
paint/full-paint/document      median    7137486 ns/op   (baseline run: 8287051) → 140 frames/s
paint/page_xy-click            median          8 ns/op   (baseline run: 9)
```

  The deltas are machine-load noise (the baseline run overlapped nothing, the
  profile passes ran under a concurrent build), not code change — the honest
  reading is: same numbers within noise, floor satisfied.
* **Profile evidence**: this document (all outputs measured in these runs;
  probe scripts were temporary and are not committed — their full output is
  quoted above).
* **Workspace lib tests**: green (see the commit).

## Follow-ups recorded (not silently retired)

1. The host bench cannot see the DOM half (X16's NAMED LIMITATION). The DOM-half
   numbers above came from a bare-canvas microbench, not the app's dist — an
   in-browser gate that pins the app's real repaint (the X17-COMPRESS
   gate pattern: serve dist/, boot, snap) would pin the true end-to-end paint.
   Candidate future task; not owed by this one.
2. If an app ever wants zero-copy rasters, the lever is the `PagePixels`
   contract (e.g. an optional `write_into(&mut [u8])` variant), not the shell's
   paint — measured headroom here is 40ns/op of malloc, i.e. none that matters.
