#!/usr/bin/env python3
"""make-fixture.py — bake the parity sweep's rich fixture (rich-fixture.docx).

The sweep's HONEST set used to hold five "state-empty" refusals (remove-footer,
update-toc, delete-comment, resolve-comment, macros) because the blank sweep
document carries none of the states those commands act on. This script starts
from the app's own blank template (assets/templates/new/en-US/new.docx) and
injects the three document states a docx can carry:

  * a running footer  — word/footer1.xml + sectPr footerReference (Layout:remove-footer);
  * a field TOC       — a complex ` TOC \\o "1-3" \\h \\z \\u ` field over two
                        outline-level paragraphs (References:update-toc);
  * an anchored comment — word/comments.xml + commentRangeStart/End/Reference
                        runs (Collaboration:delete-comment / resolve-comment).

The fourth state, the recorded macro, is session state: the engine's recorder
lives in the wasm module, so the sweep itself records one through the real
ribbon controls (View ▸ record-macro, Home ▸ bullet-list, View ▸ record-macro).

Run from the app dir:  /usr/bin/python3 tests/fixture/make-fixture.py
Deterministic: same template + same injections = byte-stable zip (fixed date).
"""
import zipfile
from pathlib import Path

APP = Path(__file__).resolve().parents[2]  # apps/web/apps/ribbon-leptos
TEMPLATE = APP.parents[3] / "assets/templates/new/en-US/new.docx"
OUT = Path(__file__).resolve().parent / "rich-fixture.docx"

FOOTER = (
    '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
    '<w:ftr xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">'
    '<w:p><w:pPr><w:jc w:val="center"/></w:pPr>'
    '<w:r><w:t>Rich fixture footer</w:t></w:r></w:p></w:ftr>'
)

COMMENTS = (
    '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
    '<w:comments xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">'
    '<w:comment w:id="1" w:author="Ada Lovelace" w:date="2026-12-05T09:00:00Z" w:initials="AL">'
    '<w:p><w:r><w:t>Rewrite this opening.</w:t></w:r></w:p></w:comment>'
    '<w:comment w:id="2" w:author="Grace Hopper" w:date="2026-12-05T09:05:00Z" w:initials="GH">'
    '<w:p><w:r><w:t>Tighten this sentence.</w:t></w:r></w:p></w:comment></w:comments>'
)

# The body the sweep measures: the commented opening paragraph, the TOC field
# (one paragraph — begin/instr/separate/result/end, the shape the parser reads
# into para.fields), two outline-level headings for it to collect, and filler
# paragraphs tall enough that the sweep's centre-of-page typing lands past them.
BODY = (
    # The comment anchored on the whole opening paragraph (marker runs + catalogue
    # reference run, exactly what the engine's insert-comment writes).
    '<w:p><w:commentRangeStart w:id="1"/>'
    '<w:r><w:t>alpha beta gamma</w:t></w:r>'
    '<w:commentRangeEnd w:id="1"/>'
    '<w:r><w:commentReference w:id="1"/></w:r></w:p>'
    # The TOC field. The cached result lists one stale entry so the update has
    # something visibly stale to rewrite.
    '<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r>'
    '<w:r><w:instrText xml:space="preserve"> TOC \\o "1-3" \\h \\z \\u </w:instrText></w:r>'
    '<w:r><w:fldChar w:fldCharType="separate"/></w:r>'
    '<w:r><w:t>First chapter</w:t></w:r>'
    '<w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>'
    # The headings the TOC collects (outline level 1 = Heading 1).
    '<w:p><w:pPr><w:outlineLvl w:val="1"/></w:pPr><w:r><w:t>First chapter</w:t></w:r></w:p>'
    '<w:p><w:pPr><w:outlineLvl w:val="1"/></w:pPr><w:r><w:t>Second chapter</w:t></w:r></w:p>'
    # Body filler: the sweep types at the centre of the page, which must land here,
    # not in the commented paragraph above.
    '<w:p><w:r><w:t>The rich fixture carries the states the parity sweep measures:'
    '</w:t></w:r></w:p>'
    '<w:p><w:r><w:t>a running footer for remove-footer,</w:t></w:r></w:p>'
    '<w:p><w:r><w:t>a field table of contents for update-toc,</w:t></w:r></w:p>'
    # The LAST paragraph carries a SECOND thread: the sweep's caret sits at the
    # document start, so Collaboration ▸ delete-comment consumes thread 1 at the
    # caret and resolve-comment then falls back to the panel's remaining thread —
    # both prove out on one fixture (the threads must anchor DIFFERENT paragraphs
    # for that: one caret, one consumer).
    '<w:p><w:commentRangeStart w:id="2"/>'
    '<w:r><w:t>and an anchored comment for resolve and delete.</w:t></w:r>'
    '<w:commentRangeEnd w:id="2"/>'
    '<w:r><w:commentReference w:id="2"/></w:r></w:p>'
)


def main() -> None:
    src = zipfile.ZipFile(TEMPLATE)
    doc = src.read("word/document.xml").decode()
    rels = src.read("word/_rels/document.xml.rels").decode()
    ct = src.read("[Content_Types].xml").decode()

    # document.xml: the rich body + the default footerReference (first in sectPr,
    # where the schema puts the header/footer references).
    assert '<w:body><w:p><w:r/><w:r/></w:p><w:sectPr>' in doc, "unexpected template body"
    doc = doc.replace(
        "<w:body><w:p><w:r/><w:r/></w:p><w:sectPr>",
        f"<w:body>{BODY}<w:sectPr>"
        '<w:footerReference w:type="default" r:id="rId6"/>',
    )

    # Relationships: rId6 footer, rId7 comments (the blank template ends at rId5).
    assert "</Relationships>" in rels
    rels = rels.replace(
        "</Relationships>",
        '<Relationship Id="rId6" Type="http://schemas.openxmlformats.org/'
        'officeDocument/2006/relationships/footer" Target="footer1.xml" />'
        '<Relationship Id="rId7" Type="http://schemas.openxmlformats.org/'
        'officeDocument/2006/relationships/comments" Target="comments.xml" />'
        "</Relationships>",
    )

    # Content types for the two new parts.
    assert "</Types>" in ct
    ct = ct.replace(
        "</Types>",
        '<Override PartName="/word/footer1.xml" ContentType="application/vnd.'
        'openxmlformats-officedocument.wordprocessingml.footer+xml"/>'
        '<Override PartName="/word/comments.xml" ContentType="application/vnd.'
        'openxmlformats-officedocument.wordprocessingml.comments+xml"/>'
        "</Types>",
    )

    with zipfile.ZipFile(OUT, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as out:
        for name in src.namelist():
            if name.endswith("/"):
                continue
            data = src.read(name)
            if name == "word/document.xml":
                data = doc.encode()
            elif name == "word/_rels/document.xml.rels":
                data = rels.encode()
            elif name == "[Content_Types].xml":
                data = ct.encode()
            info = zipfile.ZipInfo(name, date_time=(2026, 12, 5, 9, 0, 0))
            out.writestr(info, data, zipfile.ZIP_DEFLATED, compresslevel=9)
        for name, part in (("word/footer1.xml", FOOTER), ("word/comments.xml", COMMENTS)):
            info = zipfile.ZipInfo(name, date_time=(2026, 12, 5, 9, 0, 0))
            out.writestr(info, part.encode(), zipfile.ZIP_DEFLATED, compresslevel=9)
    src.close()
    print(f"rich-fixture: wrote {OUT} ({OUT.stat().st_size} B)")


if __name__ == "__main__":
    main()
