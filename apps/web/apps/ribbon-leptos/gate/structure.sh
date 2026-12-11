#!/usr/bin/env bash
# Gate: the structure ops — the engine-mapped commands (bulletList, orderedList, taskList,
# pageBreak, blankPage, horizontalRule) through Doc::exec, and the ops/structure module's
# insertTable picker (a fixed 2×2 engine op). Run from anywhere inside the repo.
cd "$(git rev-parse --show-toplevel)" && bash apps/web/apps/ribbon-leptos/gate/common.sh apps/web/apps/ribbon-leptos/gate/structure.cjs
