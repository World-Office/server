#!/usr/bin/env bash
# Gate: #superscript (Home > Font) — the engine run property lands on the selected char, it
# survives save/reload, and the layout really RAISES the glyph (the y is read back).
cd "$(git rev-parse --show-toplevel)" && bash apps/web/apps/ribbon-leptos/gate/common.sh apps/web/apps/ribbon-leptos/gate/superscript.cjs
