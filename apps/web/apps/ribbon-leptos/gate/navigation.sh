#!/usr/bin/env bash
# Gate: OPS-NAVIGATION navigation pane module (View > Navigation Pane lists the headings and
# moves the caret). Run from anywhere inside the repo.
cd "$(git rev-parse --show-toplevel)" && bash apps/web/apps/ribbon-leptos/gate/common.sh apps/web/apps/ribbon-leptos/gate/navigation.cjs
