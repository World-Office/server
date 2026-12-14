#!/usr/bin/env python3
"""Regenerate the OO dialog contract golden (gate/dialogs/oo-contract.json).

Source of truth: the ONLYOFFICE documentserver tree in the LOCAL container
(nc-ooh-onlyoffice-1 on legion; override with OO_DS_CONTAINER). For every dialog
the script lists the view's `this.(txt|str|text)*` keys (the ids the view gives
its controls) and resolves each against the flattened documenteditor locale
(en.json) under the view's locale prefix. The output is the RAW extraction —
the human-curated golden (fields[].wo selectors, open steps, deferred reasons)
is committed by hand next to it; a container-less run prints nothing and the
committed golden stands.

    OO_DS_CONTAINER=nc-ooh-onlyoffice-1 /usr/bin/python3 gate/dialogs/oo-contract.py

The rule is mechanical on purpose: `oo_key_count` in the golden is this
extraction's count, so a key the view reaches only through a template local
(`t.textNumberFormat` in PageNumberingDlg) is NOT a generator key — the golden's
`notes` name such controls instead of inflating the count (the caption golden's
precedent). Widening the regex would silently change the count of dialogs
already in the golden (measured 2026-12-14: link 10→15, list 32→33, toc 24→31,
caption 14→24), so it stays `this.`-only. The documenteditor locale carries
the Common.Views.* keys too, so a common view (SearchDialog, InsertTableDialog)
resolves exactly like a DE.Views one.

L-CONTRACT (ledger truth 2/3): five ledger rows carried L4 with ZERO contract
coverage — table, image, comment, pagenumber, textfromfile. The OO windows are
listed in DIALOGS below; their goldens are declared `pending` — the Leptos
editor ships none of them, so every OO key is a declared deferral with the
measured reason, never a fabricated field. comment and textfromfile are NOT
dialogs in OO's own source and get NO contract entry (NOT_A_DIALOG prints the
measured reason — a declared non-dialog is the truth; a contract entry
invented to turn a row green would be a lie).
"""
import json
import os
import re
import subprocess
import sys

CONTAINER = os.environ.get("OO_DS_CONTAINER", "nc-ooh-onlyoffice-1")
WEB_APPS = "/var/www/onlyoffice/documentserver/web-apps/apps"

# dialog id -> (view file, locale prefix class). The common SearchDialog lives
# under apps/common; the documenteditor views under apps/documenteditor.
DIALOGS = [
    ("search", "common/main/lib/view/SearchDialog.js", "Common.UI.SearchDialog"),
    ("paragraph", "documenteditor/main/app/view/ParagraphSettingsAdvanced.js", "DE.Views.ParagraphSettingsAdvanced"),
    ("link", "documenteditor/main/app/view/HyperlinkSettingsDialog.js", "DE.Views.HyperlinkSettingsDialog"),
    ("margins", "documenteditor/main/app/view/PageMarginsDialog.js", "DE.Views.PageMarginsDialog"),
    ("size", "documenteditor/main/app/view/PageSizeDialog.js", "DE.Views.PageSizeDialog"),
    ("list", "documenteditor/main/app/view/ListSettingsDialog.js", "DE.Views.ListSettingsDialog"),
    ("toc", "documenteditor/main/app/view/TableOfContentsSettings.js", "DE.Views.TableOfContentsSettings"),
    ("columns", "documenteditor/main/app/view/CustomColumnsDialog.js", "DE.Views.CustomColumnsDialog"),
    ("caption", "documenteditor/main/app/view/CaptionDialog.js", "DE.Views.CaptionDialog"),
    # L-CONTRACT (ledger truth 2/3). OO's INSERT-table window is the common
    # "Table Size" dialog (window-insert-table: Number of Columns / Number of
    # Rows) that the Insert > Table grid menu's 'custom' item opens
    # (controller/Toolbar.js:1949; the same window doubles as Split Cell with
    # `split: true`, DocumentHolderExt.js:2708) — the OO window the ledger row
    # dialog.table-dialog.l4 (Rows / Columns) describes. Its strings are inline
    # in the view (no locale keys).
    ("table", "common/main/lib/view/InsertTableDialog.js", "Common.Views.InsertTableDialog"),
    # OO's table FORMATTING window: "Table - advanced settings"
    # (Common.Views.AdvancedSettingsWindow; opened from the right panel's
    # 'Show advanced settings' — view/TableSettings.js:939 — and the table
    # context menu — controller/DocumentHolderExt.js:2180).
    ("tableadvanced", "documenteditor/main/app/view/TableSettingsAdvanced.js", "DE.Views.TableSettingsAdvanced"),
    # OO's image DIALOG is the shared "Image - advanced settings" window
    # (view/ImageSettingsAdvanced.js:50; opened from view/ImageSettings.js:703
    # and the image context menu DocumentHolderExt.js:2630). Insert > Image is
    # a menu into the OS picker / SelectFileDlg / the one-field URL dialog
    # Common.Views.ImageFromUrlDialog (controller/Toolbar.js:1716-2003), no
    # field-level insert dialog. The view is shared with shapes and charts —
    # the generator lists every `this.text*` key; the golden's deferred reasons
    # say which categories the image window hides (isChart / isShape, :1540-1553).
    ("image", "documenteditor/main/app/view/ImageSettingsAdvanced.js", "DE.Views.ImageSettingsAdvanced"),
    # OO's page-number DIALOG is the Header & Footer tab's "Page numbering"
    # window (controller/HeaderFooterTab.js:290, title
    # DE.Controllers.HeaderFooterTab.txtNumberingDlgTitle 'Page Numbering').
    # Insert > Page Number is a position picker that calls api.put_PageNum
    # directly (controller/Toolbar.js:2629), no dialog.
    ("pagenumber", "documenteditor/main/app/view/PageNumberingDlg.js", "DE.Views.PageNumberingDlg"),
]

