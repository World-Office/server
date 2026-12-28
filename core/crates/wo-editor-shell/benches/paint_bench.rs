//! The paint benchmark — the tree's SECOND bench (the first is
//! services/coauthoring-service/benches/crdt_bench.rs) and the render path's FIRST.
//!
//! Subject: [`wo_editor_shell::canvas::paint`] (src/canvas.rs:91) — the per-frame page
//! upload: 2d-context fetch → the app's [`PagePixels`] rasterizer call → `ImageData`
//! construction → `put_image_data`.
//!
//! NAMED LIMITATION (printed on every run — a finding, never a silent skip): two of
//! those four steps are web-sys DOM calls (`get_context("2d")`,
//! `ImageData::new_with_u8_clamped_array`, `put_image_data`) that exist only inside a
//! browser, so on this host target `paint()` cannot be driven past its first line. The
//! bench therefore drives the CLOSEST DRIVABLE UNIT — the Rust half of the paint path,
//! exactly the work `paint` does before the DOM takes over:
//!
//!   1. `paint/pixels-dispatch` — the [`PagePixels`] call at src/canvas.rs:107
//!      (`pixels(page, w, h)`), shaped like the word engine's `page_rgba`
//!      (ribbon/engine.rs): a fresh `w×h×4` `Vec<u8>` per call, `Err` on a 0×0 raster
//!      and on an out-of-range page — both asserted before anything is timed;
//!   2. `paint/imagedata-copy` — one `copy_from_slice` of that buffer into a fresh
//!      destination: the copy `ImageData::new_with_u8_clamped_array` performs when it
//!      clones the bytes onto the JS heap. (The SECOND DOM copy — `put_image_data`'s
//!      blit into the canvas backing store — is browser-only and is NOT modeled here.)
//!   3. `paint/full-paint/page` and `paint/full-paint/document` — (1) + (2) for one
//!      page, then for every page of the open document (one rev bump repaints all
//!      pages — the shell's repaint contract, canvas.rs `Pages.rev`). frames/s comes
//!      from these numbers.
//!   4. `paint/page_xy-click` — the input seam's CSS-scale correction
//!      (src/canvas.rs:66), per mousedown, to pin that input never costs a frame's
//!      budget.
//!
//! Document model (synthetic max-complexity, the engine's own page shape): 20 pages of
//! A4 at 96 dpi = 793×1123 canvas px = 3,562,156 RGBA bytes per page, ~68 MiB resident —
//! the 793×1123 pages the word engine's host tests pin ("engine's A4 at 96 dpi (793,
//! not 794), one page").
//!
//! Harness: the house hand-rolled timing loop — this track adds NO dependency (no
//! criterion). Median of 31 runs (odd, so the median is a real sample), one number per
//! run on stdout, same command and same shape every time:
//!
//!   cargo bench --manifest-path core/crates/wo-editor-shell/Cargo.toml
//!
//! The numbers are a BASELINE for X17 (which tunes this paint path), not a target:
//! host memcpy is the floor of the DOM stand-in, so the browser-measured paint is
//! strictly slower than `full-paint` here. Zero invented numbers: everything printed
//! below is measured in this run.

use std::hint::black_box;
use std::sync::Arc;
use std::time::Instant;

use wo_editor_shell::canvas::{page_xy, PagePixels};

/// A4 at 96 dpi — the engine's own page size, as pinned by the word engine's host tests.
const PAGE_W: u32 = 793;
const PAGE_H: u32 = 1123;
/// Max-complexity synthetic document: a 20-page report (the shell repaints all pages on
/// one rev bump).
const PAGES: u32 = 20;
/// Odd run count: the median is one real sample, not an average of two.
const RUNS: usize = 31;
/// page_xy is nanoseconds: time 1,000 ops per sample so timer noise averages out.
const PAGE_XY_OPS_PER_SAMPLE: u128 = 1_000;

const PAGE_BYTES: usize = (PAGE_W as usize) * (PAGE_H as usize) * 4;

