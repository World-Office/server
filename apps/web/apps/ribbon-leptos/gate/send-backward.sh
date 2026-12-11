#!/usr/bin/env bash
# Gate: the Layout tab's SEND BACKWARD control (#send-backward) — the z-order is a PIXEL
# claim: the selected shape's ring is covered by the identical rect it shares once
# send-backward swaps the paint order (read back through woProbe and the canvas).
cd "$(git rev-parse --show-toplevel)" && bash apps/web/apps/ribbon-leptos/gate/common.sh apps/web/apps/ribbon-leptos/gate/send-backward.cjs
