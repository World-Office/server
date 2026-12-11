#!/usr/bin/env bash
# Gate: the Layout tab's BRING FORWARD control (#bring-forward) — the z-order is a PIXEL
# claim: the selected shape's ring paints over / is covered by the identical rect it shares,
# and bring-forward swaps that paint order (read back through woProbe and the canvas).
cd "$(git rev-parse --show-toplevel)" && bash apps/web/apps/ribbon-leptos/gate/common.sh apps/web/apps/ribbon-leptos/gate/bring-forward.cjs
