#!/usr/bin/env bash
# Gate: #view-multiple-pages (View > Zoom, command `multiplePages`) — the two-page grid really
# engages: the .pages container, the CSS grid, and the pages' own boxes side by side.
cd "$(git rev-parse --show-toplevel)" && bash apps/web/apps/ribbon-leptos/gate/common.sh apps/web/apps/ribbon-leptos/gate/view-multiple-pages.cjs
