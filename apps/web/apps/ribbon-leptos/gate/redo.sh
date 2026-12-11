#!/usr/bin/env bash
# Gate: #redo (Home > Clipboard) — the undo/redo chain is proven on the engine's model: the
# undone edit leaves the model, the redo puts it back, byte-exact.
cd "$(git rev-parse --show-toplevel)" && bash apps/web/apps/ribbon-leptos/gate/common.sh apps/web/apps/ribbon-leptos/gate/redo.cjs
