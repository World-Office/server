#!/usr/bin/env bash
# Gate: ribbon-leptos Format Painter (ops/clipboard.rs `copyStyle`) — clicking #copy-style arms
# with the caret run's formatting; the next drag-selection paints it through the engine.
# Run from anywhere inside the repo (see gate/common.sh for build + serve + probe).
cd "$(git rev-parse --show-toplevel)" && bash apps/web/apps/ribbon-leptos/gate/common.sh apps/web/apps/ribbon-leptos/gate/format-painter.cjs
