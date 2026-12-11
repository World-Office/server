#!/usr/bin/env bash
# Gate: MARKS (Home > Paragraph > Show/Hide ¶). Run from anywhere.
cd "$(git rev-parse --show-toplevel)" && bash apps/web/apps/ribbon-leptos/gate/common.sh apps/web/apps/ribbon-leptos/gate/marks.cjs
