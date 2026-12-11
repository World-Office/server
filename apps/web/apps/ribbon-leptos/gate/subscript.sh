#!/usr/bin/env bash
# Gate: #subscript (Home > Font) — the engine run property lands on the selected char and
# survives save/reload; the measured rendering limit (no lowering) is declared.
cd "$(git rev-parse --show-toplevel)" && bash apps/web/apps/ribbon-leptos/gate/common.sh apps/web/apps/ribbon-leptos/gate/subscript.cjs
