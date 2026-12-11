#!/usr/bin/env bash
# Gate: the Layout tab's WRAPPING control (#wrapping) — a floating image square-wraps the
# following paragraph's lines beside it; the control's panel takes the typed mode (none /
# square) through set-wrap and the page's text ink moves with it (the pixel claim).
cd "$(git rev-parse --show-toplevel)" && bash apps/web/apps/ribbon-leptos/gate/common.sh apps/web/apps/ribbon-leptos/gate/wrapping.cjs
