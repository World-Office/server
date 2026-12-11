#!/usr/bin/env bash
# Gate: the Layout tab's MERGE SHAPES control (#merge-shapes) — two shapes multi-selected via
# the Draw select tool's Shift-click merge into ONE union-box shape; the white gap between
# them disappears from the page (the pixel claim), the model loses one shape and grows the
# union extents.
cd "$(git rev-parse --show-toplevel)" && bash apps/web/apps/ribbon-leptos/gate/common.sh apps/web/apps/ribbon-leptos/gate/merge-shapes.cjs
