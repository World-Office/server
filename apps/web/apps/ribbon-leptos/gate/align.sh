#!/usr/bin/env bash
# Gate: paragraph alignment controls (#align-left/#align-center/#align-right/#align-justify,
# Home > Paragraph) — each command writes the engine's paragraph alignment and it survives the
# save/reload round trip; the declared rendering gap is measured, not assumed.
cd "$(git rev-parse --show-toplevel)" && bash apps/web/apps/ribbon-leptos/gate/common.sh apps/web/apps/ribbon-leptos/gate/align.cjs