# Ledger rows that name NO OO dialog — measured in OO's own source (the
# container above), so the generator prints the reason instead of inventing a
# contract entry. id -> (ledger row, the measured reason).
NOT_A_DIALOG = [
    ("comment", "dialog.comment-dialog.l4",
     "not a dialog — a popover: Insert > Comment runs Common.Controllers.Comments."
     "addDummyComment() (controller/DocumentHolder.js:681; common/main/lib/controller/"
     "Comments.js:1432 'dialog = this.getPopover()'), i.e. the comment popover over the "
     "selection plus the left comments list; no DE.Views comment window and no DE.Views "
     "comment locale prefix. The Leptos editor matches: the Insert > Comment control "
     "(id insert-comment) opens the comments side panel on its new-comment input "
     "(ribbon/ops/comments.rs)"),
    ("textfromfile", "dialog.textfromfile-dialog.l4",
     "not a dialog — a menu action: Insert > Text from File (controller/Toolbar.js:1716 "
     "onTextFromFileClick, value 'file') calls api.asc_insertTextFromFile() — the native "
     "OS file picker, no OO view at all (the menu's other item opens the URL dialog "
     "Common.Views.ImageFromUrlDialog). The Leptos editor matches: the text-from-file "
     "control opens a hidden <input type=file accept='.txt,text/plain,.md,.csv'> "
     "(ribbon/ops/file.rs open_picker) with no dialog"),
]

def in_container(path: str) -> str:
    cmd = ["docker", "exec", CONTAINER, "cat", f"{WEB_APPS}/{path}"]
    try:
        return subprocess.run(cmd, capture_output=True, text=True, timeout=60).stdout
    except (OSError, subprocess.SubprocessError):
        return ""


def locale(locale_prefix: str) -> dict:
    raw = in_container("documenteditor/main/locale/en.json")
    if not raw:
        return {}
    try:
        flat = json.loads(raw)
    except json.JSONDecodeError:
        return {}
    return {k[len(locale_prefix) + 1:]: v for k, v in flat.items() if k.startswith(locale_prefix + ".")}


def main() -> int:
    have_container = (
        subprocess.run(["docker", "exec", CONTAINER, "true"], capture_output=True).returncode == 0
    )
    if not have_container:
        print("oo-contract: no container — the committed golden stands", file=sys.stderr)
        return 0
    for dialog, view, prefix in DIALOGS:
        src = in_container(view)
        if not src:
            print(f"== {dialog}: view not readable\n", file=sys.stderr)
            continue
        keys = sorted(set(re.findall(r"this\.(?:txt|str|text)[A-Za-z0-9]+", src)))
        keys = [k[len("this."):] for k in keys]
        loc = locale(prefix)
        print(f"== {dialog} ({len(keys)} keys, {prefix})")
        for k in keys:
            print(f"  {k} = {loc.get(k, '<no locale>')}")
        print()
    for dialog, row, reason in NOT_A_DIALOG:
        print(f"== {dialog}: NO contract entry ({row})\n  {reason}\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