/// The synthetic document: `PAGES` opaque-white A4 pages whose first pixel's red channel
/// carries the page index — deterministic content, so a silently all-equal cache (or a
/// stale single-buffer clone shared between pages) cannot pass the sanity assert.
fn synthetic_doc() -> Vec<Vec<u8>> {
    (0..PAGES)
        .map(|p| {
            let mut px = vec![255u8; PAGE_BYTES];
            px[0] = p as u8;
            px
        })
        .collect()
}

/// The [`PagePixels`] callback exactly as the word app's engine hands it to `paint`:
/// a fresh `w×h×4` Vec per call (the engine copies the raster out of its canvas),
/// `Err` on a 0×0 raster and on an out-of-range page — `page_rgba`'s contract.
fn pixels_callback(cache: Arc<Vec<Vec<u8>>>) -> PagePixels {
    Arc::new(move |page, w, h| {
        if w == 0 || h == 0 {
            return Err(format!("rasterize {w}×{h}: a 0×0 page is an error"));
        }
        let src = cache
            .get(page as usize)
            .ok_or_else(|| format!("rasterize: no page {page}"))?;
        Ok(src.clone())
    })
}

/// Median of the samples (already in ns).
fn median(mut samples: Vec<u128>) -> u128 {
    samples.sort_unstable();
    samples[samples.len() / 2]
}

/// Run `op` `RUNS` times after one untimed warmup; `op` returns how many ops one sample
/// covered (1 for frame-sized ops). Prints one median number per scenario.
fn bench(name: &str, mut op: impl FnMut() -> u128) -> u128 {
    let _ = black_box(op()); // warmup: first-touch pages and allocator warm-up, untimed
    let mut samples = Vec::with_capacity(RUNS);
    for _ in 0..RUNS {
        let t = Instant::now();
        let ops = black_box(op()).max(1);
        samples.push(t.elapsed().as_nanos() / ops);
    }
    let m = median(samples);
    println!("  {name:<30} median {m:>10} ns/op");
    m
}

