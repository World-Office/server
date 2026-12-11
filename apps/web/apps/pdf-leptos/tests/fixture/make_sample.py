#!/usr/bin/env python3
"""Generate the pdf-leptos smoke fixture: a small REAL 2-page PDF (<100 KB).

The pages carry plain (uncompressed) content streams — Helvetica text lines and a
filled rectangle — plus one Text annotation on page 1 with a real /Annots entry, so
`wo-pdf`'s parser sees pages, text AND a parsed annotation on boot.

Run from the repo root (or anywhere; output path is fixed):
    /usr/bin/python3 apps/web/apps/pdf-leptos/tests/fixture/make_sample.py
"""
import os

OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "sample.pdf")

W, H = 612, 792  # US Letter in points

PAGE1_TEXTS = [
    (72, 720, 24, "World-Office PDF fixture"),
    (72, 690, 12, "page 1 of 2 - this text is searchable"),
    (72, 660, 12, "The pdf editor renders this page with pdf.js"),
]
PAGE2_TEXTS = [
    (72, 720, 24, "Page two"),
    (72, 690, 12, "page 2 of 2 - the second searchable page"),
    (72, 660, 12, "Use View > Next Page to come here"),
]


def content_stream(texts):
    ops = ["q 0.29 0.53 0.83 rg 72 420 220 120 re f Q"]  # a filled blue rectangle
    ops.append("BT")
    ops.append("/F1 12 Tf 0 0 0 rg")
    for x, y, size, s in texts:
        ops.append(f"/F1 {size} Tf 1 0 0 1 {x} {y} Tm ({s}) Tj")
    ops.append("ET")
    return "\n".join(ops).encode("latin-1")


def build_object(num, body):
    if isinstance(body, bytes):
        return b"%d 0 obj\n" % num + body + b"\nendobj\n"
    return f"{num} 0 obj\n{body}\nendobj\n".encode("latin-1")


def main():
    objects = {}

    objects[1] = "<< /Type /Catalog /Pages 2 0 R >>"
    objects[2] = "<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>"

    annot_obj = 5
    objects[3] = (
        f"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {W} {H}] "
        f"/Resources << /Font << /F1 6 0 R >> >> "
        f"/Contents 7 0 R /Annots [{annot_obj} 0 R] >>"
    )
    objects[4] = (
        f"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {W} {H}] "
        f"/Resources << /Font << /F1 6 0 R >> >> /Contents 8 0 R >>"
    )
    objects[annot_obj] = (
        "<< /Type /Annot /Subtype /Text /Rect [440 640 560 700] "
        "/Contents (This annotation was parsed from the fixture by wo-pdf) "
        "/T (wo-pdf-leptos) /M (D:20261205) >>"
    )
    objects[6] = (
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica "
        "/Encoding /WinAnsiEncoding >>"
    )

    nums = sorted(objects)
    # Streams come after the non-stream objects so numbering stays predictable.
    s1_num, s2_num = nums[-1] + 1, nums[-1] + 2
    objects[s1_num] = {"stream": content_stream(PAGE1_TEXTS)}
    objects[s2_num] = {"stream": content_stream(PAGE2_TEXTS)}
    objects[3] = objects[3].replace("/Contents 7 0 R", f"/Contents {s1_num} 0 R")
    objects[4] = objects[4].replace("/Contents 8 0 R", f"/Contents {s2_num} 0 R")

    out = bytearray(b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n")
    offsets = {}
    for num in sorted(objects):
        offsets[num] = len(out)
        body = objects[num]
        if isinstance(body, dict):
            out += build_object(
                num,
                f"<< /Length {len(body['stream'])} >>\nstream\n".encode("latin-1")
                + body["stream"]
                + b"\nendstream",
            )
        else:
            out += build_object(num, body)

    xref_at = len(out)
    count = max(objects) + 1
    out += f"xref\n0 {count}\n".encode("latin-1")
    out += b"0000000000 65535 f \n"
    for num in range(1, count):
        out += f"{offsets[num]:010d} 00000 n \n".encode("latin-1")
    out += (
        f"trailer\n<< /Size {count} /Root 1 0 R "
        f"/Info << /Title (World-Office pdf fixture) /Producer (wo-pdf-leptos) >> >>\n"
        f"startxref\n{xref_at}\n%%EOF\n"
    ).encode("latin-1")

    with open(OUT, "wb") as f:
        f.write(bytes(out))
    print(f"wrote {OUT} ({len(out)} bytes)")


if __name__ == "__main__":
    main()
