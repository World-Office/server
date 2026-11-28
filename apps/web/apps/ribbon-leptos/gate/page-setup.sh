#!/usr/bin/env bash
# Gate: page-setup ops module (pageSize / pageOrientation / pageMargins wired through the host).
# Run from anywhere inside the repo.
cd "$(git rev-parse --show-toplevel)" && bash apps/web/apps/ribbon-leptos/gate/common.sh apps/web/apps/ribbon-leptos/gate/page-setup.cjs
