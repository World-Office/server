#!/usr/bin/env bash
# Gate: dead-command register sweep — every ribbon control is driven through the real bus and its
# status classification (DEAD / err / ok / NO-DISPATCH) is asserted against gate/register.json.
# Run from anywhere inside the repo.
cd "$(git rev-parse --show-toplevel)" && bash apps/web/apps/ribbon-leptos/gate/common.sh apps/web/apps/ribbon-leptos/gate/sweep.cjs
