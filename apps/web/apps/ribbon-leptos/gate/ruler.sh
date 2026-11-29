#!/usr/bin/env bash
# Gate: RULER — the horizontal ruler above page 1 (margin bands, ticks, caret indent markers).
cd "$(git rev-parse --show-toplevel)" && bash apps/web/apps/ribbon-leptos/gate/common.sh apps/web/apps/ribbon-leptos/gate/ruler.cjs
