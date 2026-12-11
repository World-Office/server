#!/usr/bin/env bash
# Gate: THEME — ops/theme.rs (interfaceTheme) and styles/ops-theme.css.
# Run from anywhere inside the repo. Needs playwright (WO_E2E_NODE_MODULES).
cd "$(git rev-parse --show-toplevel)" && bash apps/web/apps/ribbon-leptos/gate/common.sh apps/web/apps/ribbon-leptos/gate/theme.cjs
