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
    return 0


if __name__ == "__main__":
    sys.exit(main())
