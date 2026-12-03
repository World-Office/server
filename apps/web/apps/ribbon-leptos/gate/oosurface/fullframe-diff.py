#!/usr/bin/env python3
"""fullframe-diff.py — fullscreen WO-vs-OO surface comparison (masked).

The two fullscreen shots (OO reference at the census 827px width, WO local build at the
same 827x1064) should match everywhere EXCEPT the logo (top-left branding differs between
OnlyOffice and World-Office). Masks out a logo band (top strip, logo area while keeping
the tab labels region) and reports a pixel-agreement score; exit 0 iff >= --min (default 90%).

Usage:
  fullframe-diff.py --oo oo.png --wo wo.png [--min 90] [--mask "x,y,w,h"]

The default logo mask is computed heuristically: the top 96 rows, full width, minus the
tab-label band (rows 60..96) so the ribbon's tab row still counts. Override with --mask
"x,y,w,h" (absolute) for the campaign's committed golden if the heuristic drifts.
"""
import argparse
import sys
from PIL import Image, ImageChops


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--oo", required=True, help="OnlyOffice fullscreen PNG (golden)")
    ap.add_argument("--wo", required=True, help="World-Office fullscreen PNG (candidate)")
    ap.add_argument("--min", type=float, default=90.0, help="minimum match %% for exit 0")
    ap.add_argument("--masks", default="0,0,140,36", help='logo mask rects as "x,y,w,h;x,y,w,h" (semicolon-separated) — these pixels are EXCLUDED from the comparison (the two editors show different top-left branding)')
    a = ap.parse_args()

    oo = Image.open(a.oo).convert("RGB")
    wo = Image.open(a.wo).convert("RGB")
    if oo.size != wo.size:
        raise SystemExit(f"fullframe-diff: size mismatch OO {oo.size} vs WO {wo.size} — recapture at the same viewport")

    masks = []
    for r in (a.masks or "").split(";"):
        if not r.strip():
            continue
        x, y, w, h = (int(v) for v in r.split(","))
        masks.append((x, y, x + w, y + h))

    def masked(x, y):
        return any(mx0 <= x <= mx1 and my0 <= y <= my1 for (mx0, my0, mx1, my1) in masks)

    W, H = oo.size
    small = 24  # sample grid step — nearest-pixel agreement over the full frame
    diff = ImageChops.difference(oo, wo)
    # per-pixel "match" = all channels within tolerance 40 (visually ~indistinguishable)
    tol = 40
    total, agree = 0, 0
    for y in range(0, H, small):
        for x in range(0, W, small):
            if masked(x, y):
                continue
            r, g, b = diff.getpixel((x, y))
            total += 1
            if r <= tol and g <= tol and b <= tol:
                agree += 1
    pct = 100.0 * agree / total if total else 0.0

    print(f"fullframe-diff: OO {W}x{H} == WO {W}x{H} · sampled {total} px (masked {len(masks)} region(s)) · match {pct:.1f}% (tolerance {tol})")
    sys.exit(0 if pct >= float(a.min) else 1)


if __name__ == "__main__":
    main()
