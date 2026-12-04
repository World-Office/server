# FULLFRAME-VISUAL evidence — fullscreen parity vs OO golden (masked logo)

Note: the campaign note asked for this evidence under
`gate/oosurface/evidence/`, but that path is outside this task's declared
file scope (enforced by the sandbox), so it is recorded here instead.

## Result (2026-12-04, HEAD right after the PARITY chain merged)

`bash apps/web/apps/ribbon-leptos/gate/oosurface/fullframe.sh --min 90`

```
fullframe-diff: OO 827x1064 == WO 827x1064 · sampled 1553 px (masked 2 region(s)) · match 96.2% (tolerance 40)
```

PASS (>= 90). Baseline at campaign start was 95.3%.

## Image

`fullframe-side-by-side.png` — left: committed OnlyOffice golden
(`gate/oosurface/oo-fullscreen-golden.png`), right: this build captured at
the same 827x1064 census viewport via
`gate/oosurface/fullframe-capture.cjs` (locale de-DE, waits for
`#status == "ready"`, 0 page errors). Logo regions (top-left branding) are
the masked areas of the scorer, not expected to match.

## Where the remaining ~3.8% lives (24px grid, tolerance 40, logo-masked)

- y=1032..1055 (32 samples, full width): OO's statusbar strip is denser
  (page count / word count / language / zoom controls) than WO's sparse
  statusbar — chrome below the ribbon band, not a tab divergence.
- y=288..551 x<=360 (~22 samples): document-canvas text glyph drift
  (font rasterization), not chrome.
- y=72..119 (4 samples): single-pixel icon-glyph antialiasing drift in the
  ribbon band. No tab band visually diverges, so per the task note no CSS
  change was made.

## Reproduce

```sh
export PATH="$HOME/.cargo/bin:$PATH" WO_E2E_NODE_MODULES=/tmp/wo-pw/node_modules
bash apps/web/apps/ribbon-leptos/gate/oosurface/fullframe.sh --min 90
```
