#!/usr/bin/env bash
# Gate: #code-block (Home > Styles, command `codeBlock`) — the engine restyles the paragraph's
# runs (Consolas + #F5F5F5 highlight + spacing), the highlight really paints, undo/redo carry it.
cd "$(git rev-parse --show-toplevel)" && bash apps/web/apps/ribbon-leptos/gate/common.sh apps/web/apps/ribbon-leptos/gate/code-block.cjs