fn main() {
    println!();
    println!("paint bench — wo_editor_shell::canvas::paint (src/canvas.rs:91)");
    println!("  the tree's second bench (first: services/coauthoring-service/benches/crdt_bench.rs),");
    println!("  the render path's first. No criterion: hand-rolled loop, median of {RUNS} runs.");
    println!();
    println!("  NAMED LIMITATION (a finding, not a silent skip): paint() is two-thirds DOM —");
    println!("  get_context(\"2d\"), ImageData::new_with_u8_clamped_array and put_image_data are");
    println!("  web-sys calls that exist only in a browser, so paint() cannot be driven on this");
    println!("  host target. This bench drives the CLOSEST DRIVABLE UNIT: the Rust half of the");
    println!("  paint path — the PagePixels call paint() makes at src/canvas.rs:107, plus one");
    println!("  copy_from_slice standing in for the ImageData construction copy. putImageData's");
    println!("  blit is browser-only and unmodeled; the in-browser paint is strictly slower");
    println!("  than the full-paint numbers below.");
    println!();

    let cache = Arc::new(synthetic_doc());
    let pixels = pixels_callback(cache.clone());
    let page = 0u32;

    println!(
        "  document model: {PAGES} pages of A4 @ 96 dpi ({PAGE_W}×{PAGE_H} px, {PAGE_BYTES} RGBA bytes/page, ~{} MiB resident)",
        (PAGE_BYTES * PAGES as usize) / 1024 / 1024
    );

    // Sanity asserts BEFORE timing: the callback must hold page_rgba's contract, or the
    // numbers below would be the baseline of the wrong unit.
    assert_eq!(cache[0].len(), PAGE_BYTES, "cache pages are w×h×4 RGBA");
    assert_ne!(cache[0][0], cache[1][0], "pages carry distinct content");
    assert!(
        pixels(0, 0, 0).is_err(),
        "a 0×0 raster is an Err, not a silent blank (page_rgba's contract)"
    );
    assert!(
        pixels(PAGES, PAGE_W, PAGE_H).is_err(),
        "an out-of-range page is an Err"
    );

    println!();
    println!("  scenario                             median");
    let ns_pixels = bench("paint/pixels-dispatch", || {
        let rgba = pixels(black_box(page), black_box(PAGE_W), black_box(PAGE_H))
            .expect("pixels");
        // Borrowed, not moved: the Vec must live to the end of the closure, exactly as
        // paint()'s `rgba` lives until putImageData — its drop is part of the frame.
        let used = black_box(&rgba).len();
        black_box(used);
        1 // one frame-sized op per sample
    });

    // The ImageData construction copy, isolated: source pre-fetched once, destination
    // preallocated — the pure memcpy the DOM call performs on the same byte count.
    let src = pixels(page, PAGE_W, PAGE_H).expect("pixels");
    let mut img = vec![0u8; PAGE_BYTES];
    let ns_copy = bench("paint/imagedata-copy", || {
        img.copy_from_slice(black_box(&src));
        black_box(img[0]);
        1 // one frame-sized op per sample
    });

    // One page repaint's drivable half, then the whole document's (one rev bump
    // repaints every page — the shell's repaint contract).
    let mut img_full = vec![0u8; PAGE_BYTES];
    let ns_page = bench("paint/full-paint/page", || {
        let rgba = pixels(black_box(page), black_box(PAGE_W), black_box(PAGE_H))
            .expect("pixels");
        img_full.copy_from_slice(&rgba);
        black_box(img_full[0]);
        1 // one frame-sized op per sample
    });
    let ns_doc = bench("paint/full-paint/document", || {
        for p in 0..PAGES {
            let rgba = pixels(p, black_box(PAGE_W), black_box(PAGE_H)).expect("pixels");
            img_full.copy_from_slice(&rgba);
            black_box(img_full[0]);
        }
        1 // one whole-document repaint per sample (every page repaints on one rev bump)
    });

    let ns_xy = bench("paint/page_xy-click", || {
        let mut acc = 0u128;
        // The CSS-scale correction the host tests pin (canvas.rs
        // page_xy_corrects_for_css_scaling): a 793×1123 canvas styled at half size,
        // click at screen (175, 120) → canvas grid (150, 200). The acc swallows the
        // result so the call cannot be elided.
        for _ in 0..PAGE_XY_OPS_PER_SAMPLE {
            let (x, y) = page_xy(
                black_box(175.0),
                black_box(120.0),
                100.0,
                20.0,
                396.5,
                561.5,
                PAGE_W,
                PAGE_H,
            );
            acc += x as u128 + y as u128;
        }
        black_box(acc);
        PAGE_XY_OPS_PER_SAMPLE
    });

    let fps_page = 1_000_000_000u128 / ns_page.max(1);
    let fps_doc = 1_000_000_000u128 / ns_doc.max(1);
    let mib_s_doc = (PAGE_BYTES as u128 * PAGES as u128 * 1_000_000_000u128)
        / (ns_doc.max(1) * 1024 * 1024);

    println!();
    println!("  summary (median of {RUNS} runs, host-drivable half of paint):");
    println!("    pixels-dispatch      {ns_pixels} ns/frame   (PagePixels call, fresh w×h×4 Vec)");
    println!("    imagedata-copy       {ns_copy} ns/frame   (ImageData construction stand-in)");
    println!("    full-paint/page      {ns_page} ns/frame   → {fps_page} frames/s (one page)");
    println!("    full-paint/document  {ns_doc} ns/frame   → {fps_doc} frames/s ({PAGES}-page repaint, ~{mib_s_doc} MiB/s of RGBA)");
    println!("    page_xy-click        {ns_xy} ns/click");
    println!();
    println!("  In-browser paint per frame = these numbers + the DOM copies (ImageData");
    println!("  construction and putImageData), which only a browser gate can observe.");
    println!();
}
