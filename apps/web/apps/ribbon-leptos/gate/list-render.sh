#!/usr/bin/env bash
# Gate: the engine's list rendering (bullet/ordered/task lists via num_id + ilvl).
# Run from anywhere inside the repo.
cd "$(git rev-parse --show-toplevel)" && bash apps/web/apps/ribbon-leptos/gate/common.sh apps/web/apps/ribbon-leptos/gate/list-render.cjs
