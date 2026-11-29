#!/usr/bin/env bash
# Gate: OPS-MULTIPAGE multipage module (two-column grid, zoom fit). Run from anywhere.
cd "$(git rev-parse --show-toplevel)" && bash apps/web/apps/ribbon-leptos/gate/common.sh apps/web/apps/ribbon-leptos/gate/multipage.cjs
