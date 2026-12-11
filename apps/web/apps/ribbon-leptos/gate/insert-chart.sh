#!/usr/bin/env bash
# Gate: #insert-chart (Insert > Media, command `insertChart`) — the control answers and the
# engine seeds its chart model; what the engine does NOT do (no body block, nothing rendered,
# the Chart Design tab unreachable) is measured and declared.
cd "$(git rev-parse --show-toplevel)" && bash apps/web/apps/ribbon-leptos/gate/common.sh apps/web/apps/ribbon-leptos/gate/insert-chart.cjs
