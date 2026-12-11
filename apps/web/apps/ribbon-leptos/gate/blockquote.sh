#!/usr/bin/env bash
# Gate: #blockquote (Home > Styles) — the engine writes the quote paragraph's indent and
# spacing, the line really moves right on the canvas, and the shape survives save/reload.
cd "$(git rev-parse --show-toplevel)" && bash apps/web/apps/ribbon-leptos/gate/common.sh apps/web/apps/ribbon-leptos/gate/blockquote.cjs
